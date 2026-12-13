# Variante construite : un autre `enable = false;` précède celui du pare-feu.
# L'ancienne lecture par expression régulière prend le premier `enable`.
{ lib, config, pkgs, ... }:

{
  services.openssh.enable = false;

  networking.firewall = {
    enable = true;
    allowedTCPPorts = [ 25565 ];
  };
}
