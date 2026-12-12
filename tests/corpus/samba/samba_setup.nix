{ pkgs, lib, ... }:
{

  environment.systemPackages = [ pkgs.cifs-utils ];

  # lib.getBin: cifs-utils est multi-output, mount.cifs vit dans `bin`.
  security.wrappers."mount.cifs" = {
    setuid = true;
    owner = "root";
    group = "root";
    source = "${lib.getBin pkgs.cifs-utils}/bin/mount.cifs";
  };
}
