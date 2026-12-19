//! Messages du domaine des panneaux, traduits à l'exécution par l'interface
//! (`gettext(&issue.message)`, `gettext(&error.message)`, `gettext(problem.message())`).
//!
//! Ces messages sont des littéraux anglais des crates `core` : `xgettext` ne
//! les voit pas là où ils sont définis. Les lister ici avec `gettext("…")`
//! les fait extraire par `cargo xtask i18n` (§8.4). Cette fonction n'est
//! jamais appelée. Quand un message du domaine change ou qu'un nouveau
//! apparaît, l'ajouter ici (les messages formatés avec `format!` ne sont pas
//! traduisibles par msgid et n'y figurent pas).

use gettextrs::gettext;

/// Liste d'extraction : voir le commentaire du module.
#[allow(dead_code)]
pub fn domain_messages() -> Vec<String> {
    vec![
        // about
        gettext("The About information cannot be read"),
        gettext("The About files cannot be read"),
        gettext("The About panel cannot be loaded"),
        gettext("The computer name cannot be changed: the advanced catalog cannot be read"),
        gettext("The system name cannot be read"),
        gettext("The GLF OS version cannot be read"),
        gettext("The build identifier cannot be read"),
        gettext("The channel cannot be read"),
        gettext("The current generation cannot be read"),
        gettext("The desktop cannot be read"),
        gettext("Enter a computer name"),
        gettext("Use lowercase letters, digits and hyphens only, up to 63 characters, not starting or ending with a hyphen"),
        // customization
        gettext("The customization settings cannot be read"),
        gettext("The customization files cannot be read"),
        gettext("The Customization panel cannot be loaded"),
        gettext("glf-customizer-state.nix has no readable format line"),
        gettext("glf-customizer-state.nix contains a line the Control Center does not understand"),
        gettext("glf-customizer-state.nix was written by a newer version; nothing will be changed"),
        gettext("The GLF OS catalog cannot be read"),
        gettext("Advanced mode is hidden: its catalog cannot be read"),
        gettext("An advanced setting has a value outside its choices"),
        gettext("The channel cannot be changed: flake.nix has an unknown schema"),
        gettext("The profile is not in the GLF OS catalog"),
        gettext("The desktop is not in the GLF OS catalog"),
        // disks
        gettext("This partition no longer exists"),
        gettext("The mounts of hardware-configuration.nix cannot be understood; none is migrated and the file is left as it is"),
        gettext("The mounts of hardware-configuration.nix cannot be migrated"),
        gettext("A mount of hardware-configuration.nix cannot be migrated and stays where it is"),
        gettext("The disks cannot be read"),
        gettext("The Disks panel cannot be loaded"),
        gettext("The disks are not loaded"),
        gettext("This partition is used by the system and cannot be changed"),
        gettext("This partition has no UUID and cannot be mounted by name"),
        gettext("The mount does not exist"),
        gettext("This is not a whole disk"),
        gettext("This disk is read-only"),
        gettext("This disk has mounted partitions or is used as swap"),
        gettext("This disk holds the operating system"),
        gettext("This disk is a member of a storage pool or array"),
        gettext("The label is too long (16 bytes at most)"),
        gettext("The label contains a forbidden character"),
        gettext("This is not a disk that can be formatted"),
        gettext("The owner is not a regular user"),
        gettext("The mount point must be an absolute path"),
        gettext("The mount point must not contain spaces or control characters"),
        gettext("The mount point contains a forbidden character"),
        gettext("The mount point must be a normalized path"),
        gettext("This mount point belongs to the system and cannot be used"),
        gettext("The mount has no device or file system"),
        gettext("This mount point is already used"),
        // firewall
        gettext("The file is too large to be read (1 MiB at most); nothing will be overwritten"),
        gettext("The file contains a NUL byte and cannot be understood; nothing will be overwritten"),
        gettext("The old customConfig/firewall.nix is still present and is not read; remove it to avoid conflicting definitions"),
        gettext("The old firewall.nix cannot be understood; it is left in place"),
        gettext("The Firewall settings cannot be read"),
        gettext("The Firewall panel cannot be loaded"),
        gettext("The firewall is not loaded"),
        gettext("The rule does not exist"),
        gettext("Ports must be between 1 and 65535"),
        gettext("The start of the range must be lower than its end"),
        gettext("Enter at least one port"),
        gettext("The interface name cannot be empty"),
        gettext("The interface name is too long (15 characters at most)"),
        gettext("The interface name can only contain letters, digits and . _ - +"),
        gettext("The interface name is not valid"),
        gettext("The interface name is not valid (+ is only allowed at the end, after a prefix)"),
        gettext("The interface is already trusted"),
        gettext("The rule needs a name"),
        gettext("The rule name is too long"),
        gettext("The rule name cannot contain control characters"),
        gettext("A rule with the same protocol and ports exists"),
        // network-shares
        gettext("The old Samba files of customConfig are still present and are not read; remove them to avoid conflicting definitions"),
        gettext("The old Samba files cannot be migrated; they are left in place"),
        gettext("A bookmark or desktop shortcut could not be updated"),
        gettext("The Network Shares settings cannot be read"),
        gettext("The Network Shares panel cannot be loaded"),
        gettext("A credentials file under /etc/nixos is copied to the Nix store, readable by everyone"),
        gettext("A password is required for a new account"),
        gettext("The password cannot contain a line break"),
        gettext("The password is too long"),
        gettext("This account name is already used"),
        gettext("The panel is not loaded"),
        gettext("The share does not exist"),
        gettext("This name belongs to a system account"),
        gettext("Account name: lowercase letters, digits, \"-\" and \"_\" only"),
        gettext("The credentials file must be an absolute path"),
        gettext("The credentials file path cannot contain a comma or a line break"),
        gettext("The credentials file path cannot contain \"..\""),
        gettext("A credentials file under /etc/nixos would be copied to the Nix store, readable by everyone: use /etc/samba/credentials"),
        gettext("The bookmark name is required"),
        gettext("The bookmark name cannot contain a line break"),
        gettext("The mount path must be an absolute path"),
        gettext("The mount path is not valid"),
        gettext("The remote address must look like //server/share"),
        gettext("A mount option is not valid"),
        gettext("A timeout is a number, optionally followed by s, m or h"),
        gettext("Another share already uses this mount path"),
        gettext("The file name may only contain letters, digits, \".\", \"-\" and \"_\""),
        gettext("A user name is required"),
        gettext("The domain cannot contain a line break"),
        gettext("A password is required"),
        gettext("cifs-utils is not installed by the configuration"),
        gettext("The setuid wrapper of mount.cifs is missing"),
        gettext("The share name may only contain letters, digits, spaces, \".\", \"-\" and \"_\""),
        gettext("This share name is reserved or starts or ends with a space"),
        gettext("The shared folder must be an absolute path"),
        gettext("The comment cannot contain a line break"),
        gettext("The folder owner is not valid"),
        gettext("Choose at least one user"),
        gettext("A user name is not valid"),
        gettext("The account name is not valid"),
        gettext("The passwords do not match"),
        gettext("The password is not valid"),
        gettext("Another share already has this name"),
        // scheduler
        gettext("Your kernel can't run these schedulers"),
        // users
        gettext("The user accounts cannot be read"),
        gettext("The Users panel cannot be loaded"),
        gettext("Use lowercase letters, digits, hyphens and underscores, up to 32 characters, starting with a letter or an underscore"),
        gettext("This name is reserved for the system"),
        gettext("This account already exists"),
        gettext("The password must have at least 8 characters"),
        gettext("The password is too long"),
        gettext("The password contains a forbidden character"),
        gettext("Only accounts created here can be deleted"),
        gettext("The account you are using cannot be deleted"),
        gettext("The last administrator cannot be deleted"),
        // demo
        gettext("The message cannot be empty"),
        gettext("The message is too long"),
        gettext("The message cannot contain control characters"),
        // pending changes ("View" summary): templates filled with `{0}`, `{1}`…
        // (ChangeDescription::templated) and fixed descriptions
        gettext("Profile: {0} → {1}"),
        gettext("Application enabled: {0} / {1}"),
        gettext("Application disabled: {0} / {1}"),
        gettext("Desktop: {0} → {1} (takes effect after a restart)"),
        gettext("Channel: {0} → {1} (takes effect after a restart)"),
        gettext("Advanced setting {0}: {1}"),
        gettext("Advanced mode turned on"),
        gettext("Advanced mode turned off"),
        gettext("Move {0} mount(s) from hardware-configuration.nix to disks.nix"),
        gettext("Mount {0} on {1}"),
        gettext("Change the mount on {0}"),
        gettext("Stop mounting {0} on {1}"),
        gettext("Groups of {0}: added {1}"),
        gettext("Groups of {0}: removed {1}"),
        gettext("Groups of {0}: added {1}; removed {2}"),
        gettext("Personal folder of {0} kept (the account is removed at the next restart)"),
        gettext("Personal folder of {0} deleted"),
        gettext("Administrator account {0} created"),
        gettext("Account {0} created"),
        gettext("Account {0} deleted"),
        gettext("Preset added: {0}"),
        gettext("Trusted interface added: {0}"),
        gettext("Trusted interface removed: {0}"),
        gettext("Firewall enabled"),
        gettext("Firewall disabled"),
        gettext("Rule added: {0}"),
        gettext("Rule modified: {0}"),
        gettext("Rule removed: {0}"),
        gettext("Computer name set to {0}"),
        gettext("Computer name back to the installed one"),
        gettext("Local share {0}"),
        gettext("Local share {0} (new password)"),
        gettext("Remote share {0} ({1})"),
        gettext("firewall.nix was reformatted and will be regenerated"),
        gettext("firewall.nix is missing and will be regenerated"),
        gettext("The old firewall.nix will be migrated"),
        gettext("disks.nix was reformatted and will be regenerated"),
        gettext("disks.nix is missing and will be regenerated"),
        gettext("The mounts of hardware-configuration.nix will be migrated"),
        gettext("The old Samba files will be migrated"),
        gettext("The prerequisites of CIFS mounts will be added"),
        // app
        gettext("This build has no system adapters (feature `system`): changes cannot be applied."),
        // wiring (check_privileges)
        gettext("pkexec is not executable"),
        gettext("pkexec is not setuid root"),
        gettext("pkexec is not a regular file"),
        gettext("pkexec is missing"),
        gettext("pkexec cannot be checked"),
        gettext("The privileged helper is not executable"),
        gettext("The privileged helper is not setuid root"),
        gettext("The privileged helper is not a regular file"),
        gettext("The privileged helper is missing"),
        gettext("The privileged helper cannot be checked"),
        // details of changes and migrations
        gettext("{0} (disabled)"),
        gettext("Move {0} to {1}"),
        gettext("Move the mounts of {0} to {1}"),
        gettext("Move the Samba files to {0}"),
        gettext("The privileged helper of the Control Center is missing: changes cannot be applied."),
        gettext("The import of ./GLF-Apps is missing from customConfig/default.nix; it will be added at the next apply"),
        gettext("configuration.nix does not import ./customConfig: the settings of the Control Center are not used"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque message de `check_privileges` doit être extractible
    /// (BUG-INTEG-00-011).
    #[test]
    fn every_wiring_message_is_listed_for_extraction() {
        let listed = domain_messages();
        for message in glfos_core::usecase::privilege_messages() {
            assert!(
                listed.iter().any(|m| m == message),
                "message de câblage non listé : {message}"
            );
        }
    }
}
