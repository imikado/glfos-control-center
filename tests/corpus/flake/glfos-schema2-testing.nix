# GLF-FLAKE-SCHEMA: 2
{
  description = "GLF-OS ISO Configuration - Installer Evaluation Flake";

  inputs = {
    glf-channels.url = "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/glf-os-channels.git?ref=testing"; # Repos responsable de la bascule d'une stable à une autre
    nixpkgs.follows = "glf-channels/nixpkgs";
    nixpkgs-unstable.follows = "glf-channels/nixpkgs-unstable";
    glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=testing"; # Référence le flake racine
    glf.inputs.nixpkgs.follows = "nixpkgs";
    glf.inputs.nixpkgs-unstable.follows = "nixpkgs-unstable";
    glf.inputs.glf-channels.follows = "glf-channels";
  };

  outputs =
    inputs@{
      nixpkgs,
      nixpkgs-unstable,
      glf,
      ...
    }:

    let
      system = "x86_64-linux";

      nixpkgsConfig = {
        allowUnfree = true;
        # permittedInsecurePackages = [ ];
      };

      pkgsStable = import nixpkgs {
        inherit system;
        config = nixpkgsConfig;
      };

      pkgsUnstable = import nixpkgs-unstable {
        inherit system;
        config = nixpkgsConfig;
      };
    in
    {
      nixosConfigurations."GLF-OS" = nixpkgs.lib.nixosSystem {
        inherit system; # Maintenant 'system' est défini
        pkgs = pkgsStable;
        modules = [
          ./configuration.nix
          ./customized.nix
          glf.nixosModules.default
        ];

        specialArgs = {
          inherit inputs;
          pkgs-unstable = pkgsUnstable;
        };
      };
    };
}
