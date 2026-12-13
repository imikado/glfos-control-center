//! Page de la fonctionnalité `presets` (§4.8) : catalogue de règles par
//! catégorie, sélection multiple, bouton « Add selection ». Les presets déjà
//! présents (reconnus par leurs ports) sont grisés.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_firewall::presets::domain::{catalog, is_present, Preset};
use glfos_panel_firewall::Backend;
use glfos_panel_view::ViewContext;
use glfos_ui_kit::push_page;

use crate::{FeatureGroup, RefreshAll};

/// Titre traduit d'une catégorie du catalogue (msgids littéraux, extraits
/// par `xtask i18n`).
fn category_title(id: &str, fallback: &str) -> String {
    match id {
        "common" => gettext("Common services"),
        "gaming" => gettext("Gaming"),
        "connectivity" => gettext("Connectivity"),
        _ => fallback.to_owned(),
    }
}

/// Construit le groupe de lignes de la fonctionnalité : un lien vers la page
/// du catalogue.
pub(crate) fn group(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::new();
    let row = adw::ActionRow::builder()
        .title(gettext("Add from presets"))
        .subtitle(gettext("SSH, web, Steam, KDE Connect, Samba and more"))
        .activatable(true)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name("view-list-symbolic"));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    group.add(&row);
    {
        let backend = Rc::clone(backend);
        let ctx = ctx.clone();
        let refresh_all = Rc::clone(refresh_all);
        row.connect_activated(move |_| open_page(&backend, &ctx, &refresh_all));
    }
    Box::new(PresetsGroup { group })
}

fn open_page(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext, refresh_all: &RefreshAll) {
    let page = adw::PreferencesPage::new();
    let selected: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let add = gtk::Button::builder()
        .label(gettext("Add selection"))
        .css_classes(["suggested-action", "pill"])
        .halign(gtk::Align::Center)
        .sensitive(false)
        .build();
    let rules = backend.borrow().features().rules.items().to_vec();
    for category in &catalog().categories {
        let group = adw::PreferencesGroup::builder()
            .title(category_title(&category.id, &category.title))
            .build();
        for preset in &category.presets {
            group.add(&preset_row(
                preset,
                is_present(preset, &rules),
                &selected,
                &add,
            ));
        }
        page.add(&group);
    }
    let footer = adw::PreferencesGroup::new();
    footer.add(&add);
    page.add(&footer);

    {
        let backend = Rc::clone(backend);
        let ctx = ctx.clone();
        let refresh_all = Rc::clone(refresh_all);
        let selected = Rc::clone(&selected);
        add.connect_clicked(move |_| {
            let ids = selected.borrow().clone();
            let added = backend.borrow_mut().add_presets(&ids);
            ctx.navigation.pop();
            ctx.services.pending_changed();
            refresh_all();
            ctx.services.toast(&if added == 0 {
                gettext("The selected presets are already present")
            } else {
                gettext("Rules added")
            });
        });
    }
    push_page(&ctx.navigation, &gettext("Presets"), &page);
}

fn preset_row(
    preset: &Preset,
    present: bool,
    selected: &Rc<RefCell<Vec<String>>>,
    add: &gtk::Button,
) -> adw::ActionRow {
    let subtitle = format!("{} {}", preset.protocol.label(), preset.ports.display());
    let row = adw::ActionRow::builder()
        .title(&preset.name)
        .subtitle(if present {
            format!("{subtitle} — {}", gettext("already open"))
        } else {
            subtitle
        })
        .use_markup(false)
        .sensitive(!present)
        .build();
    let check = gtk::CheckButton::new();
    check.set_valign(gtk::Align::Center);
    check.update_property(&[gtk::accessible::Property::Label(&preset.name)]);
    row.add_prefix(&check);
    row.set_activatable_widget(Some(&check));
    let id = preset.id.clone();
    let selected = Rc::clone(selected);
    let add = add.clone();
    check.connect_toggled(move |check| {
        let mut ids = selected.borrow_mut();
        ids.retain(|i| *i != id);
        if check.is_active() {
            ids.push(id.clone());
        }
        add.set_sensitive(!ids.is_empty());
    });
    row
}

struct PresetsGroup {
    group: adw::PreferencesGroup,
}

impl FeatureGroup for PresetsGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        // Rien à rafraîchir : le catalogue se relit à chaque ouverture de la page.
    }
}
