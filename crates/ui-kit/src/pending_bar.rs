//! Barre des modifications en attente (spec §3.1, §3.3) : compteur, **Voir**,
//! **Annuler**, **Appliquer**.

use adw::prelude::*;
use gettextrs::{gettext, ngettext};

/// Barre d'action globale, révélée quand des modifications attendent.
#[derive(Clone)]
pub struct PendingBar {
    revealer: gtk::Revealer,
    label: gtk::Label,
    view: gtk::Button,
    discard: gtk::Button,
    apply: gtk::Button,
}

impl Default for PendingBar {
    fn default() -> Self {
        Self::new()
    }
}

/// Texte du compteur.
pub fn count_text(count: usize) -> String {
    ngettext(
        "{n} pending change",
        "{n} pending changes",
        u32::try_from(count).unwrap_or(u32::MAX),
    )
    .replace("{n}", &count.to_string())
}

impl PendingBar {
    /// Barre masquée.
    pub fn new() -> Self {
        let bar = gtk::ActionBar::new();
        let icon = gtk::Image::from_icon_name("media-record-symbolic");
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let label = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        label.set_accessible_role(gtk::AccessibleRole::Status);
        let start = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        start.append(&icon);
        start.append(&label);
        bar.pack_start(&start);

        let view = gtk::Button::with_mnemonic(&gettext("_View"));
        view.set_tooltip_text(Some(&gettext(
            "Show a summary of the pending changes and of the generated files",
        )));
        let discard = gtk::Button::with_mnemonic(&gettext("_Discard"));
        discard.set_tooltip_text(Some(&gettext("Forget all pending changes")));
        let apply = gtk::Button::with_mnemonic(&gettext("_Apply"));
        apply.add_css_class("suggested-action");
        apply.set_tooltip_text(Some(&gettext(
            "Apply all pending changes with a single authentication",
        )));
        bar.pack_end(&apply);
        bar.pack_end(&discard);
        bar.pack_end(&view);

        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .child(&bar)
            .reveal_child(false)
            .build();
        PendingBar {
            revealer,
            label,
            view,
            discard,
            apply,
        }
    }

    /// Met à jour le compteur ; la barre est masquée à zéro.
    pub fn set_count(&self, count: usize) {
        self.label.set_label(&count_text(count));
        self.revealer.set_reveal_child(count > 0);
    }

    /// Active ou non **Appliquer** (`reason` explique pourquoi c'est impossible :
    /// helper introuvable, application en cours…).
    pub fn set_apply_enabled(&self, enabled: bool, reason: Option<&str>) {
        self.apply.set_sensitive(enabled);
        let tooltip = match reason {
            Some(reason) if !enabled => reason.to_owned(),
            _ => gettext("Apply all pending changes with a single authentication"),
        };
        self.apply
            .set_tooltip_text(Some(&crate::text::gtk_text(&tooltip)));
    }

    /// Clic sur **Voir**.
    pub fn connect_view(&self, f: impl Fn() + 'static) {
        self.view.connect_clicked(move |_| f());
    }

    /// Clic sur **Annuler**.
    pub fn connect_discard(&self, f: impl Fn() + 'static) {
        self.discard.connect_clicked(move |_| f());
    }

    /// Clic sur **Appliquer**.
    pub fn connect_apply(&self, f: impl Fn() + 'static) {
        self.apply.connect_clicked(move |_| f());
    }

    /// Widget à placer en bas de la fenêtre.
    pub fn widget(&self) -> &gtk::Revealer {
        &self.revealer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_text_uses_plural_forms() {
        assert_eq!(count_text(1), "1 pending change");
        assert_eq!(count_text(3), "3 pending changes");
    }
}
