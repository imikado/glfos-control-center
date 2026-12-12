# Variante construite : l'utilisateur a ouvert des ports à la main dans
# default.nix. nix-firewall-mngt supprime ces lignes en injectant son import ;
# le Control Center doit les signaler (risque de double définition).
{ lib, config, pkgs, pkgs-unstable, ... }:

{
  environment.systemPackages = [ pkgs.htop ];

  networking.firewall.allowedTCPPorts = [ 22 8080 ];
  networking.firewall.allowedUDPPorts = [ 5353 ];
  networking.firewall.allowedTCPPortRanges = [
    { from = 27015; to = 27030; }
  ];

  # Add your custom configuration here ↓
}
