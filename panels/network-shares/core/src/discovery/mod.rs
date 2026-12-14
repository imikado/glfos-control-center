//! Fonctionnalité `discovery` du panneau `network-shares` (§4.8) : serveurs
//! Samba du réseau (mDNS) et partages d'un serveur (`smbclient -L`). Deux
//! ports (`HostBrowser`, `ShareLister`), jamais appelés sur le thread GTK.

pub mod domain;
pub mod infrastructure;
