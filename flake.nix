{
  description = "GLF OS Control Center : réglages de GLF OS regroupés dans une seule application";

  inputs = {
    # Même branche stable que GLF OS : la chaîne Rust vient de nixpkgs (spec §8.7),
    # sans fichier rust-toolchain séparé.
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  };

  outputs =
    { self, nixpkgs }:
    let
      # x86_64-linux est la seule cible de GLF OS ; aarch64-linux reste possible (§8.7).
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        glfos-control-center = pkgs.callPackage ./package.nix { };
        default = glfos-control-center;
      });

      # Tests système de TEST-20 (nix/tests) : `package-contents` (rapide) dans les
      # checks ; les VM nixosTest, lentes, dans `legacyPackages.<system>.nightly`
      # (CI de nuit : `nix build .#legacyPackages.x86_64-linux.nightly.vm-apply`).
      checks = forAllSystems (
        pkgs:
        let
          system = pkgs.stdenv.hostPlatform.system;
          package = self.packages.${system}.default;
        in
        {
          inherit package;
        }
        // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          inherit ((import ./nix/tests { inherit pkgs package; })) package-contents;
        }
      );

      legacyPackages = nixpkgs.lib.genAttrs [ "x86_64-linux" ] (system: {
        nightly =
          let
            all = import ./nix/tests {
              pkgs = nixpkgs.legacyPackages.${system};
              package = self.packages.${system}.default;
            };
          in
          {
            inherit (all)
              vm-apply
              vm-migration
              vm-interrupted
              vm-update-running
              ;
          };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          # Pas d'inputsFrom sur le paquet : le shell doit rester utilisable même
          # quand Cargo.lock ou package.nix sont en cours de modification.
          packages = with pkgs; [
            # Chaîne Rust de nixpkgs
            rustc
            cargo
            clippy
            rustfmt
            rust-analyzer

            # Bibliothèques et outils de build (GTK >= 4.14, libadwaita >= 1.6)
            pkg-config
            glib
            gtk4
            libadwaita
            gettext
            desktop-file-utils
            appstream

            # Outils du projet
            nixfmt # = nixfmt-rfc-style (alias déprécié dans nixpkgs 26.11)
            cargo-insta
            cargo-deny
            cargo-llvm-cov

            # Tests et QA sans écran
            xvfb-run
            xdotool
            at-spi2-core
            imagemagick
          ];

          # cargo-llvm-cov a besoin des outils LLVM de la même version que rustc.
          LLVM_COV = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-cov";
          LLVM_PROFDATA = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-profdata";

          # msgfmt/xgettext : fichiers .its de polkit pour les actions .policy.
          GETTEXTDATADIRS = "${pkgs.polkit.out}/share/gettext";

          # rust-analyzer retrouve les sources de la bibliothèque standard.
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
