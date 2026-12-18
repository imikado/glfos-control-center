# Contenu du paquet construit par `nix build` (spec §9, TEST-20) : helper de
# production (sans la feature `testing`), policy polkit, un .desktop par
# panneau, traductions. Sans VM : rapide, peut tourner à chaque fusion.
{ pkgs, cc }:
pkgs.runCommand "glfos-cc-package-contents"
  {
    nativeBuildInputs = [
      pkgs.binutils
      pkgs.gnugrep
      pkgs.desktop-file-utils
    ];
    po = ../../po;
  }
  ''
    set -eu
    out_pkg=${cc}
    helper=$out_pkg/libexec/glfos-control-center-helper

    # Helper : présent, hors de bin/, non enveloppé, jamais en version de test.
    test -x "$helper"
    test ! -e $out_pkg/bin/glfos-control-center-helper
    ! head -c 2 "$helper" | grep -q '#!'
    "$helper" --version | grep -q protocol
    if "$helper" --version | grep -q 'TESTING BUILD'; then echo "helper built with the testing feature" >&2; exit 1; fi
    if strings "$helper" | grep -q 'TESTING BUILD'; then echo "TESTING BUILD marker in the helper" >&2; exit 1; fi
    # Pas de variable de bac à sable dans le helper de production.
    if strings "$helper" | grep -q 'GLFOS_CC_ROOT'; then echo "helper reads GLFOS_CC_ROOT" >&2; exit 1; fi

    # Policy : une action, qui vise ce helper, traduite sans balise de gabarit.
    policy=$out_pkg/share/polkit-1/actions/org.glfos.control-center.policy
    test -f "$policy"
    grep -q 'org.glfos.control-center.apply' "$policy"
    grep -q "$helper" "$policy"
    ! grep -q '@helper@' "$policy"

    # Un .desktop par panneau inscrit, plus celui de l'application.
    desktops=$(ls $out_pkg/share/applications/*.desktop | wc -l)
    test "$desktops" -ge 2
    test -f $out_pkg/share/applications/org.glfos.ControlCenter.desktop
    for d in $out_pkg/share/applications/*.desktop; do
      grep -q '^Exec=.*glfos-control-center' "$d"
    done
    grep -l -- '--panel' $out_pkg/share/applications/*.desktop > /dev/null

    # Le panneau de démonstration n'est pas livré (BUG-IMPL-20-003) : ni son
    # .desktop, ni son code dans l'interface, ni son fichier de marque.
    if ls $out_pkg/share/applications/ | grep -qi demo; then echo "demo panel .desktop shipped" >&2; exit 1; fi
    if grep -rl -- '--panel demo' $out_pkg/share/applications/; then echo "demo panel launcher shipped" >&2; exit 1; fi
    for bin in $out_pkg/bin/.glfos-control-center-wrapped $out_pkg/bin/glfos-control-center $helper; do
      [ -f "$bin" ] || continue
      if strings "$bin" | grep -q "glfos-demo.txt"; then echo "demo panel compiled into $bin" >&2; exit 1; fi
    done

    # Traductions : un .mo par langue de po/.
    for p in $po/*.po; do
      [ -e "$p" ] || continue
      lang=$(basename "$p" .po)
      test -f $out_pkg/share/locale/$lang/LC_MESSAGES/glfos-control-center.mo
    done

    # Icônes et métadonnées.
    test -f $out_pkg/share/icons/hicolor/scalable/apps/org.glfos.ControlCenter.svg
    test -f $out_pkg/share/metainfo/org.glfos.ControlCenter.metainfo.xml
    test -x $out_pkg/bin/glfos-control-center
    touch $out
  ''
