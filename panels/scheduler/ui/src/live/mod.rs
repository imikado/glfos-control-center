//! Page de la fonctionnalité `live` (§4.8) : interrupteur, modes en cartes,
//! choix de l'ordonnanceur. Réglage immédiat (§3.3) : marqué comme tel, sans
//! bouton Appliquer.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_scheduler::live::domain::LiveModel;
use glfos_panel_scheduler::shared::{Intent, Mode, SCHEDULERS};
use glfos_ui_kit::marks;

use crate::hub::{FeatureGroup, Hub};
use crate::labels::{mode_icon, mode_subtitle, mode_title, sched_description, sched_label};

/// Construit les groupes de la fonctionnalité.
pub(crate) fn group(hub: &Rc<Hub>) -> Rc<dyn FeatureGroup> {
    // État et interrupteur.
    let status_row = adw::ActionRow::builder().build();
    let badge = gtk::Label::builder()
        .valign(gtk::Align::Center)
        .css_classes(["caption-heading"])
        .build();
    status_row.add_suffix(&badge);
    let enable = adw::SwitchRow::builder()
        .title(gettext("Turn on the optimized scheduler"))
        .subtitle(gettext("Spreads the processor's work better"))
        .build();
    enable.add_suffix(&marks::immediate_tag());
    let status_group = adw::PreferencesGroup::builder()
        .description(marks::immediate_group_description())
        .build();
    status_group.add(&status_row);
    status_group.add(&enable);

    // Modes en cartes.
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();
    let mut cards: Vec<(Mode, gtk::ToggleButton)> = Vec::new();
    for (i, mode) in Mode::CARDS.into_iter().enumerate() {
        let card = mode_card(mode);
        if let Some((_, first)) = cards.first() {
            card.set_group(Some(first));
        }
        grid.attach(&card, (i % 2) as i32, (i / 2) as i32, 1, 1);
        cards.push((mode, card));
    }
    let modes_group = adw::PreferencesGroup::builder()
        .title(gettext("Mode"))
        .build();
    modes_group.add(&grid);

    // Avancé : choix de l'ordonnanceur.
    let names: Vec<String> = SCHEDULERS.iter().map(|s| sched_label(s)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let sched_row = adw::ComboRow::builder()
        .title(gettext("Scheduler"))
        .model(&gtk::StringList::new(&names))
        .build();
    sched_row.add_suffix(&marks::immediate_tag());
    let advanced = adw::ExpanderRow::builder()
        .title(gettext("Advanced"))
        .build();
    advanced.add_row(&sched_row);
    let advanced_group = adw::PreferencesGroup::new();
    advanced_group.add(&advanced);

    let page = Rc::new(LiveGroup {
        hub: Rc::downgrade(hub),
        groups: [status_group, modes_group, advanced_group],
        status_row,
        badge,
        enable: enable.clone(),
        cards: cards.clone(),
        sched_row: sched_row.clone(),
        syncing: Cell::new(false),
    });

    {
        let page = Rc::clone(&page);
        enable.connect_active_notify(move |row| {
            if page.syncing.get() {
                return;
            }
            let Some(hub) = page.hub.upgrade() else {
                return;
            };
            let intent = if row.is_active() {
                hub.backend.borrow().live().model().target()
            } else {
                Intent::Stop
            };
            hub.change(intent);
        });
    }
    for (mode, button) in cards {
        let page = Rc::clone(&page);
        button.connect_toggled(move |b| {
            if page.syncing.get() || !b.is_active() {
                return;
            }
            let Some(hub) = page.hub.upgrade() else {
                return;
            };
            let sched = hub.backend.borrow().live().model().selection.sched.clone();
            hub.change(Intent::Apply { sched, mode });
        });
    }
    {
        let page = Rc::clone(&page);
        sched_row.connect_selected_notify(move |row| {
            if page.syncing.get() {
                return;
            }
            let Some(hub) = page.hub.upgrade() else {
                return;
            };
            let Some(sched) = SCHEDULERS.get(row.selected() as usize) else {
                return;
            };
            let (active, mode) = {
                let backend = hub.backend.borrow();
                let model = backend.live().model();
                (model.active(), model.selection.mode)
            };
            if active {
                hub.change(Intent::Apply {
                    sched: (*sched).to_owned(),
                    mode,
                });
            } else {
                hub.select_idle(sched);
            }
        });
    }
    page
}

fn mode_card(mode: Mode) -> gtk::ToggleButton {
    let icon = gtk::Image::from_icon_name(mode_icon(mode));
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    let title = gtk::Label::builder()
        .label(mode_title(mode))
        .xalign(0.0)
        .css_classes(["heading"])
        .build();
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.append(&icon);
    head.append(&title);
    let subtitle = gtk::Label::builder()
        .label(mode_subtitle(mode))
        .xalign(0.0)
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 4);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&head);
    content.append(&subtitle);
    gtk::ToggleButton::builder()
        .child(&content)
        .css_classes(["card"])
        .build()
}

struct LiveGroup {
    hub: std::rc::Weak<Hub>,
    groups: [adw::PreferencesGroup; 3],
    status_row: adw::ActionRow,
    badge: gtk::Label,
    enable: adw::SwitchRow,
    cards: Vec<(Mode, gtk::ToggleButton)>,
    sched_row: adw::ComboRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    syncing: Cell<bool>,
}

impl LiveGroup {
    fn show_status(&self, model: &LiveModel) {
        let active = model.active();
        self.badge.set_label(&if active {
            gettext("Active")
        } else {
            gettext("Inactive")
        });
        self.badge
            .remove_css_class(if active { "dim-label" } else { "success" });
        self.badge
            .add_css_class(if active { "success" } else { "dim-label" });
        if active {
            let name = model
                .live
                .sched
                .as_deref()
                .map(sched_label)
                .unwrap_or_else(|| gettext("Unknown scheduler"));
            self.status_row.set_title(&if model.kernel_enabled() {
                gettext("Optimized scheduler on")
            } else {
                gettext("Starting the optimized scheduler…")
            });
            let mode = mode_title(model.live.mode.unwrap_or(Mode::Auto));
            // TRANSLATORS: keep {scheduler} and {mode}, e.g. "LAVD · Gaming mode".
            let subtitle = gettext("{scheduler} · {mode} mode")
                .replace("{scheduler}", &name)
                .replace("{mode}", &mode);
            self.status_row.set_subtitle(&subtitle);
        } else {
            self.status_row
                .set_title(&gettext("Optimized scheduler off"));
            self.status_row
                .set_subtitle(&gettext("The kernel's standard scheduler is in use"));
        }
    }
}

impl FeatureGroup for LiveGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        self.groups.to_vec()
    }

    fn refresh(&self) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let backend = hub.backend.borrow();
        let model = backend.live().model();
        let usable = backend.is_operational() && model.ready;
        let free = usable && !hub.is_busy();
        let active = model.active();
        let no_settings = gettext("This scheduler has no settings for this mode");
        self.syncing.set(true);

        self.show_status(model);
        self.enable.set_active(active);
        self.enable.set_sensitive(free);

        for (mode, button) in &self.cards {
            let offered = model.modes.contains(mode);
            button.set_active(active && model.selection.mode == *mode);
            button.set_sensitive(active && free && offered);
            button.set_tooltip_text((!offered).then_some(no_settings.as_str()));
        }

        if let Some(index) = SCHEDULERS.iter().position(|s| *s == model.selection.sched) {
            self.sched_row.set_selected(index as u32);
        }
        self.sched_row
            .set_subtitle(&sched_description(&model.selection.sched));
        self.sched_row.set_sensitive(free);

        self.syncing.set(false);
    }
}
