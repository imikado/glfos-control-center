//! Petit client D-Bus générique (spec §5.6, §5.9) : lecture de propriétés et
//! appel de méthode, sur le bus système ou de session.
//!
//! Réutilisable par les panneaux derrière **leur propre port** (ex. client de
//! `scx_loader` du panneau Processeur, §6.6), et par
//! [`update_monitor`](crate::update_monitor) pour systemd.
//!
//! Écrit avec `zbus` (Rust pur, API bloquante) et non `gio::DBusProxy` :
//! cette crate est liée au helper root, qui ne doit charger ni GTK ni glib
//! (§5.2, §8.1).
//!
//! - Chaque appel a un **délai maximal** (25 s par défaut, §5.8), sauf les
//!   clients créés par [`DbusClient::interactive`] : une méthode qui déclenche
//!   une authentification polkit attend la saisie du mot de passe.
//! - Pas de cache de propriétés : chaque lecture interroge le service (des
//!   services comme `scx_loader` n'émettent pas `PropertiesChanged`).
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::collections::HashMap;
use std::time::Duration;

use glfos_core::contract::PortError;
use zbus::blocking::{proxy::Builder as ProxyBuilder, Connection, Proxy};
use zbus::proxy::{CacheProperties, MethodFlags};
use zbus::DBusError as _;

pub use zbus::zvariant;
use zbus::zvariant::{DynamicDeserialize, DynamicType, OwnedValue};

/// Délai par défaut d'un appel D-Bus.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);

/// Bus à joindre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// Bus système (systemd, `scx_loader`…).
    System,
    /// Bus de la session de l'utilisateur.
    Session,
}

/// Erreur D-Bus, classée pour l'interface.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DbusError {
    /// Bus injoignable, ou service absent du bus (`ServiceUnknown`,
    /// `NameHasNoOwner`) : le panneau qui en dépend peut être masqué.
    #[error("D-Bus service unavailable: {0}")]
    Unavailable(String),
    /// Refus d'autorisation (polkit refusé ou annulé, `AccessDenied`…).
    #[error("D-Bus access denied: {0}")]
    Denied(String),
    /// Délai dépassé.
    #[error("D-Bus call timed out: {0}")]
    Timeout(String),
    /// Objet, interface, méthode ou propriété inconnus.
    #[error("unknown D-Bus object or member: {0}")]
    Unknown(String),
    /// Réponse d'un type inattendu.
    #[error("unexpected D-Bus reply: {0}")]
    Type(String),
    /// Autre erreur (le service a répondu par une erreur).
    #[error("D-Bus error: {0}")]
    Failed(String),
}

impl DbusError {
    /// Nom d'erreur D-Bus → catégorie.
    fn from_name(name: &str, description: Option<&str>) -> Self {
        let text = match description {
            Some(d) if !d.is_empty() => format!("{name}: {d}"),
            _ => name.to_owned(),
        };
        let short = name.rsplit('.').next().unwrap_or(name);
        match short {
            "ServiceUnknown" | "NameHasNoOwner" | "NoServer" | "Disconnected" => {
                DbusError::Unavailable(text)
            }
            "AccessDenied"
            | "AuthFailed"
            | "InteractiveAuthorizationRequired"
            | "NotAuthorized" => DbusError::Denied(text),
            "Timeout" | "TimedOut" | "NoReply" => DbusError::Timeout(text),
            "UnknownMethod" | "UnknownObject" | "UnknownInterface" | "UnknownProperty"
            | "NoSuchUnit" => DbusError::Unknown(text),
            "InvalidArgs" | "InvalidSignature" => DbusError::Type(text),
            // scx_loader répond « Not allowed! » quand polkit refuse.
            _ if text.contains("Not allowed") => DbusError::Denied(text),
            _ => DbusError::Failed(text),
        }
    }

    /// Vrai si le service est absent (panneau à masquer).
    pub fn is_unavailable(&self) -> bool {
        matches!(self, DbusError::Unavailable(_))
    }

    /// Vrai si l'autorisation a été refusée ou annulée (retour silencieux).
    pub fn is_denied(&self) -> bool {
        matches!(self, DbusError::Denied(_))
    }
}

impl From<zbus::Error> for DbusError {
    fn from(error: zbus::Error) -> Self {
        match &error {
            zbus::Error::MethodError(name, description, _) => {
                DbusError::from_name(name.as_str(), description.as_deref())
            }
            zbus::Error::FDO(fdo) => DbusError::from_name(fdo.name().as_str(), fdo.description()),
            zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => {
                DbusError::Timeout(error.to_string())
            }
            zbus::Error::InputOutput(_)
            | zbus::Error::Address(_)
            | zbus::Error::Handshake(_)
            | zbus::Error::Connection(_, _) => DbusError::Unavailable(error.to_string()),
            zbus::Error::InterfaceNotFound => DbusError::Unknown(error.to_string()),
            zbus::Error::Variant(_) | zbus::Error::InvalidReply | zbus::Error::Names(_) => {
                DbusError::Type(error.to_string())
            }
            _ => DbusError::Failed(error.to_string()),
        }
    }
}

impl From<zbus::fdo::Error> for DbusError {
    fn from(error: zbus::fdo::Error) -> Self {
        DbusError::from_name(error.name().as_str(), error.description())
    }
}

impl From<DbusError> for PortError {
    fn from(error: DbusError) -> Self {
        match error {
            DbusError::Unavailable(m) => PortError::Unavailable(m),
            DbusError::Timeout(m) => PortError::Timeout(format!("D-Bus call ({m})")),
            DbusError::Type(m) => PortError::Parse {
                what: "D-Bus reply".into(),
                message: m,
            },
            other => PortError::Other(other.to_string()),
        }
    }
}

/// Client D-Bus (connexion partagée, peu coûteuse à cloner).
#[derive(Clone)]
pub struct DbusClient {
    connection: Connection,
}

impl std::fmt::Debug for DbusClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbusClient")
            .field("unique_name", &self.connection.unique_name())
            .finish()
    }
}

impl DbusClient {
    /// Connexion à `bus`, avec un délai par appel (`None` : aucun).
    pub fn connect(bus: Bus, timeout: Option<Duration>) -> Result<Self, DbusError> {
        let builder = match bus {
            Bus::System => zbus::blocking::connection::Builder::system()?,
            Bus::Session => zbus::blocking::connection::Builder::session()?,
        };
        let builder = match timeout {
            Some(t) => builder.method_timeout(t),
            None => builder,
        };
        Ok(DbusClient {
            connection: builder.build()?,
        })
    }

    /// Bus système, délai par défaut.
    pub fn system() -> Result<Self, DbusError> {
        DbusClient::connect(Bus::System, Some(DEFAULT_TIMEOUT))
    }

    /// Bus de session, délai par défaut.
    pub fn session() -> Result<Self, DbusError> {
        DbusClient::connect(Bus::Session, Some(DEFAULT_TIMEOUT))
    }

    /// Bus `bus` **sans délai**, pour les appels qui peuvent attendre une
    /// authentification polkit ([`call_interactive`](Self::call_interactive)).
    pub fn interactive(bus: Bus) -> Result<Self, DbusError> {
        DbusClient::connect(bus, None)
    }

    fn proxy<'a>(
        &self,
        destination: &'a str,
        path: &'a str,
        interface: &'a str,
    ) -> Result<Proxy<'a>, DbusError> {
        Ok(ProxyBuilder::new(&self.connection)
            .destination(destination)?
            .path(path)?
            .interface(interface)?
            .cache_properties(CacheProperties::No)
            .build()?)
    }

    /// Lit une propriété (`org.freedesktop.DBus.Properties.Get`).
    pub fn get_property<T>(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        name: &str,
    ) -> Result<T, DbusError>
    where
        T: TryFrom<OwnedValue>,
        T::Error: Into<zbus::Error>,
    {
        Ok(self
            .proxy(destination, path, interface)?
            .get_property::<T>(name)?)
    }

    /// Lit toutes les propriétés d'une interface (`GetAll`).
    pub fn get_all_properties(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
    ) -> Result<HashMap<String, OwnedValue>, DbusError> {
        let proxy = self.proxy(destination, path, "org.freedesktop.DBus.Properties")?;
        Ok(proxy.call("GetAll", &(interface,))?)
    }

    /// Appelle une méthode et renvoie sa réponse (`()` si elle n'en a pas).
    /// `body` est un tuple des arguments (`&()` s'il n'y en a pas).
    pub fn call<B, R>(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<R, DbusError>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        Ok(self
            .proxy(destination, path, interface)?
            .call(method, body)?)
    }

    /// Appelle une méthode en autorisant l'authentification interactive
    /// (`ALLOW_INTERACTIVE_AUTHORIZATION`, dialogue polkit). À utiliser avec
    /// un client [`interactive`](Self::interactive), sans délai.
    pub fn call_interactive<B, R>(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<Option<R>, DbusError>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        Ok(self.proxy(destination, path, interface)?.call_with_flags(
            method,
            MethodFlags::AllowInteractiveAuth.into(),
            body,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_names_are_classified() {
        let e = DbusError::from_name("org.freedesktop.DBus.Error.ServiceUnknown", Some("x"));
        assert!(e.is_unavailable());
        assert_eq!(
            e.to_string(),
            "D-Bus service unavailable: org.freedesktop.DBus.Error.ServiceUnknown: x"
        );
        assert!(DbusError::from_name("org.freedesktop.DBus.Error.AccessDenied", None).is_denied());
        assert!(DbusError::from_name("org.scx.Loader.Error", Some("Not allowed!")).is_denied());
        assert!(matches!(
            DbusError::from_name("org.freedesktop.systemd1.NoSuchUnit", None),
            DbusError::Unknown(_)
        ));
        assert!(matches!(
            DbusError::from_name("org.freedesktop.DBus.Error.NoReply", None),
            DbusError::Timeout(_)
        ));
        assert!(matches!(
            DbusError::from_name("com.example.Boom", None),
            DbusError::Failed(_)
        ));
    }

    #[test]
    fn errors_map_to_port_errors() {
        assert!(matches!(
            PortError::from(DbusError::Unavailable("x".into())),
            PortError::Unavailable(_)
        ));
        assert!(matches!(
            PortError::from(DbusError::Timeout("x".into())),
            PortError::Timeout(_)
        ));
        assert!(matches!(
            PortError::from(DbusError::Denied("x".into())),
            PortError::Other(_)
        ));
    }

    #[test]
    fn io_errors_are_unavailable_or_timeout() {
        let timeout = zbus::Error::InputOutput(std::sync::Arc::new(std::io::Error::from(
            std::io::ErrorKind::TimedOut,
        )));
        assert!(matches!(DbusError::from(timeout), DbusError::Timeout(_)));
        let refused = zbus::Error::InputOutput(std::sync::Arc::new(std::io::Error::from(
            std::io::ErrorKind::ConnectionRefused,
        )));
        assert!(DbusError::from(refused).is_unavailable());
    }

    /// Lecture réelle sur le bus système, si disponible (poste de
    /// développement) ; sautée sinon (bac à sable de `nix build`).
    #[test]
    fn reads_a_property_of_the_bus_daemon_if_available() {
        let Ok(client) = DbusClient::system() else {
            eprintln!("bus système absent : test sauté");
            return;
        };
        let features: Result<Vec<String>, _> = client.get_property(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Features",
        );
        // Le démon peut ne pas exposer `Features` (anciens dbus-daemon).
        if let Err(e) = &features {
            assert!(!e.is_denied(), "{e}");
        }
        let id: String = client
            .call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetId",
                &(),
            )
            .unwrap();
        assert!(!id.is_empty());
        let missing: Result<String, _> = client.call(
            "org.glfos.DoesNotExist",
            "/org/glfos/DoesNotExist",
            "org.glfos.DoesNotExist",
            "Ping",
            &(),
        );
        assert!(missing.unwrap_err().is_unavailable());
    }
}
