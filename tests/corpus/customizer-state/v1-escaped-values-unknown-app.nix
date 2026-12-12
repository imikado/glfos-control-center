# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.
{
  format = "glf-customizer-state-v1";
  profile = "streamers";
  desktop = "gnome";
  overrides = {
    "future-group.apps.unknown-app.enable" = true;
    "media.enable" = false;
  };
  advanced = {
    "mode" = true;
    "hostname" = "a\"b\${c}";
  };
}
