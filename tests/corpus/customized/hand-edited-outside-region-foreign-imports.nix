# Variante construite : l'utilisateur a ajouté des réglages hors de la région
# gérée, dont un attribut `imports` (la région persistante ne peut alors pas
# être écrite), et a modifié la région à la main (mkForce retiré).
{ lib, pkgs, ... }:

{
  imports = [ ./my-extra.nix ];

  environment.systemPackages = [ pkgs.htop ];

  # >>> glf-customizer managed >>>
  glf.profile = "studio";
  glf.features.gaming.enable = false;
  glf.features.video-production.enable = lib.mkForce true;
  # <<< glf-customizer managed <<<

  services.flatpak.enable = true;
}
