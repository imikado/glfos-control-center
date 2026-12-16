# BUG-TEST-20-002 : l'enveloppe de la fenêtre doit ajouter le thème d'icônes
# Adwaita à XDG_DATA_DIRS (adwaita-icon-theme dans buildInputs), sinon les
# icônes symboliques manquent sous un bureau qui ne l'installe pas (KDE).
{ pkgs, cc }:
pkgs.runCommand "glfos-cc-package-icon-theme"
  {
    nativeBuildInputs = [ pkgs.binutils ];
  }
  ''
    strings ${cc}/bin/glfos-control-center | grep -q 'adwaita-icon-theme'
    touch $out
  ''
