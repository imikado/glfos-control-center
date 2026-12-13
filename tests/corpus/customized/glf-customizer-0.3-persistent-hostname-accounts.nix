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
      glf.profile = "standard";
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "environment" "type" ] options) {
      glf.environment.type = lib.mkForce "plasma";
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "features" "gaming" "enable" ] options) {
      glf.features.gaming.enable = lib.mkForce true;
    })
    # advanced
    (lib.optionalAttrs (lib.hasAttrByPath [ "glf" "advanced" "enable" ] options) {
      glf.advanced.enable = lib.mkForce true;
    })
  ];
  # <<< glf-customizer managed <<<
  # >>> glf-customizer persistent >>>
  imports = [
    ({ lib, ... }: {
      networking.hostName = lib.mkForce "glf-laptop";
      users.users."alice" = { isNormalUser = true; description = "Alice Example"; extraGroups = [ "video" "wheel" ]; hashedPasswordFile = "/var/lib/glf-customizer/accounts/alice.hash"; };
      users.users."bob" = { isNormalUser = true; description = "Bob \"B\" Example"; extraGroups = [ ]; hashedPasswordFile = "/var/lib/glf-customizer/accounts/bob.hash"; };
      users.users."glfuser".extraGroups = [ "docker" ];
    })
  ];
  # <<< glf-customizer persistent <<<
}
