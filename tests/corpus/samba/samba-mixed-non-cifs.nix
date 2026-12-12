# Variante construite : un montage non CIFS dans samba.nix (nfs), ignoré par
# l'ancienne application à la lecture, donc supprimé à la réécriture.
{
  lib,
  config,
  pkgs,
  ...
}:
{
  fileSystems."/media/nas" = {
    device = "//nas.example/data";
    fsType = "cifs";
    options = [
      "credentials=/etc/samba/credentials/nas"
      "_netdev"
      "file_mode=0775"
      "dir_mode=0775"
      "nofail"
      "x-gvfs-hide"
    ];
  };
  fileSystems."/media/nfs" = {
    device = "nas.example:/export/data";
    fsType = "nfs";
    options = [ "nofail" ];
  };
}
