//! Textes affichés pour les ordonnanceurs, les modes et les problèmes du
//! panneau. Reprend les traductions de glf-scx (mêmes msgids).

use gettextrs::gettext;
use glfos_panel_scheduler::shared::Mode;

pub(crate) fn sched_label(sched: &str) -> String {
    match sched {
        "scx_lavd" => "LAVD",
        "scx_bpfland" => "BPFLand",
        "scx_cosmos" => "Cosmos",
        "scx_p2dq" => "P2DQ",
        "scx_flash" => "Flash",
        "scx_rusty" => "Rusty",
        other => other.trim_start_matches("scx_"),
    }
    .to_owned()
}

pub(crate) fn sched_description(sched: &str) -> String {
    match sched {
        "scx_lavd" => gettext("Recommended for gaming: keeps games smooth under load"),
        "scx_bpfland" => gettext("Favors interactive apps, great for everyday desktop use"),
        "scx_cosmos" => gettext("Lightweight and general purpose"),
        "scx_p2dq" => gettext("Balanced, suits most computers"),
        "scx_flash" => gettext("Shares the processor fairly, with steady latency"),
        "scx_rusty" => gettext("Built for processors with many cores"),
        _ => String::new(),
    }
}

pub(crate) fn mode_title(mode: Mode) -> String {
    match mode {
        Mode::Auto => gettext("Auto"),
        Mode::Gaming => gettext("Gaming"),
        Mode::PowerSave => gettext("Power saving"),
        Mode::LowLatency => gettext("Low latency"),
        Mode::Server => gettext("Server"),
    }
}

pub(crate) fn mode_subtitle(mode: Mode) -> String {
    match mode {
        Mode::Auto => gettext("Scheduler defaults"),
        Mode::Gaming => gettext("Priority to the game in the foreground"),
        Mode::PowerSave => gettext("Laptops, less heat"),
        Mode::LowLatency => gettext("Audio, streaming, responsiveness"),
        Mode::Server => String::new(),
    }
}

pub(crate) fn mode_icon(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto | Mode::Server => "glf-scx-auto-symbolic",
        Mode::Gaming => "glf-scx-gaming-symbolic",
        Mode::PowerSave => "glf-scx-powersave-symbolic",
        Mode::LowLatency => "glf-scx-latency-symbolic",
    }
}

/// Traduit un message de problème du backend (les `msgid` sont écrits ici en
/// toutes lettres pour être extraits par `xgettext`).
pub(crate) fn issue_text(message: &str) -> String {
    match message {
        "Your kernel can't run these schedulers" => {
            gettext("Your kernel can't run these schedulers")
        }
        "GLF-scx needs a Linux kernel with sched-ext (6.12 or newer)." => {
            gettext("GLF-scx needs a Linux kernel with sched-ext (6.12 or newer).")
        }
        "The scx_loader service isn't available" => {
            gettext("The scx_loader service isn't available")
        }
        "Turn on GLF-scx in your GLF-OS configuration, then rebuild." => {
            gettext("Turn on GLF-scx in your GLF-OS configuration, then rebuild.")
        }
        "The scheduler settings cannot be read" => gettext("The scheduler settings cannot be read"),
        "The Processor panel cannot be loaded" => gettext("The Processor panel cannot be loaded"),
        other => other.to_owned(),
    }
}
