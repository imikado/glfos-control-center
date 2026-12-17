//! `glfos-control-center` : application GTK, racine de composition (spec §3, §4.2).
//!
//! - instance unique `org.glfos.ControlCenter` : un second lancement active la
//!   fenêtre existante et y ouvre `--panel <id>` (§3.4, §5.8) ;
//! - `--demo` : adaptateurs en mémoire, aucun accès au système (§8.2) ; même
//!   app-id (classe de fenêtre attendue par l'outil de captures), mais
//!   instance indépendante ;
//! - gettext (domaine `glfos-control-center`, §8.4), `tracing` (`GLFOS_CC_LOG`, §8.3).

mod apply;
mod cli;
mod compose;
mod demo;
mod domain_messages;
mod last_apply;
mod preflight;
mod sidebar;
mod window;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

/// Identifiant de l'application (D-Bus, classe de fenêtre, `.desktop`).
pub const APP_ID: &str = "org.glfos.ControlCenter";
/// Domaine gettext unique (§8.4).
pub const GETTEXT_DOMAIN: &str = "glfos-control-center";

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("GLFOS_CC_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

fn init_i18n() {
    // Dossier fixé à la compilation par package.nix (REQ-IMPL-05-001), sinon
    // celui du système.
    let localedir =
        option_env!("GLFOS_CC_LOCALEDIR").unwrap_or("/run/current-system/sw/share/locale");
    // `setlocale` est fait par `gtk_init` (au démarrage de l'application) :
    // l'appeler ici demanderait du code `unsafe`, interdit dans le workspace.
    if let Err(error) = gettextrs::bindtextdomain(GETTEXT_DOMAIN, localedir) {
        tracing::warn!(%error, "bindtextdomain failed");
    }
    let _ = gettextrs::bind_textdomain_codeset(GETTEXT_DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(GETTEXT_DOMAIN);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("glfos-control-center: {error}\n\n{}", cli::USAGE);
            return ExitCode::from(64);
        }
    };
    if options.help {
        print!("{}", cli::USAGE);
        return ExitCode::SUCCESS;
    }
    if options.version {
        println!(
            "glfos-control-center {} ({} panels)",
            env!("CARGO_PKG_VERSION"),
            glfos_registry::descriptors().len()
        );
        return ExitCode::SUCCESS;
    }
    init_logging();
    init_i18n();

    let flags = if options.demo {
        gio::ApplicationFlags::HANDLES_COMMAND_LINE | gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::HANDLES_COMMAND_LINE
    };
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();

    let window: Rc<RefCell<Option<window::Window>>> = Rc::new(RefCell::new(None));
    let primary_options = options.clone();
    app.connect_command_line(move |app, command_line| {
        // Arguments de cette invocation (éventuellement une seconde instance).
        let args: Vec<String> = command_line
            .arguments()
            .iter()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let options = cli::parse(&args).unwrap_or_else(|_| primary_options.clone());
        let existing = window.borrow().clone();
        match existing {
            Some(w) => {
                w.0.window.present();
                w.open_initial(options.panel.as_deref());
            }
            None => {
                let comp = compose::compose(&primary_options);
                let w = window::Window::new(app, comp);
                w.present(options.panel.as_deref());
                *window.borrow_mut() = Some(w);
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.set_accels_for_action("win.search", &["<Control>f"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    let code = app.run_with_args(&std::env::args().take(1).chain(args).collect::<Vec<_>>());
    ExitCode::from(code.get())
}
