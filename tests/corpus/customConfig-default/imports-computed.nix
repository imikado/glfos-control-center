# Variante construite : `imports` calculé (concaténation + lib.optional).
# Pas de modification automatique attendue : la ligne à ajouter est affichée.
{ lib, config, pkgs, ... }:

let
  extra = ./extra.nix;
in
{
  imports = [ ./dev.nix ] ++ lib.optional (builtins.pathExists extra) extra;

  environment.systemPackages = [ pkgs.htop ];

  # Add your custom configuration here ↓
}
