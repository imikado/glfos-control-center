//! Intégration au bureau de l'utilisateur (port [`DesktopEnv`], spec §5.7).
//!
//! S'exécute **côté utilisateur, jamais en root**, après une application
//! réussie. Repris de glfos-nix-samba (`system_api.py`) et de glf-customizer
//! (`state.rs`, détection du bureau) :
//!
//! - **bureau** : `XDG_CURRENT_DESKTOP`, puis `DESKTOP_SESSION`,
//!   `KDE_FULL_SESSION`, puis shell graphique installé dans
//!   `/run/current-system/sw/bin` (`gnome-shell`, `plasmashell`) ;
//! - **signets** : GTK (`~/.config/gtk-3.0/bookmarks`, toujours, car lu par
//!   toutes les applications GTK) et KDE (`~/.local/share/user-places.xbel`,
//!   sous Plasma ou si le fichier existe déjà) ; les signets « système » de
//!   KDE ne sont jamais touchés ;
//! - **raccourcis bureau** : fichier `.desktop` de type `Link` dans le dossier
//!   `XDG_DESKTOP_DIR` (`~/.config/user-dirs.dirs`), sinon `~/Desktop`.
//!
//! Toutes les opérations sont **idempotentes** : un fichier déjà dans l'état
//! voulu n'est pas réécrit. Les écritures sont atomiques (fichier temporaire
//! dans le même dossier, `fsync`, `rename`).
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use glfos_core::contract::{Desktop, DesktopEnv, PortError};
use glfos_core::SystemPaths;

use crate::fs::io_error;

/// Environnement de la session, capturé une fois (remplaçable dans les tests).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionInfo {
    /// Dossier personnel (`HOME`).
    pub home: PathBuf,
    /// `XDG_CONFIG_HOME` (défaut `~/.config`).
    pub config_home: PathBuf,
    /// `XDG_DATA_HOME` (défaut `~/.local/share`).
    pub data_home: PathBuf,
    /// `XDG_CURRENT_DESKTOP`.
    pub current_desktop: Option<String>,
    /// `DESKTOP_SESSION`.
    pub desktop_session: Option<String>,
    /// `KDE_FULL_SESSION` ou `KDE_SESSION_VERSION` définie.
    pub kde_session: bool,
    /// Dossier des programmes du système (`/run/current-system/sw/bin`).
    pub system_bin: PathBuf,
}

impl SessionInfo {
    /// Session du processus courant.
    pub fn from_env(paths: &SystemPaths) -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let home = var("HOME").map(PathBuf::from).unwrap_or_default();
        let absolute = |name: &str, default: PathBuf| {
            var(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or(default)
        };
        SessionInfo {
            config_home: absolute("XDG_CONFIG_HOME", home.join(".config")),
            data_home: absolute("XDG_DATA_HOME", home.join(".local/share")),
            current_desktop: var("XDG_CURRENT_DESKTOP"),
            desktop_session: var("DESKTOP_SESSION"),
            kde_session: var("KDE_FULL_SESSION").is_some() || var("KDE_SESSION_VERSION").is_some(),
            system_bin: paths.current_system.join("sw/bin"),
            home,
        }
    }
}

/// Bureau de la session (voir l'en-tête du module pour l'ordre des indices).
pub fn detect_desktop(session: &SessionInfo) -> Desktop {
    let classify = |value: &str| {
        let value = value.to_ascii_lowercase();
        let tokens: Vec<&str> = value.split([':', ';']).map(str::trim).collect();
        if tokens.iter().any(|t| t.contains("gnome")) {
            Some(Desktop::Gnome)
        } else if tokens
            .iter()
            .any(|t| t.contains("kde") || t.contains("plasma"))
        {
            Some(Desktop::Plasma)
        } else {
            None
        }
    };
    if let Some(found) = session.current_desktop.as_deref().and_then(classify) {
        return found;
    }
    if let Some(found) = session.desktop_session.as_deref().and_then(classify) {
        return found;
    }
    if session.kde_session {
        return Desktop::Plasma;
    }
    // glf-customizer : shell graphique installé (un seul : décidable).
    let gnome = session.system_bin.join("gnome-shell").exists();
    let plasma = session.system_bin.join("plasmashell").exists();
    match (gnome, plasma, &session.current_desktop) {
        (_, _, Some(other)) => Desktop::Other(other.clone()),
        (true, false, None) => Desktop::Gnome,
        (false, true, None) => Desktop::Plasma,
        _ => Desktop::Unknown,
    }
}

fn invalid(what: &str, message: &str) -> PortError {
    PortError::Parse {
        what: what.to_owned(),
        message: message.to_owned(),
    }
}

/// Un URI de signet : non vide, sans blanc ni caractère de contrôle (les
/// espaces doivent être encodés `%20`, format GTK « uri libellé »).
fn check_uri(uri: &str) -> Result<(), PortError> {
    if uri.is_empty() || uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid(
            "bookmark URI",
            "empty, or contains a blank or a control character",
        ));
    }
    Ok(())
}

fn check_label(label: &str) -> Result<(), PortError> {
    if label.chars().any(char::is_control) {
        return Err(invalid("label", "contains a control character"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Signets GTK : une ligne « uri [libellé] » par signet.

/// Ajoute (ou met à jour le libellé de) `uri` ; `None` si rien ne change.
pub fn gtk_bookmarks_add(content: &str, uri: &str, label: &str) -> Option<String> {
    let wanted = if label.is_empty() {
        uri.to_owned()
    } else {
        format!("{uri} {label}")
    };
    let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
    let existing = lines.iter().position(|l| l.split(' ').next() == Some(uri));
    match existing {
        Some(i) if lines[i] == wanted => return None,
        Some(i) => lines[i] = wanted,
        None => lines.push(wanted),
    }
    Some(lines.into_iter().map(|l| l + "\n").collect())
}

/// Retire `uri` ; `None` si absent.
pub fn gtk_bookmarks_remove(content: &str, uri: &str) -> Option<String> {
    let kept: Vec<&str> = content
        .lines()
        .filter(|l| l.split(' ').next() != Some(uri))
        .collect();
    if kept.len() == content.lines().count() {
        return None;
    }
    Some(kept.into_iter().map(|l| format!("{l}\n")).collect())
}

// ---------------------------------------------------------------------------
// Signets KDE : `user-places.xbel` (XBEL). Modification textuelle prudente :
// seuls les éléments `<bookmark>` de premier niveau dont l'attribut `href`
// correspond sont ajoutés ou retirés ; le reste du fichier est conservé à
// l'octet près. Un fichier qui ne ressemble pas à du XBEL n'est pas touché.

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Valeur d'un attribut dans le texte d'une balise ouvrante.
fn attribute(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!(" {name}={quote}");
        if let Some(start) = tag.find(&needle) {
            let rest = &tag[start + needle.len()..];
            let end = rest.find(quote)?;
            return Some(xml_unescape(&rest[..end]));
        }
    }
    None
}

/// Plages `[début, fin)` des éléments `<bookmark …>…</bookmark>` dont
/// `href` vaut `uri`.
fn xbel_bookmark_ranges(content: &str, uri: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(offset) = content[from..].find("<bookmark") {
        let start = from + offset;
        let after = &content[start + "<bookmark".len()..];
        // `<bookmark:icon …/>` et autres : pas un élément bookmark.
        if !after.starts_with([' ', '\t', '\n', '\r', '>', '/']) {
            from = start + 1;
            continue;
        }
        let Some(tag_len) = content[start..].find('>') else {
            break;
        };
        let tag = &content[start..start + tag_len + 1];
        let end = if tag.ends_with("/>") {
            start + tag_len + 1
        } else {
            match content[start..].find("</bookmark>") {
                Some(close) => start + close + "</bookmark>".len(),
                None => break,
            }
        };
        if attribute(tag, "href").as_deref() == Some(uri) {
            ranges.push((start, end));
        }
        from = end;
    }
    ranges
}

const XBEL_HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:kdepriv=\"http://www.kde.org/kdepriv\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n";

fn xbel_bookmark(uri: &str, label: &str) -> String {
    let title = if label.is_empty() { uri } else { label };
    format!(
        " <bookmark href=\"{}\">\n  <title>{}</title>\n  <info>\n   <metadata owner=\"http://freedesktop.org\">\n    <bookmark:icon name=\"folder-network\"/>\n   </metadata>\n  </info>\n </bookmark>\n",
        xml_escape(uri),
        xml_escape(title)
    )
}

/// Ajoute un signet KDE ; `Ok(None)` s'il existe déjà (même `href`).
/// `content = None` : fichier absent, créé.
pub fn xbel_add(
    content: Option<&str>,
    uri: &str,
    label: &str,
) -> Result<Option<String>, PortError> {
    let Some(content) = content else {
        return Ok(Some(format!(
            "{XBEL_HEADER}{}</xbel>\n",
            xbel_bookmark(uri, label)
        )));
    };
    if !xbel_bookmark_ranges(content, uri).is_empty() {
        return Ok(None);
    }
    let Some(close) = content.rfind("</xbel>") else {
        return Err(invalid("user-places.xbel", "no closing </xbel> element"));
    };
    let mut out = String::with_capacity(content.len() + 256);
    out.push_str(&content[..close]);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&xbel_bookmark(uri, label));
    out.push_str(&content[close..]);
    Ok(Some(out))
}

/// Retire les signets KDE d'`href` `uri` ; `None` s'il n'y en a pas.
pub fn xbel_remove(content: &str, uri: &str) -> Option<String> {
    let ranges = xbel_bookmark_ranges(content, uri);
    if ranges.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(content.len());
    let mut from = 0;
    for (start, end) in ranges {
        // Retire aussi l'indentation qui précède et la fin de ligne qui suit.
        let line_start = content[..start]
            .rfind('\n')
            .map(|i| i + 1)
            .filter(|&i| content[i..start].trim().is_empty())
            .unwrap_or(start);
        out.push_str(&content[from..line_start.max(from)]);
        from = if content[end..].starts_with('\n') {
            end + 1
        } else {
            end
        };
    }
    out.push_str(&content[from..]);
    Some(out)
}

// ---------------------------------------------------------------------------
// Raccourcis bureau.

/// Dossier du bureau : `XDG_DESKTOP_DIR` de `user-dirs.dirs`, sinon `~/Desktop`.
pub fn desktop_dir(session: &SessionInfo) -> PathBuf {
    let file = session.config_home.join("user-dirs.dirs");
    let configured = std::fs::read_to_string(file).ok().and_then(|content| {
        content.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DESKTOP_DIR=")?;
            let value = value.trim().trim_matches('"');
            if let Some(rest) = value.strip_prefix("$HOME") {
                let rest = rest.trim_start_matches('/');
                Some(session.home.join(rest))
            } else if value.starts_with('/') {
                Some(PathBuf::from(value))
            } else {
                None
            }
        })
    });
    configured.unwrap_or_else(|| session.home.join("Desktop"))
}

/// Nom du fichier `.desktop` d'un raccourci : `/` et caractères de contrôle
/// remplacés, pas de nom caché.
pub fn shortcut_file_name(name: &str) -> Result<String, PortError> {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| if c == '/' || c.is_control() { '-' } else { c })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_owned();
    if cleaned.is_empty() {
        return Err(invalid("shortcut name", "empty"));
    }
    Ok(format!("{cleaned}.desktop"))
}

/// Échappement d'une valeur de fichier `.desktop` (spécification Desktop Entry).
fn desktop_value(value: &str) -> String {
    value.replace('\\', "\\\\")
}

/// Contenu d'un raccourci `.desktop` de type `Link`.
pub fn shortcut_content(name: &str, uri: &str) -> String {
    format!(
        "[Desktop Entry]\nVersion=1.0\nType=Link\nName={}\nIcon=folder-remote\nURL={}\n",
        desktop_value(name.trim()),
        desktop_value(uri)
    )
}

// ---------------------------------------------------------------------------
// Écriture côté utilisateur.

fn read_optional(path: &Path) -> Result<Option<String>, PortError> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(path, e)),
    }
}

/// Écriture atomique d'un fichier de l'utilisateur. Si `path` est un lien
/// (fichiers de configuration gérés ailleurs), c'est sa cible qui est
/// remplacée, et le lien est conservé.
fn write_user_file(path: &Path, content: &str, mode: u32) -> Result<(), PortError> {
    let target = match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => {
            std::fs::canonicalize(path).map_err(|e| io_error(path, e))?
        }
        _ => path.to_path_buf(),
    };
    let dir = target
        .parent()
        .ok_or_else(|| io_error(path, "no parent directory"))?;
    std::fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
    let name = target
        .file_name()
        .ok_or_else(|| io_error(path, "no file name"))?;
    let tmp = dir.join(format!(
        ".{}.glfos-cc-tmp.{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &target)?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| io_error(path, e))
}

/// Applique `change` au contenu d'un fichier texte, et l'écrit si besoin.
fn update_file(
    path: &Path,
    mode: u32,
    change: impl FnOnce(Option<&str>) -> Result<Option<String>, PortError>,
) -> Result<(), PortError> {
    let current = read_optional(path)?;
    match change(current.as_deref())? {
        Some(new) => write_user_file(path, &new, mode),
        None => Ok(()),
    }
}

/// Implémentation de [`DesktopEnv`] pour la session de l'utilisateur.
#[derive(Debug, Clone)]
pub struct SessionDesktop {
    session: SessionInfo,
}

impl SessionDesktop {
    /// Session du processus courant.
    pub fn from_env(paths: &SystemPaths) -> Self {
        SessionDesktop::new(SessionInfo::from_env(paths))
    }

    /// Session donnée (tests).
    pub fn new(session: SessionInfo) -> Self {
        SessionDesktop { session }
    }

    /// `~/.config/gtk-3.0/bookmarks`.
    pub fn gtk_bookmarks_path(&self) -> PathBuf {
        self.session.config_home.join("gtk-3.0/bookmarks")
    }

    /// `~/.local/share/user-places.xbel`.
    pub fn kde_places_path(&self) -> PathBuf {
        self.session.data_home.join("user-places.xbel")
    }

    fn check_home(&self) -> Result<(), PortError> {
        if !self.session.home.is_absolute() {
            return Err(PortError::Unavailable("HOME is not set".into()));
        }
        if rustix::process::geteuid().is_root() {
            // Le port ne s'exécute jamais en root (§5.7) : refus explicite.
            return Err(PortError::Other(
                "desktop integration must not run as root".into(),
            ));
        }
        Ok(())
    }

    fn uses_kde_places(&self) -> bool {
        self.desktop() == Desktop::Plasma || self.kde_places_path().exists()
    }

    fn shortcut_path(&self, name: &str) -> Result<PathBuf, PortError> {
        Ok(desktop_dir(&self.session).join(shortcut_file_name(name)?))
    }
}

impl DesktopEnv for SessionDesktop {
    fn desktop(&self) -> Desktop {
        detect_desktop(&self.session)
    }

    fn add_bookmark(&self, uri: &str, label: &str) -> Result<(), PortError> {
        self.check_home()?;
        check_uri(uri)?;
        check_label(label)?;
        update_file(&self.gtk_bookmarks_path(), 0o644, |content| {
            Ok(gtk_bookmarks_add(content.unwrap_or(""), uri, label))
        })?;
        if self.uses_kde_places() {
            update_file(&self.kde_places_path(), 0o644, |content| {
                xbel_add(content, uri, label)
            })?;
        }
        Ok(())
    }

    fn remove_bookmark(&self, uri: &str) -> Result<(), PortError> {
        self.check_home()?;
        check_uri(uri)?;
        update_file(&self.gtk_bookmarks_path(), 0o644, |content| {
            Ok(content.and_then(|c| gtk_bookmarks_remove(c, uri)))
        })?;
        update_file(&self.kde_places_path(), 0o644, |content| {
            Ok(content.and_then(|c| xbel_remove(c, uri)))
        })
    }

    fn add_desktop_shortcut(&self, name: &str, uri: &str) -> Result<(), PortError> {
        self.check_home()?;
        check_uri(uri)?;
        check_label(name)?;
        let path = self.shortcut_path(name)?;
        let wanted = shortcut_content(name, uri);
        let mode_ok = std::fs::metadata(&path)
            .map(|m| m.permissions().mode() & 0o777 == 0o755)
            .unwrap_or(false);
        if mode_ok && read_optional(&path)?.as_deref() == Some(wanted.as_str()) {
            return Ok(());
        }
        // Exécutable : condition pour que Nautilus/Dolphin l'ouvrent.
        write_user_file(&path, &wanted, 0o755)
    }

    fn remove_desktop_shortcut(&self, name: &str) -> Result<(), PortError> {
        self.check_home()?;
        let path = self.shortcut_path(name)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error(&path, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(home: &Path) -> SessionInfo {
        SessionInfo {
            home: home.to_path_buf(),
            config_home: home.join(".config"),
            data_home: home.join(".local/share"),
            current_desktop: None,
            desktop_session: None,
            kde_session: false,
            system_bin: home.join("no-system-bin"),
        }
    }

    #[test]
    fn desktop_detection_order() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = session(tmp.path());
        assert_eq!(detect_desktop(&s), Desktop::Unknown);
        s.current_desktop = Some("ubuntu:GNOME".into());
        assert_eq!(detect_desktop(&s), Desktop::Gnome);
        s.current_desktop = Some("KDE".into());
        assert_eq!(detect_desktop(&s), Desktop::Plasma);
        s.current_desktop = Some("Hyprland".into());
        assert_eq!(detect_desktop(&s), Desktop::Other("Hyprland".into()));
        s.desktop_session = Some("plasma".into());
        assert_eq!(detect_desktop(&s), Desktop::Plasma);
        s.desktop_session = None;
        s.kde_session = true;
        assert_eq!(detect_desktop(&s), Desktop::Plasma);

        // Repli glf-customizer : un seul shell graphique installé.
        let mut s = session(tmp.path());
        s.system_bin = tmp.path().join("bin");
        std::fs::create_dir_all(&s.system_bin).unwrap();
        std::fs::write(s.system_bin.join("gnome-shell"), b"").unwrap();
        assert_eq!(detect_desktop(&s), Desktop::Gnome);
        std::fs::write(s.system_bin.join("plasmashell"), b"").unwrap();
        assert_eq!(detect_desktop(&s), Desktop::Unknown);
    }

    #[test]
    fn gtk_bookmarks_are_idempotent() {
        let content = "file:///home/a/Documents\nsmb://nas/x NAS\n";
        assert_eq!(gtk_bookmarks_add(content, "smb://nas/x", "NAS"), None);
        assert_eq!(
            gtk_bookmarks_add(content, "smb://nas/x", "Nas 2").unwrap(),
            "file:///home/a/Documents\nsmb://nas/x Nas 2\n"
        );
        let added = gtk_bookmarks_add(content, "file:///mnt/nas", "Mon NAS").unwrap();
        assert_eq!(added, format!("{content}file:///mnt/nas Mon NAS\n"));
        assert_eq!(
            gtk_bookmarks_remove(&added, "file:///mnt/nas").unwrap(),
            content
        );
        assert_eq!(gtk_bookmarks_remove(content, "file:///mnt/nas"), None);
        assert_eq!(
            gtk_bookmarks_add("", "file:///x", ""),
            Some("file:///x\n".into())
        );
    }

    const KDE_PLACES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE xbel>
<xbel xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks">
 <bookmark href="file:///home/alice">
  <title>Home</title>
  <info>
   <metadata owner="http://freedesktop.org">
    <bookmark:icon name="user-home"/>
   </metadata>
   <metadata owner="http://www.kde.org">
    <isSystemItem>true</isSystemItem>
   </metadata>
  </info>
 </bookmark>
 <separator/>
</xbel>
"#;

    #[test]
    fn kde_places_add_and_remove_preserve_the_rest() {
        let added = xbel_add(Some(KDE_PLACES), "file:///mnt/a&b", "A & B")
            .unwrap()
            .unwrap();
        assert!(added.contains(r#"<bookmark href="file:///mnt/a&amp;b">"#));
        assert!(added.contains("<title>A &amp; B</title>"));
        assert!(added.trim_end().ends_with("</xbel>"));
        // Idempotent.
        assert_eq!(
            xbel_add(Some(&added), "file:///mnt/a&b", "A & B").unwrap(),
            None
        );
        // Retrait : retour exact au fichier d'origine.
        assert_eq!(xbel_remove(&added, "file:///mnt/a&b").unwrap(), KDE_PLACES);
        assert_eq!(xbel_remove(KDE_PLACES, "file:///mnt/a&b"), None);
        // Le signet système n'est pas confondu avec un autre.
        assert_eq!(xbel_remove(KDE_PLACES, "file:///home"), None);
        // Fichier absent : créé ; fichier invalide : refusé.
        let created = xbel_add(None, "file:///x", "").unwrap().unwrap();
        assert!(created.starts_with("<?xml"));
        assert!(created.contains("<title>file:///x</title>"));
        assert!(xbel_add(Some("not xml"), "file:///x", "").is_err());
    }

    #[test]
    fn shortcut_names_and_content() {
        assert_eq!(
            shortcut_file_name("NAS / films").unwrap(),
            "NAS - films.desktop"
        );
        assert_eq!(shortcut_file_name("..hidden").unwrap(), "hidden.desktop");
        assert!(shortcut_file_name("  ").is_err());
        assert_eq!(
            shortcut_content("NAS", "file:///mnt/nas"),
            "[Desktop Entry]\nVersion=1.0\nType=Link\nName=NAS\nIcon=folder-remote\nURL=file:///mnt/nas\n"
        );
    }

    #[test]
    fn desktop_dir_from_user_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let s = session(tmp.path());
        assert_eq!(desktop_dir(&s), tmp.path().join("Desktop"));
        std::fs::create_dir_all(&s.config_home).unwrap();
        std::fs::write(
            s.config_home.join("user-dirs.dirs"),
            "# comment\nXDG_DESKTOP_DIR=\"$HOME/Bureau\"\n",
        )
        .unwrap();
        assert_eq!(desktop_dir(&s), tmp.path().join("Bureau"));
    }

    #[test]
    fn port_round_trip_in_a_temporary_home() {
        if rustix::process::geteuid().is_root() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut s = session(tmp.path());
        s.current_desktop = Some("KDE".into());
        let desktop = SessionDesktop::new(s);

        desktop.add_bookmark("file:///mnt/nas", "NAS").unwrap();
        desktop.add_bookmark("file:///mnt/nas", "NAS").unwrap();
        let gtk = std::fs::read_to_string(desktop.gtk_bookmarks_path()).unwrap();
        assert_eq!(gtk, "file:///mnt/nas NAS\n");
        let kde = std::fs::read_to_string(desktop.kde_places_path()).unwrap();
        assert_eq!(kde.matches("<bookmark href").count(), 1);
        assert!(desktop.add_bookmark("file:///a b", "x").is_err());
        assert!(desktop.add_bookmark("file:///a", "x\ny").is_err());

        desktop.remove_bookmark("file:///mnt/nas").unwrap();
        desktop.remove_bookmark("file:///mnt/nas").unwrap();
        assert_eq!(
            std::fs::read_to_string(desktop.gtk_bookmarks_path()).unwrap(),
            ""
        );
        assert!(!std::fs::read_to_string(desktop.kde_places_path())
            .unwrap()
            .contains("<bookmark href"));

        desktop
            .add_desktop_shortcut("NAS", "file:///mnt/nas")
            .unwrap();
        desktop
            .add_desktop_shortcut("NAS", "file:///mnt/nas")
            .unwrap();
        let path = tmp.path().join("Desktop/NAS.desktop");
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);
        desktop.remove_desktop_shortcut("NAS").unwrap();
        desktop.remove_desktop_shortcut("NAS").unwrap();
        assert!(!path.exists());
        // Aucun fichier temporaire laissé.
        let leftovers: Vec<_> = std::fs::read_dir(tmp.path().join("Desktop"))
            .unwrap()
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn symlinked_config_keeps_the_link() {
        if rustix::process::geteuid().is_root() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let s = session(tmp.path());
        let desktop = SessionDesktop::new(s);
        let real = tmp.path().join("dotfiles/bookmarks");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "file:///a\n").unwrap();
        let link = desktop.gtk_bookmarks_path();
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        desktop.add_bookmark("file:///b", "").unwrap();
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "file:///a\nfile:///b\n"
        );
    }
}
