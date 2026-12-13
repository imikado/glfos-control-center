//! Aides pour les tests d'interface sans affichage (TEST-20).
//!
//! À réutiliser dans les `ui/tests/` des panneaux :
//! `#[path = "../../../../crates/ui-kit/tests/common/mod.rs"] mod common;`
//! (le chemin dépend de la profondeur du panneau). Les tests se lancent sous
//! un serveur X virtuel :
//!
//! ```text
//! unset WAYLAND_DISPLAY; GDK_BACKEND=x11 xvfb-run -a cargo test -p glfos-ui-kit --test widgets
//! ```
//!
//! GTK n'admet qu'un seul thread « principal » : chaque fichier de tests
//! contient **un seul** `#[test]` qui enchaîne ses scénarios (voir
//! [`run_scenarios`]). Sans affichage, les scénarios sont sautés avec un
//! message, sauf si `GLFOS_CC_REQUIRE_DISPLAY=1` (alors c'est un échec).
#![allow(dead_code)]

use adw::prelude::*;
use gtk::glib;

/// Initialise GTK et libadwaita. Faux (et message) s'il n'y a pas d'affichage.
pub fn init() -> bool {
    if gtk::init().is_err() {
        if std::env::var_os("GLFOS_CC_REQUIRE_DISPLAY").is_some() {
            panic!("GLFOS_CC_REQUIRE_DISPLAY is set but GTK cannot open a display");
        }
        eprintln!("SKIPPED: no display (run under xvfb-run, GDK_BACKEND=x11)");
        return false;
    }
    adw::init().expect("libadwaita init");
    true
}

/// Exécute les scénarios dans l'ordre sur le thread courant ; le premier
/// qui panique fait échouer le test en nommant le scénario.
pub fn run_scenarios(scenarios: &[(&str, fn())]) {
    if !init() {
        return;
    }
    for (name, scenario) in scenarios {
        eprintln!("scenario {name}");
        if let Err(e) = std::panic::catch_unwind(scenario) {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            panic!("scenario `{name}` failed: {msg}");
        }
    }
}

/// Traite les événements en attente pendant `ms` millisecondes.
pub fn pump(ms: u64) {
    let context = glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        while context.iteration(false) {}
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Fenêtre hôte affichée, pour y présenter des dialogues.
pub fn host_window() -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .default_width(900)
        .default_height(700)
        .build();
    window.set_content(Some(&gtk::Label::new(Some("host"))));
    window.present();
    pump(100);
    window
}

/// Tous les descendants de `root` (lui compris), en profondeur d'abord.
pub fn descendants(root: &impl IsA<gtk::Widget>) -> Vec<gtk::Widget> {
    fn walk(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
        out.push(w.clone());
        let mut child = w.first_child();
        while let Some(c) = child {
            walk(&c, out);
            child = c.next_sibling();
        }
    }
    let mut out = Vec::new();
    walk(root.upcast_ref(), &mut out);
    out
}

/// Textes de tous les libellés et zones de texte, visibles ou non.
pub fn all_texts(root: &impl IsA<gtk::Widget>) -> Vec<String> {
    let mut texts = Vec::new();
    for w in descendants(root) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            texts.push(l.label().to_string());
        } else if let Some(t) = w.downcast_ref::<gtk::TextView>() {
            let b = t.buffer();
            texts.push(b.text(&b.start_iter(), &b.end_iter(), false).to_string());
        }
    }
    texts
}

/// Vrai si un texte contient `needle`.
pub fn has_text(root: &impl IsA<gtk::Widget>, needle: &str) -> bool {
    all_texts(root).iter().any(|t| t.contains(needle))
}

/// Bouton dont le libellé (sans `_`) est `label`.
pub fn find_button(root: &impl IsA<gtk::Widget>, label: &str) -> Option<gtk::Button> {
    descendants(root)
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Button>().ok())
        .find(|b| {
            b.label()
                .map(|l| l.replace('_', "") == label)
                .unwrap_or(false)
        })
}

/// Bouton affiché et activé.
pub fn is_usable(button: &gtk::Button) -> bool {
    button.is_visible() && button.is_sensitive() && button.is_mapped()
}

/// Un libellé contenant `needle` est-il affiché à l'écran ?
pub fn label_visible(root: &impl IsA<gtk::Widget>, needle: &str) -> bool {
    descendants(root).into_iter().any(|w| {
        w.downcast_ref::<gtk::Label>()
            .map(|l| l.label().contains(needle) && l.is_mapped())
            .unwrap_or(false)
    })
}

/// Clique (comme l'utilisateur) puis laisse la boucle réagir.
pub fn click(button: &gtk::Button) {
    assert!(button.is_sensitive(), "button is not sensitive");
    button.emit_clicked();
    pump(50);
}
