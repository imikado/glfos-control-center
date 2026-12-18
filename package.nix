# Paquet du GLF OS Control Center (spec §9) : buildRustPackage sans Meson,
# sur le modèle de glf-scx.
#
# - bin/glfos-control-center : la fenêtre, seule enveloppée par wrapGAppsHook4 ;
# - libexec/glfos-control-center-helper : le helper root, NON enveloppé
#   (pkexec exécute exactement le chemin déclaré dans la policy, §5.2) ;
# - share/ : .desktop de l'application et de chaque panneau, metainfo,
#   policy polkit traduite, traductions, icônes.
#
# Ajouter un panneau ne demande pas de modifier ce fichier : les .desktop
# viennent du registre compilé (`xtask-registry desktop`), les icônes de
# panels/*/data/icons/, les traductions de po/*.po.
{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gettext,
  desktop-file-utils,
  appstream,
  polkit,
  gtk4,
  libadwaita,
  adwaita-icon-theme,
  hicolor-icon-theme,

  # Programmes appelés par le helper, par leur chemin dans le store, fixé à
  # la compilation (§8.1) : jamais par PATH.
  nix,
  nixos-rebuild,
  nixfmt,
  util-linux,
  gptfdisk,
  e2fsprogs,
  samba,
  mkpasswd,
  systemd,
  procps,
  coreutils,
}:

let
  # Nom de la variable lue à la compilation (`option_env!`) → chemin absolu.
  # Une variable de plus ici quand le helper (IMPL-03) ou les adaptateurs
  # (IMPL-02, `glfos_system::command::Tools::from_build`) appellent un nouveau
  # programme. `nix` et `nixos-rebuild` doivent être ceux du système : le
  # module GLF OS appelle ce paquet avec `nix = config.nix.package` (et le
  # nixos-rebuild du système) ; voir docs/integration-glfos.md (IMPL-20).
  helperPrograms = {
    GLFOS_CC_NIX = "${nix}/bin/nix";
    GLFOS_CC_NIX_INSTANTIATE = "${nix}/bin/nix-instantiate";
    GLFOS_CC_NIXOS_REBUILD = "${nixos-rebuild}/bin/nixos-rebuild";
    GLFOS_CC_NIXFMT = "${nixfmt}/bin/nixfmt";
    GLFOS_CC_LSBLK = "${util-linux}/bin/lsblk";
    GLFOS_CC_BLKID = "${util-linux}/bin/blkid";
    GLFOS_CC_SGDISK = "${gptfdisk}/bin/sgdisk";
    GLFOS_CC_MKFS_EXT4 = "${e2fsprogs}/bin/mkfs.ext4";
    GLFOS_CC_SMBPASSWD = "${samba}/bin/smbpasswd";
    GLFOS_CC_MKPASSWD = "${mkpasswd}/bin/mkpasswd";
    # Panneau Utilisateurs : suppression d'un compte et de son dossier.
    GLFOS_CC_LOGINCTL = "${systemd}/bin/loginctl";
    GLFOS_CC_PKILL = "${procps}/bin/pkill";
    GLFOS_CC_PGREP = "${procps}/bin/pgrep";
    GLFOS_CC_UMOUNT = "${util-linux}/bin/umount";
    GLFOS_CC_STAT = "${coreutils}/bin/stat";
    GLFOS_CC_RM = "${coreutils}/bin/rm";
  };

  appId = "org.glfos.ControlCenter";
  helper = "glfos-control-center-helper";
in
rustPlatform.buildRustPackage {
  pname = "glfos-control-center";
  version = (lib.importTOML ./Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./clippy.toml
      ./crates
      ./panels
      ./xtask
      ./.cargo
      ./data
      ./po
      # Exemples du protocole, vérifiés par les tests (checkPhase).
      ./docs/protocol
      # Corpus et faux programmes des tests boîte noire (TEST-00, TEST-02).
      ./tests
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;

  # La fenêtre, le helper, et l'outillage compilé avec le registre : il
  # produit les .desktop des panneaux en postInstall, puis il est retiré.
  cargoBuildFlags = [
    "--package"
    "glfos-control-center"
    "--package"
    helper
    "--package"
    "xtask"
    "--features"
    "xtask/registry"
  ];
  # Tous les tests du workspace, pas seulement ceux des default-members
  # (REQ-IMPL-00-002).
  cargoTestFlags = [ "--workspace" ];

  # Les tests boîte noire (TEST-02) appellent `nix-instantiate --parse` du PATH ;
  # dans le bac à sable de build, Nix n'a ni démon ni store écrit : on lui donne
  # des dossiers d'état jetables (les tests « vrai Nix » se sautent s'il échoue).
  nativeCheckInputs = [
    nix
    util-linux # flock du faux glf-update
  ];
  preCheck = ''
    # Les tests activent le panneau `demo` (dev-dependencies) : compilés dans un
    # dossier à part, ils ne remplacent pas les binaires livrés (BUG-IMPL-20-003).
    export CARGO_TARGET_DIR=$TMPDIR/test-target
    export HOME=$TMPDIR/home NIX_STATE_DIR=$TMPDIR/nix-state NIX_LOG_DIR=$TMPDIR/nix-log NIX_STORE_DIR=$TMPDIR/nix-store
    # Pas de base SQLite partagée entre tests parallèles : magasin factice.
    export NIX_REMOTE=dummy://
    mkdir -p "$HOME" "$NIX_STATE_DIR" "$NIX_LOG_DIR"
    # Pas de /usr/bin/env dans le bac à sable : faux programmes sur le bash du store.
    patchShebangs tests/fixtures/bin panels/network-shares/core/tests/fixtures/smbclient
  '';
  postCheck = ''
    unset CARGO_TARGET_DIR
  '';

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
    gettext
    desktop-file-utils
    appstream
  ];

  # Icônes symboliques (view-refresh-symbolic, document-edit-symbolic…) :
  # wrapGAppsHook4 ajoute le share/ des buildInputs à XDG_DATA_DIRS du wrapper,
  # ce qui les résout hors session GLF/GNOME (BUG-TEST-20-002).
  buildInputs = [
    gtk4
    libadwaita
    adwaita-icon-theme
    hicolor-icon-theme
  ];

  env = helperPrograms // {
    # Chemins de données injectés à la compilation (§9).
    GLFOS_CC_LOCALEDIR = "${placeholder "out"}/share/locale";
    GLFOS_CC_DATADIR = "${placeholder "out"}/share";
    GLFOS_CC_HELPER = "${placeholder "out"}/libexec/${helper}";
    # Règles ITS de polkit, pour que msgfmt traduise la policy.
    GETTEXTDATADIRS = "${polkit.out}/share/gettext";
  };

  # Seule la fenêtre est enveloppée : pkexec doit exécuter le helper tel quel (§9).
  dontWrapGApps = true;

  postInstall = ''
    install -d $out/libexec
    mv $out/bin/${helper} $out/libexec/

    work=$(mktemp -d)

    # Traductions (po/*.po, IMPL-20) : catalogues, et liste des langues pour
    # msgfmt --desktop/--xml.
    install -d $work/po
    : > $work/po/LINGUAS
    for po in po/*.po; do
      [ -e "$po" ] || continue
      lang=$(basename "$po" .po)
      echo "$lang" >> $work/po/LINGUAS
      cp "$po" $work/po/
      install -d $out/share/locale/$lang/LC_MESSAGES
      msgfmt --check -o $out/share/locale/$lang/LC_MESSAGES/glfos-control-center.mo "$po"
    done

    # .desktop : l'application, puis un par panneau inscrit (§3.4, §4.7).
    install -d $out/share/applications $out/share/metainfo $out/share/polkit-1/actions
    msgfmt --desktop -d $work/po --template data/${appId}.desktop.in \
      -o $out/share/applications/${appId}.desktop
    $out/bin/xtask-registry desktop --out $work/desktop
    for desktop in $work/desktop/*.desktop; do
      msgfmt --desktop -d $work/po --template "$desktop" \
        -o $out/share/applications/$(basename "$desktop")
    done

    # msgfmt choisit ses règles ITS d'après le nom du fichier : copies sans `.in`.
    cp data/${appId}.metainfo.xml.in $work/${appId}.metainfo.xml
    msgfmt --xml -d $work/po --template $work/${appId}.metainfo.xml \
      -o $out/share/metainfo/${appId}.metainfo.xml

    # Policy polkit (data/polkit/, IMPL-03) : @helper@ = chemin du helper.
    for policy in data/polkit/*.policy.in; do
      [ -e "$policy" ] || continue
      name=$(basename "$policy" .in)
      substitute "$policy" $work/$name --subst-var-by helper $out/libexec/${helper}
      msgfmt --xml -d $work/po --template $work/$name -o $out/share/polkit-1/actions/$name
    done

    # Icônes : l'application, puis celles des panneaux (panels/*/data/icons/).
    icons=$out/share/icons/hicolor
    install -Dm644 data/icons/${appId}.svg -t $icons/scalable/apps
    install -Dm644 data/icons/${appId}-symbolic.svg -t $icons/symbolic/apps
    for icon in panels/*/data/icons/*.svg; do
      [ -e "$icon" ] || continue
      case "$icon" in
        *-symbolic.svg) install -Dm644 "$icon" -t $icons/symbolic/apps ;;
        *) install -Dm644 "$icon" -t $icons/scalable/apps ;;
      esac
    done

    rm -f $out/bin/xtask $out/bin/xtask-registry
  '';

  postFixup = ''
    # Le hook n'ajoute que les gsettings-schemas des buildInputs : les thèmes
    # d'icônes sont ajoutés explicitement (BUG-TEST-20-002).
    gappsWrapperArgs+=(--prefix XDG_DATA_DIRS : "${adwaita-icon-theme}/share:${hicolor-icon-theme}/share")
    wrapGApp $out/bin/glfos-control-center
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck

    # Le helper est dans libexec, seul, non enveloppé.
    test -x $out/libexec/${helper}
    test ! -e $out/bin/${helper}
    test ! -e $out/bin/xtask -a ! -e $out/bin/xtask-registry
    if head -c 2 $out/libexec/${helper} | grep -q '#!'; then
      echo "the helper must not be wrapped (§9)" >&2; exit 1
    fi

    # Le helper n'est lié ni à GTK ni à libadwaita, même compilé avec la
    # fenêtre : une unification de features le trahirait ici (§5.2).
    if ''${READELF:-readelf} -d $out/libexec/${helper} | grep NEEDED | grep -Ei 'gtk|adwaita|gdk'; then
      echo "the helper is linked to GTK (spec §5.2)" >&2; exit 1
    fi

    # Une policy par fichier de data/polkit/, qui vise ce helper.
    for policy in data/polkit/*.policy.in; do
      [ -e "$policy" ] || continue
      installed=$out/share/polkit-1/actions/$(basename "$policy" .in)
      grep -q "$out/libexec/${helper}" "$installed"
    done

    desktop-file-validate $out/share/applications/*.desktop
    appstreamcli validate --no-net --explain $out/share/metainfo/${appId}.metainfo.xml

    runHook postInstallCheck
  '';

  passthru = {
    inherit helperPrograms;
  };

  meta = {
    description = "Settings for GLF OS gathered in a single application";
    homepage = "https://framagit.org/gaming-linux-fr/glf-os/glf-os";
    license = lib.licenses.gpl3Plus;
    mainProgram = "glfos-control-center";
    platforms = lib.platforms.linux;
  };
}
