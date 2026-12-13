# Coupure pendant l'application (§5.8) : la VM est tuée pendant que glf-update
# travaille, puis relancée ; le journal de transaction permet de reprendre.
machine.wait_for_unit("multi-user.target")
reset_etc_nixos()
# Le décor du test doit être sur disque : seul le travail du helper est mis à l épreuve.
machine.succeed("sync")
original = snapshot()

glf_update_conf("FAKE_GLF_UPDATE_CODE=hang\n")
run_as("alice", "apply", make_plan("Cut"), bg=True)
wait_until("grep -q '^pid ' /var/lib/fake-glf-update.calls", timeout=120)
# Les fichiers sont écrits, le journal est sur disque, glf-update tient son verrou.
assert exists(STATE + "/journal.json")
assert "Cut" in read(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")

machine.crash()
machine.start()
machine.wait_for_unit("multi-user.target")

with subtest("the journal survived the power cut"):
    assert exists(STATE + "/journal.json"), "journal.json lost after the cut"

with subtest("a new application is refused with code 8 (recovery needed)"):
    glf_update_conf()
    code, evs = run("apply", make_plan("After"))
    assert code == 8 and result(evs)["reason"] == "recovery_needed", (code, evs)

with subtest("recover restore puts /etc/nixos back as it was"):
    code, evs = run("recover restore", "")
    assert code == 0, (code, evs, read("/tmp/helper-err"))
    assert not exists(STATE + "/journal.json")
    assert not exists(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")
    assert_same(original, "files differ from the state before the cut")

with subtest("applications work again; if glf-update resumes its own transaction first (code 6) it is retried"):
    # BUG-TEST-20-003 : le cache SQLite de nix de root peut être corrompu par la coupure.
    machine.succeed("rm -rf /root/.cache/nix")
    code, evs = run("apply", make_plan("Recovered"))
    if code == 6:
        # Les sauvegardes du faux glf-update ont survécu à la coupure : il reprend sa transaction.
        assert result(evs)["reason"] == "retry_needed", evs
        assert_same(original, "files differ after the retry request")
        code, evs = run("apply", make_plan("Recovered"))
    assert code == 0, (code, evs, read("/tmp/helper-err"))
    assert "Recovered" in read(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")
