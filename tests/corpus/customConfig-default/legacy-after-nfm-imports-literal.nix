# Variante construite : l'attrset renvoyé a déjà une liste littérale
# `imports` (modules de l'utilisateur). Cas « ajout en tête de la liste ».
{ lib, config, pkgs, pkgs-unstable, ... }:

{
  imports = [
    ./gaming-extra.nix # mes réglages de jeu
    ./dev.nix
    ./firewall.nix
  ];

  environment.systemPackages = [ pkgs.htop ];

  # Add your custom configuration here ↓
}

