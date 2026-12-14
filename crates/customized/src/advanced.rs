//! Catalogue du mode avancé, miroir tolérant de
//! `/etc/glf/customizer/advanced.json` publié par glf-os (repris de
//! `domain/advanced.rs` de glf-customizer).
//!
//! Les libellés sont des msgids anglais, traduits par l'interface dans le
//! domaine [`ADVANCED_DOMAIN`] : cette crate ne dépend pas de gettext.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::accounts::{self, ACCOUNTS_KEY, ADMIN_GROUP, GROUPS_PREFIX};

/// Domaine gettext des libelles du catalogue du mode avance, publies par
/// glf-os dans `advanced-locale/` a cote du catalogue.
pub const ADVANCED_DOMAIN: &str = "glf-advanced";
const SCHEMA: u64 = 1;
/// Cle de la case dans l'etat durable, interdite comme identifiant d'entree.
pub const MODE_KEY: &str = "mode";
/// Seul motif `text` reconnu : sans moteur d'expressions regulieres, une
/// entree d'un autre motif est ignoree plutot que mal validee.
pub const HOSTNAME_PATTERN: &str = "^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$";

/// Identifiant d'entree ou de choix : `^[a-z][a-z0-9-]*$`.
pub fn is_key(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Segment d'un chemin d'option : `^[a-zA-Z][a-zA-Z0-9]*$`.
fn is_segment(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Switch,
    Boot,
}

#[derive(Debug, Clone)]
pub struct Choice {
    pub id: String,
    label: String,
    description: Option<String>,
}

impl Choice {
    /// msgid du libellé.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// msgid de la description.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

/// Reglage `enum` : une option Nix dont les valeurs sont les choix.
#[derive(Debug, Clone)]
pub struct EnumSetting {
    pub option: Vec<String>,
    pub activation: Activation,
    pub default: String,
    pub choices: Vec<Choice>,
}

impl EnumSetting {
    pub fn option_path(&self) -> String {
        self.option.join(".")
    }

    pub fn has_choice(&self, id: &str) -> bool {
        self.choices.iter().any(|c| c.id == id)
    }
}

/// Reglage `text` : une option Nix de type chaine, valeur au motif publie.
#[derive(Debug, Clone)]
pub struct TextSetting {
    pub option: Vec<String>,
    pub activation: Activation,
}

impl TextSetting {
    pub fn option_path(&self) -> String {
        self.option.join(".")
    }

    pub fn accepts(&self, value: &str) -> bool {
        accounts::is_hostname(value)
    }
}

/// Groupe de la liste fermee publiee par glf-os.
#[derive(Debug, Clone)]
pub struct GroupChoice {
    pub id: String,
    label: String,
}

impl GroupChoice {
    /// msgid du libellé.
    pub fn label(&self) -> &str {
        &self.label
    }
}

/// Reglage `accounts` : comptes et groupes, sans option propre.
#[derive(Debug, Clone)]
pub struct AccountsSetting {
    pub activation: Activation,
    pub groups: Vec<GroupChoice>,
}

impl AccountsSetting {
    pub fn has_group(&self, id: &str) -> bool {
        self.groups.iter().any(|g| g.id == id)
    }
}

#[derive(Debug, Clone)]
pub enum EntryKind {
    Enum(EnumSetting),
    Text(TextSetting),
    Accounts(AccountsSetting),
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    label: String,
    description: Option<String>,
    /// Ecrite quel que soit l'etat de la case ; decocher masque seulement.
    pub persistent: bool,
    pub kind: EntryKind,
}

impl Entry {
    /// msgid du libellé.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// msgid de la description.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn setting(&self) -> Option<&EnumSetting> {
        match &self.kind {
            EntryKind::Enum(setting) => Some(setting),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&TextSetting> {
        match &self.kind {
            EntryKind::Text(setting) => Some(setting),
            _ => None,
        }
    }

    pub fn accounts(&self) -> Option<&AccountsSetting> {
        match &self.kind {
            EntryKind::Accounts(setting) => Some(setting),
            _ => None,
        }
    }

    fn option_path(&self) -> Option<String> {
        match &self.kind {
            EntryKind::Enum(setting) => Some(setting.option_path()),
            EntryKind::Text(setting) => Some(setting.option_path()),
            EntryKind::Accounts(_) => None,
        }
    }

    fn activation(&self) -> Activation {
        match &self.kind {
            EntryKind::Enum(setting) => setting.activation,
            EntryKind::Text(setting) => setting.activation,
            EntryKind::Accounts(setting) => setting.activation,
        }
    }

    /// Ecrite selon la case : cochee, ou toujours pour une entree persistante.
    fn written(&self, mode: Option<bool>) -> bool {
        self.persistent || mode == Some(true)
    }
}

/// Choix de l'utilisateur : la case (None tant qu'elle n'a jamais ete connue)
/// et une valeur par entree choisie ou memorisee.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pub mode: Option<bool>,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct AdvancedCatalog {
    gate: Vec<String>,
    pub entries: Vec<Entry>,
}

fn text(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn option_path(value: Option<&Value>) -> Option<Vec<String>> {
    let segments: Vec<String> = value?
        .as_array()?
        .iter()
        .map(|v| v.as_str().filter(|s| is_segment(s)).map(str::to_string))
        .collect::<Option<_>>()?;
    (!segments.is_empty()).then_some(segments)
}

fn choice(value: &Value) -> Result<Choice, String> {
    let obj = value.as_object().ok_or("choix qui n'est pas un objet")?;
    let id = text(obj, "id")
        .filter(|id| is_key(id))
        .ok_or("identifiant de choix invalide")?;
    let label = text(obj, "label").ok_or_else(|| format!("choix {id} sans libelle"))?;
    Ok(Choice {
        id,
        label,
        description: text(obj, "description"),
    })
}

fn activation(obj: &Map<String, Value>) -> Result<Activation, String> {
    let activation = match obj.get("activation").and_then(Value::as_str) {
        Some("switch") => Activation::Switch,
        Some("boot") => Activation::Boot,
        _ => return Err("activation invalide".to_string()),
    };
    if !matches!(
        obj.get("risk").and_then(Value::as_str),
        Some("low" | "medium" | "high")
    ) {
        return Err("risque invalide".to_string());
    }
    Ok(activation)
}

fn enum_setting(obj: &Map<String, Value>) -> Result<EnumSetting, String> {
    let option = option_path(obj.get("option")).ok_or("option invalide")?;
    let activation = activation(obj)?;
    let choices = obj
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("choix absents")?
        .iter()
        .map(choice)
        .collect::<Result<Vec<_>, _>>()?;
    if choices.is_empty() {
        return Err("aucun choix".to_string());
    }
    if choices
        .iter()
        .enumerate()
        .any(|(i, c)| choices[..i].iter().any(|d| d.id == c.id))
    {
        return Err("choix en double".to_string());
    }
    let default = text(obj, "default").ok_or("defaut absent")?;
    if !choices.iter().any(|c| c.id == default) {
        return Err(format!("defaut hors des choix ({default})"));
    }
    Ok(EnumSetting {
        option,
        activation,
        default,
        choices,
    })
}

fn text_setting(obj: &Map<String, Value>) -> Result<TextSetting, String> {
    let option = option_path(obj.get("option")).ok_or("option invalide")?;
    let activation = activation(obj)?;
    if obj.get("pattern").and_then(Value::as_str) != Some(HOSTNAME_PATTERN) {
        return Err("motif non pris en charge".to_string());
    }
    Ok(TextSetting { option, activation })
}

fn group_choice(value: &Value) -> Result<GroupChoice, String> {
    let obj = value.as_object().ok_or("groupe qui n'est pas un objet")?;
    let id = text(obj, "id")
        .filter(|id| accounts::is_account_name(id) && id != ADMIN_GROUP)
        .ok_or("identifiant de groupe invalide")?;
    let label = text(obj, "label").ok_or_else(|| format!("groupe {id} sans libelle"))?;
    Ok(GroupChoice { id, label })
}

fn accounts_setting(obj: &Map<String, Value>) -> Result<AccountsSetting, String> {
    let activation = activation(obj)?;
    let groups = obj
        .get("groups")
        .and_then(Value::as_array)
        .ok_or("groupes absents")?
        .iter()
        .map(group_choice)
        .collect::<Result<Vec<_>, _>>()?;
    if groups.is_empty() {
        return Err("aucun groupe".to_string());
    }
    let ids: BTreeSet<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    if ids.len() != groups.len() {
        return Err("groupe en double".to_string());
    }
    Ok(AccountsSetting { activation, groups })
}

fn entry(value: &Value) -> Result<Entry, String> {
    let obj = value.as_object().ok_or("entree qui n'est pas un objet")?;
    let id = text(obj, "id")
        .filter(|id| is_key(id) && id != MODE_KEY)
        .ok_or("identifiant d'entree invalide")?;
    let label = text(obj, "label").ok_or_else(|| format!("entree {id} sans libelle"))?;
    if obj.get("status").and_then(Value::as_str) != Some("available") {
        return Err(format!("entree {id} : statut inconnu"));
    }
    let kind = match obj.get("type").and_then(Value::as_str) {
        Some("enum") => enum_setting(obj).map(EntryKind::Enum),
        Some("text") => text_setting(obj).map(EntryKind::Text),
        Some("accounts") => accounts_setting(obj).map(EntryKind::Accounts),
        other => Err(format!(
            "type non pris en charge ({})",
            other.unwrap_or("absent")
        )),
    }
    .map_err(|e| format!("entree {id} : {e}"))?;
    let persistent = match obj.get("persistent") {
        None => false,
        Some(Value::Bool(persistent)) => *persistent,
        Some(_) => return Err(format!("entree {id} : persistent invalide")),
    };
    Ok(Entry {
        id,
        label,
        description: text(obj, "description"),
        persistent,
        kind,
    })
}

impl AdvancedCatalog {
    /// Lit le catalogue. Une erreur (JSON invalide, schema inconnu, porte
    /// invalide) rend le mode invisible ; une entree invalide est seulement
    /// ignoree, et la raison renvoyee avec le catalogue.
    pub fn parse(content: &str) -> Result<(Self, Vec<String>), String> {
        let root: Value =
            serde_json::from_str(content).map_err(|e| format!("JSON invalide : {e}"))?;
        let schema = root.get("schema").and_then(Value::as_u64);
        if schema != Some(SCHEMA) {
            return Err(format!(
                "schema non pris en charge ({})",
                root.get("schema").unwrap_or(&Value::Null)
            ));
        }
        let gate = option_path(root.get("gate")).ok_or("porte invalide")?;
        let raw_entries = root
            .get("entries")
            .and_then(Value::as_array)
            .ok_or("entrees absentes")?;

        let mut catalog = AdvancedCatalog {
            gate,
            entries: Vec::new(),
        };
        let mut skipped = Vec::new();
        for raw in raw_entries {
            match entry(raw) {
                Ok(entry) => {
                    if let Some(reason) = catalog.conflict(&entry) {
                        skipped.push(reason);
                    } else {
                        catalog.entries.push(entry);
                    }
                }
                Err(reason) => skipped.push(reason),
            }
        }
        Ok((catalog, skipped))
    }

    fn conflict(&self, entry: &Entry) -> Option<String> {
        if self.entry(&entry.id).is_some() {
            return Some(format!("entree {} en double", entry.id));
        }
        // Une seule entree de chaque type persistant : un drapeau d'argv chacun.
        if (entry.text().is_some() && self.text_entry().is_some())
            || (entry.accounts().is_some() && self.accounts_entry().is_some())
        {
            return Some(format!("entree {} : type deja present", entry.id));
        }
        let path = entry.option_path()?;
        let taken = path == self.gate_path() || self.entry_for_option(&path).is_some();
        taken.then(|| format!("entree {} : option {path} deja prise", entry.id))
    }

    pub fn gate_path(&self) -> String {
        self.gate.join(".")
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn setting(&self, id: &str) -> Option<&EnumSetting> {
        self.entry(id)?.setting()
    }

    pub fn available(&self) -> impl Iterator<Item = (&Entry, &EnumSetting)> {
        self.entries.iter().filter_map(|e| Some((e, e.setting()?)))
    }

    pub fn text_entry(&self) -> Option<(&Entry, &TextSetting)> {
        self.entries.iter().find_map(|e| Some((e, e.text()?)))
    }

    pub fn accounts_entry(&self) -> Option<(&Entry, &AccountsSetting)> {
        self.entries.iter().find_map(|e| Some((e, e.accounts()?)))
    }

    /// Entrees persistantes, dans l'ordre du catalogue.
    pub fn persistent(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.persistent)
    }

    /// Entree qui ecrit l'option `path` (chemin pointe).
    pub fn entry_for_option(&self, path: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.option_path().as_deref() == Some(path))
            .map(|e| e.id.as_str())
    }

    pub fn accepts(&self, id: &str, value: &str) -> bool {
        match self.entry(id).map(|e| &e.kind) {
            Some(EntryKind::Enum(setting)) => setting.has_choice(value),
            Some(EntryKind::Text(setting)) => setting.accepts(value),
            _ => false,
        }
    }

    /// Cle du bloc `advanced` de l'etat durable remplacee par une application
    /// portee par ce catalogue.
    pub fn owns_value(&self, key: &str) -> bool {
        self.entry(key).is_some()
            || (self.accounts_entry().is_some()
                && (key == ACCOUNTS_KEY || key.starts_with(GROUPS_PREFIX)))
    }

    /// Affectations de la region geree de customized.nix, chemin pointe et
    /// valeur Nix : rien tant que la case n'a jamais ete connue, la porte seule
    /// quand elle est decochee (les valeurs dorment dans l'etat durable), sauf
    /// pour une entree `enum` persistante. L'entree `text` va dans la seconde
    /// region (`text_assignment`).
    pub fn assignments(&self, selection: &Selection) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Some(mode) = selection.mode {
            out.push((self.gate_path(), mode.to_string()));
        }
        for entry in self.entries.iter().filter(|e| e.written(selection.mode)) {
            let Some(value) = selection.values.get(&entry.id) else {
                continue;
            };
            if let EntryKind::Enum(setting) = &entry.kind {
                if setting.has_choice(value) {
                    out.push((setting.option_path(), format!("\"{value}\"")));
                }
            }
        }
        out
    }

    /// Chemin pointe et valeur (validee, non echappee) de l'entree `text`,
    /// ecrite dans la seconde region de customized.nix.
    pub fn text_assignment(&self, selection: &Selection) -> Option<(String, String)> {
        let (entry, setting) = self.text_entry()?;
        let value = selection
            .values
            .get(&entry.id)
            .filter(|v| entry.written(selection.mode) && setting.accepts(v))?;
        Some((setting.option_path(), value.clone()))
    }

    /// Valeur effective d'une entree : la sienne si elle est ecrite, sinon le
    /// defaut (aucun pour une entree `text`).
    fn effective(&self, entry: &Entry, selection: &Selection) -> Option<String> {
        let default = entry.setting().map(|s| s.default.clone());
        if entry.written(selection.mode) {
            selection.values.get(&entry.id).cloned().or(default)
        } else {
            default
        }
    }

    /// Une entree `boot` change-t-elle de valeur effective ? Les comptes
    /// sont compares par l'appelant, qui connait la demande.
    pub fn boot_required(&self, before: &Selection, after: &Selection) -> bool {
        self.entries.iter().any(|entry| {
            entry.accounts().is_none()
                && entry.activation() == Activation::Boot
                && self.effective(entry, before) != self.effective(entry, after)
        })
    }

    /// Un changement de comptes demande-t-il un redemarrage ?
    pub fn accounts_need_boot(&self) -> bool {
        self.accounts_entry()
            .is_some_and(|(_, setting)| setting.activation == Activation::Boot)
    }
}
