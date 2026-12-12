"""Harnais de caractérisation de glfos-nix-samba.

Lancé par tools/legacy-harness/run.sh dans `nix shell` (python3, nix, nixfmt),
sur une COPIE des sources de l'application (jamais le dossier d'origine).

Usage : python3 -I harness.py <copie de src> <tests/corpus> <dossier de sortie>

Caractérise :
- la lecture des samba*.nix (NixFileApi.parse_config_file : `nix eval` avec
  des arguments factices), puis le passage par les dépôts du domaine
  (RemoteShareRepository, LocalShareRepository) et la réécriture que fait
  l'application si l'utilisateur enregistre sans rien changer ;
- la génération de samba.nix et samba-server.nix depuis des scénarios ;
- RequirementsDomain sur les customConfig/default.nix du corpus (imports).

Aucun effet de bord hors du dossier de sortie : la copie de secours que
parse_config_file fait dans /tmp en cas d'échec est interceptée et notée.
"""

import copy
import json
import os
import subprocess
import sys

SRC, CORPUS, OUT = sys.argv[1], sys.argv[2], sys.argv[3]
sys.path.insert(0, SRC)

from domain.entity.local_share import LocalShare  # noqa: E402
from domain.entity.remote_share import RemoteShare  # noqa: E402
from domain.repository.local_share_repository import LocalShareRepository  # noqa: E402
from domain.repository.remote_share_repository import RemoteShareRepository  # noqa: E402
from domain.requirements_domain import RequirementsDomain  # noqa: E402
import infrastructure.api.nix_file_api as nix_file_api_module  # noqa: E402
from infrastructure.api.local_samba_file_api import LocalSambaFileApi  # noqa: E402
from infrastructure.api.nix_file_api import NixFileApi  # noqa: E402
from infrastructure.api.samba_file_api import SambaFileApi  # noqa: E402


class _InterceptingSubprocess:
    """Remplace le module subprocess vu par nix_file_api : laisse passer
    `nix eval` et `nixfmt`, intercepte la copie de secours `cp … /tmp/…`."""

    CalledProcessError = subprocess.CalledProcessError

    def __init__(self):
        self.intercepted = []

    def run(self, args, **kwargs):
        if args and args[0] == "cp":
            self.intercepted.append(list(args[:1]) + ["<fichier lu>", "/tmp/samba.nix.backup<date>"])
            return subprocess.CompletedProcess(args, 0)
        return subprocess.run(args, **kwargs)


INTERCEPT = _InterceptingSubprocess()
nix_file_api_module.subprocess = INTERCEPT


def nix_parses(text):
    """Le texte est-il du Nix syntaxiquement valide ? (nix-instantiate --parse)"""
    r = subprocess.run(["nix-instantiate", "--parse", "-"], input=text, text=True,
                       capture_output=True)
    return r.returncode == 0


def rel(path):
    return "tests/corpus/" + os.path.relpath(path, CORPUS)


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(value, f, indent=2, ensure_ascii=False, sort_keys=True)
        f.write("\n")


def files(directory, ext):
    if not os.path.isdir(directory):
        return []
    return sorted(
        os.path.join(directory, n) for n in os.listdir(directory) if n.endswith(ext)
    )


def remote_json(r):
    return {
        "path": r.path,
        "remote_path": r.remote_path,
        "label": r.label,
        "fs_type": r.fs_type,
        "options": list(r.options),
        "show_on_desktop": r.show_on_desktop,
    }


def local_json(s):
    return {
        "name": s.name,
        "path": s.path,
        "comment": s.comment,
        "guest_ok": s.guest_ok,
        "read_only": s.read_only,
        "valid_users": list(s.valid_users),
        "dedicated_user": s.dedicated_user,
        "force_user": s.force_user,
        "has_dedicated_user": s.has_dedicated_user(),
        "nixcontent": s.get_nixcontent(),
    }


class _FixedSambaFileApi(LocalSambaFileApi):
    """LocalSambaFileApi qui lit un fichier du corpus au lieu de /etc/nixos."""

    def __init__(self, path):
        super().__init__()
        self._nix_file_path = path


def characterize_parse():
    api = NixFileApi()
    for path in files(os.path.join(CORPUS, "samba"), ".nix"):
        INTERCEPT.intercepted = []
        nix_dict = api.parse_config_file(path)
        result = {
            "input": rel(path),
            "parse_config_file": copy.deepcopy(nix_dict),
            "backup_copy_intercepted": bool(INTERCEPT.intercepted),
        }
        # Client CIFS : dépôt des partages distants (sans signets).
        repo = RemoteShareRepository()
        repo.set_list([])
        repo.load_from_dict_and_bookmark_list(nix_dict, [])
        remotes = repo.get_list()
        result["remote_shares"] = [remote_json(r) for r in remotes]
        if nix_dict.get("fileSystems") is not None:
            # Réécriture si l'utilisateur enregistre sans rien changer.
            text = SambaFileApi().convert_remote_list_to_nix_content(remotes)
            result["remote_rewritten_unchanged"] = text
            result["remote_rewritten_unchanged_parses"] = nix_parses(text)
        # Serveur Samba : dépôt des partages locaux.
        local_api = _FixedSambaFileApi(path)
        local_api._parsed_nix_dict = nix_dict
        settings = local_api.get_nix_dict()
        dedicated = local_api.get_dedicated_user_list()
        result["server_settings"] = settings
        result["dedicated_users"] = dedicated
        if settings:
            lrepo = LocalShareRepository()
            lrepo.set_list([])
            lrepo.load_from_dict(settings, dedicated)
            shares = lrepo.get_list()
            result["local_shares"] = [local_json(s) for s in shares]
            text = local_api.convert_local_share_list_to_nix_content(shares)
            result["server_rewritten_unchanged"] = text
            result["server_rewritten_unchanged_parses"] = nix_parses(text)
        name = os.path.splitext(os.path.basename(path))[0]
        write_json(os.path.join(OUT, "parse", name + ".json"), result)


def characterize_generate():
    for path in files(os.path.join(CORPUS, "scenarios", "samba"), ".json"):
        with open(path, encoding="utf-8") as f:
            scenario = json.load(f)
        remotes = []
        for r in scenario.get("remote_shares", []):
            share = RemoteShare(r["path"], r["remote_path"], r["label"], r.get("show_on_desktop", False))
            # set_options ajoute _netdev, file_mode, dir_mode, nofail, x-gvfs-hide.
            share.set_options(list(r.get("options", [])))
            remotes.append(share)
        locals_ = [LocalShare(**s) for s in scenario.get("local_shares", [])]
        result = {"scenario": rel(path)}
        if "remote_shares" in scenario:
            result["remote_shares"] = [remote_json(r) for r in remotes]
            result["samba_nix"] = SambaFileApi().convert_remote_list_to_nix_content(remotes)
            result["samba_nix_parses"] = nix_parses(result["samba_nix"])
        if "local_shares" in scenario:
            result["local_shares"] = [local_json(s) for s in locals_]
            result["samba_server_nix"] = LocalSambaFileApi().convert_local_share_list_to_nix_content(locals_)
            result["samba_server_nix_parses"] = nix_parses(result["samba_server_nix"])
        name = os.path.splitext(os.path.basename(path))[0]
        write_json(os.path.join(OUT, "generate", name + ".json"), result)


class _FakeSystemApi:
    """Aucun fichier samba*.nix n'existe : fix_requirements les crée tous."""

    def file_exists(self, path):
        return False


def characterize_requirements():
    for path in files(os.path.join(CORPUS, "customConfig-default"), ".nix"):
        with open(path, encoding="utf-8") as f:
            content = f.read()
        result = {"input": rel(path)}
        for case, (remote, local) in {
            "remote_only": (True, False),
            "remote_and_local": (True, True),
            "local_only": (False, True),
        }.items():
            domain = RequirementsDomain(_FakeSystemApi())
            domain._need_fix_all_imports = False
            entry = {}
            try:
                valid = domain.is_requirements_valid(content, remote, local)
                entry["is_requirements_valid"] = valid
                entry["need_fix_all_imports"] = domain._need_fix_all_imports
                entry["missing_imports"] = list(domain._need_fix_missing_list)
                if not valid:
                    entry["fix_requirements"] = domain.fix_requirements()
            except Exception as e:  # le comportement d'erreur fait partie de la caractérisation
                entry["error"] = "%s: %s" % (type(e).__name__, e)
            result[case] = entry
        domain = RequirementsDomain(_FakeSystemApi())
        result["has_samba_imports"] = domain.has_samba_imports(content)
        if result["has_samba_imports"]:
            result["remove_samba_imports"] = domain.remove_samba_imports()
        name = os.path.splitext(os.path.basename(path))[0]
        write_json(os.path.join(OUT, "requirements", name + ".json"), result)


characterize_parse()
characterize_generate()
characterize_requirements()
