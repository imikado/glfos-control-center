# Variante construite : samba.nix retouché à la main avec lib.mkIf. Avec les
# arguments factices de nix-samba (lib = {}), l'évaluation échoue : l'ancienne
# application repart d'une configuration VIDE (spec §2.5).
{ lib, config, pkgs, ... }:
{
  fileSystems."/media/nas" = lib.mkIf true {
    device = "//nas.example/data";
    fsType = "cifs";
    options = [ "credentials=/etc/samba/credentials/nas" "_netdev" "nofail" ];
  };
}
