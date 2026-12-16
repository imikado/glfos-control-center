//! Domaine de la fonctionnalité `remote` : montages CIFS (client), entités,
//! validation, options de montage. **Sans E/S** (§4.1, §4.8).
//!
//! Les options imposées par l'application (`_netdev`, `file_mode=0775`…) ne
//! sont jamais stockées : elles sont ajoutées à l'écriture et retirées à la
//! lecture. L'ancienne application les ajoutait une seconde fois à chaque
//! relecture (TEST-00, `samba-mixed-non-cifs`).

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

use crate::shared::credentials_path_problem;

/// Options ajoutées à chaque montage, dans cet ordre.
pub const IMPOSED_OPTIONS: [&str; 5] = [
    "_netdev",
    "file_mode=0775",
    "dir_mode=0775",
    "nofail",
    "x-gvfs-hide",
];

/// Quand le partage est monté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountBehavior {
    /// `x-systemd.automount` seul (« Auto mount at boot » de l'ancienne application).
    Boot,
    /// `noauto` + `x-systemd.automount` : monté au premier accès.
    #[default]
    OnAccess,
}

/// Un partage distant monté par `fileSystems."<point de montage>"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteShare {
    /// Point de montage, absolu.
    pub mount_path: String,
    /// Nom du signet dans le gestionnaire de fichiers.
    pub label: String,
    /// Adresse `//hôte/partage`.
    pub address: String,
    /// Fichier d'identifiants (vide : aucun, accès invité).
    #[serde(default)]
    pub credentials: String,
    /// Propriétaire des fichiers vus (`uid=`).
    #[serde(default)]
    pub uid: Option<u32>,
    /// Groupe des fichiers vus (`gid=`).
    #[serde(default)]
    pub gid: Option<u32>,
    /// Montage au démarrage ou à l'accès.
    #[serde(default)]
    pub behavior: MountBehavior,
    /// `x-systemd.idle-timeout=` (vide : non écrit).
    #[serde(default)]
    pub idle_timeout: String,
    /// `x-systemd.device-timeout=`.
    #[serde(default)]
    pub device_timeout: String,
    /// `x-systemd.mount-timeout=`.
    #[serde(default)]
    pub mount_timeout: String,
    /// Raccourci sur le bureau.
    #[serde(default)]
    pub show_on_desktop: bool,
    /// Autres options reprises d'une configuration existante (`guest`,
    /// `vers=3.0`…), conservées telles quelles.
    #[serde(default)]
    pub extra_options: Vec<String>,
}

impl RemoteShare {
    /// Partage avec les valeurs par défaut de l'ancienne application.
    pub fn new(
        mount_path: impl Into<String>,
        label: impl Into<String>,
        address: impl Into<String>,
    ) -> Self {
        RemoteShare {
            mount_path: mount_path.into(),
            label: label.into(),
            address: address.into(),
            credentials: String::new(),
            uid: None,
            gid: None,
            behavior: MountBehavior::OnAccess,
            idle_timeout: "300".into(),
            device_timeout: "10s".into(),
            mount_timeout: "10s".into(),
            show_on_desktop: false,
            extra_options: Vec::new(),
        }
    }

    /// Liste d'options écrite dans `fileSystems.<point>.options`.
    pub fn options(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.credentials.is_empty() {
            out.push(format!("credentials={}", self.credentials));
        }
        if let Some(uid) = self.uid {
            out.push(format!("uid={uid}"));
        }
        if let Some(gid) = self.gid {
            out.push(format!("gid={gid}"));
        }
        for extra in &self.extra_options {
            if !out.contains(extra) {
                out.push(extra.clone());
            }
        }
        if self.behavior == MountBehavior::OnAccess {
            out.push("noauto".into());
        }
        out.push("x-systemd.automount".into());
        for (key, value) in [
            ("idle-timeout", &self.idle_timeout),
            ("device-timeout", &self.device_timeout),
            ("mount-timeout", &self.mount_timeout),
        ] {
            if !value.is_empty() {
                out.push(format!("x-systemd.{key}={value}"));
            }
        }
        out.extend(IMPOSED_OPTIONS.iter().map(|o| (*o).to_owned()));
        out
    }

    /// Reprend une liste d'options lue. Les options imposées sont retirées
    /// (jamais dupliquées), les options inconnues gardées dans
    /// `extra_options`, sans doublon.
    pub fn with_options(mut self, options: &[String]) -> Self {
        let mut automount = false;
        let mut noauto = false;
        self.credentials.clear();
        self.uid = None;
        self.gid = None;
        self.idle_timeout.clear();
        self.device_timeout.clear();
        self.mount_timeout.clear();
        self.extra_options.clear();
        for option in options {
            let option = option.as_str();
            if IMPOSED_OPTIONS.contains(&option) {
                continue;
            }
            if option == "x-systemd.automount" {
                automount = true;
            } else if option == "noauto" {
                noauto = true;
            } else if let Some(v) = option.strip_prefix("credentials=") {
                self.credentials = v.to_owned();
            } else if let Some(v) = option.strip_prefix("uid=") {
                match v.parse() {
                    Ok(uid) => self.uid = Some(uid),
                    Err(_) => self.add_extra(option),
                }
            } else if let Some(v) = option.strip_prefix("gid=") {
                match v.parse() {
                    Ok(gid) => self.gid = Some(gid),
                    Err(_) => self.add_extra(option),
                }
            } else if let Some(v) = option.strip_prefix("x-systemd.idle-timeout=") {
                self.idle_timeout = v.to_owned();
            } else if let Some(v) = option.strip_prefix("x-systemd.device-timeout=") {
                self.device_timeout = v.to_owned();
            } else if let Some(v) = option.strip_prefix("x-systemd.mount-timeout=") {
                self.mount_timeout = v.to_owned();
            } else {
                self.add_extra(option);
            }
        }
        self.behavior = if automount && noauto {
            MountBehavior::OnAccess
        } else {
            MountBehavior::Boot
        };
        self
    }

    fn add_extra(&mut self, option: &str) {
        if !self.extra_options.iter().any(|o| o == option) {
            self.extra_options.push(option.to_owned());
        }
    }

    /// Dernier composant du point de montage : nom de signet par défaut.
    pub fn default_label(mount_path: &str) -> String {
        mount_path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(mount_path)
            .to_owned()
    }
}

/// Réglages de la fonctionnalité (sa section de `settings.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteSettings {
    /// Partages distants, dans l'ordre d'affichage.
    #[serde(default)]
    pub items: Vec<RemoteShare>,
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

fn valid_timeout(value: &str) -> bool {
    let digits = value.strip_suffix(['s', 'm', 'h']).unwrap_or(value);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Problèmes d'un partage, indépendamment des autres (messages anglais,
/// msgids gettext).
pub fn problems(share: &RemoteShare) -> Vec<&'static str> {
    let mut out = Vec::new();
    if share.label.trim().is_empty() {
        out.push("The bookmark name is required");
    } else if has_control(&share.label) {
        out.push("The bookmark name cannot contain a line break");
    }
    let mount = share.mount_path.trim();
    if mount.is_empty() || !mount.starts_with('/') {
        out.push("The mount path must be an absolute path");
    } else if mount == "/" || has_control(mount) || mount.split('/').any(|p| p == "..") {
        out.push("The mount path is not valid");
    }
    let address = share.address.trim();
    let mut parts = address.strip_prefix("//").unwrap_or("").splitn(2, '/');
    let host_ok = parts.next().is_some_and(|h| !h.is_empty());
    let share_ok = parts.next().is_some_and(|s| !s.is_empty());
    if !(host_ok && share_ok) || has_control(address) {
        out.push("The remote address must look like //server/share");
    }
    if let Some(problem) = credentials_path_problem(&share.credentials) {
        out.push(problem);
    }
    // Options reprises d'un `samba.nix` ou de `settings.json` : fstab les joint
    // par des virgules, un contrôle ou une virgule en ferait plusieurs options
    // (BUG-QA-03-007).
    if share
        .extra_options
        .iter()
        .any(|o| o.trim().is_empty() || has_control(o) || o.contains(','))
    {
        out.push("A mount option is not valid");
    }
    for value in [
        &share.idle_timeout,
        &share.device_timeout,
        &share.mount_timeout,
    ] {
        if !value.is_empty() && !valid_timeout(value) {
            out.push("A timeout is a number, optionally followed by s, m or h");
            break;
        }
    }
    out
}

/// Valide un partage face aux autres : mêmes règles que [`problems`], plus
/// l'unicité du point de montage.
pub fn validate_against(
    share: &RemoteShare,
    others: &[RemoteShare],
) -> Result<(), ValidationError> {
    if let Some(problem) = problems(share).first() {
        return Err(ValidationError::new(*problem));
    }
    if others.iter().any(|o| o.mount_path == share.mount_path) {
        return Err(ValidationError::new(
            "Another share already uses this mount path",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share() -> RemoteShare {
        let mut s = RemoteShare::new("/media/nas", "NAS", "//nas.example/data");
        s.credentials = "/etc/samba/credentials/nas".into();
        s.uid = Some(1000);
        s.gid = Some(100);
        s
    }

    #[test]
    fn options_are_written_in_a_fixed_order() {
        assert_eq!(
            share().options(),
            [
                "credentials=/etc/samba/credentials/nas",
                "uid=1000",
                "gid=100",
                "noauto",
                "x-systemd.automount",
                "x-systemd.idle-timeout=300",
                "x-systemd.device-timeout=10s",
                "x-systemd.mount-timeout=10s",
                "_netdev",
                "file_mode=0775",
                "dir_mode=0775",
                "nofail",
                "x-gvfs-hide",
            ]
        );
    }

    #[test]
    fn options_round_trip_without_duplicating_the_imposed_ones() {
        let first = share();
        let read = RemoteShare::new("/media/nas", "NAS", "//nas.example/data")
            .with_options(&first.options());
        assert_eq!(read.options(), first.options());
        // Relire plusieurs fois ne change rien (bogue de nix-samba).
        let again = read.clone().with_options(&read.options());
        assert_eq!(again.options(), first.options());
        assert_eq!(read.behavior, MountBehavior::OnAccess);
    }

    #[test]
    fn unknown_options_are_kept_once() {
        let opts: Vec<String> = ["guest", "vers=3.0", "guest", "nofail", "uid=abc"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let read = RemoteShare::new("/m", "m", "//h/s").with_options(&opts);
        assert_eq!(read.extra_options, ["guest", "vers=3.0", "uid=abc"]);
        assert_eq!(read.uid, None);
        assert_eq!(read.behavior, MountBehavior::Boot);
        let written = read.options();
        assert_eq!(written.iter().filter(|o| *o == "nofail").count(), 1);
        assert!(written.contains(&"guest".to_owned()));
    }

    #[test]
    fn validation_rules_of_the_old_form() {
        assert!(problems(&share()).is_empty());
        let mut s = share();
        s.label = "  ".into();
        s.mount_path = "media".into();
        s.address = "//host".into();
        s.idle_timeout = "1x".into();
        assert_eq!(problems(&s).len(), 4);
        s.address = "//host/share".into();
        s.mount_path = "/media/x".into();
        s.label = "x".into();
        s.idle_timeout = "5m".into();
        s.device_timeout = String::new();
        assert!(problems(&s).is_empty());
    }

    #[test]
    fn credentials_under_etc_nixos_are_refused() {
        let mut s = share();
        s.credentials = "/etc/nixos/smb-credentials".into();
        assert!(validate_against(&s, &[]).is_err());
    }

    #[test]
    fn mount_paths_are_unique() {
        let a = share();
        let mut b = share();
        assert!(validate_against(&b, std::slice::from_ref(&a)).is_err());
        b.mount_path = "/media/other".into();
        assert!(validate_against(&b, &[a]).is_ok());
    }

    #[test]
    fn default_label_is_the_last_component() {
        assert_eq!(RemoteShare::default_label("/media/nas/"), "nas");
        assert_eq!(RemoteShare::default_label("/"), "/");
    }
}
