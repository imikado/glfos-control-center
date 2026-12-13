# Variante construite d'après les tests de glf-customizer 0.3.0
# (managed_accounts_need_the_durable_list_and_the_region) : nom de machine et
# comptes écrits DANS la région gérée (avant la région persistante).
{ lib, options, ... }:
{
  # >>> glf-customizer managed >>>
  config = lib.mkMerge [
    # advanced
    (lib.optionalAttrs (lib.hasAttrByPath [ "networking" "hostName" ] options) {
      networking.hostName = lib.mkForce "glf-desktop";
    })
    (lib.optionalAttrs (lib.hasAttrByPath [ "users" "users" ] options) {
      users.users."bob" = { isNormalUser = true; description = "Bob"; extraGroups = [ "wheel" ]; hashedPasswordFile = "/var/lib/glf-customizer/accounts/bob.hash"; };
      users.users."eve" = { isNormalUser = true; description = "Eve"; extraGroups = [ ]; hashedPasswordFile = "/var/lib/glf-customizer/accounts/eve.hash"; };
      users.users."alice".extraGroups = [ "docker" ];
    })
  ];
  # <<< glf-customizer managed <<<
}
