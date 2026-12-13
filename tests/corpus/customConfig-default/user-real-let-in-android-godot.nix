{
  lib,
  config,
  pkgs,
  pkgs-unstable,
  ...
}:

let
  androidPkgs = import pkgs.path {
    inherit (pkgs) system;
    config = {
      allowUnfree = true;
      android_sdk.accept_license = true;
    };
  };

  androidComposition = androidPkgs.androidenv.composeAndroidPackages {
    cmdLineToolsVersion = "latest";
    platformToolsVersion = "latest";
    buildToolsVersions = [ "34.0.0" ];
    platformVersions = [ "34" ];
    includeEmulator = false;
    includeSystemImages = false;
    includeNDK = false;
    includeSources = false;
  };

  # Godot export templates (Linux, Web, Android only), same version as pkgs-unstable.godot
  godot = pkgs-unstable.godot;
  godotTemplatesVersion = builtins.replaceStrings [ "-" ] [ "." ] godot.version; # ex: 4.7.2.stable
  godotExportTemplates = pkgs.runCommand "godot-export-templates-linux-web-android-${godot.version}" { } ''
    src=${godot.export-templates-bin}/share/godot/export_templates/${godotTemplatesVersion}
    dst=$out/${godotTemplatesVersion}
    mkdir -p $dst
    cp $src/version.txt $dst/
    cp $src/linux_* $src/web_* $src/android_* $dst/
  '';
in
{
  environment.systemPackages = [
    # Stable apps
    pkgs.google-chrome
    pkgs.vscode
    godot
    pkgs.android-studio
    pkgs.android-tools
    pkgs.jdk

    # Android SDK with license accepted via local nixpkgs instance
    androidComposition.androidsdk
  ];

  # Godot cherche les templates dans ~/.local/share/godot/export_templates/<version>
  # Godot looks for templates in ~/.local/share/godot/export_templates/<version>
  systemd.user.tmpfiles.rules = [
    "L+ %h/.local/share/godot/export_templates/${godotTemplatesVersion} - - - - ${godotExportTemplates}/${godotTemplatesVersion}"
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

