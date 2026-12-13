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

/// État de chargement d'un panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadState {
    /// Pas de chargement en cours.
    Idle,
    /// `load_job()` tourne sur un thread de travail.
    Loading,
}

/// Un panneau dans la fenêtre.
pub struct PanelSlot {
    /// Descripteur.
    pub descriptor: &'static PanelDescriptor,
    /// Backend partagé avec la vue.
    pub backend: Rc<RefCell<dyn PanelBackend>>,
    view: Box<dyn PanelView>,
    load: Cell<LoadState>,
    loaded_once: Cell<bool>,
    built: Cell<bool>,
    hidden: Cell<bool>,
    navigation: adw::NavigationView,
    stack: gtk::Stack,
    issues: gtk::Box,
    holder: gtk::Box,
    row: gtk::ListBoxRow,
    dot: gtk::Image,
    waiters: RefCell<Vec<async_channel::Sender<()>>>,
}

impl PanelSlot {
    /// Vrai si le panneau a des modifications en attente (sans paniquer si
    /// le backend est emprunté ailleurs).
    pub fn has_pending(&self) -> bool {
        self.backend
            .try_borrow()
            .map(|b| b.has_pending_changes())
            .unwrap_or(false)
    }

    /// Titre traduit.
    pub fn title(&self) -> String {
        gettext(self.descriptor.title)
    }

    /// Met à jour la vue après un changement d'état du backend.
    pub fn refresh_view(&self) {
        if self.built.get() {
            self.view.refresh();
        }
    }
}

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

    fn make_slot(panel: RegisteredPanel) -> PanelSlot {
        let RegisteredPanel {
            descriptor,
            backend,
            view,
        } = panel;
        let title = gettext(descriptor.title);

        // Ligne de la barre latérale : icône, titre, pastille « modifié ».
        let icon = gtk::Image::from_icon_name(descriptor.icon_name);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let label = gtk::Label::builder()
            .label(&title)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let dot = gtk::Image::builder()
            .icon_name("document-modified-symbolic")
            .visible(false)
            .tooltip_text(gettext("Pending changes"))
            .css_classes(["accent"])
            .build();
        dot.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Pending changes",
        ))]);
        let row_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        row_box.append(&icon);
        row_box.append(&label);
        row_box.append(&dot);
        let row = gtk::ListBoxRow::builder().child(&row_box).build();
        row.set_widget_name(descriptor.id);
        row.update_property(&[gtk::accessible::Property::Label(&title)]);

        // Page racine du panneau : barre de titre, problèmes, vue.
        let spinner_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .build();
        let spinner = adw::Spinner::builder()
            .width_request(32)
            .height_request(32)
            .build();
        let loading = gtk::Label::new(Some(&gettext("Loading…")));
        loading.set_accessible_role(gtk::AccessibleRole::Status);
        spinner_box.append(&spinner);
        spinner_box.append(&loading);
        let issues = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(12)
            .margin_end(12)
            .margin_top(12)
            .visible(false)
            .build();
        let holder = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .vexpand(true)
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&issues);
        content.append(&holder);
        let stack = gtk::Stack::new();
        stack.add_named(&spinner_box, Some("loading"));
        stack.add_named(&content, Some("content"));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&stack));
        let root = adw::NavigationPage::builder()
            .title(title.as_str())
            .tag(descriptor.id)
            .child(&toolbar)
            .build();
        let navigation = adw::NavigationView::new();
        navigation.add(&root);

        PanelSlot {
            descriptor,
            backend,
            view,
            load: Cell::new(LoadState::Idle),
            loaded_once: Cell::new(false),
            built: Cell::new(false),
            hidden: Cell::new(false),
            navigation,
            stack,
            issues,
            holder,
            row,
            dot,
            waiters: RefCell::new(Vec::new()),
        }
    }

    fn weak(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    fn setup_sidebar(&self) {
        let inner = &self.0;
        let descriptors: Vec<&PanelDescriptor> =
            inner.panels.iter().map(|p| p.descriptor).collect();
        for index in sidebar::display_order(&descriptors) {
            inner.list.append(&inner.panels[index].row);
        }

        let weak = self.weak();
        inner.list.set_filter_func(move |row| {
            let Some(inner) = weak.upgrade() else {
                return true;
            };
            let Some(slot) = Window(inner.clone()).slot_by_id(row.widget_name().as_str()) else {
                return true;
            };
            !slot.hidden.get() && sidebar::matches(&inner.search.text(), slot.descriptor)
        });

        let weak = self.weak();
        inner.list.set_header_func(move |row, before| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let w = Window(inner);
            let group = w
                .slot_by_id(row.widget_name().as_str())
                .map(|s| s.descriptor.group);
            let previous = before
                .and_then(|b| w.slot_by_id(b.widget_name().as_str()))
                .map(|s| s.descriptor.group);
            match group {
                Some(group) if previous != Some(group) => {
                    let label = gtk::Label::builder()
                        .label(sidebar::group_title(group))
                        .xalign(0.0)
                        .margin_start(12)
                        .margin_top(if before.is_some() { 18 } else { 6 })
                        .margin_bottom(6)
                        .css_classes(["heading", "dim-label"])
                        .build();
                    label.set_accessible_role(gtk::AccessibleRole::Heading);
                    row.set_header(Some(&label));
                }
                _ => row.set_header(None::<&gtk::Widget>),
            }
        });

        let weak = self.weak();
        inner.search.connect_search_changed(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner.list.invalidate_filter();
                inner.list.invalidate_headers();
            }
        });
        let weak = self.weak();
        inner.search.connect_activate(move |_| {
            // Entrée : ouvre le premier panneau visible.
            if let Some(inner) = weak.upgrade() {
                let w = Window(inner);
                if let Some(id) = w.first_visible_id() {
                    w.show_panel(&id);
                }
            }
        });
        let weak = self.weak();
        inner.list.connect_row_activated(move |_, row| {
            if let Some(inner) = weak.upgrade() {
                Window(inner).show_panel(row.widget_name().as_str());
            }
        });
    }

    fn setup_panels(&self) {
        for (index, slot) in self.0.panels.iter().enumerate() {
            self.0
                .content_stack
                .add_named(&slot.navigation, Some(slot.descriptor.id));
            let _ = index;
        }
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

    /// Panneau par identifiant.
    pub fn slot_by_id(&self, id: &str) -> Option<Rc<PanelSlot>> {
        self.0
            .panels
            .iter()
            .find(|s| s.descriptor.id == id)
            .cloned()
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.0.panels.iter().position(|s| s.descriptor.id == id)
    }

    fn first_visible_id(&self) -> Option<String> {
        let mut index = 0;
        while let Some(row) = self.0.list.row_at_index(index) {
            if row.is_child_visible() {
                return Some(row.widget_name().to_string());
            }
            index += 1;
        }
        None
    }

    /// Présente la fenêtre, ouvre `panel` (ou le premier panneau), puis
    /// charge tous les panneaux en arrière-plan.
    pub fn present(&self, panel: Option<&str>) {
        self.0.window.present();
        self.open_initial(panel);
        // Après l'affichage : chargement des autres panneaux (panneaux masqués,
        // migrations à proposer, §5.8), un à la fois pour ne pas saturer.
        let w = self.clone();
        glib::spawn_future_local(async move {
            for index in 0..w.0.panels.len() {
                w.load_panel(index).await;
            }
        });
        self.start_update_polling();
        self.check_wiring();
        self.check_last_apply();
    }

    /// Ouvre un panneau demandé par `--panel` (aussi depuis une seconde
    /// instance, §5.8 « Deux fenêtres »).
    pub fn open_initial(&self, panel: Option<&str>) {
        match panel {
            Some(id) if self.slot_by_id(id).is_some() => {
                self.show_panel(id);
                self.0.split.set_show_content(true);
            }
            Some(id) => {
                self.0
                    .toaster
                    .toast(&gettext("Unknown panel “{id}”").replace("{id}", id));
                self.show_first();
            }
            None => self.show_first(),
        }
    }

    fn show_first(&self) {
        if self.0.content_stack.visible_child_name().as_deref() != Some("empty") {
            return;
        }
        match self.first_visible_id() {
            Some(id) => {
                self.show_panel(&id);
                self.0.split.set_show_content(false);
            }
            None => self.0.content_stack.set_visible_child_name("empty"),
        }
    }

    /// Affiche un panneau : sélection, construction de sa vue à la première
    /// ouverture, chargement s'il n'a jamais été chargé.
    pub fn show_panel(&self, id: &str) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let slot = self.0.panels[index].clone();
        if slot.hidden.get() {
            self.0
                .toaster
                .toast(&gettext("This panel is not available on this system."));
            return;
        }
        self.0.list.select_row(Some(&slot.row));
        self.0.content_stack.set_visible_child_name(id);
        self.0.content_page.set_title(&slot.title());
        self.0.split.set_show_content(true);
        if slot.loaded_once.get() {
            self.build_view(index);
        } else {
            let w = self.clone();
            glib::spawn_future_local(async move { w.load_panel(index).await });
        }
    }

    fn build_view(&self, index: usize) {
        let slot = &self.0.panels[index];
        if slot.built.replace(true) {
            return;
        }
        let ctx = ViewContext {
            navigation: slot.navigation.clone(),
            services: Rc::new(Services {
                inner: self.weak(),
                index,
            }),
        };
        let widget = slot.view.build(&ctx);
        widget.set_vexpand(true);
        slot.holder.append(&widget);
    }

    /// Charge (ou recharge) un panneau : `load_job()` sur un thread de
    /// travail, puis `on_loaded()` / `on_load_failed()` sur le thread GTK
    /// (§4.3). Se termine quand le chargement en cours est intégré.
    pub async fn load_panel(&self, index: usize) {
        let slot = self.0.panels[index].clone();
        let (tx, rx) = async_channel::bounded::<()>(1);
        slot.waiters.borrow_mut().push(tx);
        if slot.load.replace(LoadState::Loading) == LoadState::Idle {
            if !slot.loaded_once.get() {
                slot.stack.set_visible_child_name("loading");
            }
            let job = slot.backend.borrow().load_job();
            let w = self.clone();
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(job).await;
                w.finish_load(index, result);
            });
        }
        let _ = rx.recv().await;
    }

    fn finish_load(
        &self,
        index: usize,
        result: Result<Result<Loaded, PanelError>, Box<dyn std::any::Any + Send>>,
    ) {
        let slot = self.0.panels[index].clone();
        {
            let mut backend = slot.backend.borrow_mut();
            match result {
                Ok(Ok(loaded)) => {
                    if let Err(error) = backend.on_loaded(loaded) {
                        tracing::warn!(panel = slot.descriptor.id, %error, "on_loaded failed");
                        backend.on_load_failed(error);
                    }
                }
                Ok(Err(error)) => {
                    tracing::warn!(panel = slot.descriptor.id, %error, "load failed");
                    backend.on_load_failed(error);
                }
                Err(_) => {
                    tracing::error!(panel = slot.descriptor.id, "load job panicked");
                    backend.on_load_failed(PanelError::Other(
                        "the panel loading task stopped unexpectedly".into(),
                    ));
                }
            }
        }
        slot.load.set(LoadState::Idle);
        slot.loaded_once.set(true);
        self.update_slot(index);
        for waiter in slot.waiters.borrow_mut().drain(..) {
            let _ = waiter.try_send(());
        }
    }

    /// Met à jour l'affichage d'un panneau après un chargement : masquage,
    /// problèmes, vue.
    fn update_slot(&self, index: usize) {
        let slot = self.0.panels[index].clone();
        let (availability, health) = {
            let backend = slot.backend.borrow();
            (backend.availability(), backend.health())
        };
        let hidden = matches!(availability, Availability::Hidden(_));
        if let Availability::Hidden(reason) = &availability {
            tracing::info!(panel = slot.descriptor.id, reason, "panel hidden");
        }
        if slot.hidden.replace(hidden) != hidden {
            self.0.list.invalidate_filter();
            self.0.list.invalidate_headers();
        }
        let visible_id = self.0.content_stack.visible_child_name();
        if hidden && visible_id.as_deref() == Some(slot.descriptor.id) {
            self.0.content_stack.set_visible_child_name("empty");
            self.show_first();
        }

        // Problèmes : ceux de `Degraded`, sinon ceux de `health()`.
        while let Some(child) = slot.issues.first_child() {
            slot.issues.remove(&child);
        }
        let (title, list): (String, Vec<Issue>) = match availability {
            Availability::Degraded(issues) => (
                gettext("This panel cannot be used: its files could not be read"),
                issues,
            ),
            _ => (gettext("Notices"), health),
        };
        if !list.is_empty() {
            slot.issues.append(&issues::issues_group(&title, &list));
        }
        slot.issues.set_visible(!list.is_empty());

        slot.stack.set_visible_child_name("content");
        if visible_id.as_deref() == Some(slot.descriptor.id) {
            self.build_view(index);
        }
        slot.refresh_view();
        self.schedule_pending_update();
    }

    /// Recalcule la barre d'attente et les pastilles au prochain passage de
    /// la boucle (les vues appellent `pending_changed` pendant leurs rappels).
    pub fn schedule_pending_update(&self) {
        if self.0.pending_scheduled.replace(true) {
            return;
        }
        let w = self.clone();
        glib::idle_add_local_once(move || {
            w.0.pending_scheduled.set(false);
            w.update_pending();
        });
    }

    /// Nombre de modifications en attente (au moins une par panneau modifié).
    pub fn pending_count(&self) -> usize {
        self.0
            .panels
            .iter()
            .filter(|s| s.has_pending())
            .map(|s| {
                s.backend
                    .try_borrow()
                    .map(|b| b.pending_summary().len().max(1))
                    .unwrap_or(1)
            })
            .sum()
    }

    fn update_pending(&self) {
        for slot in &self.0.panels {
            let pending = slot.has_pending();
            slot.dot.set_visible(pending);
            let label = if pending {
                format!("{}, {}", slot.title(), gettext("pending changes"))
            } else {
                slot.title()
            };
            slot.row
                .update_property(&[gtk::accessible::Property::Label(&label)]);
        }
        self.0.pending_bar.set_count(self.pending_count());
    }

    /// Active ou non **Appliquer** selon le branchement et l'état.
    pub fn update_apply_sensitivity(&self) {
        let inner = &self.0;
        let issues = inner.wiring_issues.borrow();
        if inner.busy.get() {
            inner.pending_bar.set_apply_enabled(
                false,
                Some(&gettext("An application is already in progress")),
            );
        } else if let Some(first) = issues.first() {
            inner
                .pending_bar
                .set_apply_enabled(false, Some(&first.message));
        } else {
            inner.pending_bar.set_apply_enabled(true, None);
        }
    }

    /// Recharge tous les panneaux (après un succès, §3.3 point 6), ou seulement
    /// ceux sans modification en attente.
    pub async fn reload_all(&self, keep_pending: bool) {
        for index in 0..self.0.panels.len() {
            if keep_pending && self.0.panels[index].has_pending() {
                continue;
            }
            self.load_panel(index).await;
        }
    }

    /// Branchement au lancement (§5.8 : pkexec, helper) ; en cas de problème,
    /// bandeau et **Appliquer** désactivé.
    pub fn check_wiring(&self) {
        let preflight = self.0.comp.preflight.clone();
        let w = self.clone();
        glib::spawn_future_local(async move {
            let issues = gio::spawn_blocking(move || preflight.wiring())
                .await
                .unwrap_or_else(|_| vec![Issue::error("wiring check failed")]);
            w.set_wiring(issues);
        });
    }

    /// Enregistre le résultat du contrôle de branchement.
    pub fn set_wiring(&self, issues: Vec<Issue>) {
        let inner = &self.0;
        match issues.first() {
            Some(first) => {
                inner.wiring_banner.set_title(&format!(
                    "{} {}",
                    gettext("Changes cannot be applied:"),
                    first.message
                ));
                inner.wiring_banner.set_revealed(true);
            }
            None => inner.wiring_banner.set_revealed(false),
        }
        *inner.wiring_issues.borrow_mut() = issues;
        self.update_apply_sensitivity();
    }

    fn check_last_apply(&self) {
        let comp_demo = self.0.comp.demo.clone();
        let simulated = self.0.comp.is_simulated();
        let ports: Ports = self.0.comp.ports.clone();
        let w = self.clone();
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || {
                let read = match comp_demo {
                    Some(scenario) => Ok(crate::demo::last_apply(&scenario)),
                    None => ports
                        .fs
                        .read(&ports.paths.last_apply())
                        .map_err(|e| e.to_string()),
                };
                // Un résultat déjà montré n'est pas remontré (marque écrite ici,
                // hors du thread GTK).
                match read {
                    Ok(Some(bytes))
                        if !crate::compose::last_apply_unseen(
                            simulated,
                            &last_apply::content_key(&bytes),
                        ) =>
                    {
                        Ok(None)
                    }
                    other => other,
                }
            })
            .await;
            let Ok(read) = read else {
                return;
            };
            w.show_last_apply(read);
        });
    }

    fn show_last_apply(&self, read: Result<Option<Vec<u8>>, String>) {
        let inner = &self.0;
        let path = inner.comp.ports.paths.last_apply();
        let (title, detail) = match read {
            Ok(None) => return,
            Err(error) => (
                gettext("The result of the last application cannot be read"),
                format!("{}: {error}", path.display()),
            ),
            Ok(Some(bytes)) => match last_apply::parse(&bytes) {
                Err(error) => (
                    gettext("The result of the last application cannot be read"),
                    format!("{}: {error}", path.display()),
                ),
                Ok(last) if last.succeeded() => {
                    if !last.reboot_required {
                        return;
                    }
                    (
                            gettext("The last application succeeded; restart the computer to use the new configuration"),
                            String::new(),
                        )
                }
                Ok(last) => {
                    let when = last
                        .finished_at
                        .map(glfos_ui_kit::time::local_datetime)
                        .unwrap_or_default();
                    (
                        gettext("The last application of changes failed"),
                        [
                            when,
                            last.reason.unwrap_or_default(),
                            last.message.unwrap_or_default(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    )
                }
            },
        };
        inner.last_apply_banner.set_title(&title);
        if detail.is_empty() {
            inner
                .last_apply_banner
                .set_button_label(Some(&gettext("_Dismiss")));
        } else {
            inner
                .last_apply_banner
                .set_button_label(Some(&gettext("_Details")));
            *inner.last_apply_detail.borrow_mut() = Some((title, detail));
        }
        inner.last_apply_banner.set_revealed(true);
    }

    /// Surveillance de glf-update toutes les 2 s, fenêtre visible (§5.9).
    fn start_update_polling(&self) {
        let weak = self.weak();
        let tick = move || {
            let Some(inner) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if inner.window.is_visible() && !inner.update_poll_in_flight.replace(true) {
                let w = Window(inner);
                glib::spawn_future_local(async move { w.poll_update().await });
            }
            glib::ControlFlow::Continue
        };
        tick();
        glib::timeout_add_local(Duration::from_secs(2), tick);
    }

    async fn poll_update(&self) {
        let updates = self.0.comp.ports.updates.clone();
        let status = gio::spawn_blocking(move || updates.status()).await;
        self.0.update_poll_in_flight.set(false);
        let Ok(Ok(status)) = status else {
            return;
        };
        let inner = &self.0;
        match &status.running {
            Some(running) => {
                inner
                    .update_banner
                    .set_title(&update_dialog::banner_text(running.since));
                inner.update_banner.set_revealed(true);
            }
            None => inner.update_banner.set_revealed(false),
        }
        let was_running = inner.update_running.replace(status.running.is_some());
        if was_running && status.running.is_none() && !inner.busy.get() {
            // La mise à jour a pu changer le système : relecture des panneaux
            // sans modification en attente (§5.9).
            if !matches!(
                status.last_result,
                Some(glfos_core::contract::LastRebuild::Failure(_))
            ) {
                inner.toaster.toast(&gettext(
                    "The GLF OS update is finished; panels are reloaded.",
                ));
            }
            self.reload_all(true).await;
        }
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
