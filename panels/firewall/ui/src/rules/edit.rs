//! Page d'ajout et de modification d'une règle (poussée dans la navigation
//! du panneau, §3.1) : nom, protocole, et un port, une plage ou plusieurs
//! ports. Validation en direct avec le domaine de la crate `core`.

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_firewall::rules::domain::validate_against;
use glfos_panel_firewall::shared::{parse_port_list, PortSpec, Protocol, Rule};
use glfos_ui_kit::push_page;

use super::Inner;

const PROTOCOLS: [Protocol; 3] = [Protocol::Tcp, Protocol::Udp, Protocol::Both];

/// Widgets du formulaire.
struct Form {
    name: adw::EntryRow,
    protocol: adw::ComboRow,
    mode: adw::ComboRow,
    single: adw::EntryRow,
    from: adw::EntryRow,
    to: adw::EntryRow,
    several: adw::EntryRow,
    error: gtk::Label,
    save: gtk::Button,
}

fn combo(title: &str, items: &[String]) -> adw::ComboRow {
    let strings: Vec<&str> = items.iter().map(String::as_str).collect();
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&strings))
        .build()
}

fn single_port(text: &str) -> Result<u16, String> {
    match parse_port_list(text)?.as_slice() {
        [port] => Ok(*port),
        _ => Err("Enter a single port".into()),
    }
}

impl Form {
    /// Règle décrite par le formulaire, ou le message d'erreur à afficher.
    fn read(&self, enabled: bool) -> Result<Rule, String> {
        let ports = match self.mode.selected() {
            0 => PortSpec::Single(single_port(&self.single.text())?),
            1 => PortSpec::Range(
                single_port(&self.from.text())?,
                single_port(&self.to.text())?,
            ),
            _ => PortSpec::from_list(&parse_port_list(&self.several.text())?)
                .ok_or_else(|| String::from("Enter at least one port"))?,
        };
        let protocol = PROTOCOLS
            .get(self.protocol.selected() as usize)
            .copied()
            .unwrap_or(Protocol::Tcp);
        let mut rule = Rule::new(self.name.text().trim(), protocol, ports);
        rule.enabled = enabled;
        Ok(rule)
    }

    /// Montre les champs du mode de ports choisi.
    fn show_mode(&self) {
        let mode = self.mode.selected();
        self.single.set_visible(mode == 0);
        self.from.set_visible(mode == 1);
        self.to.set_visible(mode == 1);
        self.several.set_visible(mode == 2);
    }

    fn fill(&self, rule: &Rule) {
        self.name.set_text(&rule.name);
        let index = PROTOCOLS.iter().position(|p| *p == rule.protocol);
        self.protocol.set_selected(index.unwrap_or(0) as u32);
        match &rule.ports {
            PortSpec::Single(p) => {
                self.mode.set_selected(0);
                self.single.set_text(&p.to_string());
            }
            PortSpec::Range(a, b) => {
                self.mode.set_selected(1);
                self.from.set_text(&a.to_string());
                self.to.set_text(&b.to_string());
            }
            PortSpec::Multiple(_) => {
                self.mode.set_selected(2);
                self.several.set_text(&rule.ports.display());
            }
        }
    }
}

/// Ouvre la page : `index` désigne la règle à modifier, `None` pour une
/// nouvelle règle.
pub(super) fn open(inner: &Rc<Inner>, index: Option<usize>) {
    let existing: Option<Rule> = index.and_then(|i| {
        inner
            .backend
            .borrow()
            .features()
            .rules
            .items()
            .get(i)
            .cloned()
    });
    let form = Rc::new(Form {
        name: adw::EntryRow::builder().title(gettext("Name")).build(),
        protocol: combo(
            &gettext("Protocol"),
            &["TCP".into(), "UDP".into(), "TCP+UDP".into()],
        ),
        mode: combo(
            &gettext("Ports"),
            &[
                gettext("Single port"),
                gettext("Range"),
                gettext("Several ports"),
            ],
        ),
        single: adw::EntryRow::builder().title(gettext("Port")).build(),
        from: adw::EntryRow::builder().title(gettext("From")).build(),
        to: adw::EntryRow::builder().title(gettext("To")).build(),
        several: adw::EntryRow::builder()
            .title(gettext("Ports, separated by commas"))
            .build(),
        error: gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["error", "caption"])
            .build(),
        save: gtk::Button::builder()
            .label(if existing.is_some() {
                gettext("Save")
            } else {
                gettext("Add")
            })
            .css_classes(["suggested-action", "pill"])
            .halign(gtk::Align::Center)
            .build(),
    });
    if let Some(rule) = &existing {
        form.fill(rule);
    }

    let group = adw::PreferencesGroup::new();
    for widget in [
        form.name.upcast_ref::<gtk::Widget>(),
        form.protocol.upcast_ref(),
        form.mode.upcast_ref(),
        form.single.upcast_ref(),
        form.from.upcast_ref(),
        form.to.upcast_ref(),
        form.several.upcast_ref(),
    ] {
        group.add(widget);
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&group);
    content.append(&form.error);
    content.append(&form.save);
    let clamp = adw::Clamp::builder()
        .maximum_size(640)
        .child(&content)
        .build();
    let scrolled = gtk::ScrolledWindow::builder().child(&clamp).build();

    let enabled = existing.as_ref().is_none_or(|r| r.enabled);
    let validate = {
        let form = Rc::clone(&form);
        let weak = Rc::downgrade(inner);
        Rc::new(move || {
            let Some(inner) = weak.upgrade() else { return };
            let verdict = form.read(enabled).and_then(|rule| {
                let backend = inner.backend.borrow();
                let others: Vec<Rule> = backend
                    .features()
                    .rules
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| Some(*i) != index)
                    .map(|(_, r)| r.clone())
                    .collect();
                validate_against(&rule, &others)
                    .map(|()| rule)
                    .map_err(|e| e.message)
            });
            match verdict {
                Ok(_) => {
                    form.error.set_label("");
                    form.error.set_visible(false);
                    form.save.set_sensitive(true);
                }
                Err(message) => {
                    // Pas de message tant que le formulaire est vide.
                    let untouched = form.name.text().is_empty();
                    form.error.set_label(&gettext(&message));
                    form.error.set_visible(!untouched);
                    form.save.set_sensitive(false);
                }
            }
        })
    };
    form.show_mode();
    for row in [
        &form.name,
        &form.single,
        &form.from,
        &form.to,
        &form.several,
    ] {
        let validate = Rc::clone(&validate);
        row.connect_changed(move |_| validate());
    }
    for row in [&form.protocol, &form.mode] {
        let validate = Rc::clone(&validate);
        let form = Rc::clone(&form);
        row.connect_selected_notify(move |_| {
            form.show_mode();
            validate();
        });
    }
    validate();

    {
        let form = Rc::clone(&form);
        let weak = Rc::downgrade(inner);
        form.clone().save.connect_clicked(move |_| {
            let Some(inner) = weak.upgrade() else { return };
            let Ok(rule) = form.read(enabled) else { return };
            let result = match index {
                Some(i) => inner
                    .backend
                    .borrow_mut()
                    .features_mut()
                    .rules
                    .update(i, rule),
                None => inner
                    .backend
                    .borrow_mut()
                    .features_mut()
                    .rules
                    .add(rule)
                    .map(|_| ()),
            };
            match result {
                Ok(()) => {
                    inner.ctx.navigation.pop();
                    inner.changed();
                }
                Err(error) => inner.ctx.services.toast(&gettext(&error.message)),
            }
        });
    }
    let title = if existing.is_some() {
        gettext("Edit rule")
    } else {
        gettext("Add a rule")
    };
    push_page(&inner.ctx.navigation, &title, &scrolled);
}
