{
  lib,
  config,
  pkgs,
  ...
}:
{

  fileSystems."/media/nas-photos" = {
    device = "//nas.example/photos";
    fsType = "cifs";
    options = [
      "credentials=/etc/samba/credentials/nas"
      "uid=1000"
      "gid=100"
      "x-systemd.automount"
      "noauto"
      "x-systemd.idle-timeout=60"
      "x-systemd.device-timeout=5s"
      "x-systemd.mount-timeout=5s"
      "_netdev"
      "file_mode=0775"
      "dir_mode=0775"
      "nofail"
      "x-gvfs-hide"
    ];
  };
  fileSystems."/media/partage public" = {
    device = "//192.0.2.10/Public Docs";
    fsType = "cifs";
    options = [
      "guest"
      "uid=1000"
      "_netdev"
      "file_mode=0775"
      "dir_mode=0775"
      "nofail"
      "x-gvfs-hide"
    ];
  };
}

