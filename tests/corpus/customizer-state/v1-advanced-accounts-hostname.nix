# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.
{
  format = "glf-customizer-state-v1";
  profile = "standard";
  desktop = "plasma";
  overrides = {
    "gaming.enable" = true;
    "communication.apps.discord.enable" = false;
  };
  advanced = {
    "mode" = false;
    "accounts" = "alice,bob";
    "groups.alice" = "video,wheel";
    "groups.glfuser" = "docker";
    "hostname" = "glf-laptop";
    "plymouth-theme" = "rising";
  };
}
