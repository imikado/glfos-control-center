//! Dialogue d'erreur avec « Copier le rapport » (spec §7).
//!
//! Le rapport ne contient que le titre, le détail technique fourni par
//! l'appelant et la version : les textes des ports et du helper ne portent
//! jamais de secret (§8.1). Par précaution, les lignes qui ressemblent à une
//! affectation de mot de passe sont masquées ([`redact`]).

use adw::prelude::*;
use gettextrs::gettext;

use crate::text::gtk_text;

/// Texte du rapport copié dans le presse-papiers.
pub fn report_text(title: &str, detail: &str) -> String {
    format!(
        "GLF OS Control Center {}\n{}\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        title,
        redact(detail)
    )
}

/// Masque la valeur des lignes `password=…`, `passwd: …`, `secret …`, `pin=…`
/// (filet de sécurité : aucun texte du socle ne doit en contenir).
pub fn redact(text: &str) -> String {
    const KEYS: [&str; 5] = ["password", "passwd", "secret", "pin", "token"];
    text.lines()
        .map(|line| {
            // `to_ascii_lowercase` garde les positions en octets de `line`.
            let lower = line.to_ascii_lowercase();
            let hit = KEYS.iter().find_map(|key| {
                let start = lower.find(key)?;
                let rest = &lower[start + key.len()..];
                let sep = rest.find(['=', ':'])?;
                // Le séparateur suit directement le mot-clé (espaces et
                // guillemets tolérés).
                rest[..sep]
                    .chars()
                    .all(|c| c.is_whitespace() || c == '"' || c == '\'')
                    .then_some(start + key.len() + sep + 1)
            });
            match hit {
                Some(cut) => format!("{} [REDACTED]", &line[..cut]),
                None => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Affiche une erreur dans un `AdwAlertDialog` : titre, message, détail
/// technique replié, et bouton « Copier le rapport ».
pub fn show_error(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    message: &str,
    detail: Option<&str>,
) {
    let (title, message) = (gtk_text(title), gtk_text(message));
    let dialog = adw::AlertDialog::new(Some(&title), Some(&message));
    if let Some(detail) = detail.filter(|d| !d.trim().is_empty()) {
        let label = gtk::Label::builder()
            .label(gtk_text(detail))
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .xalign(0.0)
            .css_classes(["monospace", "caption"])
            .build();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&label)
            .max_content_height(200)
            .propagate_natural_height(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let expander = gtk::Expander::builder()
            .label(gettext("Details"))
            .child(&scrolled)
            .build();
        dialog.set_extra_child(Some(&expander));
        dialog.add_response("copy", &gettext("_Copy Report"));
    }
    dialog.add_response("close", &gettext("_Close"));
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    let report = gtk_text(&report_text(
        &title,
        &format!("{message}\n\n{}", detail.unwrap_or("")),
    ))
    .into_owned();
    dialog.connect_response(Some("copy"), move |dialog, _| {
        dialog.clipboard().set_text(&report);
    });
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_contains_title_detail_and_version() {
        let report = report_text("Failure", "exit code: 1");
        assert!(report.contains("Failure"));
        assert!(report.contains("exit code: 1"));
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn password_like_lines_are_redacted() {
        let text = "ok line\nsmb password = hunter2\nPIN: 1234\nnot a pinned thing";
        let out = redact(text);
        assert!(!out.contains("hunter2"));
        assert!(!out.contains("1234"));
        assert!(out.contains("ok line"));
        assert!(out.contains("not a pinned thing"));
        assert!(out.contains("smb password = [REDACTED]"));
    }
}
