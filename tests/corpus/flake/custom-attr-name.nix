# GLF-FLAKE-SCHEMA: 2
# Variante construite : l'utilisateur a renommé la configuration
# (nixosConfigurations."glf-host"), et le flake déclare une seconde sortie
# sans rapport. La détection de l'attribut doit trouver "glf-host".
{
  description = "GLF-OS ISO Configuration - Installer Evaluation Flake";

  inputs = {
    glf-channels.url = "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/glf-os-channels.git?ref=main";
    nixpkgs.follows = "glf-channels/nixpkgs";
    nixpkgs-unstable.follows = "glf-channels/nixpkgs-unstable";
    glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=main";
    glf.inputs.nixpkgs.follows = "nixpkgs";
    glf.inputs.nixpkgs-unstable.follows = "nixpkgs-unstable";
    glf.inputs.glf-channels.follows = "glf-channels";
  };

  outputs = inputs@{ nixpkgs, nixpkgs-unstable, glf, ... }:
    let
      system = "x86_64-linux";
      pkgsUnstable = import nixpkgs-unstable { inherit system; config.allowUnfree = true; };
    in
    {
      formatter.${system} = nixpkgs.legacyPackages.${system}.nixfmt-rfc-style;

      nixosConfigurations."glf-host" = nixpkgs.lib.nixosSystem {
        inherit system;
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
