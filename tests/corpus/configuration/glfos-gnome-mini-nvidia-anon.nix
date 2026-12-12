{ inputs, config, pkgs, lib, ... }:

{
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  imports =
    [ # Include the results of the hardware scan + GLF modules
      ./hardware-configuration.nix
      ./customConfig

    ];

  glf.environment.type = "gnome";
  glf.environment.edition = "mini";

  glf.nvidia_config = {
    enable = true;
    laptop = false;
    # Intel Corporation CoffeeLake-H GT2 [UHD Graphics 630]
    intelBusId = "PCI:0:2:0";
    # NVIDIA Corporation GP107GLM [Quadro P620] (rev a1)
    nvidiaBusId = "PCI:1:0:0";
  };

  # Detected GPU: Intel Corporation CoffeeLake-H GT2 [UHD Graphics 630] (driver: i915)
  # Detected GPU: NVIDIA Corporation GP107GLM [Quadro P620] (rev a1) (driver: nvidia)
  glf.amdgpu_config.enable = false;
  glf.intel_config.enable = true;

  # Bootloader.
  boot.loader.systemd-boot.enable = true;
  boot.loader.efi.canTouchEfiVariables = true;

  networking.hostName = "glf-host"; # Define your hostname.

  # Enable networking
  networking.networkmanager.enable = true;

  # Set your time zone.
  time.timeZone = "Europe/Paris";

  # Select internationalisation properties.
  i18n.defaultLocale = "fr_FR.UTF-8";

  # Configure keymap
  # earlySetup pushes the console keymap into the initrd so the LUKS passphrase
  # prompt (stage-1 boot) follows the chosen layout — without it, useXkbConfig
  # only applies to the stage-2 console and the LUKS prompt stays QWERTY/US.
  console.earlySetup = true;
  console.useXkbConfig = true;
  services.xserver.xkb = {
    layout = "fr";
    variant = "";
  };

  # Define a user account.
  users.users.glfuser = {
    isNormalUser = true;
    description = "";
    extraGroups = [ "networkmanager" "wheel" "scanner" "lp" "disk" "input" "render" "video" ];
    hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
  };

  # Root account password (declarative, NixOS way).
  users.users.root.hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";

  system.stateVersion = "26.05"; # DO NOT TOUCH
}
