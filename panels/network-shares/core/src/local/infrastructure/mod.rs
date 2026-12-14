//! Infrastructure de la fonctionnalité `local` : écriture de
//! `samba-server.nix` (`services.samba`, comptes dédiés, service des mots de
//! passe en attente) et relecture du même fichier par l'arbre syntaxique.

use std::collections::BTreeMap;

use glfos_nix::syntax::{bindings, literal};
use glfos_nix::{AttrSet, Expr, Literal, NixDocument};

use super::domain::{Access, LocalShare};
use crate::shared::{SambaUser, DEDICATED_GROUP, PENDING_PASSWORDS_DIR, PENDING_SERVICE};

/// Section `global` écrite telle quelle (comme nix-samba).
pub const GLOBAL_SETTINGS: [(&str, &str); 4] = [
    ("workgroup", "WORKGROUP"),
    ("server string", "nix-samba"),
    ("security", "user"),
    ("map to guest", "Bad User"),
];

/// Script du service qui pose les mots de passe en attente au démarrage.
/// Pas de `pkgs` : le module reste lisible sans évaluation.
const PENDING_SCRIPT: &str = r#"for f in /var/lib/nix-samba/pending-passwords/*; do
  [ -f "$f" ] || continue
  user=$(basename "$f")
  if id -u "$user" >/dev/null 2>&1 && /run/current-system/sw/bin/smbpasswd -s -a "$user" < "$f" >/dev/null; then
    rm -f "$f"
  fi
done
"#;

/// Ajoute au corps du module `services.samba`, et les comptes dédiés.
pub fn add_server(body: &mut AttrSet, shares: &[LocalShare]) {
    body.insert_path(&["services", "samba", "enable"], true);
    body.insert_path(&["services", "samba", "openFirewall"], true);
    let mut global = AttrSet::new();
    for (key, value) in GLOBAL_SETTINGS {
        global.insert(key, value);
    }
    body.insert_path(&["services", "samba", "settings", "global"], global);
    let mut dedicated = false;
    for share in shares {
        let mut section = AttrSet::new();
        for (key, value) in share.settings() {
            section.insert(key, value);
        }
        body.insert_path(
            &["services", "samba", "settings", share.name.as_str()],
            section,
        );
        if let Some(account) = share.dedicated_account() {
            dedicated = true;
            // Compte système sans mot de passe Unix ni shell de connexion :
            // seul son mot de passe Samba (`smbpasswd`) est posé.
            let user = AttrSet::new()
                .with("isSystemUser", true)
                .with("group", DEDICATED_GROUP)
                .with(
                    "description",
                    format!("Samba account for share {} (nix-samba)", share.name),
                );
            body.insert_path(&["users", "users", account.as_str()], user);
        }
    }
    if dedicated {
        body.insert_path(&["users", "groups", DEDICATED_GROUP], AttrSet::new());
        let service = AttrSet::new()
            .with("description", "Set pending Samba passwords (nix-samba)")
            .with("wantedBy", Expr::list(["multi-user.target"]))
            .with("before", Expr::list(["samba-smbd.service"]))
            .with_path(
                &["unitConfig", "ConditionDirectoryNotEmpty"],
                PENDING_PASSWORDS_DIR,
            )
            .with_path(&["serviceConfig", "Type"], "oneshot")
            .with("script", Expr::multiline(PENDING_SCRIPT));
        body.insert_path(&["systemd", "services", PENDING_SERVICE], service);
    }
}

/// Ce que contient un `samba-server.nix` relu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedServer {
    /// Partages reconnus.
    pub shares: Vec<LocalShare>,
    /// Ce qui n'est pas compris (le panneau refuse alors d'écraser).
    pub foreign: Vec<String>,
}

fn is_yes(value: &str) -> bool {
    value == "yes"
}

/// Lit un `samba-server.nix` (ancien ou généré).
pub fn read(text: &str) -> Result<ParsedServer, String> {
    let doc = NixDocument::parse(text).map_err(|e| e.to_string())?;
    let body = doc.module_body().map_err(|e| e.to_string())?;
    let mut out = ParsedServer::default();
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut dedicated_users: Vec<String> = Vec::new();
    for binding in bindings(&body) {
        let shown = binding.path.join(".");
        if binding.dynamic {
            out.foreign.push(shown);
            continue;
        }
        let path: Vec<&str> = binding.path.iter().map(String::as_str).collect();
        match path.as_slice() {
            ["services", "samba", "enable" | "openFirewall"] => {}
            ["services", "samba", "settings", section, key] => match literal(&binding.value) {
                Some(Literal::String(value)) => {
                    if !sections.contains_key(*section) {
                        order.push((*section).to_owned());
                    }
                    sections
                        .entry((*section).to_owned())
                        .or_default()
                        .insert((*key).to_owned(), value);
                }
                _ => out.foreign.push(shown),
            },
            ["users", "users", user, "group"] => {
                if matches!(literal(&binding.value), Some(Literal::String(g)) if g == DEDICATED_GROUP)
                {
                    dedicated_users.push((*user).to_owned());
                }
            }
            ["users", "users", _, "isSystemUser" | "description"] | ["users", "groups", ..] => {}
            ["systemd", "services", service, ..] if *service == PENDING_SERVICE => {}
            _ => out.foreign.push(shown),
        }
    }
    for name in order {
        let keys = &sections[&name];
        if name == "global" {
            let same = keys.len() == GLOBAL_SETTINGS.len()
                && GLOBAL_SETTINGS
                    .iter()
                    .all(|(k, v)| keys.get(*k).map(String::as_str) == Some(*v));
            if !same {
                out.foreign
                    .push("services.samba.settings.global".to_owned());
            }
            continue;
        }
        let known = keys.keys().all(|k| {
            matches!(
                k.as_str(),
                "path"
                    | "browseable"
                    | "read only"
                    | "guest ok"
                    | "guest only"
                    | "comment"
                    | "force user"
                    | "valid users"
            )
        });
        if !known {
            out.foreign
                .push(format!("services.samba.settings.\"{name}\""));
            continue;
        }
        let get = |key: &str| keys.get(key).map(String::as_str);
        let valid_users: Vec<String> = get("valid users")
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let guest = get("guest ok").is_some_and(is_yes);
        let dedicated = match valid_users.as_slice() {
            [one] if dedicated_users.contains(one) => SambaUser::new(one.clone()).ok(),
            _ => None,
        };
        let access = match (guest, dedicated) {
            (true, _) => Access::Guest,
            (false, Some(account)) => Access::Dedicated { account },
            (false, None) => Access::Users { users: valid_users },
        };
        let mut share = LocalShare::new(name, get("path").unwrap_or(""), access);
        share.comment = get("comment").unwrap_or("").to_owned();
        share.read_only = get("read only").is_none_or(is_yes);
        if share.uses_force_user() {
            share.force_user = get("force user").unwrap_or("").to_owned();
        }
        out.shares.push(share);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_nix::NixFile;

    fn render(shares: &[LocalShare]) -> String {
        let mut body = AttrSet::new();
        add_server(&mut body, shares);
        NixFile::module(&["lib", "config", "pkgs"], body)
            .render()
            .unwrap()
    }

    fn samples() -> Vec<LocalShare> {
        let mut public = LocalShare::new("Public", "/srv/public", Access::Guest);
        public.comment = "Accès invité".into();
        public.force_user = "glfuser".into();
        let mut family = LocalShare::new(
            "Famille",
            "/home/glfuser/Partage",
            Access::Users {
                users: vec!["glfuser".into(), "alice".into()],
            },
        );
        family.read_only = false;
        let mut games = LocalShare::new(
            "Jeux",
            "/srv/jeux",
            Access::Dedicated {
                account: SambaUser::new("jeux-share").unwrap(),
            },
        );
        games.read_only = false;
        games.force_user = "glfuser".into();
        vec![public, family, games]
    }

    #[test]
    fn written_server_is_read_back_identically() {
        let shares = samples();
        let text = render(&shares);
        assert!(text.contains("nix-samba-pending-passwords"), "{text}");
        let parsed = read(&text).unwrap();
        assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
        let mut expected = shares.clone();
        expected.sort_by(|a, b| a.name.cmp(&b.name));
        let mut got = parsed.shares.clone();
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(got, expected);
        assert_eq!(render(&parsed.shares), text);
    }

    #[test]
    fn without_a_dedicated_account_there_is_no_service() {
        let text = render(&samples()[..2]);
        assert!(!text.contains("pending"));
        assert!(!text.contains("users.users"));
    }

    #[test]
    fn the_initial_server_file_has_no_share() {
        let parsed = read("{ pkgs, lib, ... }:\n{\n  services.samba.enable = true;\n}\n").unwrap();
        assert!(parsed.shares.is_empty() && parsed.foreign.is_empty());
    }

    #[test]
    fn hand_written_content_is_reported_not_dropped() {
        let text = "{ ... }: {\n  services.samba.enable = true;\n  services.samba.settings.global.workgroup = \"HOME\";\n  services.samba.nsswins = true;\n}";
        let parsed = read(text).unwrap();
        assert_eq!(parsed.foreign.len(), 2, "{:?}", parsed.foreign);
    }
}
