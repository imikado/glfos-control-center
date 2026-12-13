{ inputs, config, pkgs, lib, ... }:

{
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  imports =
    [ # Include the results of the hardware scan + GLF modules
      ./hardware-configuration.nix
      ./customConfig
    ];

  glf.environment.type = "gnome";
  glf.environment.edition = "standard";

  boot.loader.systemd-boot.enable = true;
  boot.loader.efi.canTouchEfiVariables = true;

  networking.hostName = "glf-host";
  networking.networkmanager.enable = true;

  time.timeZone = "Europe/Paris";
  i18n.defaultLocale = "fr_FR.UTF-8";

  users.users.glfuser = {
    isNormalUser = true;
    description = "";
    extraGroups = [ "networkmanager" "wheel" ];
    hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
  };

  system.stateVersion = "26.05"; # DO NOT TOUCH
}
