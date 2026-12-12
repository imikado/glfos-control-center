# Fichier de personnalisation gere par GLF Customizer.
#
# La region balisee ci-dessous est reecrite automatiquement par
# l'application GLF Customizer pour activer ou desactiver les modules
# (glf.features.*) et selectionner le profil (glf.profile). Ne pas l'editer
# a la main : toute modification dans cette region sera ecrasee.
#
# Pour des reglages manuels libres, utiliser customConfig/default.nix, que
# GLF Customizer ne touche jamais.

{ options, lib, ... }:

{
  # >>> glf-customizer managed >>>
  config = lib.mkMerge [
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "profile" ] options) {
      glf.profile = "mini";
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "environment" "type" ] options) {
      glf.environment.type = lib.mkForce "gnome";
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "communication" "apps" "discord" "enable" ] options) {
      glf.features.communication.apps.discord.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "communication" "apps" "element" "enable" ] options) {
      glf.features.communication.apps.element.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "communication" "apps" "thunderbird" "enable" ] options) {
      glf.features.communication.apps.thunderbird.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "communication" "enable" ] options) {
      glf.features.communication.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "media" "apps" "sysmonitor" "enable" ] options) {
      glf.features.media.apps.sysmonitor.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "media" "apps" "transmission" "enable" ] options) {
      glf.features.media.apps.transmission.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "media" "enable" ] options) {
      glf.features.media.enable = lib.mkForce true;
    })
  ];
  # <<< glf-customizer managed <<<
}
