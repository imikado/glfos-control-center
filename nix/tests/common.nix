# Machine virtuelle commune : le Control Center installé, polkit, un faux
# glf-update fidèle (tests/fixtures/bin/glf-update) et un /etc/nixos de GLF OS.
{
  pkgs,
  cc,
  fixtures,
}:
let
  lib = pkgs.lib;
  helper = "${cc}/libexec/glfos-control-center-helper";

  # Fichiers réels anonymisés des cinq anciennes applications (tests/corpus/).
  c = ../../tests/corpus;
  corpus = pkgs.linkFarm "corpus-legacy" [
    {
      name = "default.nix";
      path = c + "/customConfig-default/legacy-after-nfm-and-nix-samba.nix";
    }
    {
      name = "firewall.nix";
      path = c + "/firewall/nfm-generated-all-presets.nix";
    }
    {
      name = "samba.nix";
      path = c + "/samba/nix-samba-generated-remote-shares.nix";
    }
    {
      name = "samba_setup.nix";
      path = c + "/samba/samba_setup.nix";
    }
    {
      name = "hardware-configuration.nix";
      path = c + "/hardware-configuration/glfos-real-ext4-anon.nix";
    }
    {
      name = "customized.nix";
      path = c + "/customized/glf-customizer-0.3-real-advanced.nix";
    }
    {
      name = "glf-customizer-state.nix";
      path = c + "/customizer-state/v1-real-advanced.nix";
    }
    {
      name = "scx-config.toml";
      path = c + "/scx/glf-scx-written-lavd-gaming.toml";
    }
  ];

  # Le faux glf-update lit sa configuration dans /var/lib/fake-glf-update.env,
  # réécrite par les tests à chaque scénario. Il est installé sous le nom
  # `glf-update` dans /run/current-system/sw/bin, là où le helper le cherche.
  fakeGlfUpdate = pkgs.runCommand "glf-update" { } ''
    install -Dm755 ${fixtures}/glf-update $out/libexec/glf-update.real
    patchShebangs $out/libexec/glf-update.real
    mkdir -p $out/bin
    cat > $out/bin/glf-update <<'WRAP'
    #!${pkgs.runtimeShell}
    export PATH=${
      lib.makeBinPath [
        pkgs.util-linux
        pkgs.coreutils
        pkgs.gnused
        pkgs.findutils
      ]
    }
    export FAKE_GLF_UPDATE_CONF=/var/lib/fake-glf-update.env
    WRAP
    echo "exec $out/libexec/glf-update.real \"\$@\"" >> $out/bin/glf-update
    chmod +x $out/bin/glf-update
  '';

  # Un flake sans entrée : `nix eval …toplevel.drvPath` (la pré-évaluation réelle
  # du helper, §5.8) réussit hors ligne ; le fichier `customized.nix` y est lu,
  # donc une erreur de syntaxe dans les fichiers produits la ferait échouer.
  flakeNix = pkgs.writeText "flake.nix" ''
    # GLF-FLAKE-SCHEMA: 2
    {
      description = "GLF-OS test flake";
      outputs = { self }: {
        nixosConfigurations."GLF-OS".config.system.build.toplevel.drvPath =
          builtins.seq (builtins.readFile ./customized.nix) "/nix/store/00000000000000000000000000000000-nixos-system-test.drv";
      };
    }
  '';
  configurationNix = pkgs.writeText "configuration.nix" ''
    { ... }:
    {
      imports = [ ./hardware-configuration.nix ./customConfig ];
    }
  '';
  defaultNix = pkgs.writeText "default.nix" ''
    { lib, config, pkgs, pkgs-unstable, ... }:

    {
      environment.systemPackages = [ ];

      # Add your custom configuration here ↓
    }
  '';
  customizedNix = pkgs.writeText "customized.nix" ''
    { lib, ... }:
    {
      # >>> glf-customizer managed >>>
      # <<< glf-customizer managed <<<
    }
  '';
in
{
  inherit
    helper
    flakeNix
    configurationNix
    defaultNix
    customizedNix
    ;

  node =
    { ... }:
    {
      imports = [ ];
      virtualisation.memorySize = 1536;
      users.users.alice = {
        isNormalUser = true;
        uid = 1000;
        extraGroups = [ "wheel" ];
      };
      users.users.bob = {
        isNormalUser = true;
        uid = 1001;
      };
      nix.settings.experimental-features = [
        "nix-command"
        "flakes"
      ];
      security.polkit.enable = true;
      security.polkit.enablePkexecWrapper = true;
      # La vraie policy du paquet (org.glfos.control-center.apply) ; la règle
      # remplace seulement l'agent d'authentification graphique : alice est
      # authentifiée d'office, bob jamais.
      security.polkit.extraConfig = ''
        polkit.addRule(function(action, subject) {
          if (action.id == "org.glfos.control-center.apply" && subject.user == "alice")
            return polkit.Result.YES;
          if (action.id == "org.glfos.control-center.apply")
            return polkit.Result.NO;
        });
      '';
      environment.systemPackages = [
        cc
        fakeGlfUpdate
        pkgs.jq
        pkgs.util-linux
      ];
      systemd.tmpfiles.rules = [ "f /var/lib/fake-glf-update.env 0644 root root -" ];
      # Fichiers de départ de /etc/nixos, et corpus des anciennes applications (migration).
      environment.etc."glfos-cc-test-corpus".source = corpus;
      environment.etc."glfos-cc-test-etc-nixos".source = "${pkgs.linkFarm "etc-nixos-fixture" [
        {
          name = "flake.nix";
          path = flakeNix;
        }
        {
          name = "configuration.nix";
          path = configurationNix;
        }
        {
          name = "customized.nix";
          path = customizedNix;
        }
        {
          name = "default.nix";
          path = defaultNix;
        }
      ]}";
    };

  prelude = ''
    HELPER = "${helper}"
    CC = "${cc}"
    ETC_FIXTURE = "/etc/glfos-cc-test-etc-nixos"
  ''
  + builtins.readFile ./lib.py;
}
