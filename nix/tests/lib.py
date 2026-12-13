# Aides communes des scénarios de VM (TEST-20). Préfixées par `common.prelude`,
# qui définit HELPER (chemin du helper installé), CC et ETC_FIXTURE.
import base64
import json

SECRET = "Tr3s-S3cret-Pin-4242"
ETC = "/etc/nixos"
STATE = "/var/lib/glfos-control-center"
BASE_ENV = (
    "GLFOS_CC_ROOT=/\n"
    "FAKE_GLF_UPDATE_STAGED_ROOT=/run/glf-customizer\n"
    "FAKE_GLF_UPDATE_LOG=/var/lib/fake-glf-update.calls\n"
)
GLF_APPS_DEFAULT = (
    "# glfos-control-center: panel=core version=1\n"
    "{ ... }:\n{\n  imports = [ ./demo/demo.nix ];\n}\n"
)


def put(path, text, mode="644"):
    b64 = base64.b64encode(text.encode()).decode()
    machine.succeed(f"echo {b64} | base64 -d > {path} && chmod {mode} {path}")


def glf_update_conf(extra=""):
    """Réécrit la configuration du faux glf-update (une ligne VAR=valeur par ligne)."""
    put("/var/lib/fake-glf-update.env", BASE_ENV + extra)


def sha(path):
    return machine.succeed(f"sha256sum {path}").split()[0]


def exists(path):
    return machine.execute(f"test -e {path}")[0] == 0


def read(path):
    return machine.succeed(f"cat {path}")


def reset_etc_nixos(default_nix=None):
    """Installation GLF OS minimale, état de l'application et du faux glf-update vierges."""
    machine.succeed(
        f"rm -rf {ETC} {STATE} /var/lib/glfos /run/glf-customizer /run/glfos-control-center "
        "/var/lib/fake-glf-update.calls /run/lock/glf-update.lock"
    )
    machine.succeed(
        f"mkdir -p {ETC}/customConfig && cd {ETC_FIXTURE} && "
        f"cp --no-preserve=mode flake.nix configuration.nix customized.nix {ETC}/ && "
        f"cp --no-preserve=mode default.nix {ETC}/customConfig/default.nix && "
        f"echo '{{ }}' > {ETC}/glf-customizer-state.nix"
    )
    if default_nix is not None:
        put(f"{ETC}/customConfig/default.nix", default_nix)
    glf_update_conf()


def expected(rel):
    return {"sha256": sha(f"{ETC}/{rel}")} if exists(f"{ETC}/{rel}") else "absent"


def demo_files(message):
    nix = (
        "# glfos-control-center: panel=demo version=1\n{ ... }:\n{\n"
        f'  environment.etc."glfos-demo.txt".text = "{message}";\n}}\n'
    )
    settings = json.dumps({"panel": "demo", "data_version": 1, "message": message}, indent=2) + "\n"
    out = []
    for rel, content in (
        ("customConfig/GLF-Apps/demo/demo.nix", nix),
        ("customConfig/GLF-Apps/demo/settings.json", settings),
    ):
        out.append({"op": "write", "path": rel, "content": content, "expected": expected(rel)})
    return out


def make_plan(message="Hello", rebuild="switch", with_secret=False, actions=None, protocol=1):
    """Entrée standard du helper : plan JSON puis, le cas échéant, les secrets."""
    wiring = []
    if not exists(f"{ETC}/customConfig/GLF-Apps/default.nix"):
        wiring.append(
            {
                "op": "write",
                "path": "customConfig/GLF-Apps/default.nix",
                "content": GLF_APPS_DEFAULT,
                "expected": "absent",
            }
        )
    if "./GLF-Apps" not in read(f"{ETC}/customConfig/default.nix"):
        wiring.append(
            {
                "op": "add_import",
                "path": "customConfig/default.nix",
                "import": "./GLF-Apps",
                "expected": expected("customConfig/default.nix"),
            }
        )
    acts = list(actions if actions is not None else [{"type": "write_marker", "text": message}])
    if with_secret:
        acts.append({"type": "write_secret_digest", "secret": "demo:pin"})
    request = {
        "protocol": protocol,
        "command": "apply",
        "plan": {
            "rebuild": rebuild,
            "wiring": wiring,
            "panels": [
                {"panel": "demo", "data_version": 1, "files": demo_files(message), "actions": acts}
            ],
            "secrets": ["demo:pin"] if with_secret else [],
        },
    }
    text = json.dumps(request, separators=(",", ":")) + "\n"
    if with_secret:
        text += json.dumps({"id": "demo:pin", "value": SECRET}) + "\n"
    return text


def run_as(user, args, stdin_text, bg=False):
    """pkexec HELPER <args> en tant que `user`, comme l'interface (vrai pkexec setuid,
    vraie policy). Renvoie (code de sortie, événements)."""
    put("/tmp/helper-in", stdin_text, "644")
    machine.succeed("rm -f /tmp/helper-out /tmp/helper-err; touch /tmp/helper-out /tmp/helper-err; chmod 666 /tmp/helper-out /tmp/helper-err")
    cmd = f"su -s /bin/sh {user} -c '/run/wrappers/bin/pkexec {HELPER} {args} < /tmp/helper-in > /tmp/helper-out 2> /tmp/helper-err'"
    if bg:
        machine.succeed(f"systemd-run --unit=helper-bg --collect sh -c \"{cmd}; echo $? > /tmp/helper-rc\"")
        return None
    status, _ = machine.execute(cmd)
    return status, events()


def events():
    lines = read("/tmp/helper-out").splitlines()
    return [json.loads(line) for line in lines if line.strip()]


def run(args, stdin_text, user="alice"):
    return run_as(user, args, stdin_text)


def result(evs):
    last = evs[-1]
    assert last["type"] == "result", evs
    return last


def assert_untouched_since(before):
    """Aucun fichier de /etc/nixos n'a changé (empreintes relevées par snapshot())."""
    assert snapshot() == before, "files of /etc/nixos changed"


def snapshot():
    return machine.succeed(f"cd {ETC} && find . -type f ! -name '.*.fake-backup' -exec sha256sum {{}} + | sort")


def no_secret_leak():
    """La valeur secrète n'est ni sur disque (hors du fichier d'entrée jetable) ni dans le journal."""
    machine.succeed("rm -f /tmp/helper-in")
    machine.fail(f"grep -rIl '{SECRET}' /etc /var/lib /var/log /run 2>/dev/null")
    machine.fail(f"journalctl --no-pager | grep -q '{SECRET}'")
