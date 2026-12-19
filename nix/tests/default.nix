# Tests `nixosTest` du GLF OS Control Center (TEST-20, spec §8.2).
#
# Lents (une VM par test) : à lancer la nuit, pas à chaque fusion. Sans
# branchement dans `flake.nix` (propriété d'INTEG-00, REQ-TEST-20-001) :
#
#   nix build --impure -L --expr \
#     'import ./nix/tests/run.nix' -A vm-apply        # ou vm-migration, vm-interrupted,
#                                                     # vm-update-running, package-contents
#
# `run.nix` construit le paquet et les VM à partir du `nixpkgs` du flake.
{ pkgs, package }:
let
  # Le paquet sans `cargo test` : les VM éprouvent l'installation, pas le code.
  cc = package.overrideAttrs (_: {
    doCheck = false;
  });
  # Les scénarios des VM appliquent un plan du panneau Démo, absent du paquet livré
  # (BUG-IMPL-20-003) : ils tournent sur une variante qui compile aussi ce panneau
  # dans le registre. Seuls `package-contents` et `package-icon-theme` éprouvent le
  # paquet livré lui-même.
  ccDemo = cc.overrideAttrs (old: {
    cargoBuildFlags = old.cargoBuildFlags ++ [
      "--features"
      "glfos-registry/demo"
    ];
  });
  fixtures = ../../tests/fixtures/bin;
  common = import ./common.nix {
    inherit pkgs fixtures;
    cc = ccDemo;
  };
  vm =
    name: script:
    pkgs.testers.runNixOSTest {
      name = "glfos-cc-${name}";
      nodes.machine = common.node;
      testScript = common.prelude + builtins.readFile script;
    };
in
{
  vm-apply = vm "apply" ./apply.py;
  vm-migration = vm "migration" ./migration.py;
  vm-interrupted = vm "interrupted" ./interrupted.py;
  vm-update-running = vm "update-running" ./update-running.py;
  package-contents = import ./package-contents.nix { inherit pkgs cc; };
  package-icon-theme = import ./package-icon-theme.nix { inherit pkgs cc; };
}
