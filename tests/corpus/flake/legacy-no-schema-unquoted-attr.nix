# Variante construite : flake d'une ancienne installation, sans en-tête
# GLF-FLAKE-SCHEMA, attribut nixosConfigurations.GLF-OS sans guillemets,
# glf.url sans ?ref (aucun canal désigné), customized.nix non câblé.
{
  description = "GLF-OS ISO Configuration - Installer Evaluation Flake";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-24.11";
    nixpkgs-unstable.url = "github:NixOS/nixpkgs/nixos-unstable";
    glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git";
    glf.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = inputs@{ nixpkgs, nixpkgs-unstable, glf, ... }:
    let
      system = "x86_64-linux";
      pkgsUnstable = import nixpkgs-unstable { inherit system; config.allowUnfree = true; };
    in
    {
      nixosConfigurations.GLF-OS = nixpkgs.lib.nixosSystem {
        inherit system;
        modules = [ ./configuration.nix glf.nixosModules.default ];
        specialArgs = { inherit inputs; pkgs-unstable = pkgsUnstable; };
      };
    };
}
