//! Résumé des modifications en attente et erreurs de validation (spec §3.3).

use serde::{Deserialize, Serialize};

/// Nature d'une modification en attente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Élément ajouté (règle, montage, partage…).
    Added,
    /// Élément modifié.
    Modified,
    /// Élément supprimé.
    Removed,
    /// Reprise d'un ancien format (§4.6), listée fichier par fichier.
    Migration,
}

/// Une ligne du résumé « Voir » des modifications en attente (spec §3.3, point 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeDescription {
    /// Nature de la modification.
    pub kind: ChangeKind,
    /// Fonctionnalité du panneau concernée (§4.8), ex. `rules`.
    pub feature: Option<String>,
    /// Texte lisible en anglais (rendu du gabarit `msgid` avec `args`, ou
    /// message fixe) : base des journaux et des tests ; l'interface le
    /// traduit (`ChangeDescription::localized`).
    pub summary: String,
    /// Gabarit anglais traduisible, à `{0}`, `{1}`… pour les valeurs
    /// (BUG-IMPL-20-002) ; `None` pour un message fixe (traduit par `summary`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msgid: Option<String>,
    /// Valeurs insérées dans le gabarit (jamais traduites).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Détail facultatif (valeurs avant/après).
    pub detail: Option<String>,
    /// Gabarit anglais traduisible du détail (comme `msgid`), s'il en a un.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_msgid: Option<String>,
    /// Valeurs insérées dans le gabarit du détail (jamais traduites).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detail_args: Vec<String>,
}

impl ChangeDescription {
    /// Modification sans fonctionnalité ni détail.
    pub fn new(kind: ChangeKind, summary: impl Into<String>) -> Self {
        ChangeDescription {
            kind,
            feature: None,
            summary: summary.into(),
            msgid: None,
            args: Vec::new(),
            detail: None,
            detail_msgid: None,
            detail_args: Vec::new(),
        }
    }

    /// Modification décrite par un gabarit traduisible : `template` est un
    /// littéral anglais à `{0}`, `{1}`… (à lister dans
    /// `crates/app/src/domain_messages.rs` pour l'extraction), `args` les
    /// valeurs, jamais traduites.
    pub fn templated<I, S>(kind: ChangeKind, template: &'static str, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        ChangeDescription {
            kind,
            feature: None,
            summary: render_template(template, &args),
            msgid: Some(template.to_owned()),
            args,
            detail: None,
            detail_msgid: None,
            detail_args: Vec::new(),
        }
    }

    /// Texte à afficher : le gabarit (ou le message fixe) traduit par
    /// `translate`, puis rempli avec les valeurs.
    pub fn localized(&self, translate: impl Fn(&str) -> String) -> String {
        match &self.msgid {
            Some(template) => render_template(&translate(template), &self.args),
            None => translate(&self.summary),
        }
    }

    /// Détail décrit par un gabarit traduisible (à lister dans
    /// `crates/app/src/domain_messages.rs`), rempli avec `args`.
    pub fn with_templated_detail<I, S>(mut self, template: &'static str, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        self.detail = Some(render_template(template, &args));
        self.detail_msgid = Some(template.to_owned());
        self.detail_args = args;
        self
    }

    /// Détail à afficher : le gabarit traduit par `translate` puis rempli, ou
    /// le détail brut (valeurs, jamais traduit).
    pub fn localized_detail(&self, translate: impl Fn(&str) -> String) -> Option<String> {
        match &self.detail_msgid {
            Some(template) => Some(render_template(&translate(template), &self.detail_args)),
            None => self.detail.clone(),
        }
    }

    /// Rattache la modification à une fonctionnalité.
    pub fn in_feature(mut self, feature: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self
    }
}

/// Remplit un gabarit : `{0}`, `{1}`… sont remplacés en un seul passage (une
/// valeur contenant `{1}` n'est pas réinterprétée) ; un indice inconnu reste tel quel.
pub fn render_template(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let index = tail[1..]
            .find('}')
            .and_then(|end| tail[1..1 + end].parse::<usize>().ok().map(|i| (i, end)));
        match index.and_then(|(i, end)| args.get(i).map(|a| (a, end))) {
            Some((arg, end)) => {
                out.push_str(arg);
                rest = &tail[end + 2..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Erreur de validation : bloque l'application et renvoie au panneau fautif
/// (spec §3.3, point 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ValidationError {
    /// Fonctionnalité concernée (§4.8).
    pub feature: Option<String>,
    /// Champ ou élément concerné (identifiant stable, pour placer le message
    /// sous la bonne ligne du formulaire, §7).
    pub field: Option<String>,
    /// Message lisible, déjà traduit.
    pub message: String,
}

impl ValidationError {
    /// Erreur sans fonctionnalité ni champ.
    pub fn new(message: impl Into<String>) -> Self {
        ValidationError {
            feature: None,
            field: None,
            message: message.into(),
        }
    }

    /// Rattache l'erreur à une fonctionnalité et un champ.
    pub fn at(mut self, feature: impl Into<String>, field: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self.field = Some(field.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_rendered_in_one_pass() {
        let c = ChangeDescription::templated(ChangeKind::Added, "Rule {0} on {1}", ["a{1}", "b"]);
        assert_eq!(c.summary, "Rule a{1} on b");
        assert_eq!(
            c.localized(|t| t.replace("Rule", "Règle")),
            "Règle a{1} on b"
        );
    }

    #[test]
    fn templated_detail_is_translated_then_filled() {
        let c = ChangeDescription::new(ChangeKind::Added, "x")
            .with_templated_detail("{0} (disabled)", ["SSH"]);
        assert_eq!(c.detail.as_deref(), Some("SSH (disabled)"));
        assert_eq!(
            c.localized_detail(|t| t.replace("disabled", "désactivée")),
            Some("SSH (désactivée)".to_owned())
        );
    }

    #[test]
    fn fixed_message_is_translated_whole() {
        let c = ChangeDescription::new(ChangeKind::Modified, "Firewall enabled");
        assert_eq!(c.localized(|t| t.to_uppercase()), "FIREWALL ENABLED");
    }

    #[test]
    fn unknown_index_and_stray_braces_stay() {
        assert_eq!(
            render_template("{2} { {x} {0}", &["a".into()]),
            "{2} { {x} a"
        );
    }
}
