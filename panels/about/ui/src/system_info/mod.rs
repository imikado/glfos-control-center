//! Page de la fonctionnalité `system-info` (§4.8) : version de GLF OS, canal,
//! génération courante et bureau, en lecture seule. Une valeur illisible est
//! dite « Unknown », jamais laissée vide.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_about::shared::Reading;
use glfos_panel_about::Backend;

use crate::FeatureGroup;

type Getter = fn(&glfos_panel_about::system_info::Info) -> &Reading;

/// Lignes affichées : titre (msgid) et lecteur de la valeur.
fn rows() -> Vec<(String, Getter)> {
    vec![
        (gettext("System"), |i| &i.system),
        (gettext("Version"), |i| &i.version),
        (gettext("Build"), |i| &i.build),
        (gettext("Channel"), |i| &i.channel),
        (gettext("Current generation"), |i| &i.generation),
        (gettext("Desktop"), |i| &i.desktop),
    ]
}

struct SystemInfoGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    rows: Vec<(adw::ActionRow, Getter)>,
}

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("System information"))
        .build();
    let rows = rows()
        .into_iter()
        .map(|(title, getter)| {
            let row = adw::ActionRow::builder()
                .title(glfos_ui_kit::gtk_text(&title).as_ref())
                .subtitle_selectable(true)
                .build();
            row.add_css_class("property");
            group.add(&row);
            (row, getter)
        })
        .collect();
    Box::new(SystemInfoGroup {
        backend: Rc::clone(backend),
        group,
        rows,
    })
}

impl FeatureGroup for SystemInfoGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let info = backend.features().system_info.info();
        self.group.set_visible(info.is_some());
        for (row, getter) in &self.rows {
            let text = match info.map(getter) {
                Some(Reading::Known(value)) => value.clone(),
                _ => gettext("Unknown"),
            };
            row.set_subtitle(&glfos_ui_kit::gtk_text(&text));
        }
    }
}
