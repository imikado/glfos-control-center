# Application réelle par le helper de production (spec §5.1, §5.4, §5.5, §5.8).
machine.wait_for_unit("multi-user.target")
reset_etc_nixos()

with subtest("the installed package: policy, helper without the testing feature"):
    version = machine.succeed(f"{HELPER} --version")
    assert "protocol" in version and "TESTING BUILD" not in version, version
    machine.fail(f"strings {HELPER} | grep -q 'TESTING BUILD'")
    action = machine.succeed("pkaction --action-id org.glfos.control-center.apply --verbose")
    assert "auth_admin_keep" in action and HELPER in action, action
    machine.succeed("test -x /run/current-system/sw/bin/glf-update")
    machine.succeed("glf-update --capabilities | grep -q apply-config=1")

with subtest("polkit refuses a user who is not allowed: nothing runs, nothing changes"):
    before = snapshot()
    status, _ = machine.execute(
        f"su -s /bin/sh bob -c '/run/wrappers/bin/pkexec {HELPER} apply < /dev/null > /dev/null 2>&1'"
    )
    assert status in (126, 127), status
    assert_untouched_since(before)
    assert not exists(STATE + "/journal.json")

with subtest("successful switch: real pkexec, real pre-evaluation, fake glf-update"):
    before = snapshot()
    code, evs = run("apply", make_plan("Hello", with_secret=True))
    assert code == 0, (code, evs, read("/tmp/helper-err"))
    res = result(evs)
    assert res["status"] == "success" and not res["reboot_required"], res
    steps = [e["id"] for e in evs if e["type"] == "step"]
    assert "pre_evaluate" in steps, steps
    assert "Hello" in read(f"{ETC}/customConfig/GLF-Apps/demo/demo.nix")
    assert "./GLF-Apps" in read(f"{ETC}/customConfig/default.nix")
    assert read(f"{STATE}/demo/marker").strip() == "Hello"
    machine.succeed(f"stat -c %U {ETC}/customConfig/GLF-Apps/demo/demo.nix | grep -qx root")
    calls = read("/var/lib/fake-glf-update.calls")
    assert "switch=1" in calls and "result 0" in calls, calls
    assert not exists(STATE + "/journal.json")
    assert machine.succeed("ls -A /run/glf-customizer | wc -l").strip() == "0"
    last = json.loads(read(STATE + "/last-apply.json"))
    assert last["result"] in ("success", "Success") or "success" in json.dumps(last).lower(), last
    no_secret_leak()
    machine.succeed("nix-instantiate --parse " + ETC + "/customConfig/default.nix > /dev/null")

with subtest("stale fingerprint: code 3, nothing written"):
    plan = make_plan("Second")
    put(f"{ETC}/customConfig/GLF-Apps/demo/settings.json", '{"edited":"by hand"}\n')
    before = snapshot()
    code, evs = run("apply", plan)
    assert code == 3, (code, evs)
    assert_untouched_since(before)

with subtest("refused plans: path outside the allow list (2), protocol mismatch (4)"):
    before = snapshot()
    bad = json.loads(make_plan("Third").splitlines()[0])
    bad["plan"]["panels"][0]["files"][0]["path"] = "../../etc/passwd"
    code, evs = run("apply", json.dumps(bad) + "\n")
    assert code == 2, (code, evs)
    code, evs = run("apply", make_plan("Third", protocol=99))
    assert code == 4, (code, evs)
    assert_untouched_since(before)
    code, evs = run("apply", "{ not json\n")
    assert code == 2, (code, evs)
    assert_untouched_since(before)

with subtest("failed rebuild: code 1, files restored, changes kept pending"):
    put(f"{ETC}/customConfig/GLF-Apps/demo/settings.json", '{"panel":"demo","data_version":1}\n')
    glf_update_conf("FAKE_GLF_UPDATE_CODE=1\n")
    before = snapshot()
    code, evs = run("apply", make_plan("Broken"))
    assert code == 1, (code, evs)
    assert result(evs)["status"] == "failure", evs
    assert_untouched_since(before)
    assert not exists(STATE + "/journal.json")
    assert "failure" in read(STATE + "/last-apply.json").lower() or "failed" in read(STATE + "/last-apply.json").lower()
    glf_update_conf("FAKE_GLF_UPDATE_CODE=2\n")
    code, evs = run("apply", make_plan("Broken"))
    assert code == 1, (code, evs)
    assert_untouched_since(before)

with subtest("pre-evaluation failure: code 2, nothing written"):
    glf_update_conf()
    flake = read(f"{ETC}/flake.nix")
    put(f"{ETC}/flake.nix", flake.replace("builtins.seq", 'builtins.throw "boom" // builtins.seq'))
    before = snapshot()
    code, evs = run("apply", make_plan("PreEval"))
    assert code == 2 and result(evs)["reason"] == "pre_evaluation_failed", (code, evs)
    assert_untouched_since(before)
    put(f"{ETC}/flake.nix", flake)

with subtest("boot mode: code 0, restart requested, glf-update called without --switch"):
    code, evs = run("apply", make_plan("Boot", rebuild="boot"))
    assert code == 0, (code, evs, read("/tmp/helper-err"))
    res = result(evs)
    assert res["reboot_required"] is True, res
    assert "switch=0" in read("/var/lib/fake-glf-update.calls").splitlines()[-4], read("/var/lib/fake-glf-update.calls")

with subtest("dry run writes nothing"):
    before = snapshot()
    code, evs = run("apply --dry-run", make_plan("Dry"))
    assert code == 0, (code, evs)
    assert_untouched_since(before)
