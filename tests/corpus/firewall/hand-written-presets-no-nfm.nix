# Variante construite : firewall.nix écrit à la main (ou par une version de
# nix-firewall-mngt antérieure aux commentaires « # nfm: »). Aucun nom de
# règle : l'ancienne application reconnaît les presets (SSH, HTTP / HTTPS,
# Steam, KDE Connect, Samba…) et nomme les autres « TCP <port> ».
{ lib, config, pkgs, ... }:

{
  networking.firewall = {
    enable = true;
    allowedTCPPorts = [ 22 80 139 443 445 8080 ];
    allowedUDPPorts = [ 53 137 138 ];
    allowedTCPPortRanges = [
      { from = 1714; to = 1764; }
      { from = 27015; to = 27030; }
    ];
    allowedUDPPortRanges = [
      { from = 1714; to = 1764; }
      { from = 27015; to = 27030; }
    ];
    trustedInterfaces = [ "docker0" ];
  };
}
