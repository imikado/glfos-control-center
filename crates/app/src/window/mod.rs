//! Fenêtre principale (spec §3.1) : `AdwNavigationSplitView`, barre latérale
//! construite **uniquement** depuis le registre, chargement asynchrone des
//! panneaux (§4.3), barre des modifications en attente (§3.3), bandeaux
//! (glf-update en cours §5.9, branchement §5.8, dernière application §5.8).
//!
//! Aucun code propre à un panneau : tout passe par `PanelDescriptor`,
//! `PanelBackend` et `PanelView`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_core::contract::Ports;
use glfos_panel_api::{Availability, Issue, Loaded, PanelBackend, PanelDescriptor, PanelError};
use glfos_panel_view::{PanelView, ViewContext, ViewServices};
use glfos_registry_views::RegisteredPanel;
use glfos_ui_kit::{issues, update_dialog, PendingBar, Toaster};
use gtk::{gio, glib};

use crate::compose::Composition;
use crate::last_apply;
use crate::sidebar;
mod nav;
mod slot;
mod status;

pub use slot::PanelSlot;

/// État partagé de la fenêtre.
pub struct Inner {
    /// Fenêtre.
    pub window: adw::ApplicationWindow,
    split: adw::NavigationSplitView,
    list: gtk::ListBox,
    search: gtk::SearchEntry,
    content_page: adw::NavigationPage,
    content_stack: gtk::Stack,
    /// Toasts.
    pub toaster: Toaster,
    pending_bar: PendingBar,
    update_banner: adw::Banner,
    wiring_banner: adw::Banner,
    last_apply_banner: adw::Banner,
    /// Panneaux, dans l'ordre du registre.
    pub panels: Vec<Rc<PanelSlot>>,
    /// Composition (ports, vérifications, mode).
    pub comp: Composition,
    pending_scheduled: Cell<bool>,
    /// Vrai pendant une application (de **Appliquer** à l'écran de fin).
    pub busy: Cell<bool>,
    wiring_issues: RefCell<Vec<Issue>>,
    update_running: Cell<bool>,
    update_poll_in_flight: Cell<bool>,
    allow_close: Cell<bool>,
    last_apply_detail: RefCell<Option<(String, String)>>,
}

/// Fenêtre principale.
#[derive(Clone)]
pub struct Window(pub Rc<Inner>);

struct Services {
    inner: Weak<Inner>,
    index: usize,
}

impl ViewServices for Services {
    fn toast(&self, message: &str) {
        if let Some(inner) = self.inner.upgrade() {
            inner.toaster.toast(message);
        }
    }

    fn pending_changed(&self) {
        if let Some(inner) = self.inner.upgrade() {
            Window(inner).schedule_pending_update();
        }
    }

    fn request_reload(&self) {
        if let Some(inner) = self.inner.upgrade() {
            let window = Window(inner);
            let index = self.index;
            glib::spawn_future_local(async move { window.load_panel(index).await });
        }
    }

    fn show_error(&self, title: &str, detail: &str) {
        if let Some(inner) = self.inner.upgrade() {
            glfos_ui_kit::show_error(&inner.window, title, detail, None);
        }
    }
}

impl Window {
    /// Construit la fenêtre et ses panneaux, à partir du registre.
    pub fn new(app: &adw::Application, comp: Composition) -> Self {
        let registered = glfos_registry_views::views(&comp.ports);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(gettext("Control Center"))
            .default_width(1000)
            .default_height(700)
            .width_request(360)
            .height_request(294)
            .build();
        if comp.demo.is_some() {
            window.add_css_class("devel");
        }

        // Barre latérale.
        let search = gtk::SearchEntry::builder()
            .placeholder_text(gettext("Search"))
            .margin_start(6)
            .margin_end(6)
            .margin_bottom(6)
            .build();
        search.update_property(&[gtk::accessible::Property::Label(&gettext("Search panels"))]);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label(&gettext("Panels"))]);
        let sidebar_scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let sidebar_toolbar = adw::ToolbarView::new();
        let sidebar_header = adw::HeaderBar::new();
        let title = if comp.demo.is_some() {
            gettext("Control Center (Demo)")
        } else {
            gettext("Control Center")
        };
        sidebar_header.set_title_widget(Some(&adw::WindowTitle::new(&title, "")));
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.add_top_bar(&search);
        sidebar_toolbar.set_content(Some(&sidebar_scroll));
        let sidebar_page = adw::NavigationPage::builder()
            .title(title.as_str())
            .tag("sidebar")
            .child(&sidebar_toolbar)
            .build();

        // Contenu.
        let content_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("preferences-system-symbolic")
            .title(gettext("No Panel"))
            .description(gettext("No panel is available."))
            .build();
        let empty_toolbar = adw::ToolbarView::new();
        empty_toolbar.add_top_bar(&adw::HeaderBar::new());
        empty_toolbar.set_content(Some(&empty));
        content_stack.add_named(&empty_toolbar, Some("empty"));
        let content_page = adw::NavigationPage::builder()
            .title(gettext("Panel"))
            .tag("content")
            .child(&content_stack)
            .build();

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar_page)
            .content(&content_page)
            .min_sidebar_width(220.0)
            .max_sidebar_width(300.0)
            .vexpand(true)
            .build();

        // Bandeaux et barre d'attente, communs aux deux volets.
        let update_banner = adw::Banner::new("");
        let wiring_banner = adw::Banner::builder()
            .button_label(gettext("_Details"))
            .build();
        let last_apply_banner = adw::Banner::builder()
            .button_label(gettext("_Dismiss"))
            .build();
        let pending_bar = PendingBar::new();
        let outer = adw::ToolbarView::new();
        outer.set_content(Some(&split));
        outer.add_bottom_bar(&last_apply_banner);
        outer.add_bottom_bar(&wiring_banner);
        outer.add_bottom_bar(&update_banner);
        outer.add_bottom_bar(pending_bar.widget());
        let toaster = Toaster::new();
        toaster.set_child(&outer);
        window.set_content(Some(toaster.widget()));

        // Repli en navigation simple sur fenêtre étroite (§3.1).
        let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            600.0,
            adw::LengthUnit::Sp,
        ));
        breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(breakpoint);

        let panels = registered
            .into_iter()
            .map(|panel| Rc::new(Self::make_slot(panel)))
            .collect::<Vec<_>>();

        let inner = Rc::new(Inner {
            window,
            split,
            list,
            search,
            content_page,
            content_stack,
            toaster,
            pending_bar,
            update_banner,
            wiring_banner,
            last_apply_banner,
            panels,
            comp,
            pending_scheduled: Cell::new(false),
            busy: Cell::new(false),
            wiring_issues: RefCell::new(Vec::new()),
            update_running: Cell::new(false),
            update_poll_in_flight: Cell::new(false),
            allow_close: Cell::new(false),
            last_apply_detail: RefCell::new(None),
        });
        let this = Window(inner);
        this.setup_sidebar();
        this.setup_panels();
        this.setup_actions();
        this.setup_close();
        this.update_apply_sensitivity();
        this
    }

    fn weak(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    fn setup_actions(&self) {
        let inner = &self.0;
        let search = gio::SimpleAction::new("search", None);
        let weak = self.weak();
        search.connect_activate(move |_, _| {
            if let Some(inner) = weak.upgrade() {
                inner.split.set_show_content(false);
                inner.search.grab_focus();
            }
        });
        inner.window.add_action(&search);

        let w = self.clone();
        inner
            .pending_bar
            .connect_apply(move || crate::apply::start(&w));
        let w = self.clone();
        inner
            .pending_bar
            .connect_discard(move || crate::apply::confirm_discard(&w));
        let w = self.clone();
        inner
            .pending_bar
            .connect_view(move || crate::apply::show_summary(&w));

        let weak = self.weak();
        inner.wiring_banner.connect_button_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                let detail = inner
                    .wiring_issues
                    .borrow()
                    .iter()
                    .map(|i| match &i.path {
                        Some(p) => format!("{} ({})", i.message, p.display()),
                        None => i.message.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                glfos_ui_kit::show_error(
                    &inner.window,
                    &gettext("Changes cannot be applied"),
                    &detail,
                    None,
                );
            }
        });
        let weak = self.weak();
        inner
            .last_apply_banner
            .connect_button_clicked(move |banner| {
                banner.set_revealed(false);
                if let Some(inner) = weak.upgrade() {
                    if let Some((title, detail)) = inner.last_apply_detail.borrow_mut().take() {
                        glfos_ui_kit::show_error(&inner.window, &title, &detail, None);
                    }
                }
            });
    }

    fn setup_close(&self) {
        let weak = self.weak();
        self.0.window.connect_close_request(move |window| {
            let Some(inner) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if inner.allow_close.get() {
                return glib::Propagation::Proceed;
            }
            let w = Window(inner.clone());
            let pending = w.pending_count();
            if !inner.busy.get() && pending == 0 {
                return glib::Propagation::Proceed;
            }
            let (heading, body) = if inner.busy.get() {
                (
                    gettext("An application is in progress"),
                    gettext("The system rebuild continues in the background if you close the window; its result will be shown at the next launch."),
                )
            } else {
                (
                    gettext("Discard pending changes?"),
                    glfos_ui_kit::pending_bar::count_text(pending)
                        + ". "
                        + &gettext("They will be lost if you close the window."),
                )
            };
            let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
            dialog.add_response("cancel", &gettext("_Cancel"));
            dialog.add_response("close", &gettext("_Close Anyway"));
            dialog.set_response_appearance("close", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            let weak = Rc::downgrade(&inner);
            let window = window.clone();
            dialog.connect_response(Some("close"), move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    inner.allow_close.set(true);
                }
                window.close();
            });
            dialog.present(Some(&inner.window));
            glib::Propagation::Stop
        });
    }

    /// Ports partagés.
    pub fn ports(&self) -> &Ports {
        &self.0.comp.ports
    }

    /// Préflight partagé.
    pub fn preflight(&self) -> Arc<dyn crate::preflight::Preflight> {
        self.0.comp.preflight.clone()
    }

    /// Sélectionne un panneau fautif (validation, §3.3 point 4).
    pub fn focus_panel(&self, id: &str) {
        self.show_panel(id);
    }
}
