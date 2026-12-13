{ inputs, config, pkgs, lib, ... }:

{
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  imports =
    [ # Include the results of the hardware scan + GLF modules
      ./hardware-configuration.nix
      ./customConfig
    ];

  glf.environment.type = "plasma";
  glf.environment.edition = "standard";

  # Detected GPU: Advanced Micro Devices, Inc. [AMD/ATI] Navi 23 (driver: amdgpu)
  glf.nvidia_config.enable = false;
  glf.amdgpu_config.enable = true;
  glf.intel_config.enable = false;

  # Bootloader.
  boot.loader.systemd-boot.enable = true;
  boot.loader.efi.canTouchEfiVariables = true;

  # LUKS
  boot.initrd.luks.devices."luks-22222222-2222-4222-8222-222222222222".device = "/dev/disk/by-uuid/22222222-2222-4222-8222-222222222222";

  networking.hostName = "glf-desktop"; # Define your hostname.
  networking.networkmanager.enable = true;

  time.timeZone = "Europe/Brussels";
  i18n.defaultLocale = "fr_BE.UTF-8";

  console.earlySetup = true;
  console.useXkbConfig = true;
  services.xserver.xkb = {
    layout = "be";
    variant = "";
  };

  users.users.alice = {
    isNormalUser = true;
    description = "Alice Example";
    extraGroups = [ "networkmanager" "wheel" "scanner" "lp" "disk" "input" "render" "video" ];
    initialHashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
  };

  users.users.root.initialHashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";

  system.stateVersion = "25.11"; # DO NOT TOUCH
}
