# Variante construite : montage écrit en notation pointée (sans bloc
# `{ … };`) puis un montage par étiquette. Piège pour la lecture et la
# réécriture par recherche de texte de nix-disk.
{ config, lib, pkgs, modulesPath, ... }:

{
  imports = [ (modulesPath + "/installer/scan/not-detected.nix") ];

  fileSystems."/" =
    { device = "/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000e1";
      fsType = "ext4";
    };

  fileSystems."/boot" =
    { device = "/dev/disk/by-uuid/EEEE-0001";
      fsType = "vfat";
    };

  fileSystems."/srv/backup".device = "/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000e2";
  fileSystems."/srv/backup".fsType = "ext4";

  fileSystems."/media/LABELED" = {
    device = "/dev/disk/by-label/GLFDATA";
    fsType = "exfat";
    options = [ "nofail" ];
  };

  swapDevices = [ ];
}
