// SEUL POINT D'INSCRIPTION DES PANNEAUX (spec §4.7).
//
// Une ligne par panneau : identifiant (celui du descripteur, `-` remplacé par
// `_`), crate `core`, crate `ui`, précédée de la feature du panneau. Ce
// fichier est inclus par `glfos-registry` (registres sans GTK) et par
// `glfos-registry-views` (vues GTK) : chacun lui donne son propre
// `glfos_panels!`. Ajouter un panneau : cette ligne, plus sa feature dans
// `Cargo.toml` et `views/Cargo.toml` (fait par `cargo xtask new-panel`).

glfos_panels! {
    // id    crate core         crate ui
    #[cfg(feature = "demo")]
    demo => glfos_panel_demo, glfos_panel_demo_ui;
    #[cfg(feature = "firewall")]
    firewall => glfos_panel_firewall, glfos_panel_firewall_ui;
    #[cfg(feature = "scheduler")]
    scheduler => glfos_panel_scheduler, glfos_panel_scheduler_ui;
    #[cfg(feature = "disks")]
    disks => glfos_panel_disks, glfos_panel_disks_ui;
    #[cfg(feature = "network-shares")]
    network_shares => glfos_panel_network_shares, glfos_panel_network_shares_ui;
    #[cfg(feature = "customization")]
    customization => glfos_panel_customization, glfos_panel_customization_ui;
    #[cfg(feature = "users")]
    users => glfos_panel_users, glfos_panel_users_ui;
    #[cfg(feature = "about")]
    about => glfos_panel_about, glfos_panel_about_ui;
}
