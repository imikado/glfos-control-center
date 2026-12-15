//! Widgets communs GTK/Libadwaita du GLF OS Control Center (spec §4.2, §7).
//!
//! | Module | Rôle | Spec |
//! |---|---|---|
//! | [`form`] | lignes de formulaire avec validation en direct | §7 |
//! | [`error_dialog`] | dialogue d'erreur avec « Copier le rapport » (sans secret) | §7 |
//! | [`toast`] | notifications légères | §7 |
//! | [`panel_home`] | page d'accueil d'un panneau, qui dispose ses fonctionnalités | §4.8 |
//! | [`issues`] | problèmes d'un panneau (`Degraded`, prérequis) avec chemin et détail | §4.3, §5.8 |
//! | [`marks`] | réglages immédiats / en attente, visiblement distincts | §3.3 |
//! | [`pending_bar`] | barre des modifications en attente | §3.3 |
//! | [`summary`] | résumé « Voir » : changements par panneau, diff des fichiers | §3.3 |
//! | [`rebuild_dialog`] | dialogue de reconstruction non fermable, journal en direct | §3.3, §5.3 |
//! | [`update_dialog`] | mise à jour glf-update en cours : bandeau, attente | §5.9 |
//! | [`outcome`] | écran de fin : message par code de sortie (pur, testable) | §5.5, §5.8 |
//! | [`ansi`], [`diff`], [`time`] | utilitaires purs | §5.3 |
//!
//! Les panneaux utilisent surtout [`form`], [`panel_home`], [`marks`],
//! [`issues`] et [`error_dialog`] ; le reste sert à la fenêtre principale
//! (`crates/app`). Aucune de ces fonctions ne fait d'E/S : le thread GTK
//! n'est jamais bloqué (§7).

pub mod ansi;
pub mod diff;
pub mod error_dialog;
pub mod form;
pub mod issues;
pub mod marks;
pub mod outcome;
pub mod panel_home;
pub mod pending_bar;
pub mod rebuild_dialog;
pub mod summary;
pub mod text;
pub mod time;
pub mod toast;
pub mod update_dialog;

pub use error_dialog::show_error;
pub use form::ValidatedEntryRow;
pub use outcome::{interpret, ApplyEnd, EndKind, ResultReport};
pub use panel_home::{push_page, PanelHome};
pub use pending_bar::PendingBar;
pub use rebuild_dialog::RebuildDialog;
pub use summary::{FileChange, PanelChanges, SummaryDialog};
pub use text::{gtk_text, markup};
pub use toast::Toaster;
pub use update_dialog::UpdateWaitDialog;
