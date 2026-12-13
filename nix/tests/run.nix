# Point d'entrée hors flake : `nix build --impure -L -f nix/tests/run.nix vm-apply`.
# Le nixpkgs est celui de flake.lock (le même que le paquet).
let
  locked = (builtins.fromJSON (builtins.readFile ../../flake.lock)).nodes.nixpkgs.locked;
  nixpkgs = builtins.fetchTree locked;
  pkgs = import nixpkgs { system = builtins.currentSystem; };
in
import ./default.nix {
  inherit pkgs;
  package = pkgs.callPackage ../../package.nix { };
}
