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
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "communication" "enable" ] options) {
      glf.features.communication.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "internet" "apps" "firefox" "enable" ] options) {
      glf.features.internet.apps.firefox.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "internet" "apps" "freetube" "enable" ] options) {
      glf.features.internet.apps.freetube.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "internet" "apps" "thunderbird" "enable" ] options) {
      glf.features.internet.apps.thunderbird.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "internet" "apps" "transmission" "enable" ] options) {
      glf.features.internet.apps.transmission.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-brother" "enable" ] options) {
      glf.features.printing.apps.impression-brother.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-canon" "enable" ] options) {
      glf.features.printing.apps.impression-canon.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-epson-legacy" "enable" ] options) {
      glf.features.printing.apps.impression-epson-legacy.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-epson" "enable" ] options) {
      glf.features.printing.apps.impression-epson.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-hp" "enable" ] options) {
      glf.features.printing.apps.impression-hp.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression-samsung" "enable" ] options) {
      glf.features.printing.apps.impression-samsung.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "impression" "enable" ] options) {
      glf.features.printing.apps.impression.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "numerisation-brother-brscan4" "enable" ] options) {
      glf.features.printing.apps.numerisation-brother-brscan4.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "numerisation-brother-brscan5" "enable" ] options) {
      glf.features.printing.apps.numerisation-brother-brscan5.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "numerisation-epson-legacy" "enable" ] options) {
      glf.features.printing.apps.numerisation-epson-legacy.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "numerisation-hp" "enable" ] options) {
      glf.features.printing.apps.numerisation-hp.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "apps" "numerisation" "enable" ] options) {
      glf.features.printing.apps.numerisation.enable = lib.mkForce false;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "printing" "enable" ] options) {
      glf.features.printing.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "system-tools" "apps" "btop" "enable" ] options) {
      glf.features.system-tools.apps.btop.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "system-tools" "apps" "gearlever-auto-update" "enable" ] options) {
      glf.features.system-tools.apps.gearlever-auto-update.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "system-tools" "apps" "gearlever" "enable" ] options) {
      glf.features.system-tools.apps.gearlever.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "system-tools" "enable" ] options) {
      glf.features.system-tools.enable = lib.mkForce true;
    })
    # advanced
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "advanced" "enable" ] options) {
      glf.advanced.enable = lib.mkForce true;
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "boot" "plymouth" "theme" ] options) {
      glf.boot.plymouth.theme = lib.mkForce "rising";
    })
  ];
  # <<< glf-customizer managed <<<
}
