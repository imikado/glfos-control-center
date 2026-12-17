# Guide utilisateur du Centre de contrôle GLF OS

Le Centre de contrôle réunit dans une seule fenêtre les réglages de GLF OS :
personnalisation, disques, processeur, utilisateurs, informations sur le
système, pare-feu et partages réseau. Il remplace les anciennes applications
GLF Customizer, Nix Disk, Nix Firewall Manager, GLF Nix Samba et GLF-scx.

Les captures de ce guide sont prises avec des **données factices** (mode
`--demo`, voir la fin) : aucun réglage de votre système n'est lu ni modifié.
Un panneau « Démo » (exemple pour les développeurs) apparaît aussi dans la barre
latérale des captures ; il n'est pas destiné aux utilisateurs.

## Ouvrir le Centre de contrôle

- Depuis le menu des applications : **Centre de contrôle GLF OS**.
- Directement sur un panneau, depuis le menu ou la recherche du bureau :
  chaque panneau a son lanceur (« Pare-feu », « Disques », « Processeur »…).
- Depuis un terminal : `glfos-control-center --panel firewall` (identifiants :
  `customization`, `disks`, `scheduler`, `users`, `about`, `firewall`,
  `network-shares`).

La barre latérale classe les panneaux par groupe (Système, Réseau, Matériel) ;
la zone de recherche filtre par titre et mots-clés. Un panneau dont le service
manque sur votre machine est masqué ; un panneau dont les fichiers ne peuvent
pas être lus s'affiche avec une explication, **sans rien écraser**.

## Les modifications en attente

La plupart des réglages ne sont **pas appliqués tout de suite**. Vous modifiez
ce que vous voulez dans un ou plusieurs panneaux ; les changements s'accumulent,
puis sont appliqués ensemble.

![Une modification en attente](screenshots/pending-bar.png)

- Un point bleu dans la barre latérale marque les panneaux modifiés.
- La **barre du bas** indique le nombre de changements en attente et propose
  trois boutons :
  - **Voir** : résumé, panneau par panneau, des changements et des fichiers de
    `/etc/nixos` qui seront écrits (lignes `+` ajoutées, `-` retirées) ;
  - **Abandonner** : oublie tous les changements ;
  - **Appliquer** : applique tout en une fois.
- Fermer la fenêtre avec des changements en attente demande confirmation.

![Résumé des changements](screenshots/pending-summary.png)

Quelques réglages sont **immédiats** (l'ordonnanceur du processeur par exemple) :
ils n'ont pas de bouton Appliquer et sont marqués « Appliqué immédiatement ».

## Appliquer : la reconstruction du système

Appliquer demande **une seule authentification** (mot de passe administrateur),
écrit les fichiers de configuration, puis **reconstruit le système** (quelques
minutes). Un journal s'affiche en direct ; il n'est pas possible de fermer le
dialogue tant que la reconstruction tourne.

- Selon les changements, le système est reconstruit et activé tout de suite, ou
  les changements ne prennent effet **qu'au prochain redémarrage** (changement
  de bureau ou de canal, partages réseau…). Le résumé et le dialogue final le
  disent ; le bouton « Redémarrer maintenant » est alors proposé.
- Si la reconstruction échoue, la configuration précédente est restaurée, rien
  n'est cassé, et le message d'erreur est affiché (bouton « Copier le rapport »
  pour le transmettre à l'équipe).
- Vos changements sont gardés en cas d'échec : corrigez, puis appliquez de nouveau.
- Fermer la fenêtre pendant une application n'arrête pas la reconstruction : son
  résultat est montré au prochain lancement.

### Une mise à jour de GLF OS est en cours

GLF OS se met à jour automatiquement (toutes les 12 heures) ou quand vous lancez
`glf-update`. Le Centre de contrôle le détecte :

- un bandeau indique qu'une mise à jour tourne ; vous pouvez **préparer** vos
  changements, les panneaux restent utilisables ;
- en cliquant sur **Appliquer**, un dialogue « Mise à jour en cours » propose
  **Appliquer à la fin** (attente automatique ; le mot de passe n'est demandé
  qu'à ce moment-là) ou d'annuler en gardant vos changements en attente ;
- une fois la mise à jour terminée, les panneaux sont **rechargés** (la mise à
  jour a pu changer le système) avant l'application ;
- si une mise à jour automatique est prévue dans moins de 10 minutes, un
  avertissement vous le signale ; si elle démarre pendant l'application,
  celle-ci attend sa fin ;
- au bout de 2 heures d'attente, l'attente s'arrête et vos changements sont gardés.

Sans connexion Internet, la reconstruction attend le réseau jusqu'à 10 minutes
puis échoue : le dialogue vous prévient avant d'appliquer.

## Revenir en arrière

Chaque application crée une nouvelle **génération** de GLF OS ; les précédentes
restent démarrables.

- Pour annuler un changement **avant** de l'appliquer : « Abandonner ».
- Pour revenir à l'état précédent **après** application : au démarrage, dans le
  menu du chargeur, choisir une génération antérieure. Le système démarre alors
  comme avant votre changement.
- Après un retour arrière, les fichiers de réglages de `/etc/nixos` sont ceux
  de la génération la plus récente. Si une version plus récente du Centre de
  contrôle les a écrits dans un format qu'une version plus ancienne ne comprend
  pas, le panneau concerné s'affiche en lecture seule avec une explication et
  **n'écrase rien**.

## Les panneaux

### Personnalisation

![Personnalisation](screenshots/customization.png)

Profil (ensemble d'applications), groupes d'applications installés, environnement
de bureau (GNOME ou Plasma), canal de GLF OS (stable `main` ou `testing`) et
**mode avancé** pour les utilisateurs expérimentés. Un changement de bureau ou
de canal ne prend effet qu'après un redémarrage.

### Disques

![Disques](screenshots/disks.png)

Liste des disques et partitions détectés, **points de montage au démarrage**
(ajout, changement, suppression ; plusieurs par partition), montages dont la
partition est absente (disque débranché : suppression proposée), et
**formatage** d'un disque entier en ext4 (étiquette et propriétaire au choix).
Le formatage est immédiat et efface tout : une confirmation est demandée.
Les montages de `hardware-configuration.nix` sont repris automatiquement.

### Processeur

![Processeur](screenshots/scheduler.png)

Activer un ordonnanceur sched-ext optimisé et choisir son mode (Jeux, Faible
latence, Économie d'énergie, Auto), avec les réglages avancés de l'ordonnanceur.
Les changements sont **immédiats** ; l'interrupteur « Réactiver au démarrage »
garde le choix après un redémarrage. Si le service est absent ou le noyau trop
ancien (sched-ext, 6.12 ou plus), un message l'explique.

### Utilisateurs

![Utilisateurs](screenshots/users.png)

Créer des comptes (avec mot de passe, administrateur ou non, groupes) et les
supprimer en choisissant le sort du dossier personnel. Seuls les comptes créés
ici peuvent être supprimés ; le compte que vous utilisez et le dernier
administrateur ne peuvent pas l'être. Ce panneau n'apparaît que si le catalogue
de GLF OS publie la gestion des comptes.

### À propos

![À propos](screenshots/about.png)

Nom de l'ordinateur (modifiable) et informations sur le système : version,
construction, canal, génération courante, bureau.

### Pare-feu

![Pare-feu](screenshots/firewall.png)

Interrupteur du pare-feu NixOS, **règles de ports** (TCP, UDP, les deux ; port
unique, plage ou plusieurs ports ; nom ; activation individuelle), préréglages
(SSH, web, Steam, KDE Connect, Samba…) et **interfaces de confiance** (docker0,
virbr0, br0…). Les règles désactivées sont gardées dans la configuration mais
n'ouvrent aucun port. Une modification faite à la main dans le fichier généré
est reprise si elle est reconnue ; sinon, le panneau le dit et n'écrase rien :
les réglages libres vont dans `customConfig/default.nix`.

### Partages réseau

![Partages réseau](screenshots/network-shares.png)

Partages **distants** (monter le dossier d'un autre ordinateur, avec signet dans
le gestionnaire de fichiers et raccourci facultatif sur le bureau), dossiers
**partagés** par cet ordinateur (Samba, accès invité, utilisateurs choisis ou
compte dédié), **fichiers d'identifiants** (créés tout de suite, lisibles par
root seulement) et **découverte du réseau** (bouton réseau à côté de l'adresse
d'un partage). Les montages sont appliqués au prochain redémarrage.

## Migration depuis les anciennes applications

Au premier lancement, le Centre de contrôle **reprend les fichiers** des
anciennes applications : règles du pare-feu (`customConfig/firewall.nix`, noms
compris), montages de `hardware-configuration.nix`, partages Samba
(`customConfig/samba*.nix`).

- Rien n'est repris en silence : la reprise apparaît dans le résumé (**Voir**)
  comme une « Migration », que vous appliquez avec les autres changements.
- Les fichiers de GLF Customizer (`customized.nix`, `glf-customizer-state.nix`)
  gardent leur emplacement et leur format.
- Les réglages de GLF-scx (`/var/lib/glf-scx/config.toml`) sont relus tels quels.
- Les anciens fichiers repris sont ensuite remplacés par `customConfig/GLF-Apps/<panneau>/`
  (un dossier par panneau, entièrement généré : **ne pas l'éditer à la main**) ;
  une seule ligne est ajoutée à `customConfig/default.nix` (`imports = [ ./GLF-Apps ];`).
- Un fichier ancien qui ne peut pas être compris est laissé en place et signalé.
- Vos réglages libres vont dans `customConfig/default.nix`, qui reste à vous.

Les anciens noms de commandes (`nix-firewall-mngt`, `nix-disk`, `glf-customizer`,
`glfos-nix-samba`, `glf-scx`) ouvrent le panneau correspondant du Centre de
contrôle pendant la période de transition.

## Essayer sans risque : le mode démonstration

```
glfos-control-center --demo [--panel <id>]
```

Données factices, aucun accès au système : pratique pour découvrir l'interface.
`--dry-run` applique sans rien écrire ni reconstruire. `GLFOS_CC_LOG=debug`
active les journaux détaillés.

## Aide et signalement d'un problème

Le dialogue d'erreur propose « Copier le rapport » : joignez-le à votre
signalement sur le dépôt du projet
(<https://framagit.org/gaming-linux-fr/glf-os/glfos-control-center/-/issues>).
