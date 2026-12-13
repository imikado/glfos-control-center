//! Barre latérale (groupes, ordre, recherche) et navigation entre panneaux (§3.1, §3.4).

use super::*;

impl Window {
    pub(super) fn setup_sidebar(&self) {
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

    pub(super) fn setup_panels(&self) {
        for slot in &self.0.panels {
            self.0
                .content_stack
                .add_named(&slot.navigation, Some(slot.descriptor.id));
        }
    }

    /// Panneau par identifiant.
    pub fn slot_by_id(&self, id: &str) -> Option<Rc<PanelSlot>> {
        self.0
            .panels
            .iter()
            .find(|s| s.descriptor.id == id)
            .cloned()
    }

    pub(super) fn index_of(&self, id: &str) -> Option<usize> {
        self.0.panels.iter().position(|s| s.descriptor.id == id)
    }

    pub(super) fn first_visible_id(&self) -> Option<String> {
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

    pub(super) fn show_first(&self) {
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
        self.notify_visibility();
    }
}
