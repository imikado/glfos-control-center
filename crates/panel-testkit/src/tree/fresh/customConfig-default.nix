{
  lib,
  config,
  pkgs,
  pkgs-unstable,
  ...
}:

{
  environment.systemPackages = [
    # Stable apps
    # pkgs.vscode

    # Unstable apps
    # pkgs-unstable.vscode
  ];

  # Désactiver Firefox / Disable Firefox
  # glf.firefox.enable = lib.mkForce false;

  # ⚠️ Désactiver les mises à jour automatiques (attention : risque pour la sécurité) / ⚠️ Disable automatic updates (warning: security risk)
  # glf.autoUpgrade.enable = false;

  # Add your custom configuration here ↓
}
