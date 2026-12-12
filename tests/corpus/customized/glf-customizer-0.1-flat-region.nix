# Fichier de personnalisation gere par GLF Customizer.
# La region balisee est reecrite automatiquement ; ne pas l'editer a la main.
# Pour des reglages manuels libres, utiliser customConfig/default.nix.

{ lib, ... }:

{
  # >>> glf-customizer managed >>>
  glf.profile = "standard";
  glf.features.gaming.enable = lib.mkForce true;
  glf.features.communication.apps.discord.enable = lib.mkForce false;
  glf.features.office.enable = lib.mkForce false;
  # <<< glf-customizer managed <<<
}
