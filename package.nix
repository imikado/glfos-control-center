# Paquet minimal posé par IMPL-00 (vague 0). IMPL-05 l'enrichit (spec §9) :
# helper dans libexec, policy polkit, .desktop, traductions, chemins du store
# injectés à la compilation.
{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gettext,
  gtk4,
  libadwaita,
}:

rustPlatform.buildRustPackage {
  pname = "glfos-control-center";
  version = (lib.importTOML ./Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./crates
      ./panels
      ./xtask
      ./.cargo
      # Exemples du protocole, vérifiés par les tests (checkPhase).
      ./docs/protocol
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
    gettext
  ];

  buildInputs = [
    gtk4
    libadwaita
  ];

  # Seule la fenêtre est enveloppée : pkexec doit exécuter le helper tel quel (§9).
  dontWrapGApps = true;

  postInstall = ''
    install -d $out/libexec
    if [ -e $out/bin/glfos-control-center-helper ]; then
      mv $out/bin/glfos-control-center-helper $out/libexec/
    fi
    rm -f $out/bin/xtask
  '';

  postFixup = ''
    wrapGApp $out/bin/glfos-control-center
  '';

  meta = {
    description = "Settings for GLF OS gathered in a single application";
    homepage = "https://framagit.org/gaming-linux-fr/glf-os/glf-os";
    license = lib.licenses.gpl3Plus;
    mainProgram = "glfos-control-center";
    platforms = lib.platforms.linux;
  };
}
