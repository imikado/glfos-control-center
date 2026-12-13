# Variante construite : import de customConfig écrit sous une autre forme
# (chemin vers default.nix, ordre différent, commentaires dans la liste,
# arguments du module dans un autre ordre).
{ lib, pkgs, config, inputs, ... }:
{
  imports = [
    # matériel
    ./hardware-configuration.nix

    # configuration de l'utilisateur
    ./customConfig/default.nix
  ];

  glf.environment = {
    type = "gnome";
    edition = "studio-pro";
  };

  networking.hostName = "glf-host";
  networking.networkmanager.enable = true;

  users.users."glfuser" = {
    isNormalUser = true;
    extraGroups = [ "wheel" "video" ];
    hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
  };

  system.stateVersion = "25.05";
}
