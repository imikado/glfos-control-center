# Variante construite : le corps du module est un `lib.mkMerge`.
# Pas de modification automatique attendue.
{ lib, config, pkgs, ... }:

lib.mkMerge [
  {
    environment.systemPackages = [ pkgs.htop ];
  }
  (lib.mkIf config.services.xserver.enable {
    environment.systemPackages = [ pkgs.firefox ];
  })
]
