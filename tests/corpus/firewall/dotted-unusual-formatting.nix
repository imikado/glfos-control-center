# Variante construite : notation pointée, listes sur plusieurs lignes,
# commentaires dans les listes, pas de section allowed*PortRanges.
{ lib, config, pkgs, ... }:
{
  networking.firewall.enable = true;
  networking.firewall.allowedTCPPorts = [
    22    # ssh
    53317 # localsend
  ];
  networking.firewall.allowedUDPPorts = [ 53 ];
  networking.firewall.allowedUDPPortRanges = [ { from = 60000; to = 61000; } ];
  networking.firewall.trustedInterfaces = [
    "virbr0"
    "br0"
  ];
}
