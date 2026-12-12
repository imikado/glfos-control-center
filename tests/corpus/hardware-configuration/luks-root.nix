# Variante construite : racine chiffrée (LUKS), périphérique /dev/mapper.
{ config, lib, pkgs, modulesPath, ... }:

{
  imports =
    [ (modulesPath + "/installer/scan/not-detected.nix")
    ];

  boot.initrd.availableKernelModules = [ "xhci_pci" "nvme" ];
  boot.initrd.luks.devices."luks-00000000-0000-4000-8000-0000000000d2".device = "/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000d2";

  fileSystems."/" =
    { device = "/dev/mapper/luks-00000000-0000-4000-8000-0000000000d2";
      fsType = "ext4";
    };

  fileSystems."/boot" =
    { device = "/dev/disk/by-uuid/DDDD-0001";
      fsType = "vfat";
      options = [ "fmask=0077" "dmask=0077" ];
    };

  swapDevices = [ ];

  nixpkgs.hostPlatform = lib.mkDefault "x86_64-linux";
}
