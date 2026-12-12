{
  lib,
  config,
  pkgs,
  ...
}:
{
  services.samba = {
    enable = true;
    openFirewall = true;
    settings = {
      global = {
        workgroup = "WORKGROUP";
        "server string" = "nix-samba";
        security = "user";
        "map to guest" = "Bad User";
      };
      Public = {
        path = "/srv/public";
        browseable = "yes";
        "read only" = "yes";
        "guest ok" = "yes";
        comment = "Accès invité";
        "guest only" = "yes";
        "force user" = "glfuser";
      };
      Famille = {
        path = "/home/glfuser/Partage";
        browseable = "yes";
        "read only" = "no";
        "guest ok" = "no";
        "valid users" = "glfuser alice";
      };
      Jeux = {
        path = "/srv/jeux";
        browseable = "yes";
        "read only" = "no";
        "guest ok" = "no";
        "force user" = "glfuser";
        "valid users" = "jeux-share";
      };
    };
  };
  users.groups = {
    nix-samba-share = { };
  };
  users.users = {
    jeux-share = {
      isSystemUser = true;
      group = "nix-samba-share";
      description = "Samba account for share Jeux (nix-samba)";
    };
  };
  systemd.services.nix-samba-pending-passwords = {
    description = "Set pending Samba passwords (nix-samba)";
    wantedBy = [ "multi-user.target" ];
    before = [ "samba-smbd.service" ];
    unitConfig.ConditionDirectoryNotEmpty = "/var/lib/nix-samba/pending-passwords";
    serviceConfig.Type = "oneshot";
    script = ''
      for f in /var/lib/nix-samba/pending-passwords/*; do
        [ -f "$f" ] || continue
        user=$(basename "$f")
        if id -u "$user" >/dev/null 2>&1 && /run/current-system/sw/bin/smbpasswd -s -a "$user" < "$f" >/dev/null; then
          rm -f "$f"
        fi
      done
    '';
  };
}

