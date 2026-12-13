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
      "credentials=/etc/nixos/smb-credentials"
      "uid=1000"
      "gid=100"
      "_netdev"
      "file_mode=0775"
      "dir_mode=0775"
      "nofail"
      "x-gvfs-hide"
    ];
  };
}

