{
  lib,
  config,
  pkgs,
  pkgs-unstable,
  ...
}:

let
  # Paquets choisis par l'utilisateur
  myTools = with pkgs; [ htop git ];
in
{
  environment.systemPackages = [
    # Stable apps
    # pkgs.vscode
  ] ++ myTools ++ [

    # Unstable apps
    # pkgs-unstable.vscode
  ];

  # --- OPTIONS DE DÉSACTIVATION (décommenter pour désactiver) / DISABLE OPTIONS (uncomment to disable) ---
  # Après modification, appliquer avec : `glf-update` / After editing, apply with: `glf-update`

  # Désactiver Firefox / Disable Firefox
  # glf.firefox.enable = lib.mkForce false;

  # Désactiver le pack gaming (manettes, Steam, Lutris, Faugus, Heroic, Oversteer/Wine, Piper, etc.) / Disable gaming pack (controllers, Steam, Lutris, Faugus, Heroic, Oversteer/Wine, Piper, etc.)
  # glf.gaming.enable = lib.mkForce false;

  # Désactiver le pilote NVIDIA (utile en cas de passage vers une carte AMD) / Disable NVIDIA driver (useful when switching to an AMD GPU)
  # glf.nvidia_config.enable = lib.mkForce false;

  # Désactiver la compatibilité et les outils d'impression / Disable printing compatibility and tools
  # glf.printing.enable = lib.mkForce false;

  # ⚠️ Désactiver les mises à jour automatiques (attention : risque pour la sécurité) / ⚠️ Disable automatic updates (warning: security risk)
  # glf.autoUpgrade.enable = false;

  # Ne pas mettre à jour ni nettoyer les Flatpaks pendant glf-update / Do not update or clean up Flatpaks during glf-update
  # glf.autoUpgrade.flatpak.enable = false;

  # Activer le support RAID logiciel (mdadm) — nécessaire si votre rootfs est sur un volume md0/md1.../ Enable software RAID (mdadm) support — required when your rootfs lives on a md0/md1/... volume.
  # Pousse dm_mod + raid* dans l'initrd. Voir / See : https://framagit.org/gaming-linux-fr/glf-os/glf-os/-/wikis/Overview/Activer-RAID-mdadm
  # boot.swraid.enable = true;

  # Ajouter des modules kernel supplémentaires à l'initrd / Add extra kernel modules to the initrd
  # Exemple : Btrfs RAID, NBD, etc. / Example : Btrfs RAID, NBD, etc.
  # boot.initrd.kernelModules = [ "btrfs" "nbd" ];

  # Add your custom configuration here ↓
}
