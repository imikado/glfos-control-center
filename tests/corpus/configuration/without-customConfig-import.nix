# Variante construite : ancienne installation (avant customConfig/), imports
# sur une ligne, sans import de ./customConfig. Le Control Center doit le
# signaler au lancement (spec §4.6, « Chaîne des imports »).
{ config, pkgs, lib, ... }:

{
  imports = [ ./hardware-configuration.nix ];

  glf.environment.type = "gnome";
  glf.environment.edition = "standard";
  glf.nvidia_config.enable = false;

  boot.loader.systemd-boot.enable = true;
  boot.loader.efi.canTouchEfiVariables = true;

  networking.hostName = "glf-host";
  networking.networkmanager.enable = true;
  time.timeZone = "Europe/Paris";
  i18n.defaultLocale = "fr_FR.UTF-8";

  users.users.glfuser = {
    isNormalUser = true;
    description = "GLF User";
    extraGroups = [ "networkmanager" "wheel" ];
    hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
  };

  system.stateVersion = "24.11"; # DO NOT TOUCH
}
