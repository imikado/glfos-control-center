# Variante construite : `imports = [];` vide, sur une ligne, en fin d'attrset.
{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.htop ];
  imports = [];
  # Add your custom configuration here ↓
}
