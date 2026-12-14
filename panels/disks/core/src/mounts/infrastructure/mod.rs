//! Infrastructure de `mounts` : aucun adaptateur propre. Les montages sont
//! lus et écrits à travers `settings.json` et `disks.nix` (`crate::files`,
//! `crate::nix`), le retrait des blocs de `hardware-configuration.nix` par la
//! migration (`crate::migration`).
