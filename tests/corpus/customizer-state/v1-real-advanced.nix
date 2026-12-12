# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.
{
  format = "glf-customizer-state-v1";
  profile = "mini";
  desktop = "gnome";
  overrides = {
    "communication.apps.discord.enable" = true;
    "communication.apps.element.enable" = true;
    "communication.apps.thunderbird.enable" = false;
    "communication.enable" = true;
    "internet.apps.firefox.enable" = true;
    "internet.apps.freetube.enable" = false;
    "internet.apps.thunderbird.enable" = false;
    "internet.apps.transmission.enable" = false;
    "media.apps.sysmonitor.enable" = true;
    "media.apps.transmission.enable" = false;
    "media.enable" = true;
    "printing.apps.impression-brother.enable" = false;
    "printing.apps.impression-canon.enable" = false;
    "printing.apps.impression-epson-legacy.enable" = false;
    "printing.apps.impression-epson.enable" = true;
    "printing.apps.impression-hp.enable" = false;
    "printing.apps.impression-samsung.enable" = false;
    "printing.apps.impression.enable" = false;
    "printing.apps.numerisation-brother-brscan4.enable" = false;
    "printing.apps.numerisation-brother-brscan5.enable" = false;
    "printing.apps.numerisation-epson-legacy.enable" = false;
    "printing.apps.numerisation-hp.enable" = false;
    "printing.apps.numerisation.enable" = false;
    "printing.enable" = true;
    "system-tools.apps.btop.enable" = true;
    "system-tools.apps.gearlever-auto-update.enable" = true;
    "system-tools.apps.gearlever.enable" = true;
    "system-tools.enable" = true;
  };
  advanced = {
    "mode" = true;
    "plymouth-theme" = "rising";
  };
}
