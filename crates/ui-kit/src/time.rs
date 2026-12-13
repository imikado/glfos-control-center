//! Heures affichées (« depuis 14:02 », « à 21:33 », spec §5.9).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Secondes Unix d'un instant (0 avant 1970).
pub fn unix_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

/// Heure locale `HH:MM` d'un instant en secondes Unix.
pub fn local_hm(secs: u64) -> String {
    let secs = i64::try_from(secs).unwrap_or(i64::MAX);
    gtk::glib::DateTime::from_unix_local(secs)
        .and_then(|dt| dt.format("%H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| String::from("?"))
}

/// Date et heure locales (`%x %H:%M`) d'un instant en secondes Unix.
pub fn local_datetime(secs: u64) -> String {
    let secs = i64::try_from(secs).unwrap_or(i64::MAX);
    gtk::glib::DateTime::from_unix_local(secs)
        .and_then(|dt| dt.format("%x %H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| String::from("?"))
}

/// Heure locale `HH:MM` d'un instant.
pub fn system_time_hm(time: SystemTime) -> String {
    local_hm(unix_secs(time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_without_panicking() {
        assert_eq!(local_hm(0).len(), 5);
        assert!(local_hm(1_700_000_000).contains(':'));
        assert_eq!(unix_secs(UNIX_EPOCH - Duration::from_secs(5)), 0);
        assert!(!local_datetime(1_700_000_000).is_empty());
    }
}
