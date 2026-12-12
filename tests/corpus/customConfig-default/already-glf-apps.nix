# Variante construite : import ./GLF-Apps déjà présent (ligne repérable du
# Control Center). L'insertion doit être idempotente (aucune modification).
{ lib, config, pkgs, pkgs-unstable, ... }:

{
  # Applications GLF OS (pare-feu, partages, disques…), géré par GLF OS Control Center : ne pas retirer
  imports = [ ./GLF-Apps ];

  environment.systemPackages = [ pkgs.htop ];

  # Add your custom configuration here ↓
}
