# Variante construite : customized.nix écrit à la main, sans marqueurs.
# glf-customizer remplace alors tout le fichier par son modèle.
{ lib, ... }:
{
  glf.profile = "mini";
  glf.features.gaming.enable = lib.mkForce false;
}
