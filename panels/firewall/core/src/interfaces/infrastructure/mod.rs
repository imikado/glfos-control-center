//! Infrastructure de la fonctionnalité `interfaces` : adaptateurs des ports
//! déclarés dans `../domain/` (commande, D-Bus…), choisis selon
//! `Ports::mode` (vrai système ou `--demo`).
//!
//! Vide pour l'instant : la fonctionnalité ne lit que `settings.json`, à
//! travers le port partagé `FileSystem` (`crate::files`).
