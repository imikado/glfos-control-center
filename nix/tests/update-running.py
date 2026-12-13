# glf-update en cours pendant l'application (§5.9) : le helper attend, n'écrit
# rien, puis applique quand le verrou est libéré.
machine.wait_for_unit("multi-user.target")
reset_etc_nixos()

# Mise à jour automatique simulée : le faux glf-update prend le vrai verrou
# (flock) et le garde 40 secondes.
machine.succeed(
    "systemd-run --unit=fake-update --collect -E FAKE_GLF_UPDATE_SLEEP=40 "
    "/run/current-system/sw/bin/glf-update --switch"
)
machine.wait_until_succeeds("grep -q FLOCK /proc/locks", timeout=60)

before = snapshot()
run_as("alice", "apply", make_plan("Queued"), bg=True)
machine.wait_until_succeeds("grep -q '\"type\":\"waiting\"' /tmp/helper-out", timeout=60)
evs = events()
waiting = [e for e in evs if e["type"] == "waiting"]
assert waiting[0]["reason"] == "glf_update_running", waiting
assert snapshot() == before, "files were written while glf-update was running"
assert not exists(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")

with subtest("the application resumes by itself when the update ends"):
    machine.wait_until_succeeds("test -s /tmp/helper-rc", timeout=180)
    assert machine.succeed("cat /tmp/helper-rc").strip() == "0", read("/tmp/helper-err")
    evs = events()
    assert result(evs)["status"] == "success", evs
    assert "Queued" in read(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")
    assert not exists(STATE + "/journal.json")
