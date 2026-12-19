# Essayer le Centre de contrôle (testeurs)

Le dépôt doit être lisible par le testeur (dépôt partagé, ou fork). Dans les exemples,
remplacez `<url>` par l'adresse du dépôt, par exemple `github:<org>/glfos-control-center`.

## 1. Voir l'interface, sans rien installer

```sh
nix run <url>
```

L'interface s'ouvre seule. Il n'y a pas de `pkexec` dans ce mode : on peut parcourir les
panneaux et préparer des changements, mais le bouton « Appliquer » ne peut pas modifier le
système (assistant privilégié et action polkit absents).

## 2. Tester « Appliquer » pour de vrai

Il faut que le paquet fasse partie de la configuration, sinon la génération suivante le
perd. Sur GLF OS, à partir d'une **copie** de la configuration (pas de `/etc/nixos`) :

1. Copiez la configuration : `cp -r /etc/nixos ~/nixos-test`.
2. Ajoutez le dépôt aux entrées du flake de la copie, puis le paquet à
   `environment.systemPackages` (et l'action polkit fournie par le paquet).
3. Activez-la en mode test, sans la rendre permanente :
   `cd ~/nixos-test && sudo nixos-rebuild test --impure --flake path:$PWD#GLF-OS`
4. Lancez `glfos-control-center` depuis le menu ou le terminal.

Un redémarrage revient à la dernière génération installée, donc sans le Centre de
contrôle : refaire l'étape 3. Ne pas redémarrer pendant les tests.

À noter : « Appliquer » écrit dans `/etc/nixos` (migrations, par exemple Samba) ; une
sauvegarde est faite dans `/var/lib/glfos-control-center/backups/`.

## 3. Signaler un problème

Joindre : la version (`glfos-control-center --version`), ce qui a été fait, et les
journaux `journalctl -t pkexec` et `/var/lib/glfos-control-center/last-apply.json`.
