# Coexistence avec les cinq anciennes applications (§2.5, §4.6) : un /etc/nixos
# configuré par glf-customizer, nix-firewall-mngt, glfos-nix-samba et nix-disk
# (fichiers réels anonymisés du corpus) reçoit le câblage `./GLF-Apps` sans
# qu'aucun de leurs fichiers ne soit touché.
machine.wait_for_unit("multi-user.target")
CORPUS = "/etc/glfos-cc-test-corpus"
reset_etc_nixos()
machine.succeed(
    f"cp --no-preserve=mode {CORPUS}/default.nix {ETC}/customConfig/default.nix && "
    f"cp --no-preserve=mode {CORPUS}/firewall.nix {CORPUS}/samba.nix {CORPUS}/samba_setup.nix {ETC}/customConfig/ && "
    f"cp --no-preserve=mode {CORPUS}/hardware-configuration.nix {ETC}/hardware-configuration.nix && "
    f"cp --no-preserve=mode {CORPUS}/customized.nix {CORPUS}/glf-customizer-state.nix {ETC}/ && "
    f"mkdir -p /var/lib/glf-scx && cp --no-preserve=mode {CORPUS}/scx-config.toml /var/lib/glf-scx/config.toml"
)
for f in ("customConfig/default.nix", "customConfig/firewall.nix", "customConfig/samba.nix",
          "customConfig/samba_setup.nix", "hardware-configuration.nix", "customized.nix",
          "glf-customizer-state.nix"):
    machine.succeed(f"nix-instantiate --parse {ETC}/{f} > /dev/null")
legacy = {
    f: sha(f"{ETC}/{f}")
    for f in ("customConfig/firewall.nix", "customConfig/samba.nix", "customConfig/samba_setup.nix",
              "hardware-configuration.nix", "customized.nix", "glf-customizer-state.nix")
}
scx = sha("/var/lib/glf-scx/config.toml")

with subtest("wiring is added next to the legacy imports, the legacy files are untouched"):
    code, evs = run("apply", make_plan("Migrated"))
    assert code == 0, (code, evs, read("/tmp/helper-err"))
    text = read(f"{ETC}/customConfig/default.nix")
    assert text.count("./GLF-Apps") == 1, text
    for legacy_import in ("./firewall.nix", "./samba.nix", "./samba_setup.nix"):
        assert legacy_import in text, text
    machine.succeed(f"nix-instantiate --parse {ETC}/customConfig/default.nix > /dev/null")
    for f, digest in legacy.items():
        assert sha(f"{ETC}/{f}") == digest, f"{f} was modified"
    assert sha("/var/lib/glf-scx/config.toml") == scx

with subtest("a second application does not duplicate the import"):
    code, evs = run("apply", make_plan("Migrated again"))
    assert code == 0, (code, evs)
    assert read(f"{ETC}/customConfig/default.nix").count("./GLF-Apps") == 1
    for f, digest in legacy.items():
        assert sha(f"{ETC}/{f}") == digest, f"{f} was modified"

with subtest("every nix file of the configuration still parses"):
    machine.succeed(f"find {ETC} -name '*.nix' -exec nix-instantiate --parse {{}} \; > /dev/null")
