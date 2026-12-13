//! Fixtures du panneau `demo`, partagées par les tests du testkit.

use glfos_panel_testkit::tree::DEFAULT_NIX;
use glfos_panel_testkit::NixosTree;

/// Message saisi par la fixture : guillemets, interpolation, accents.
pub const MESSAGE: &str = "Contract suite: \"quotes\", ${interpolation}, \\ and é";

/// Ancien `customConfig/demo.nix` (format relu par le panneau) et son import
/// dans `customConfig/default.nix`.
pub fn demo_legacy_tree() -> NixosTree {
    NixosTree::fresh_install()
        .with_file(
            "customConfig/demo.nix",
            "{ ... }:\n{\n  environment.etc.\"glfos-demo.txt\".text = \"Legacy message\";\n}\n",
        )
        .with_file(
            DEFAULT_NIX,
            "{ lib, pkgs, ... }:\n\n{\n  imports = [\n    ./demo.nix\n  ];\n\n  environment.systemPackages = [ ];\n}\n",
        )
}
