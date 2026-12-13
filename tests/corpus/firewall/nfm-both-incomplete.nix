# Variante construite : un commentaire « both » dont seule la moitié TCP est
# encore présente (UDP retiré à la main), et un port TCP présent deux fois.
# nfm:rule:Sunshine:both:47984-47990
# nfm:rule:Doublon:tcp:3000
{ lib, config, pkgs, ... }:

{
  networking.firewall = {
    enable = true;
    allowedTCPPorts = [ 3000 3000 ];
    allowedUDPPorts = [ ];
    allowedTCPPortRanges = [
      { from = 47984; to = 47990; }
    ];
    allowedUDPPortRanges = [];
    trustedInterfaces = [];
  };
}
