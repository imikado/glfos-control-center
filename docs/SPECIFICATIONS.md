# GLF OS Control Center — Spécifications

| | |
|---|---|
| Statut | Brouillon v0.2, à relire (relecture prérequis, robustesse, maintenance, tests) |
| Date | 2026-12-12 |
| Périmètre | Regroupement des applications de `glf/apps` dans une application unique |
| Stack | Rust, GTK4, Libadwaita |
| Architecture | Clean Architecture (sur le modèle de `glfos-nix-samba`), sources organisées par panneau puis par fonctionnalité (§4.2, §4.7, §4.8) |
| Licence | GPL-3.0-or-later |

---

## 1. Contexte et objectifs

GLF OS propose aujourd'hui cinq applications graphiques indépendantes pour régler le système sans éditer de fichiers `.nix` à la main :

| Application | Rôle | Stack | Taille |
|---|---|---|---|
| `glf-customizer` | Profil GLF OS, modules `glf.features.*`, canal main/testing, mode avancé, nom de la machine, comptes utilisateurs | Rust, couches domain/application/infrastructure/ui | ~10 400 lignes |
| `glfos-nix-samba` | Partages réseau distants (client CIFS), partages locaux (serveur Samba), fichiers d'identifiants, découverte réseau | **Python**, Clean Architecture | ~5 700 lignes |
| `nix-disk` | Points de montage des disques, formatage ext4, détection des partitions manquantes | Rust, models/utils/ui | ~2 800 lignes |
| `nix-firewall-mngt` | Pare-feu : activation, règles TCP/UDP, presets, interfaces de confiance | Rust, models/utils/ui | ~2 500 lignes |
| `glf-scx` | Ordonnanceur CPU sched-ext : activation, choix de l'ordonnanceur et du mode (Jeu, Faible latence, Économie d'énergie, Auto), ordonnanceur lancé au démarrage | Rust, lib partagée + fenêtre + helper root | ~1 300 lignes |

Les quatre premières réimplémentent chacune à sa façon la lecture et l'écriture de fichiers Nix, l'élévation de privilèges et la reconstruction du système. glf-scx suit un autre modèle : elle agit en direct sur un service système (`scx_loader` via D-Bus), sans reconstruction. Le résultat est une expérience incohérente pour l'utilisateur et autant de code de maintenance que d'applications.

### Objectifs

1. **Une application unique**, `glfos-control-center`, organisée comme les Paramètres de GNOME : une barre latérale de panneaux, un panneau par domaine fonctionnel.
2. **Un seul pipeline d'application** des changements : une authentification, une reconstruction, un journal en direct, quelle que soit la combinaison de panneaux modifiés.
3. **Une architecture commune** (Clean Architecture) qui sépare le métier, testable sans système, des accès au système et de l'interface.
4. **Mettre en commun** ce qui est dupliqué aujourd'hui (voir §2.3) et corriger au passage les pratiques à risque.
5. **Aucune régression fonctionnelle** : chaque fonction des cinq applications existe dans le Control Center avant le retrait de l'application d'origine.
6. **Modularité** : ajouter un panneau ne demande d'écrire que son métier, sa génération Nix et ses pages, sans toucher à la fenêtre principale, au helper, au pipeline ni à la policy polkit (§4.7). Le code commun est factorisé une fois pour toutes, et les frontières entre panneaux sont vérifiées en CI.

### Hors périmètre (v1)

- Ajouter des fonctions nouvelles au-delà de celles des cinq applications (elles viendront sous forme de nouveaux panneaux une fois le socle en place).
- Remplacer `glf-update` : le Control Center s'appuie dessus.
- Remplacer `scx_loader` ou son module NixOS (dans glf-os) : le panneau Processeur le pilote.
- Gérer des machines distantes.

---

## 2. État des lieux technique

### 2.1 Fichiers système modifiés

| Application | Fichiers écrits |
|---|---|
| glf-customizer | `/etc/nixos/customized.nix`, `/etc/nixos/glf-customizer-state.nix`, `/etc/nixos/flake.nix` (canal, câblage de `customized.nix`), empreintes de mots de passe |
| glfos-nix-samba | `/etc/nixos/customConfig/samba.nix`, `samba-server.nix`, `samba_setup.nix`, imports dans `customConfig/default.nix`, fichiers d'identifiants, comptes Samba (`smbpasswd`), signets GTK/KDE, raccourcis bureau |
| nix-disk | `/etc/nixos/hardware-configuration.nix` (blocs `fileSystems`), tables de partition et systèmes de fichiers (formatage) |
| nix-firewall-mngt | `/etc/nixos/customConfig/firewall.nix`, import dans `customConfig/default.nix`, `~/.config/nix-firewall-mngt/theme.conf` |
| glf-scx | `/var/lib/glf-scx/config.toml` (ordonnanceur au démarrage, lu par `scx_loader`) ; état courant lu et modifié via D-Bus `org.scx.Loader` (bus système) |

### 2.2 Élévation de privilèges et reconstruction

| Application | Élévation | Reconstruction | Mode | Retour utilisateur |
|---|---|---|---|---|
| glf-customizer | `pkexec glf-customizer --apply`, arguments revalidés en root, dossier privé `/run/glf-customizer/apply-*` (0700), secrets sur stdin | `glf-update --apply-config --staged <dir> [--switch]`, repli `nixos-rebuild` | `switch`, ou `boot` si bureau/canal changent | Journal en direct dans l'app, proposition de redémarrage |
| glfos-nix-samba | `pkexec bash <script>` généré dans `/tmp` | `glf-update` (complet), repli `nixos-rebuild boot` | `boot` | Journal en direct, bouton « Redémarrer » |
| nix-disk | `sudo` dans un émulateur de terminal (kgx, gnome-terminal, konsole…) | `sudo nixos-rebuild switch [--flake]` | `switch` | Terminal externe, fichier de statut |
| nix-firewall-mngt | `sudo` dans un émulateur de terminal | `sudo nixos-rebuild switch [--flake]` | `switch` | Terminal externe |
| glf-scx | À chaud : polkit du service `scx_loader` (D-Bus). Démarrage : `pkexec glf-scx-boot set\|clear` (helper dédié dans `libexec`, arguments validés contre une liste fermée, écriture atomique) | Aucune | Immédiat | État relu toutes les 2 s, message si polkit refuse |

### 2.3 Code dupliqué ou divergent

| Sujet | Constat |
|---|---|
| Reconstruction | 4 implémentations, 3 commandes différentes, 2 modes (`switch`/`boot`) sans règle commune |
| Détection de l'attribut flake (`nixosConfigurations.<nom>`) | 3 implémentations (grep bash, regex Rust, parseur Rust) |
| Ajout d'un import dans `customConfig/default.nix` | 2 implémentations (samba, firewall) |
| Lecture des fichiers Nix | `nix eval` (samba), expressions régulières (disk, firewall), écrivain par région balisée (customizer) |
| Génération Nix | `nixfmt` (samba), concaténation de chaînes (disk, firewall), écrivain dédié (customizer) |
| Utilisateurs système | lecture de `/etc/passwd`/`/etc/group` (customizer) et `pwd` Python (samba) |
| Détection du bureau GNOME/KDE | samba (signets), customizer (changement de bureau) |
| Thème clair/sombre | réglage propre au pare-feu, les autres suivent le système |
| Traductions | 5 domaines gettext, langues différentes : customizer (en fr de es it pt), firewall (fr en br de es it nl pt wa), disk (fr it), samba (en fr), scx (fr de it es pt) |
| Politique polkit | une action par application, chemins et messages différents |
| Versions GTK/Adw | gtk4-rs 0.9 (v4_10) et libadwaita-rs 0.7 (v1_4) pour customizer/disk/firewall ; gtk4-rs 0.11 (v4_14) et libadwaita-rs 0.9 (v1_6) pour glf-scx |
| Packaging | Meson + Cargo (customizer, disk, firewall), Meson + Python (samba), `buildRustPackage` seul (scx) |
| Licences | GPL-3.0-or-later (customizer, disk ; firewall dans `Cargo.toml`, mais son fichier `LICENSE` contient la LGPL-3.0), LGPL-2.1 (samba), MIT (scx) : toutes compatibles avec la GPL-3.0-or-later retenue pour le Control Center |

### 2.4 Bonnes pratiques à généraliser

- **Helper root séparé et minimal** (glf-scx) : binaire distinct installé dans `libexec`, non enveloppé par `wrapGApps` pour que pkexec exécute exactement le chemin déclaré dans la policy, arguments validés contre une liste fermée, écriture atomique. C'est le modèle retenu pour le helper commun (§5.2).
- **Bibliothèque partagée entre l'UI et le helper** (glf-scx `lib.rs`) : format des données et validation définis une fois, utilisés des deux côtés.
- **Transaction et restauration via glf-update** (glf-customizer).
- **Domaine testable avec doublures des ports** (glfos-nix-samba).

### 2.5 Pratiques à corriger

- **Script bash dans `/tmp` exécuté en root** (samba, disk, firewall) : fenêtre TOCTOU, un autre processus de l'utilisateur peut modifier le script entre l'écriture et l'exécution.
- **`sudo` dans un émulateur de terminal** (disk, firewall) : dépend d'un terminal installé, aucun suivi d'erreur fiable dans l'application, expérience peu adaptée au grand public.
- **Écriture dans `hardware-configuration.nix`** (disk) : ce fichier est régénéré par `nixos-generate-config` ; les modifications peuvent être perdues.
- **Lecture du Nix par expressions régulières** (disk, firewall) : fragile dès que l'utilisateur modifie le fichier à la main.
- **Lecture du Nix par évaluation avec des arguments factices** (samba : `import samba.nix { config = {}; lib = {}; pkgs = {}; }`) : échoue dès que le module utilise `pkgs` ou `lib`, ce que fait justement `samba_setup.nix`.
- **Réinitialisation silencieuse en cas d'erreur de lecture** (samba) : si le fichier ne s'évalue pas, l'application copie une sauvegarde dans `/tmp` et repart d'une configuration **vide**. Le prochain enregistrement efface les réglages de l'utilisateur.
- **Fichier d'identifiants proposé dans `/etc/nixos`** (samba, texte d'exemple `/etc/nixos/smb-credentials`) : `/etc/nixos` est un flake de type chemin, entièrement copié dans `/nix/store` à chaque évaluation, donc **lisible par tous les utilisateurs**. Un mot de passe placé là fuite dans le store.

---

## 3. Vision produit

### 3.1 Fenêtre principale

Calquée sur les Paramètres de GNOME :

```
┌──────────────────────┬─────────────────────────────────────────────┐
│ 🔍 Rechercher         │  Pare-feu                          [≡]      │
├──────────────────────┤─────────────────────────────────────────────┤
│ SYSTÈME              │                                             │
│   Personnalisation   │   (contenu du panneau)                      │
│   Utilisateurs       │                                             │
│   À propos           │                                             │
│ RÉSEAU               │                                             │
│ ● Pare-feu           │                                             │
│   Partages réseau    │                                             │
│ MATÉRIEL             │                                             │
│   Disques            │                                             │
│   Processeur         │                                             │
├──────────────────────┴─────────────────────────────────────────────┤
│ 3 modifications en attente      [Voir]  [Annuler]  [Appliquer]     │
└────────────────────────────────────────────────────────────────────┘
```

- `AdwNavigationSplitView` : barre latérale (liste de panneaux groupés) + contenu ; repli en navigation simple sur fenêtre étroite.
- Chaque panneau utilise `AdwNavigationView` pour ses sous-pages (ajout/édition), comme nix-samba.
- Recherche dans la barre latérale par titre et mots-clés de panneau.
- Les panneaux modifiés portent une pastille dans la barre latérale.

### 3.2 Panneaux v1

| Panneau | Groupe | Origine | Contenu |
|---|---|---|---|
| Personnalisation | Système | glf-customizer | Profil, modules `glf.features.*` par groupe et par application, bureau, canal main/testing, mode avancé |
| Utilisateurs | Système | glf-customizer (mode avancé) | Comptes humains : création, modification, suppression, groupes |
| À propos | Système | glf-customizer (mode avancé) + nouveau | Nom de la machine, version GLF OS, canal, génération courante |
| Pare-feu | Réseau | nix-firewall-mngt | Activation, règles, presets, interfaces de confiance |
| Partages réseau | Réseau | glfos-nix-samba | Onglets « Partages distants » / « Partages locaux », fichiers d'identifiants, découverte réseau |
| Disques | Matériel | nix-disk | Points de montage, formatage, partitions manquantes |
| Processeur | Matériel | glf-scx | Ordonnanceur sched-ext en cours, mode, ordonnanceur au démarrage |

La découpe de glf-customizer en trois panneaux est une proposition (voir §11) : elle rapproche l'application des Paramètres de GNOME, où utilisateurs et nom de la machine ont leur propre entrée.

### 3.3 Modifications en attente et application globale

Principe central : **les modifications de tous les panneaux s'accumulent en mémoire, puis sont appliquées ensemble.**

1. Chaque panneau garde son état modifié en mémoire (comme le `_need_to_save` de nix-samba).
2. Une barre d'action globale affiche le nombre de modifications en attente et les boutons **Voir**, **Annuler**, **Appliquer**.
3. **Voir** ouvre un résumé par panneau (liste des changements lisibles, et en option le diff des fichiers Nix générés).
4. **Appliquer** :
   - valide tous les panneaux (une erreur bloque l'application et renvoie au panneau fautif) ;
   - demande **une seule** authentification polkit ;
   - écrit tous les fichiers en une transaction ;
   - lance **une seule** reconstruction ;
   - affiche le journal en direct dans un dialogue non fermable tant que la reconstruction tourne ;
   - à la fin : succès (proposition de redémarrage si le mode est `boot`), ou échec avec restauration et message clair.
5. Fermer la fenêtre avec des modifications en attente demande confirmation.
6. Après un succès, chaque panneau relit son état depuis le système.

**Réglages immédiats.** Certains réglages ne touchent pas la configuration NixOS et s'appliquent sur-le-champ, comme dans les Paramètres de GNOME : l'ordonnanceur CPU (glf-scx) agit en direct sur `scx_loader`. Ces réglages ne passent pas par la barre d'attente ; le panneau les applique au clic et affiche l'état réel relu depuis le service. Un panneau peut mélanger les deux types ; l'interface rend la différence visible (réglage immédiat sans bouton Appliquer, réglage différé marqué « en attente »).

### 3.4 Lancement direct d'un panneau

- `glfos-control-center --panel <id>` ouvre directement un panneau (ex. `--panel firewall`).
- Un fichier `.desktop` par panneau, généré à partir de son descripteur (§4.7), sert à ouvrir un panneau directement (`--panel <id>`). Il est caché du menu (`NoDisplay=true`) : une seule icône, celle du Centre de contrôle, apparaît dans les applications ; les mots-clés des panneaux (pare-feu, disques…) sont repris dans son `.desktop` pour la recherche du bureau.
- Pendant la transition, les anciens noms de binaires (`nix-firewall-mngt`, `nix-disk`, `glf-customizer`, `glfos-nix-samba`) peuvent être fournis comme alias qui ouvrent le panneau correspondant.

---

## 4. Architecture logicielle

### 4.1 Principes (repris de glfos-nix-samba)

| Concept nix-samba (Python) | Équivalent Rust |
|---|---|
| `domain/entity/` | `struct`/`enum` du domaine, sans dépendance GTK ni E/S |
| `domain/contract/` (classes abstraites) | `trait` (ports) définis dans le domaine |
| `domain/repository/` | dépôt en mémoire de l'état modifiable, chargé paresseusement |
| `domain/*_domain.py` | cas d'usage (services du domaine) qui reçoivent les ports par injection |
| `infrastructure/api/` | adaptateurs qui implémentent les traits (fichiers, `nix`, commandes système) |
| `infrastructure/ui/` | pages GTK/Adw qui n'appellent que les cas d'usage |
| injection par constructeur dans `main.py` | racine de composition dans le binaire principal |

**Règle de dépendance** : `ui → usecase → domain ← infrastructure`. Les cas d'usage (`usecase/`) jouent le rôle de la couche application. Le domaine ne dépend d'aucune crate GTK, ne lit aucun fichier et ne lance aucun processus. La règle est vérifiée en CI (§4.7) :
- par la structure en crates, pour GTK (une crate `core` n'a pas `gtk4` dans son graphe de dépendances) ;
- par `clippy::disallowed_methods` / `disallowed_types` configurés sur `src/domain/`, pour `std::fs`, `std::process` et les adaptateurs. `std` n'étant pas une dépendance Cargo, la structure seule ne suffit pas.

### 4.2 Organisation en workspace Cargo

```
glfos-control-center/
├── Cargo.toml                      # workspace
├── crates/
│   ├── core/                       # glfos-core : domaine partagé
│   │   ├── entity/                 #   ChangeSet, ManagedFile, RebuildMode, Issue…
│   │   ├── contract/               #   traits des ports : FileSystem, NixEvaluator, NixFormatter,
│   │   │                           #   PrivilegedExecutor, SystemUsers, DesktopEnv, Clock…
│   │   └── usecase/                #   assemblage du plan d'application, validation globale
│   ├── panel-api/                  # glfos-panel-api : le « SDK » des panneaux (§4.3)
│   │                               #   traits PanelDescriptor, PanelBackend,
│   │                               #   PrivilegedHandler, Migration ; aucune dépendance GTK
│   │   └── view/                   # glfos-panel-view : partie GTK du contrat
│   │                               #   (PanelView, ViewContext), crate séparée
│   ├── panel-testkit/              # doublures des ports, harnais de fixtures, snapshots Nix
│   ├── nix/                        # glfos-nix : lecture/génération Nix, insertion d'import
│   ├── system/                     # glfos-system : adaptateurs système partagés
│   │                               #   (fichiers, nix eval, nixfmt, pkexec, glf-update, /etc/passwd)
│   ├── ui-kit/                     # glfos-ui-kit : widgets communs GTK/Adw
│   │                               #   (dialogue de reconstruction, barre d'attente, résumé,
│   │                               #   lignes de formulaire validées, toasts, erreurs)
│   ├── registry/                   # glfos-registry : liste des panneaux compilés (§4.7),
│   │   │                           #   seul point d'inscription ; registres sans GTK
│   │   └── views/                  # glfos-registry-views : registre des vues GTK, crate séparée
│   ├── helper/                     # glfos-control-center-helper : binaire privilégié, sans GTK
│   └── app/                        # glfos-control-center : binaire GTK, racine de composition
├── panels/                         # UN DOSSIER PAR PANNEAU, puis un module par fonctionnalité (§4.8)
│   ├── firewall/
│   │   ├── core/                   # glfos-panel-firewall : SANS GTK
│   │   │   ├── src/
│   │   │   │   ├── lib.rs          #   descripteur + PanelBackend : assemble les fonctionnalités
│   │   │   │   ├── rules/          #   fonctionnalité « règles »
│   │   │   │   │   ├── domain/     #     entity/, contract/, repository/, usecase/
│   │   │   │   │   └── infrastructure/
│   │   │   │   ├── presets/        #   fonctionnalité « presets »
│   │   │   │   ├── interfaces/     #   fonctionnalité « interfaces de confiance »
│   │   │   │   ├── shared/         #   ce qui sert à plusieurs fonctionnalités du panneau
│   │   │   │   ├── nix/            #   settings.json ↔ firewall.nix (générateur + lecteur)
│   │   │   │   ├── privileged.rs   #   actions root du panneau (PrivilegedHandler), si besoin
│   │   │   │   └── migration.rs    #   reprise des anciens formats (ex. firewall.nix de nfm)
│   │   │   └── tests/              #   tests par fonctionnalité, fixtures, snapshots du Nix généré
│   │   ├── ui/                     # glfos-panel-firewall-ui : pages GTK (PanelView)
│   │   │   └── src/{rules,presets,interfaces}/   # mêmes fonctionnalités, même découpage
│   │   ├── data/                   # icône, mots-clés, fragment .desktop
│   │   └── README.md               # rôle, fonctionnalités, fichiers gérés, actions root, mode de reconstruction
│   ├── disks/
│   ├── network-shares/
│   ├── customization/
│   ├── scheduler/
│   ├── users/
│   └── about/
├── xtask/                          # cargo xtask : new-panel, new-feature, check-architecture, i18n, desktop
├── data/                           # policy polkit, metainfo, icône de l'application
├── po/                             # un seul domaine gettext
└── docs/                           # dont ADDING_A_PANEL.md
```

**Deux crates par panneau, `core` et `ui`**, et non une crate avec une feature `gtk` : Cargo unifie les features dans un même build, et le helper root se retrouverait lié à GTK dès que l'application et lui sont compilés ensemble. Avec deux crates, le helper ne dépend que des `core`, et c'est vérifiable (§4.7). La même règle vaut pour le socle : la partie GTK du contrat (`glfos-panel-view`) et le registre des vues (`glfos-registry-views`) sont des crates séparées de `glfos-panel-api` et de `glfos-registry`, et non des features `gtk` (constaté : avec une feature, le helper construit avec le workspace était lié à libgtk-4 et libadwaita).

### 4.3 Contrat d'un panneau (`panel-api`)

Le contrat est découpé selon les couches, pour que chaque partie soit utilisable là où elle sert : l'UI dans l'application, le métier dans les tests et dans le helper. La partie GTK (`PanelView`, `ViewContext`) est dans la crate `glfos-panel-view` ; tout le reste est dans `glfos-panel-api`, sans GTK (§4.2).

```rust
/// Métadonnées statiques : barre latérale, recherche, .desktop, liste blanche du helper.
pub struct PanelDescriptor {
    pub id: &'static str,                    // "firewall" = nom du dossier GLF-Apps/<id>/
    pub title: &'static str,                 // msgid gettext
    pub icon_name: &'static str,
    pub group: PanelGroup,                   // System | Network | Hardware
    pub order: u16,                          // position dans le groupe
    pub keywords: &'static [&'static str],   // msgids gettext
    pub managed_files: &'static [&'static str], // fichiers sous GLF-Apps/<id>/ (§4.6)
    pub legacy_files: &'static [&'static str],  // anciens fichiers (relatifs à /etc/nixos) que les
                                             // migrations du panneau peuvent supprimer ou modifier :
                                             // liste blanche « migration » du helper (§4.6, §5.2)
    pub data_version: u32,                   // version du format des fichiers générés
}

/// Métier du panneau, sans GTK : testable seul, utilisable par le helper.
/// Vit sur le thread GTK (Rc<RefCell<…>>) : aucune E/S dans ses méthodes,
/// sauf via la tâche de chargement, exécutée hors du thread GTK.
pub trait PanelBackend {
    fn descriptor(&self) -> &'static PanelDescriptor;

    /// Tâche de lecture (fichiers, lsblk, D-Bus…) : `Send`, exécutée par un
    /// thread de travail. Elle ne touche pas au backend et renvoie des données.
    fn load_job(&self) -> LoadJob;            // Box<dyn FnOnce() -> Result<Loaded, PanelError> + Send>
    /// Intègre le résultat sur le thread GTK : état courant, disponibilité, prérequis.
    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError>;
    /// Reçoit l'erreur de la tâche de chargement : le panneau passe en `Degraded`,
    /// jamais dans un état vide. Méthode requise, sans implémentation par défaut.
    fn on_load_failed(&mut self, error: PanelError);

    fn availability(&self) -> Availability;  // Available | Hidden(raison) | Degraded(Vec<Issue>)
    fn health(&self) -> Vec<Issue>;          // prérequis manquants, calculés au chargement

    fn has_pending_changes(&self) -> bool;
    fn pending_summary(&self) -> Vec<ChangeDescription>;
    fn validate(&self) -> Result<(), Vec<ValidationError>>;
    fn contribution(&self) -> Result<Contribution, PanelError>; // §4.4
    fn discard(&mut self);                   // revient à l'état chargé, sans E/S

    fn migrations(&self) -> Vec<Box<dyn Migration>> { vec![] } // reprise d'anciens formats
}

/// Interface GTK du panneau (crate `ui`), construite à la première ouverture.
/// Définie dans la crate séparée `glfos-panel-view` (§4.2), pas dans `glfos-panel-api`.
pub trait PanelView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget; // ctx : backend partagé, toasts, navigation
    fn refresh(&self);                                  // après on_loaded()
}

/// Actions root propres au panneau, exécutées par le helper (§5.2).
pub trait PrivilegedHandler: Send + Sync {
    fn panel_id(&self) -> &'static str;
    /// Désérialise ET valide l'action : tout ce qui n'est pas reconnu est refusé.
    fn parse(&self, action: &serde_json::Value, secrets: &SecretStore)
        -> Result<Box<dyn PrivilegedAction>, Refusal>;
}

pub trait PrivilegedAction {
    fn describe(&self) -> String;            // ligne du journal
    fn phase(&self) -> Phase;                // BeforeRebuild | AfterRebuild | Immediate
    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError>;
}
```

- La fenêtre principale ne connaît que ces traits : aucun code propre à un panneau dans `crates/app`.
- Le backend est partagé entre la vue et la fenêtre par un `Rc<RefCell<…>>` dans `ViewContext` ; la vue n'appelle que les cas d'usage du backend, jamais les adaptateurs.
- Le chargement est toujours asynchrone : la fenêtre lance `load_job()` sur un thread de travail (`gio::spawn_blocking`), affiche un état « chargement » dans le panneau, puis appelle `on_loaded()`, ou `on_load_failed()` si la tâche a échoué. Le rechargement après application passe par le même chemin. Le thread GTK n'est jamais bloqué (§7).
- Une erreur de lecture **n'est jamais remplacée par un état vide** (contrairement à nix-samba aujourd'hui, §2.5) : le panneau passe en `Degraded`, affiche l'erreur et refuse de produire une contribution tant que la lecture n'a pas réussi.
- Un panneau sans actions root (cas le plus courant) n'implémente pas `PrivilegedHandler`.
- Un panneau à réglages immédiats (Processeur) ne renvoie jamais de `Contribution` en attente et applique ses changements via ses propres ports (D-Bus, ou action `Immediate` du helper).

### 4.4 Contribution d'un panneau

```rust
pub struct Contribution {
    /// Opérations sur fichiers : écriture complète d'un fichier géré
    /// (customConfig/GLF-Apps/<id>/, limités à descriptor.managed_files),
    /// régions gérées de customized.nix (Personnalisation), ou opérations de
    /// migration (§4.6). Chaque opération porte l'empreinte du fichier tel
    /// qu'il a été lu, pour détecter une modification concurrente (§5.8).
    pub files: Vec<FileOp>,               // Write | Delete | EditRegion | AddImport | RemoveImport | RemoveBlock
    /// Actions root du panneau, sérialisées ; le helper les confie au
    /// PrivilegedHandler du même panneau, qui les revalide.
    pub actions: Vec<serde_json::Value>,
    /// Mode de reconstruction minimal requis.
    pub rebuild: RebuildMode,             // None | Switch | Boot
    /// Secrets saisis dans le panneau et référencés par ses actions (par
    /// identifiant). Jamais sérialisés dans le plan : ils le suivent sur
    /// l'entrée standard du helper (§5.2, docs/protocol/secrets.md).
    /// Effacés de la mémoire après usage, absents de Debug et des journaux.
    pub secrets: Vec<Secret>,
}
```

Exemples d'actions définies **dans les panneaux** et non dans un type central :

| Panneau | Actions |
|---|---|
| network-shares | `SetSambaPassword`, `RemoveSambaAccount`, `WriteCredentialsFile` |
| users | `SetUserPasswordHash`, `DeleteHome` |
| disks | `FormatDisk` (immédiate) |
| scheduler | `SetBootScheduler`, `ClearBootScheduler` (immédiates) |

Le helper reste **fermé** : il n'exécute que le code des `PrivilegedHandler` compilés avec lui, après validation par le handler du panneau qui a émis l'action. Ajouter une action ne demande aucune modification du helper ni de la policy polkit.

### 4.5 Fichiers Nix : lecture et génération

Une seule bibliothèque, `crates/nix`, remplace les quatre approches :

- **Source de vérité : un fichier de données par panneau** (proposition, §11). Chaque panneau écrit `GLF-Apps/<id>/settings.json`, désérialisé avec `serde` et versionné (`data_version`). Le module `.nix` du même dossier est **généré** depuis ces données. Cela règle plusieurs problèmes :
  - la relecture ne demande plus d'évaluer du Nix : pas d'arguments factices qui échouent dès qu'un module utilise `pkgs` (§2.5), pas de dépendance à `nix` dans l'interface, lecture instantanée ;
  - les métadonnées qui n'ont pas de sens en Nix (ex. noms de règles du pare-feu, aujourd'hui en commentaires `# nfm:`) ont leur place naturelle ;
  - une modification à la main du `.nix` est détectée et reprise, grâce à l'empreinte enregistrée dans le JSON (ci-dessous).

#### Empreinte du `.nix` dans `settings.json` : faut-il relire le `.nix` ?

À chaque écriture, le helper enregistre dans `settings.json` l'empreinte SHA-256 de chaque `.nix` généré, calculée sur les octets exacts écrits :

```json
{
  "panel": "firewall",
  "data_version": 1,
  "generated": {
    "firewall.nix": { "sha256": "9f2c…", "generator": "glfos-control-center 1.0.0" }
  },
  "settings": {
    "rules":      { "enable": true, "items": [ … ] },
    "presets":    { "applied": [ … ] },
    "interfaces": { "trusted": [ … ] }
  }
}
```

`settings` contient une section par fonctionnalité du panneau (§4.8).

Au chargement, le panneau calcule l'empreinte du `.nix` présent et la compare à celle du JSON :

| Situation | Lecture | Comportement |
|---|---|---|
| Empreinte identique | JSON seul | Cas normal : le `.nix` n'est pas relu, chargement instantané |
| Empreinte différente (`.nix` modifié à la main) | **Relecture du `.nix`** par le lecteur Nix du panneau (arbre syntaxique, le même que pour la migration) | Les modifications reconnues sont reprises dans le modèle et signalées (« modifications manuelles reprises dans firewall.nix », avec le diff). À la prochaine application, le `.nix` est régénéré dans sa forme canonique et le JSON mis à jour |
| Empreinte différente et `.nix` non reconnu (structure inconnue, ajout hors modèle) | Échec de la relecture | Panneau en `Degraded` avec le diff. L'utilisateur choisit : garder son fichier (panneau en lecture seule, rien n'est écrasé) ou revenir aux données du JSON après confirmation. Les ajouts libres ont leur place dans `customConfig/default.nix`, ce que le message indique |
| `.nix` présent, JSON absent | Relecture du `.nix` | Même chemin que la migration depuis une ancienne application (version 0) |
| JSON présent, `.nix` absent | JSON seul | `.nix` régénéré à la prochaine application, signalé dans le résumé |
| JSON illisible, ou `data_version` plus récente que l'application | Aucune | Panneau en `Degraded`, rien n'est écrit : un JSON d'une version future n'est jamais réécrit dans un format ancien (cas d'un retour arrière) |

- L'en-tête des `.nix` générés indique donc : « Généré par GLF OS Control Center depuis settings.json. Les modifications à la main sont reprises si possible ; pour des réglages libres, utiliser customConfig/default.nix. »
- La même empreinte sert à détecter une modification concurrente entre la lecture et l'application (§5.8).
- Chaque panneau qui génère du Nix fournit donc un lecteur de ses propres `.nix` : il sert à la fois à la migration et à la reprise des modifications à la main. Le test « génération → lecture → mêmes données » de la suite commune (§8.2) garantit que ce lecteur comprend tout ce que le générateur produit.

- **Lecture des anciens fichiers** (migration, §4.6, et reprise des modifications à la main ci-dessus) : par l'arbre syntaxique (`rnix`) pour les fichiers dont la structure est connue (`firewall.nix`, blocs `fileSystems`), ou par `nix eval --json` avec les vrais `lib` et `pkgs` du système (`<nixpkgs>` de la génération courante) quand une évaluation est nécessaire. En cas d'échec, la migration de ce fichier est **refusée** et le fichier laissé en place : jamais de reprise sur une configuration vide.
- **Génération** : un constructeur d'expressions Nix typé (attrsets, listes, chaînes échappées) suivi de `nixfmt` si disponible. Aucune concaténation de chaînes avec des valeurs saisies par l'utilisateur sans échappement. La sortie est déterministe (ordre des clés stable) : même entrée, même fichier, octet pour octet, ce qui permet les snapshots et évite des reconstructions inutiles.
- **Validation** : `nix-instantiate --parse` sur chaque fichier généré avant l'application.
- **Modification partielle** de fichiers non gérés : `flake.nix` et `customized.nix` uniquement par région balisée, comme le fait glf-customizer, avec sauvegarde ; `customConfig/default.nix` uniquement pour la ligne d'import `./GLF-Apps` et le retrait des anciens imports (§4.6) ; `hardware-configuration.nix` uniquement pendant la migration, par retrait de blocs connus.
- **Attribut flake** : une seule fonction de détection de `nixosConfigurations.<nom>` (défaut `GLF-OS`), alignée sur celle de `glf-update`. Elle gère le nom entre guillemets, forme utilisée par GLF OS (`nixosConfigurations."GLF-OS"`).
- **Version du flake** : `flake.nix` commence par un en-tête `# GLF-FLAKE-SCHEMA: <n>` (2 sur un système actuel), géré par glf-os et glf-update. Le Control Center le lit pour vérifier qu'il connaît la structure du flake avant d'y toucher (seul cas : changement de canal, réécriture idempotente des URL `glf.url` et `glf-channels.url`, reprise de glf-customizer). Avec un schéma inconnu, il n'y écrit pas et signale qu'une mise à jour est nécessaire.
- **Arguments des modules générés** : le flake passe `inputs` et `pkgs-unstable` en `specialArgs`. Les modules de `GLF-Apps/` peuvent donc déclarer `{ config, lib, pkgs, pkgs-unstable, ... }:` ; ils s'en tiennent à `pkgs` sauf besoin réel, pour rester valides si glf-os change ces arguments.

### 4.6 Emplacement des fichiers générés : `customConfig/GLF-Apps/<application>/`

**Décision (équipe)** : chaque application, c'est-à-dire chaque panneau qui génère du Nix, écrit ses fichiers dans `/etc/nixos/customConfig/GLF-Apps/<application>/`.

- `GLF-Apps/` est une **zone réservée** à l'intérieur de `customConfig/` : entièrement générée par le Control Center. Chaque fichier y commence par un en-tête « Généré par GLF OS Control Center, ne pas modifier : utiliser customConfig/default.nix ». Dans le reste de `customConfig/`, le Control Center ne touche qu'à une seule ligne : l'import de `./GLF-Apps` dans `default.nix`.
- Un dossier par application garde les fichiers d'un même panneau ensemble et laisse de la place à de futurs panneaux sans collision de noms.
- Les noms de dossiers reprennent les identifiants de panneau (§4.3) : `firewall`, `network-shares`, `disks`.
- glf-customizer garde ses fichiers à la racine de `/etc/nixos` (`customized.nix`, `glf-customizer-state.nix`). Ils sont branchés par glf-os dans `flake.nix`, et leur format est nécessaire aux retours arrière vers une génération antérieure.
- L'utilisateur peut toujours compléter ou surcharger un réglage depuis `customConfig/default.nix` (avec `lib.mkForce` si besoin).

#### Branchement : qui importe `GLF-Apps/` ?

**Décision (équipe)** : **`customConfig/default.nix` importe `./GLF-Apps`**, sur une seule ligne. `customized.nix` n'est pas modifié.

- **Un seul import pour toutes les applications** : `GLF-Apps/default.nix` (généré) liste les modules qui existent après le plan d'application (un panneau sans fichier généré n'y figure pas ; un panneau ajouté plus tard y apparaît dès son premier fichier). Ajouter un panneau plus tard ne demande pas de retoucher `customConfig/default.nix`.
- **Visible pour l'utilisateur** : en ouvrant son `default.nix`, il voit d'où viennent les réglages des applications GLF.
- **Ligne repérable** : elle est ajoutée avec un commentaire qui l'identifie, ce qui permet de la retrouver de façon fiable.
- **Vérification à chaque ouverture** : comme `default.nix` appartient à l'utilisateur, la ligne peut disparaître. Le Control Center vérifie sa présence à chaque lancement (contrôle global du socle, hors panneaux : `core::usecase::check_wiring`), et à chaque application. Si elle manque, il la signale et la remet dans le même plan d'application, avec l'accord de l'utilisateur. Insertion idempotente : elle n'est jamais ajoutée deux fois.
- **Code commun** : cette vérification et cette insertion remplacent les deux implémentations actuelles (samba, firewall) par une seule, dans `crates/nix`.

#### Insertion de l'import dans `customConfig/default.nix`

Constat sur un système GLF OS installé : `flake.nix` charge `./configuration.nix`, `./customized.nix` et `glf.nixosModules.default` ; `configuration.nix` importe `./customConfig` (donc `customConfig/default.nix`), juste après `./hardware-configuration.nix`. Le `customConfig/default.nix` généré par l'installeur est une fonction (`{ lib, config, pkgs, pkgs-unstable, ... }:`), souvent avec un bloc `let … in`. Il renvoie un attrset **sans attribut `imports`**, se termine par le repère `# Add your custom configuration here ↓`, et l'utilisateur y ajoute ses paquets et options.

L'insertion travaille donc sur l'**arbre syntaxique** du fichier (crate `rnix`, ou `tree-sitter-nix`), jamais par expression régulière. Elle localise l'attrset renvoyé par la fonction, en traversant `let … in` s'il existe, puis applique l'un des trois cas :

| Situation | Action |
|---|---|
| L'attrset renvoyé a déjà `imports = [ … ];` (liste littérale) | Ajout de `./GLF-Apps` en tête de la liste |
| L'attrset renvoyé n'a pas d'`imports` (cas de l'installeur) | Ajout d'un attribut `imports` en première position de l'attrset |
| Autre structure : `imports` calculé (`++`, `lib.optional`…), corps en `lib.mkMerge`, fichier absent ou illisible | Pas de modification automatique : le Control Center affiche la ligne à ajouter à la main et bloque l'application des panneaux qui écrivent dans `GLF-Apps/` |

Résultat sur le fichier de l'installeur (seules les lignes marquées `+` sont ajoutées, tout le reste est conservé à l'octet près, commentaires compris) :

```nix
{ lib, config, pkgs, pkgs-unstable, ... }:

let
  …
in
{
+  # Applications GLF OS (pare-feu, partages, disques…), géré par GLF OS Control Center : ne pas retirer
+  imports = [ ./GLF-Apps ];
+
  environment.systemPackages = [ … ];
  …
  # Add your custom configuration here ↓
}
```

Le fichier modifié est ensuite validé par `nix-instantiate --parse` ; en cas d'échec, rien n'est écrit. Ces cas sont couverts par des tests sur fixtures : fichier de l'installeur, avec et sans `let … in`, avec `imports` existant, avec `imports` calculé.

#### Organisation cible

Légende : **[GARDÉ]** inchangé · **[MODIFIÉ]** modifié par le Control Center · **[MIGRÉ →]** contenu déplacé puis ancien fichier supprimé · **[SUPPRIMÉ]** retiré sans remplacement · **[NOUVEAU]** créé.

```
/etc/nixos/
├── flake.nix ........................ [GARDÉ]    charge configuration.nix + customized.nix (glf-os)
├── hardware-configuration.nix ....... [MODIFIÉ]   blocs fileSystems ajoutés par nix-disk
│                                                  → customConfig/GLF-Apps/disks/disks.nix
│                                                  (/, /boot, /nix, swap restent ici)
├── customized.nix ................... [GARDÉ]     régions glf-customizer (panneau Personnalisation)
├── glf-customizer-state.nix ......... [GARDÉ]     format conservé (retours arrière)
│
└── customConfig/
    ├── default.nix .................. [MODIFIÉ]   + import ./GLF-Apps (une ligne, vérifiée)
    │                                              − imports des anciennes applis (migration)
    ├── firewall.nix ................. [MIGRÉ →]   GLF-Apps/firewall/firewall.nix
    │                                              (commentaires « # nfm: » → données)
    ├── samba.nix .................... [MIGRÉ →]   GLF-Apps/network-shares/samba.nix
    ├── samba_setup.nix .............. [MIGRÉ →]   fusionné dans GLF-Apps/network-shares/samba.nix
    │                                              (cifs-utils + wrapper mount.cifs)
    ├── samba-server.nix ............. [MIGRÉ →]   GLF-Apps/network-shares/samba-server.nix
    ├── (autres fichiers utilisateur)  [GARDÉ]
    │
    └── GLF-Apps/ .................... [NOUVEAU]   zone réservée, entièrement générée
        ├── default.nix .............. [NOUVEAU]   liste des modules des applications
        ├── firewall/
        │   ├── settings.json ........ [NOUVEAU]   données du panneau (source de vérité, §4.5)
        │   └── firewall.nix ......... [NOUVEAU]   généré depuis settings.json
        ├── network-shares/
        │   ├── settings.json ........ [NOUVEAU]
        │   ├── samba.nix ............ [NOUVEAU]   client CIFS + prérequis (ex-samba_setup)
        │   └── samba-server.nix ..... [NOUVEAU]   serveur Samba
        └── disks/
            ├── settings.json ........ [NOUVEAU]
            └── disks.nix ............ [NOUVEAU]   panneau Disques
```

**Droits et contenu de la zone** :
- GLF OS livre `customConfig/` en lecture seule (dossier `0555`, fichiers `0444`, propriétaire root). `GLF-Apps/` suit la même convention : seul le helper y écrit, en root.
- `/etc/nixos` est un flake de type chemin, copié en entier dans `/nix/store` (lisible par tous) à chaque évaluation. On n'y met donc **ni secret, ni sauvegarde, ni journal** :
  - les sauvegardes vont dans `/var/lib/glfos-control-center/backups/` (`0700`, rotation sur les 10 dernières applications) ;
  - les secrets restent sur l'entrée standard du helper, puis dans les emplacements prévus par chaque service (`/var/lib/…`, `0600`).
- Si `/etc/nixos` devient un dépôt git (ce n'est pas le cas sur un système actuel), un flake ignore les fichiers non suivis. Le helper le détecte (présence de `.git`) et ajoute les nouveaux fichiers à l'index, ou refuse d'appliquer avec un message explicite.

#### Chaîne des imports

```
flake.nix                                               (inchangé)
│  nixosConfigurations."GLF-OS" = nixpkgs.lib.nixosSystem {
│    modules = [ ./configuration.nix ./customized.nix glf.nixosModules.default ];
│    specialArgs = { inherit inputs; pkgs-unstable = …; };
│  };
│
├──▶ glf.nixosModules.default                           (modules GLF OS, dépôt glf-os)
│
├──▶ customized.nix                                     (inchangé)
│      # >>> glf-customizer managed >>>   …
│      # >>> glf-customizer persistent >>> …
│
└──▶ configuration.nix                                  (inchangé)
       imports = [ ./hardware-configuration.nix ./customConfig ];
       │
       └──▶ customConfig/default.nix
              imports = [                ← attribut créé s'il n'existe pas
                ./GLF-Apps               ← AJOUTÉ (seul ajout, vérifié à chaque lancement)
                ./firewall.nix           ← RETIRÉ (migration)
                ./samba.nix              ← RETIRÉ (migration)
                ./samba_setup.nix        ← RETIRÉ (migration)
                ./samba-server.nix       ← RETIRÉ (migration)
                …imports de l'utilisateur   (inchangés)
              ];
              │
              └──▶ customConfig/GLF-Apps/default.nix   (généré)
                     imports = [
                       ./firewall/firewall.nix
                       ./network-shares/samba.nix
                       ./network-shares/samba-server.nix
                       ./disks/disks.nix
                     ];
```

- `GLF-Apps/default.nix` est régénéré à chaque application à partir du registre des panneaux (§4.7). Il liste les fichiers de **tous** les panneaux compilés, toujours générés, éventuellement vides (`{ }`). Un nouveau panneau y apparaît sans modification ailleurs, et il n'y a pas d'import conditionnel à gérer.
- Le Control Center compte sur l'import de `./customConfig` par `configuration.nix`, constaté sur un système installé. Il le vérifie au lancement et le signale s'il manque.

#### Fichiers hors `/etc/nixos`

| Fichier | Statut | Remarque |
|---|---|---|
| `/etc/glf/customizer/catalog.json`, `advanced.json` | GARDÉ | Fournis par glf-os, lecture seule |
| `/var/lib/glf-customizer/accounts/` | GARDÉ | Empreintes des mots de passe, écrites par le helper |
| `/var/lib/nix-samba/pending-passwords/` | GARDÉ | Lu par le service `nix-samba-pending-passwords` |
| `/var/lib/glf-scx/config.toml` | GARDÉ | Lu par `scx_loader` (§11) |
| Fichiers d'identifiants Samba | GARDÉ, ou DÉPLACÉ | Chemins choisis par l'utilisateur ; s'ils sont sous `/etc/nixos`, déplacement proposé vers `/etc/samba/credentials/` (fuite dans le store, §2.5) |
| `~/.config/gtk-3.0/bookmarks`, `~/.local/share/user-places.xbel` | GARDÉ | Signets, côté utilisateur |
| `~/.config/nix-firewall-mngt/theme.conf` | SUPPRIMÉ | Le Control Center suit le thème du système |
| `/run/glf-customizer/apply-*` | RÉUTILISÉ | Dossier préparé passé à glf-update 1.5.0, seule racine qu'il accepte (§5.5) |

#### Migration

Faite une seule fois, à la première application depuis le Control Center, dans la transaction du helper (§5.1) :

1. **Détection** : présence d'un des anciens fichiers de `customConfig/`, d'un de leurs imports dans `customConfig/default.nix`, ou de `fileSystems` hors `/`, `/boot`, `/nix` dans `hardware-configuration.nix`.
2. **Lecture** des anciens fichiers par les panneaux concernés (formats des applications d'origine), puis génération des nouveaux modules dans `customConfig/GLF-Apps/`.
3. **Mise à jour des imports** dans `customConfig/default.nix`, ligne par ligne, sans toucher au reste du fichier : ajout de `./GLF-Apps` et retrait des anciens imports. Le retrait est **obligatoire** : les anciens fichiers et les nouveaux n'ont pas le même chemin, donc la déduplication des modules ne joue pas. `fileSystems` et `services.samba` seraient définis deux fois et la reconstruction échouerait.
4. **Suppression** des anciens fichiers de `customConfig/` et retrait des blocs migrés de `hardware-configuration.nix`, avec sauvegarde dans `/var/lib/glfos-control-center/backups/`. Une migration est **idempotente** : relancée sur un système déjà migré, elle ne produit aucune opération.
5. **Résumé avant application** : la migration y est listée fichier par fichier. Pour `hardware-configuration.nix`, rien ne distingue les montages ajoutés par nix-disk de ceux écrits par `nixos-generate-config` : tous les `fileSystems` sauf `/`, `/boot`, `/nix` (et le swap) sont proposés à la migration, chacun **décochable** par l'utilisateur.
6. **Retour arrière** : la génération précédente reste démarrable. Si la reconstruction échoue, glf-update restaure ses fichiers (`customized.nix`, état, flake) et le helper restaure les siens (`customConfig/`, `hardware-configuration.nix`, anciens fichiers migrés) depuis ses sauvegardes.

Les marqueurs de régions de `customized.nix` (`glf-customizer managed` / `persistent`) sont conservés tels quels pour rester compatibles avec les systèmes installés et avec glf-update.

### 4.7 Modularité : ajouter un panneau

Objectif : **ajouter un panneau ne touche ni à la fenêtre principale, ni au helper, ni au pipeline d'application, ni à la policy polkit, ni à `customConfig/default.nix`**. Tout ce qui est commun est fourni par les crates partagées ; un panneau n'écrit que son métier, son générateur Nix et ses pages.

#### Inscription

Un seul point d'inscription, explicite et lisible, plutôt qu'un enregistrement automatique à l'édition de liens (`inventory`, `linkme`), plus magique et plus difficile à déboguer :

```rust
// crates/registry/src/panels.rs
glfos_panels! {
    // id               crate core                     crate ui
    customization => glfos_panel_customization, glfos_panel_customization_ui;
    users         => glfos_panel_users,         glfos_panel_users_ui;
    about         => glfos_panel_about,         glfos_panel_about_ui;
    firewall      => glfos_panel_firewall,      glfos_panel_firewall_ui;
    network_shares=> glfos_panel_network_shares,glfos_panel_network_shares_ui;
    disks         => glfos_panel_disks,         glfos_panel_disks_ui;
    scheduler     => glfos_panel_scheduler,     glfos_panel_scheduler_ui;
}
```

La macro produit deux registres :
- `registry::backends()` et `registry::handlers()`, **sans GTK**, utilisés par le helper ;
- `views()`, dans la crate séparée `glfos-registry-views` (GTK, §4.2), utilisé par l'application.

La liste unique est `crates/registry/src/panels.rs`, incluse par les deux crates. Chaque ligne y est conditionnée par la feature du panneau (`#[cfg(feature = "<id>")]`). Le croquis ci-dessus omet cet attribut.

Chaque panneau est aussi une feature Cargo de `registry` et de `registry-views`, activée par défaut. Une variante de GLF OS peut ainsi exclure un panneau à la compilation. À l'exécution, `availability()` masque un panneau dont le service est absent (ex. Processeur sans `scx_loader`).

#### Ce qui découle automatiquement du registre

| Élément | Source | Mécanisme |
|---|---|---|
| Entrée de la barre latérale, groupe, ordre, recherche | `PanelDescriptor` | Lu par `crates/app` au démarrage |
| `customConfig/GLF-Apps/default.nix` | `managed_files` de tous les panneaux | Régénéré à chaque application ; un nouveau panneau y apparaît sans autre changement |
| Liste blanche des fichiers du helper | `managed_files` (et `legacy_files`, pour la migration seulement) | Calculée par le helper à partir du même registre |
| Actions root acceptées | `registry::handlers()` | Distribution par `panel_id`, validation par le handler |
| Fichier `.desktop` par panneau, `--panel <id>` | `PanelDescriptor` + `panels/<id>/data/` | Généré au build (`cargo xtask desktop`) |
| Chaînes à traduire | sources de `panels/*/` | `po/POTFILES` généré (`cargo xtask i18n`) |
| Migrations des anciens formats | `migrations()` | Exécutées par le pipeline commun, listées dans le résumé |

#### Création d'un panneau

`cargo xtask new-panel <id> --group network` génère un squelette compilable et testé :

```
panels/<id>/
├── core/   (Cargo.toml, descriptor, lib.rs d'assemblage, une première fonctionnalité `global/` avec domain/ et infrastructure/, nix/, test de fumée)
├── ui/     (page d'accueil du panneau + page de la fonctionnalité `global/`, branchées sur le backend)
├── data/   (icône provisoire, mots-clés)
└── README.md
```

La première fonctionnalité s'appelle `global/` et non `main/` : un module `main` déclenche le lint rustc `special_module_name`, et Cargo prendrait `ui/src/main.rs` pour un binaire. Le panneau la renomme ou la découpe ensuite selon §4.8.

…et ajoute la ligne correspondante dans `crates/registry` et les dépendances du workspace. Il reste à écrire :
1. les fonctionnalités, une par module (§4.8) : entités et cas d'usage dans `core/src/<fonctionnalité>/domain/` ;
2. la génération et la lecture du Nix (`core/src/nix/`), avec snapshots ;
3. les pages (`ui/src/<fonctionnalité>/`), avec les widgets de `ui-kit` ;
4. si besoin, un `PrivilegedHandler` et des migrations.

Le guide `docs/ADDING_A_PANEL.md` décrit ces étapes et sert de liste de vérification de revue : README rempli, fichiers gérés déclarés, tests verts, chaînes traduisibles, captures avec données factices.

#### Garde-fous d'architecture (CI)

`cargo xtask check-architecture` lit `cargo metadata` et échoue si :
- une crate `panels/*/core`, `core`, `panel-api`, `registry`, `nix` ou `helper` dépend de `gtk4`/`libadwaita`, directement ou non (sont des crates GTK : `panel-view`, `registry-views`, `ui-kit`, `app` et les crates `ui`) ;
- un panneau dépend d'un autre panneau (les besoins communs remontent dans `crates/`) ;
- une crate `ui` est utilisée par autre chose que `registry-views` ;
- une fonctionnalité d'un panneau importe les internes d'une autre fonctionnalité au lieu de passer par `shared/` (§4.8) ;
- le domaine d'une fonctionnalité (`src/<fonctionnalité>/domain/`) importe `std::process`, `std::fs` ou un adaptateur (vérification par `clippy::disallowed_methods`/`disallowed_types` configurés par crate).

#### Évolution des formats

- Chaque fichier généré commence par un en-tête `# glfos-control-center: panel=<id> version=<data_version>`.
- Quand un panneau change son format, il incrémente `data_version` et fournit une `Migration` depuis la version précédente. Le pipeline l'applique comme les migrations depuis les anciennes applications (§4.6) : même mécanisme, même résumé, même retour arrière.
- La reprise des fichiers des anciennes applications n'est donc pas un cas particulier : c'est la migration « version 0 » de chaque panneau.

#### Stabilité du contrat

- `panel-api` est la seule interface entre les panneaux et le reste. Ses changements sont rares, documentés dans `CHANGELOG`, et appliqués à tous les panneaux dans le même commit (monorepo).
- Les méthodes ajoutées au contrat ont une implémentation par défaut quand c'est possible, pour ne pas obliger à modifier chaque panneau.

### 4.8 Organisation interne d'un panneau : par fonctionnalité

Objectif : **faire évoluer une fonctionnalité d'un panneau sans toucher aux autres**, et retrouver tout son code au même endroit. Le découpage par couches (domaine, infrastructure, interface) se fait **à l'intérieur** de chaque fonctionnalité, et non au niveau du panneau. On évite ainsi les gros dossiers `domain/` et `ui/` où toutes les fonctionnalités se mélangent, comme dans `window.rs` de glf-customizer (~720 lignes) ou de nix-disk.

#### Découpage cible des panneaux v1

| Panneau | Fonctionnalités (un module chacune, dans `core` et dans `ui`) |
|---|---|
| firewall | `rules`, `presets`, `interfaces` |
| network-shares | `remote` (partages distants), `local` (serveur Samba), `credentials`, `discovery` (mDNS, liste des partages), `bookmarks` (signets, raccourcis bureau), `requirements` (cifs-utils, wrapper) |
| disks | `mounts`, `format`, `missing` (partitions absentes), `inventory` (lsblk) |
| customization | `profile`, `modules`, `desktop`, `channel`, `advanced` |
| users | `accounts`, `groups`, `home` (garde-fous de suppression) |
| scheduler | `live` (scx_loader, D-Bus), `boot` (ordonnanceur au démarrage) |
| about | `hostname`, `system-info` |

#### Règles

- **Une fonctionnalité = un module** dans `core/src/<fonctionnalité>/`, avec ses propres `domain/` et `infrastructure/`, et un module du même nom dans `ui/src/<fonctionnalité>/`. Ses tests sont dans `core/tests/<fonctionnalité>/`.
- **Pas d'accès direct entre fonctionnalités** : une fonctionnalité n'importe pas les internes d'une autre. Ce qui est partagé dans le panneau va dans `shared/` (ex. entité `SambaUser` utilisée par `local` et `credentials`). Ce qui est partagé entre panneaux remonte dans `crates/`. Vérifié par `check-architecture` (règles de visibilité `pub(crate)` + `clippy::disallowed_*` par module).
- **`lib.rs` assemble** : il construit les fonctionnalités, implémente `PanelBackend` en déléguant (`has_pending_changes` = OU des fonctionnalités, `contribution` = fusion de leurs contributions, `validate` = union des erreurs), et produit `settings.json` en regroupant leurs sections. Ce fichier reste court ; il ne contient pas de logique métier.
- **Une section de `settings.json` par fonctionnalité** (`{"rules": …, "presets": …, "interfaces": …}`) : une fonctionnalité fait évoluer son format sans toucher aux autres, avec sa propre migration dans le `data_version` du panneau.
- **Pages** : chaque fonctionnalité fournit ses pages (`AdwPreferencesGroup` ou page poussée dans l'`AdwNavigationView` du panneau). La page d'accueil du panneau ne fait que les disposer.
- **Taille** : un fichier qui dépasse ~400 lignes, ou une fonctionnalité qui en couvre plusieurs, est découpé à la revue.

#### Faire évoluer une fonctionnalité existante

Exemple : ajouter la limitation par adresse IP source aux règles du pare-feu.
1. `firewall/core/src/rules/domain/` : champ dans l'entité, règle de validation, test unitaire.
2. `firewall/core/src/nix/` : génération et lecture du nouveau champ, snapshot mis à jour (visible en revue).
3. `firewall/core/src/migration.rs` : si le format de `settings.json` change, `data_version` + 1 et migration depuis la version précédente.
4. `firewall/ui/src/rules/` : la ligne de saisie dans la page d'édition de règle.

Rien d'autre ne change : ni les autres fonctionnalités du panneau, ni les autres panneaux, ni le socle.

#### Ajouter une fonctionnalité à un panneau

`cargo xtask new-feature <panneau> <fonctionnalité>` crée les modules `core/src/<fonctionnalité>/` et `ui/src/<fonctionnalité>/` avec un test de fumée, et les déclare dans `lib.rs` et dans la page d'accueil du panneau.

#### Fonctionnalité ou nouveau panneau ?

| Créer un **nouveau panneau** quand… | Ajouter une **fonctionnalité** à un panneau existant quand… |
|---|---|
| Il s'agit d'un autre élément du système, que l'utilisateur cherche sous son propre nom (ex. « Imprimantes », « Bluetooth », « Sauvegardes ») | Il s'agit d'un aspect d'un élément déjà couvert (ex. « limitation par IP » pour le pare-feu) |
| Il produit ses propres fichiers Nix ou pilote un autre service | Il écrit dans les mêmes fichiers que le panneau |
| Il peut être absent sur certaines machines (`availability`) indépendamment des autres | Il n'a de sens qu'avec le reste du panneau |

Exemples de futurs panneaux, chacun ajouté sans toucher au socle (§4.7) : Imprimantes (`services.printing`), Bluetooth, Sauvegardes, Mises à jour (réglages de `glf.autoUpgrade`, qui figurent aujourd'hui en commentaires dans `customConfig/default.nix`), Virtualisation, Manettes.

---

## 5. Pipeline d'application centralisé

C'est la pièce maîtresse du chantier : il remplace les mécanismes d'élévation et de reconstruction de §2.2.

### 5.1 Séquence

**Décision (équipe)** : glf-update est utilisé **tel quel** (1.5.0), sans modification. Le Control Center gère lui-même la transaction de ses propres fichiers, et confie à glf-update la reconstruction et la transaction des fichiers que glf-update connaît.

```
UI (utilisateur)                         Helper (root, via pkexec)              glf-update 1.5.0
────────────────                         ─────────────────────────              ────────────────
1. collecte les Contribution
2. fusionne → ApplyPlan
   (opérations sur fichiers, actions, mode)
3. valide (nix-instantiate --parse)
4. glf-update en cours ? (§5.9)
   oui → attendre sa fin, puis 1-3
5. pkexec helper apply ──────────────▶ 6. lit le plan (JSON) et les
   plan JSON + secrets sur stdin           secrets sur stdin
                                        7. revalide tout (liste blanche,
                                           actions, empreintes, schéma)
                                        8. pré-évaluation sur une copie
                                           temporaire de /etc/nixos
                                        9. glf-update en cours ? (§5.9)
                                           oui → attend sa fin
                                        10. transaction du Control Center :
                                           sauvegarde + journal, puis
                                           écriture de customConfig/GLF-Apps/,
                                           customConfig/default.nix,
                                           migrations
                                        11. prépare /run/glf-customizer/
                                           apply-* (0700) avec customized.nix
                                           et glf-customizer-state.nix
                                           (modifiés, ou copiés à l'identique)
                                        12. ────────────────────────────────▶ 13. --apply-config --staged
                                                                                 [--switch]
                                                                                 verrou, transaction de
                                                                                 ses 5 fichiers, rebuild,
                                                                                 restauration si échec
                                        14. code 0 → valide sa transaction,
                                            actions post-rebuild
                                            code 1/2 → restaure ses fichiers
                                            code 75 → attend la fin, relance 12
15. affiche le flux ◀────────────────── événements JSON Lines sur stdout
16. succès / échec / redémarrage
```

- glf-update exige `customized.nix` et `glf-customizer-state.nix` dans le dossier préparé, et rien d'autre (sauf `flake.nix`). Le helper les fournit à chaque application : version modifiée si le panneau Personnalisation a des changements, sinon **copie à l'identique** des fichiers en place. La copie n'a aucun effet sur la configuration, et elle rend l'appel valide pour n'importe quel panneau. S'ils n'existent pas (système hors GLF OS), on passe en repli `nixos-rebuild`.
- La racine `/run/glf-customizer` est la seule acceptée par glf-update 1.5.0. Le helper l'utilise, en respectant ses conditions : dossier root, `0700`, enfant direct, sans lien.
- `customConfig/GLF-Apps/`, `customConfig/default.nix` et `hardware-configuration.nix` sont hors de la transaction de glf-update. Le helper les sauvegarde (`/var/lib/glfos-control-center/backups/`) et tient un journal (`/var/lib/glfos-control-center/journal.json`) : la transaction n'est validée qu'au code `0` de glf-update, et restaurée sinon.
- Mode : `--switch` si le plan est en `Switch`, rien sinon (`boot`, défaut de glf-update).

### 5.2 Helper privilégié

- Binaire séparé `glfos-control-center-helper`, **sans GTK** : surface minimale exécutée en root, aucune bibliothèque graphique chargée en root.
- Invoqué uniquement par `pkexec` avec un chemin absolu, déclaré dans une action polkit unique `org.glfos.control-center.apply` (`exec.path` = chemin du helper, `auth_admin_keep`).
- Entrée : plan sérialisé en JSON sur stdin, suivi des secrets. Jamais de fichier temporaire modifiable par l'utilisateur, jamais de script shell généré.
- Revalidation complète en root : le helper ne fait pas confiance à l'UI.
  - chemins de destination dans une **liste blanche** calculée à partir du registre compilé dans le helper (§4.7) : `customConfig/GLF-Apps/<id>/<fichier>` déclarés par `managed_files`, `GLF-Apps/default.nix`, `customized.nix`, `glf-customizer-state.nix`, `flake.nix` ; dans `customConfig/default.nix`, seulement l'ajout de la ligne `./GLF-Apps` et le retrait des anciens imports connus ; pour la seule migration (§4.6) : suppression des anciens fichiers connus de `customConfig/`, retrait de blocs `fileSystems` de `hardware-configuration.nix` ;
  - contenus Nix analysés (`--parse`) ;
  - actions confiées au `PrivilegedHandler` du panneau émetteur, qui les désérialise et les valide (noms d'utilisateur, périphériques bloc existants et non montés en `/`, `/boot`, `/nix`…) ; une action d'un panneau inconnu ou non reconnue par son handler fait échouer tout le plan.
- Mode `--dry-run` : fait tout sauf écrire et reconstruire, affiche ce qui serait fait. Utilisé par les tests d'intégration.

### 5.3 Protocole de sortie

Le helper émet des événements **JSON Lines** sur stdout, plutôt que des sentinelles textuelles (`::glf-reboot-required::` aujourd'hui) :

```json
{"type":"step","id":"stage","label":"Préparation des fichiers"}
{"type":"log","stream":"stdout","line":"building the system configuration..."}
{"type":"result","status":"success","reboot_required":true,"reason":"desktop_changed"}
```

La sortie brute de `glf-update`/`nixos-rebuild` est relayée en événements `log`. Les séquences ANSI sont retirées côté UI.

### 5.4 Mode de reconstruction

- Chaque contribution déclare un mode minimal ; le plan retient le plus fort : `None < Switch < Boot`.
- `Boot` est requis pour : changement de bureau, changement de canal, réglages avancés marqués `boot`, et partages Samba (comportement actuel de nix-samba, à confirmer §11).
- `Switch` est le mode par défaut des autres changements (pare-feu, montages, modules).
- En mode `Boot`, l'écran de fin propose **Redémarrer maintenant** ou **Plus tard**.

### 5.5 Intégration avec glf-update

- Détection par `glf-update --capabilities`, chemin absolu `/run/current-system/sw/bin/glf-update`, jamais via `PATH`.
- Codes de sortie traduits en messages : `0` succès, `1` échec avec restauration, `2` dossier préparé refusé (erreur interne du Control Center, à remonter), `75` mise à jour déjà en cours, `76` installation interrompue reprise (relancer).
- Codes `126`/`127` de pkexec : authentification annulée, retour silencieux à l'état précédent.

#### Comportement constaté de glf-update 1.5.0

| Point | Comportement actuel |
|---|---|
| Capacités | `--capabilities` renvoie `apply-config=1` |
| Racine acceptée | `/run/glf-customizer` uniquement ; dossier `0700`, enfant direct, propriétaire root, sans lien symbolique |
| Fichiers acceptés | `customized.nix` et `glf-customizer-state.nix` (**obligatoires**), `flake.nix` (facultatif) ; tout autre fichier fait refuser le dossier (code `2`) |
| Installation | Copie atomique dans `/etc/nixos` (`mktemp`, `mv -T`), mode `0644` |
| Transaction | Sauvegarde et restaure **uniquement** `flake.nix`, `flake.lock`, `configuration.nix`, `customized.nix`, `glf-customizer-state.nix`, plus le profil système ; reprise après coupure au lancement suivant |
| Espace disque | Exige 10 Go libres sur `/nix/store`, sinon échec |
| Réseau | Attend NetworkManager (`nm-online`, 1 min), puis Internet jusqu'à 10 min, **y compris en `--apply-config`** |
| Pré-évaluation | Aucune en `--apply-config` : les fichiers sont installés, la reconstruction lancée, puis restaurés en cas d'échec. Le `dry-build` n'existe qu'en mode `--debug` |
| Action par défaut | `boot` ; `--switch` pour activer tout de suite |
| Migrations | Lance ses propres migrations (`_ensure_customizer_configuration`, migrations temporaires) à chaque exécution, `--apply-config` compris |
| Journaux | `/var/log/glfos-update.log`, état dans `/var/lib/glfos/last-rebuild-status` |

#### Limites acceptées en gardant glf-update tel quel

| Limite | Conséquence | Atténuation dans le Control Center |
|---|---|---|
| Deux transactions (la nôtre, celle de glf-update) non atomiques ensemble | Une coupure entre l'écriture de nos fichiers et la fin de glf-update laisse nos fichiers écrits, mais la génération active ancienne | Journal du helper : au lancement suivant, application interrompue détectée, restauration ou nouvelle tentative proposée. Les fichiers ayant passé la pré-évaluation, une mise à jour automatique qui les prendrait entre-temps reconstruit un système cohérent |
| Attente d'Internet jusqu'à 10 min, même pour une modification locale | Application lente ou en échec hors ligne | Test de connexion avant d'appliquer, avertissement explicite |
| 10 Go exigés sur `/nix/store` | Échec après authentification | Vérifié dans l'interface avant de demander le mot de passe |
| Pas de vérification avant installation | Une erreur Nix n'apparaît qu'au moment de reconstruire | Pré-évaluation par le helper (étape 8) |
| Fichiers installés en `0644` | `customized.nix` reste en `0644`, comme aujourd'hui | Aucune (comportement actuel de glf-customizer) |

#### Évolutions possibles de glf-update (non bloquantes)

Ce ne sont pas des prérequis. Chacune retire une limite ci-dessus, et le Control Center utilisera une capacité si `--capabilities` l'annonce (ex. `apply-config=2`), sinon il garde le fonctionnement décrit plus haut. À proposer à l'équipe glf-os :
1. **Racine** : accepter `/run/glfos-control-center` (en plus de `/run/glf-customizer`, gardée pour la compatibilité).
2. **Arborescence préparée** : accepter des chemins relatifs sous `/etc/nixos` limités à une liste fermée : `customConfig/default.nix`, `customConfig/GLF-Apps/**`, `hardware-configuration.nix`, en plus des trois fichiers actuels. Plus un manifeste de **suppressions** (anciens fichiers migrés, sous-dossier `GLF-Apps/<id>/` d'un panneau retiré).
3. **Fichiers facultatifs** : `customized.nix` et `glf-customizer-state.nix` ne sont plus obligatoires (une application qui ne touche que le pare-feu n'en produit pas).
4. **Transaction élargie** : sauvegarder et restaurer aussi `customConfig/default.nix`, tout `customConfig/GLF-Apps/`, `hardware-configuration.nix` et les fichiers supprimés.
5. **Droits** : conserver la convention de `customConfig/` (`0444` pour les fichiers, `0555` pour les dossiers) au lieu de `0644`.
6. **Réseau facultatif** en `--apply-config` : une modification locale (règle de pare-feu) ne doit pas attendre 10 minutes Internet. Proposition : pas d'attente ; si la reconstruction doit télécharger et échoue faute de réseau, message `network-offline` dédié.
7. **Vérification sans écriture** : option `--check` (évaluation de `toplevel.drvPath` sur l'arborescence préparée, sans rien installer), pour que le Control Center signale une erreur avant de toucher au système.
8. **Sortie structurée** (facultatif) : lignes d'état préfixées et stables (`::step::`, `::result::`), pour un affichage fiable sans analyser du texte traduit.
#### Repli sans glf-update

Seulement si glf-update est absent, ou si `customized.nix` / `glf-customizer-state.nix` n'existent pas (système hors GLF OS) : même transaction du helper, puis `nixos-rebuild <switch|boot> --flake /etc/nixos#<attr>` lancé par le helper sous le verrou `/run/lock/glf-update.lock`, pour ne jamais tourner en même temps qu'une mise à jour. L'UI signale ce mode.

### 5.6 Actions immédiates (hors reconstruction)

Certaines opérations ne passent pas par la configuration NixOS : formatage d'un disque, création d'un fichier d'identifiants Samba, choix de l'ordonnanceur lancé au démarrage (`/var/lib/glf-scx/config.toml`). Elles utilisent le **même helper**, avec `rebuild = None`, mais sont déclenchées à part et non mises en attente avec les autres modifications ; confirmation explicite pour les opérations destructives (formatage), dialogue de journal seulement pour les opérations longues.

Les réglages pilotés par un service système qui gère lui-même son autorisation polkit (cas de `scx_loader` sur D-Bus) n'ont pas besoin du helper : l'UI appelle directement le service, via un port du domaine (`SchedulerService`) dont l'adaptateur parle D-Bus (`gio::DBusProxy`, déjà utilisé par glf-scx).

### 5.7 Actions côté utilisateur (sans privilèges)

Signets GTK/KDE et raccourcis bureau (partages réseau) restent exécutés dans le processus UI, après le succès de l'application, via un port `DesktopIntegration`.

### 5.8 Robustesse

Chaque situation ci-dessous a un comportement défini et un test associé (§8.2).

**Concurrence**

| Situation | Comportement |
|---|---|
| Deux fenêtres du Control Center | Instance unique (`gio::Application`, comportement par défaut) : le second lancement active la fenêtre existante, et `--panel <id>` y ouvre le panneau demandé |
| Deux applications simultanées (deux sessions, ou pkexec relancé) | Verrou exclusif du helper (`flock` sur `/run/glfos-control-center/lock`, non bloquant) : le second échoue avec « une application est déjà en cours » |
| Mise à jour de GLF OS en cours (automatique ou manuelle) | Détectée avant d'appliquer, attente de sa fin puis application (§5.9) ; code `75` traité par attente et nouvelle tentative, jamais par un échec |
| Fichier modifié entre la lecture et l'application (édition à la main, autre outil, mise à jour) | Chaque `FileOp` porte l'empreinte SHA-256 du fichier lu. Le helper la compare avant d'écrire ; si elle diffère, **rien n'est écrit**, le plan est refusé, et l'interface propose de recharger le panneau concerné en gardant les modifications non conflictuelles |
| Ancien fichier encore utilisé par une ancienne application installée en parallèle (transition) | Les anciennes applications sont retirées de glf-os en J5 ; d'ici là, le Control Center détecte leurs fichiers à chaque lancement et propose la migration |

**Vérifications avant d'appliquer** (dans le helper, avant toute écriture)
- **Espace disque** : même seuil que glf-update (10 Go libres sur `/nix/store`), vérifié **dans l'interface avant de demander le mot de passe**, plus assez de place sur `/boot` pour une nouvelle génération (cause fréquente d'échec en mode `boot`). Sinon, message qui propose le nettoyage des anciennes générations, au lieu d'un échec de glf-update après authentification.
- **Réseau** : tant que glf-update 1.5.0 attend Internet jusqu'à 10 minutes en `--apply-config` (§5.5), l'interface teste la connexion avant d'appliquer et prévient l'utilisateur.
- **Syntaxe** : `nix-instantiate --parse` sur chaque fichier produit.
- **Pré-évaluation** : glf-update 1.5.0 n'en fait pas en `--apply-config`, il installe, reconstruit, puis restaure en cas d'échec. Le helper évalue donc `nixosConfigurations."GLF-OS".config.system.build.toplevel.drvPath` sur une copie temporaire de `/etc/nixos` contenant les fichiers produits. Cela détecte avant toute écriture une option inconnue, un conflit de définition ou une erreur de type. Quand glf-update offrira `--check` (§5.5), le helper s'appuiera dessus.
- **Branchement** : présence de l'import `./customConfig` dans `configuration.nix` et de `./GLF-Apps` dans `customConfig/default.nix` (ou leur ajout dans le plan).
- **Schéma du flake** connu (`GLF-FLAKE-SCHEMA`, §4.5) si le plan touche `flake.nix`.

**Pannes pendant l'application**

| Situation | Comportement |
|---|---|
| L'interface est fermée ou plante pendant la reconstruction | Le helper continue seul et ignore `SIGPIPE` : une reconstruction n'est jamais interrompue à mi-chemin. Le journal complet est aussi envoyé à journald (`SYSLOG_IDENTIFIER=glfos-control-center`). Au prochain lancement, l'interface lit le résultat de la dernière application (`/var/lib/glfos-control-center/last-apply.json`) et l'affiche |
| Coupure de courant ou arrêt brutal | glf-update reprend ou annule sa propre transaction au démarrage suivant (code `76`). Le helper tient son propre journal (`/var/lib/glfos-control-center/journal.json`) pour ses fichiers ; au lancement suivant, une application interrompue est détectée, l'état de la génération est comparé au journal, et l'utilisateur choisit : terminer (relancer glf-update) ou restaurer les sauvegardes |
| Échec de la reconstruction | glf-update restaure ses fichiers, le helper restaure les siens. Les modifications restent en attente dans l'interface : l'utilisateur peut corriger et réessayer sans tout ressaisir |
| Échec d'une action après une reconstruction réussie (ex. mot de passe Samba) | La configuration n'est pas annulée. L'échec est présenté comme un avertissement ciblé, et l'action peut être relancée seule. Toutes les actions sont **idempotentes** (les relancer ne produit pas de double effet) |
| Authentification annulée (pkexec `126`/`127`) | Aucun changement, modifications conservées, aucun message d'erreur |
| Pas de réseau | glf-update 1.5.0 attend Internet jusqu'à 10 min puis échoue (`network-offline`) : message dédié, modifications conservées. Test de connexion avant d'appliquer (§5.8) ; une évolution de glf-update pourrait supprimer cette attente (§5.5) |
| `pkexec` non setuid, polkit absent, helper introuvable | Détecté au lancement (`check_wiring`), panneaux en lecture seule avec explication, au lieu d'un échec au moment d'appliquer |

**Pannes de lecture** : un fichier illisible ou invalide met le panneau en `Degraded`, avec le message d'erreur et le chemin du fichier. Le panneau ne remplace jamais une erreur par un état vide (§4.3), et les autres panneaux restent utilisables.

**Limites** : le plan transmis au helper est limité en taille (1 Mio) et en nombre d'opérations ; un dépassement est refusé avant tout traitement. Chaque commande externe (`lsblk`, `smbclient`, `nix`…) a un délai maximal, sauf la reconstruction elle-même, dont l'interface affiche la progression sans délai imposé.

### 5.9 Coexistence avec une mise à jour glf-update en cours

Une mise à jour peut tourner au moment où l'utilisateur veut appliquer : mise à jour automatique (`glfos-update.timer` → `glfos-update.service`, toutes les 12 h sur un système actuel), ou `glf-update` lancé à la main dans un terminal. Le Control Center le détecte et **attend la fin** au lieu de se heurter au verrou.

#### Détection, sans droits et sans perturber glf-update

| Source | Ce qu'elle dit | Accès |
|---|---|---|
| `/proc/locks` + inode de `/run/lock/glf-update.lock` | **Un glf-update tient son verrou**, quelle que soit la façon dont il a été lancé (minuteur, terminal, autre outil) : c'est la source qui fait foi | Lecture seule, sans droits (fichier de verrou `0644`, `/proc/locks` lisible par tous) |
| systemd (D-Bus) : `glfos-update.service` | Mise à jour **automatique** en cours (`ActiveState` = `activating`/`active`) et depuis quand (`ExecMainStartTimestamp`) | D-Bus système, sans droits |
| systemd (D-Bus) : `glfos-update.timer` | Heure de la **prochaine** mise à jour automatique (`NextElapseUSecRealtime`) | D-Bus système, sans droits |
| `/var/lib/glfos/last-rebuild-status` | Résultat de la mise à jour qui vient de finir | Lecture, `0644` |
| `/var/log/glfos-update.log` | Progression, pour l'afficher pendant l'attente (facultatif) | Lecture, `0644` |

- Le Control Center **ne prend jamais** le verrou de glf-update pour tester s'il est libre. Même un essai de quelques millisecondes ferait échouer avec le code `75` un glf-update qui démarre au même instant. Seule exception : le repli `nixos-rebuild` (§5.5), où le helper tient ce verrou pendant toute sa reconstruction, justement pour exclure glf-update.
- Les noms (`glfos-update.service`, `glfos-update.timer`, chemin du verrou) sont regroupés dans une seule structure de `crates/system`, avec un test de conformité contre le vrai glf-update dans la machine virtuelle (§8.2), pour repérer un changement côté glf-os.

#### Comportement dans l'interface

| Moment | Situation | Comportement |
|---|---|---|
| Ouverture, et en continu (toutes les 2 s, fenêtre visible) | Mise à jour en cours | Bandeau global : « Une mise à jour de GLF OS est en cours depuis 14:02. Vous pouvez préparer vos modifications ; elles pourront être appliquées à la fin. » Les panneaux restent utilisables |
| Clic sur **Appliquer** | Mise à jour en cours | Dialogue « Mise à jour en cours » avec la progression (dernières lignes du journal) et deux choix : **Appliquer à la fin** (attente automatique) ou **Annuler** (modifications gardées en attente). Le mot de passe n'est demandé **qu'après** la fin de la mise à jour : une authentification faite avant aurait expiré |
| Clic sur **Appliquer** | Mise à jour automatique prévue dans moins de 10 min | Avertissement non bloquant (« une mise à jour automatique démarrera à 21:33 ») : si elle démarre pendant notre application, notre application attend (ci-dessous) |
| Fin de la mise à jour attendue | Succès (`last-rebuild-status`) | La mise à jour a pu changer le système (nouvelles entrées du flake, migrations de glf-update sur `customized.nix`). Tous les panneaux sont **rechargés** avant d'appliquer. Les modifications en attente sont gardées, et les conflits éventuels détectés par les empreintes (§5.8) |
| Fin de la mise à jour attendue | Échec | L'application automatique est suspendue, et le message de glf-update est affiché. L'utilisateur décide de réessayer |
| Fin de la mise à jour attendue | Toujours en cours au bout de 2 h | Attente arrêtée, message, modifications gardées |

#### Garde dans le helper

L'interface peut se tromper : une mise à jour peut démarrer entre son contrôle et l'authentification. Le helper refait donc le contrôle, en root, juste avant d'écrire (étape 9 de §5.1) :
- **verrou tenu avant l'écriture de nos fichiers** : le helper attend la fin (même source `/proc/locks`, et même limite de 2 h) en émettant des événements `waiting`, puis continue. Rien n'est encore écrit ;
- **glf-update démarre entre l'écriture de nos fichiers et notre appel** (fenêtre de quelques millisecondes), notre appel renvoie `75`. Le helper **garde** ses fichiers, car la mise à jour automatique peut déjà les avoir pris en compte, et ils ont passé la pré-évaluation. Il attend la fin, puis relance l'étape 12. Les restaurer ici pourrait laisser une génération construite avec des fichiers qui n'existent plus ;
- le helper continue même si l'interface est fermée pendant l'attente (§5.8).

---

## 6. Spécifications fonctionnelles par panneau

Chaque panneau reprend **toutes** les fonctions de l'application d'origine (critère de §1). Liste des points à porter et des changements prévus.

### 6.1 Pare-feu (depuis nix-firewall-mngt)

- Activer / désactiver le pare-feu.
- Règles : ajout, modification, suppression, activation individuelle ; protocoles TCP, UDP, TCP+UDP ; port unique, plage, ports multiples ; validation 1–65535 et doublons.
- Presets par catégorie (SSH, HTTP/HTTPS, DNS, Steam, Sunshine/Moonlight, KDE Connect, Syncthing, Samba…), reconnaissance des presets dans une configuration existante.
- Interfaces de confiance.
- Noms de règles personnalisés persistants.
- **Changements** : lecture par évaluation Nix au lieu de regex ; noms stockés en données (§4.5) avec migration des commentaires `# nfm:` ; suppression du réglage de thème propre (le Control Center suit `AdwStyleManager`) ; reconstruction via le pipeline commun.

### 6.2 Disques (depuis nix-disk)

- Liste des disques et partitions (`lsblk --json`, plutôt que `/proc/partitions` + appels multiples).
- Points de montage : ajout, modification, suppression, plusieurs points par partition, défaut `/media/…`.
- Options de montage selon le système de fichiers (btrfs compression, NTFS permissions…).
- Filtrage des partitions critiques (`/`, `/boot`, `/nix`) — non modifiables.
- Partitions configurées mais absentes : signalées au chargement, suppression proposée.
- Formatage GPT + ext4 avec étiquette et propriétaire, via action immédiate du helper (§5.6).
- **Changements** : les montages sont écrits dans `customConfig/GLF-Apps/disks/disks.nix` et plus dans `hardware-configuration.nix`, avec migration des blocs existants (§4.6) ; plus aucun émulateur de terminal requis.

### 6.3 Partages réseau (depuis glfos-nix-samba, portage Python → Rust)

- Partages distants (client CIFS) : liste, ajout, édition, suppression ; adresse `//hôte/partage`, point de montage absolu, fichier d'identifiants, UID/GID, automount systemd, délais (`s`, `m`, `h`).
- Découverte réseau : serveurs Samba via mDNS, liste des partages d'un serveur.
- Signet dans le gestionnaire de fichiers (GTK ou KDE) et raccourci bureau optionnel.
- Fichiers d'identifiants : création en `0600` dans `/etc/samba/credentials/` par défaut. Un chemin sous `/etc/nixos` est refusé, car il serait copié dans le store lisible par tous (§2.5).
- Partages locaux (serveur Samba) : accès invité ou utilisateurs choisis, lecture seule ou lecture/écriture, comptes dédiés au partage avec mot de passe.
- Vérification et correction des prérequis (`cifs-utils`, wrapper `mount.cifs`).
- **Choix techniques à valider** : crate `mdns-sd` pour la découverte ; `smbclient -L` (paquet déjà présent sur le système) ou crate SMB native pour lister les partages.
- **Changements** : plus de script bash dans `/tmp` ; les comptes et mots de passe Samba passent par des actions typées du helper ; les tests du domaine Python (`tests/domain/*`) sont portés en tests Rust.

### 6.4 Personnalisation (depuis glf-customizer)

- Catalogue `/etc/glf/customizer/catalog.json` comme source de vérité (inchangé).
- Profils (mini, standard, studio, studio-pro, streamers), modules par groupe et par application.
- Bureau (GNOME / Plasma) et canal (main / testing), avec reconstruction `boot`.
- Mode avancé : catalogue `advanced.json`, réglages `enum`, traductions du domaine `glf-advanced`.
- État durable `/etc/nixos/glf-customizer-state.nix` et fichier `customized.nix` : formats conservés pour ne pas casser les systèmes installés et les retours arrière.
- **Changements** : le code `--apply` actuel est déplacé dans le helper commun ; les variables d'environnement de test (`GLF_CUSTOMIZER_*`) deviennent un mécanisme commun de surcharge des chemins (§8.3).

### 6.5 Utilisateurs (depuis glf-customizer, mode avancé)

- Comptes humains : création (mot de passe haché en root), modification des groupes (liste fermée du catalogue), suppression avec garde-fous sur le dossier personnel (processus, montages de session).
- Disponible en permanence dans la barre latérale si le catalogue publie l'entrée `accounts`.
- Le compte créé à l'installation est défini dans `configuration.nix` (`users.users.<compte>`). Ses modifications passent par `customized.nix` (définitions fusionnées par NixOS, `lib.mkForce` pour les valeurs uniques), sans toucher à `configuration.nix`.

### 6.6 Processeur (depuis glf-scx)

- Interrupteur d'activation de l'ordonnanceur sched-ext ; état réel relu depuis `scx_loader` (le service n'émet pas `PropertiesChanged` : interrogation périodique de 2 s, seulement quand le panneau est visible ; relecture différée après un changement, le temps que l'ordonnanceur se charge).
- Choix de l'ordonnanceur dans la liste proposée (LAVD recommandé pour le jeu, BPFLand, Cosmos, P2DQ, Flash, Rusty), avec la description de chacun.
- Choix du mode en cartes : Jeu, Faible latence, Économie d'énergie, Auto.
- Ordonnanceur lancé au démarrage : enregistrer le choix courant ou revenir au défaut, via les actions immédiates `SetBootScheduler` / `ClearBootScheduler` du panneau, exécutées par le helper commun.
- Message clair si `scx_loader` est absent (module GLF OS non activé) ou si polkit refuse.
- **Changements** : `glf-scx-boot` est absorbé par le helper commun ; la liste des ordonnanceurs et le format du fichier de démarrage (`lib.rs`) deviennent le domaine du panneau, partagé avec le helper ; la feuille CSS propre est remplacée par les styles communs de `ui-kit`.

### 6.7 À propos (depuis glf-customizer + nouveau)

- Nom de la machine (motif publié par le catalogue, validation en direct). `configuration.nix` définit déjà `networking.hostName` : la valeur choisie est écrite dans la région persistante de `customized.nix` avec `lib.mkForce`, comme le fait glf-customizer aujourd'hui. `configuration.nix` n'est jamais modifié.
- Lecture seule : version de GLF OS, canal, génération NixOS courante, bureau.

---

## 7. Interface : conventions communes

- gtk4-rs 0.11 (`v4_14`) et libadwaita-rs 0.9 (`v1_6`) : versions déjà exigées par glf-scx, donc livrées par GLF OS. `AdwDialog`, `AdwAlertDialog`, `AdwNavigationSplitView` et `AdwSpinner` sont disponibles. Le code porté depuis gtk4-rs 0.9 / libadwaita-rs 0.7 est mis à niveau.
- Formulaires en `AdwPreferencesPage` / `AdwPreferencesGroup` / lignes Adw ; validation en direct avec message sous la ligne.
- Confirmations et erreurs : `AdwAlertDialog` ; notifications légères : `AdwToast`.
- Un seul dialogue de reconstruction (`ui-kit`), porté depuis `rebuild_dialog.py` de nix-samba et le flux de glf-customizer.
- Aucun appel bloquant dans le thread GTK : les E/S passent par `gio::spawn_blocking` ou un exécuteur asynchrone, résultats renvoyés par canal (`async-channel`, déjà utilisé par glf-customizer).
- Accessibilité : libellés accessibles sur toutes les commandes, navigation clavier complète, pas d'information portée par la couleur seule.

---

## 8. Exigences non fonctionnelles

### 8.1 Sécurité

- L'interface ne tourne jamais en root.
- Une seule action polkit, exécutable unique, entrée sur stdin, revalidation complète en root (§5.2).
- Secrets (mots de passe) uniquement sur stdin, jamais en argv ni en fichier lisible ; zéroïsés après usage (`zeroize`).
- Écritures atomiques (fichier temporaire dans le même dossier, `fsync`, `rename`, `fsync` du dossier), permissions explicites.
- Aucun lien symbolique suivi lors des écritures en root : ouverture avec `O_NOFOLLOW`, chemins parcourus composant par composant (`openat`), refus si un élément de `customConfig/GLF-Apps/` est un lien.
- Aucun `sh -c` avec des valeurs utilisateur ; les arguments passent en `argv`.
- Le helper appelle les programmes externes (`nix`, `nixos-rebuild`, `sgdisk`, `mkfs.ext4`, `smbpasswd`, `mkpasswd`…) par leur **chemin absolu dans le store Nix, fixé à la compilation**, jamais via `PATH`. pkexec fournit un environnement minimal, et un `PATH` contrôlé par l'utilisateur ne doit rien pouvoir substituer. Seule exception : `glf-update`, appelé par `/run/current-system/sw/bin/glf-update` pour suivre la version installée.
- Aucun secret dans les journaux, les événements JSON, les panics ou `last-apply.json` : les types qui portent un secret n'implémentent pas `Debug`/`Display` en clair (`secrecy`).
- `cargo deny` en CI : avis de sécurité (RustSec), licences compatibles GPL-3.0-or-later, sources de crates autorisées.

### 8.2 Tests et non-régression

**Règle générale** : toute correction de bogue est livrée avec un test qui le reproduit, et aucune fonction d'une ancienne application n'est retirée tant que son test équivalent n'est pas vert dans le Control Center.

#### Niveaux de tests

| Niveau | Portée | Outils | Exécution |
|---|---|---|---|
| Unitaires du domaine | Entités, validations, cas d'usage de chaque panneau et de `core` ; ports remplacés par les doublures de `panel-testkit` (équivalent des `mock_system_api` de nix-samba) | `cargo test` | Chaque MR |
| Génération Nix | Nix produit par chaque panneau pour un jeu d'entrées représentatif | snapshots `insta` (toute modification du Nix généré apparaît en revue) | Chaque MR |
| Propriétés | Aller-retour `settings.json` → entités → `settings.json` ; échappement des chaînes Nix (aucune entrée ne produit un Nix invalide ou une injection) ; insertion d'import idempotente ; plan fusionné indépendant de l'ordre des panneaux | `proptest` | Chaque MR |
| Contrat des panneaux | Suite générique de `panel-testkit` exécutée sur **chaque panneau du registre** : descripteur valide, génération → lecture du `.nix` → mêmes données, les six cas d'empreinte de §4.5 (identique, modifié et repris, modifié non reconnu, JSON absent, `.nix` absent, version future), fichiers produits = `managed_files`, `discard` revient exactement à l'état chargé, erreur de lecture → `Degraded` et jamais d'état vide, migrations idempotentes, sortie déterministe | `cargo test` | Chaque MR |
| Corpus réel | Fichiers issus de vrais systèmes (`tests/corpus/`) : `configuration.nix`, `flake.nix`, `customConfig/default.nix` de l'installeur, `firewall.nix`, `samba*.nix`, `hardware-configuration.nix`, `customized.nix`, `glf-customizer-state.nix` de plusieurs versions. Chaque migration et chaque insertion d'import est testée dessus, avec résultat attendu en snapshot. Les fichiers sont **anonymisés** (empreintes de mots de passe, noms d'hôte, UUID) | `cargo test` | Chaque MR |
| Évaluation Nix | Les modules générés sont évalués dans une vraie configuration NixOS minimale avec les modules GLF OS (`nix flake check`) : détecte une option renommée ou un type incorrect, y compris après une mise à jour de nixpkgs ou de glf-os | `nix flake check` | Chaque MR ; nuit avec les dernières versions de nixpkgs et glf-os |
| Helper | Plans valides et invalides en `--dry-run` sur une arborescence temporaire (`GLFOS_CC_ROOT`) : liste blanche, chemin hors zone, lien symbolique, action inconnue, JSON malformé, plan trop gros, empreinte périmée, secret absent des journaux | `cargo test` | Chaque MR |
| Pipeline | Application complète avec un faux `glf-update` et un faux `pkexec` qui renvoient chaque code (`0`, `1`, `2`, `75`, `76`, `126`, `127`, plantage, sortie interrompue) ; coexistence (§5.9) : verrou tenu par un faux glf-update (vrai `flock`, détection via `/proc/locks` sans prise du verrou), attente puis reprise, `75` après écriture de nos fichiers (fichiers gardés, nouvelle tentative), restauration de notre transaction sur code `1`, et un test de conformité contre le vrai glf-update en mode `--debug` et dans la machine virtuelle ; mode repli ; reprise après interruption | `cargo test` | Chaque MR |
| Interface | Construction de chaque `PanelView` avec un backend factice, sans panic ni avertissement GTK ; parcours principaux (modifier, voir le résumé, annuler, appliquer) | GTK en mode sans affichage (`GDK_BACKEND=broadway` ou `xvfb-run`) | Chaque MR |
| Système complet | Machine virtuelle NixOS avec les modules GLF OS : migration depuis les cinq anciennes applications, application réelle, `switch` et `boot`, échec de reconstruction et restauration, coupure pendant l'application | `nixosTest` | Nuit, et avant chaque version |

#### Reprise des tests existants

Les tests des anciennes applications sont la base de la non-régression. Chacun est porté ou explicitement classé « obsolète » avec la raison, dans `docs/TEST_PARITY.md`, vérifié en revue de chaque jalon.

| Application | Tests existants | Destination |
|---|---|---|
| glf-customizer | ~110 tests Rust (`application/state`, `domain/*`, `infrastructure/*`, `tests/apply_dry_run.rs`) | Panneaux Personnalisation, Utilisateurs, À propos ; tests d'`apply` vers le helper et le pipeline |
| glfos-nix-samba | `tests/domain/` : `local_share_domain`, `network_discovery_domain`, `requirements_domain` ; `tests/ui/` : `rebuild_output`, `icon_theme` | Panneau Partages réseau (portage Python → Rust) ; `rebuild_output` vers le dialogue de reconstruction commun |
| glf-scx | 3 tests (`lib.rs` : format du fichier de démarrage, refus d'un ordonnanceur inconnu, numéros des modes) | Panneau Processeur |
| nix-disk | 1 test (options de montage par système de fichiers) | Panneau Disques, complété (aucune couverture aujourd'hui de la lecture ni de l'écriture) |
| nix-firewall-mngt | aucun | Panneau Pare-feu : tests écrits **avant** le portage, sur le comportement actuel (lecture des `firewall.nix` réels, noms `# nfm:`, fusion TCP+UDP, presets) |

Pour nix-firewall-mngt et nix-disk, peu ou pas testés, on écrit d'abord des tests de caractérisation sur l'ancien code : on fige son comportement réel sur le corpus, puis on vérifie que le panneau porté donne le même résultat.

#### Couverture et qualité

- Couverture mesurée (`cargo llvm-cov`) : au moins 80 % des lignes pour `core`, `nix`, `panel-api`, le helper et les crates `core` des panneaux. Une baisse fait échouer la MR. Les crates `ui` sont mesurées sans seuil.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo deny check`, `cargo xtask check-architecture`, `nix build`, `nix flake check` : tous bloquants.
- Captures d'écran : mode « données factices » qui branche des adaptateurs en mémoire, sur le modèle de `tools/take_screenshots.py`. Chaque panneau fournit ses données factices, et l'outil parcourt le registre. Elles servent à la documentation et à la revue visuelle.

### 8.3 Configuration et environnement

- Tous les chemins système passent par une structure `SystemPaths` injectée, surchargeable par variables d'environnement préfixées `GLFOS_CC_` pour les tests et le développement. `GLFOS_CC_ROOT` déplace toute l'arborescence (`/etc/nixos`, `/var/lib`, `/run`) sous un dossier temporaire. Dans le helper, ces surcharges ne sont acceptées que dans un binaire de test (`cfg(test)` ou feature `testing`, jamais dans le paquet livré).
- Journalisation via `tracing`, niveau réglable par `GLFOS_CC_LOG`.

### 8.4 Traductions

- Un seul domaine gettext `glfos-control-center`.
- Langues cibles : union des langues existantes (en, fr, br, de, es, it, nl, pt, wa) ; les traductions existantes des cinq applications sont fusionnées.
- Textes source en anglais (comme glf-scx et glf-customizer) ; les textes source en français de nix-disk et nix-firewall-mngt sont convertis.
- Le domaine `glf-advanced` publié par glf-os reste chargé à part.

### 8.5 Performance

- Démarrage de la fenêtre < 500 ms ; chaque panneau charge ses données à la première ouverture, en arrière-plan.

### 8.6 Compatibilité

- Les systèmes déjà configurés par les cinq applications sont relus sans perte ; toute migration de fichier est annoncée dans le résumé et réversible par retour à la génération précédente.
- Le Control Center fonctionne avec glf-update 1.5.0 tel quel (§5.5), utilise les capacités supplémentaires si une version future les annonce, et passe en repli `nixos-rebuild` sans glf-update.

### 8.7 Prérequis techniques

| Élément | Version / exigence | Remarque |
|---|---|---|
| Rust | édition 2021, version de nixpkgs stable de GLF OS ; MSRV (`rust-version` de `Cargo.toml`, 1.99) = version du Rust du nixpkgs de GLF OS, sans vérification séparée | Pas de `rust-toolchain` séparé : la chaîne vient de nixpkgs, comme pour le paquet |
| GTK | ≥ 4.14 (gtk4-rs 0.11, feature `v4_14`) | Déjà exigé par glf-scx |
| Libadwaita | ≥ 1.6 (libadwaita-rs 0.9, feature `v1_6`) | `AdwSpinner`, `AdwDialog`, `AdwNavigationSplitView` |
| Nix | `nix-instantiate`, `nix eval` (flakes activés, déjà le cas dans `configuration.nix`) | Pré-évaluation, migration, validation |
| `nixfmt` | Optionnel (`nixfmt-rfc-style`) | Sans lui, sortie déjà indentée par le générateur |
| polkit + `pkexec` setuid | Requis | Vérifié au lancement (§5.8) |
| glf-update | 1.5.0, utilisé tel quel (`--apply-config --staged`, racine `/run/glf-customizer`) | Aucune modification requise (§5.5) ; évolutions possibles, non bloquantes |
| `GLF-FLAKE-SCHEMA` | 2 (valeurs connues listées dans `crates/nix`) | Inconnue : pas d'écriture dans `flake.nix` |
| Outils système appelés par le helper | `util-linux` (`lsblk`, `blkid`), `gptfdisk` ou `parted`, `e2fsprogs`, `samba` (`smbpasswd`, `smbclient`), `mkpasswd` | Chemins du store fixés à la compilation (§8.1) |
| Services | `scx_loader` (D-Bus système) pour le panneau Processeur | Absent : panneau masqué (`Hidden`) |
| Fichiers fournis par glf-os | `/etc/glf/customizer/catalog.json`, `advanced.json` | Absents : panneau Personnalisation en `Degraded` |
| Architecture matérielle | `x86_64-linux` (seule cible du flake GLF OS actuel) | Le code ne suppose pas l'architecture, pour un futur `aarch64` |

### 8.8 Maintenance et évolutivité

- **Monorepo** : socle, panneaux, outils et documentation dans ce dépôt. Un changement du contrat `panel-api` est appliqué à tous les panneaux dans la même MR.
- **Décisions tracées** : chaque décision structurante (ex. `customConfig/GLF-Apps/`, import dans `customConfig/default.nix`, données en JSON) est consignée dans `docs/adr/NNNN-titre.md` (contexte, décision, conséquences). La spécification renvoie aux ADR plutôt que de recopier les débats.
- **Documentation à jour** : un `README.md` par panneau (rôle, fichiers gérés, actions root, mode de reconstruction, migrations), `docs/ADDING_A_PANEL.md`, `docs/TEST_PARITY.md`, `docs/ARCHITECTURE.md` (vue d'ensemble, diagrammes).
- **Versions** : versionnage sémantique de l'application, `CHANGELOG.md` tenu à chaque MR. Les formats de données (`data_version` par panneau, protocole UI ↔ helper) ont leur propre version, vérifiée de part et d'autre : un helper et une interface de versions incompatibles refusent de travailler ensemble avec un message clair.
- **Dépendances** : `Cargo.lock` versionné, mises à jour groupées et régulières (Renovate sur Framagit), `cargo deny` bloquant. Pas de dépendance ajoutée sans justification dans la MR.
- **Revue** : toute MR qui touche au helper, à la liste blanche, aux actions root ou à la migration demande deux relectures, dont une centrée sur la sécurité.
- **Diagnostic** : bouton « Copier le rapport » dans le dialogue d'erreur (versions, journal de la dernière application, sans secret), et journaux dans journald, pour le support sur Discord et les forums.
- **Retrait d'un panneau** : supprimer sa ligne du registre ne suffit pas, car ses fichiers resteraient importés. Un panneau retiré garde une migration de sortie : elle supprime `GLF-Apps/<id>/`, ou le laisse en place, inerte, avec un avertissement.

---

## 9. Build et packaging

- Workspace Cargo, paquet Nix par `rustPlatform.buildRustPackage` **sans Meson**, sur le modèle de glf-scx : les données (desktop, policy polkit, icônes, metainfo, traductions `msgfmt`) sont installées en `postInstall`. Un seul outil de build à maintenir au lieu de Meson + `build-rust.sh`.
- Les données propres aux panneaux (fichiers `.desktop`, icônes, `po/POTFILES`) sont générées ou rassemblées depuis `panels/*/data/` par `cargo xtask`, appelé par `postInstall`. Ajouter un panneau ne demande pas de modifier `package.nix`.
- Chemins de données injectés à la compilation par variables d'environnement (`GLFOS_CC_LOCALEDIR`, `GLFOS_CC_DATADIR`, `GLFOS_CC_HELPER`), comme les `GLF_SCX_*`.
- Paquet unique (`package.nix` + `flake.nix`) exposant `glfos-control-center` (dans `bin/`) et `glfos-control-center-helper` (dans `libexec/`). Seul le binaire UI est enveloppé par `wrapGAppsHook4` (`dontWrapGApps = true` + enveloppe explicite) : pkexec doit exécuter exactement le chemin du helper déclaré dans la policy.
- App-id : `org.glfos.ControlCenter`.
- Intégration GLF OS : remplacement des cinq paquets par celui-ci dans glf-os, avec alias des anciens binaires pendant une version de transition.

---

## 10. Plan de réalisation

Chaque jalon se termine par une version utilisable. **Conditions communes à tous les jalons** : CI entièrement verte (§8.2), couverture ≥ 80 % sur les crates concernées, `docs/TEST_PARITY.md` à jour pour les applications portées, tests de caractérisation de l'ancienne application écrits avant son portage, `README.md` du panneau rempli, au moins un test sur machine virtuelle (`nixosTest`) du parcours principal.

| Jalon | Contenu | Critères d'acceptation |
|---|---|---|
| **J0 — Socle** | Workspace, `core`, `panel-api`, `panel-testkit`, `registry`, `nix`, `system`, `ui-kit`, helper, `xtask` (`new-panel`, `new-feature`, `check-architecture`, `desktop`, `i18n`), fenêtre avec barre latérale, barre d'attente, dialogue de reconstruction, polkit, CI, packaging, `docs/ADDING_A_PANEL.md` | Un panneau de démonstration créé par `cargo xtask new-panel` applique un fichier via glf-update et via le repli, **sans modification de `crates/app` ni de `crates/helper`** ; tests du helper en `--dry-run`, tests de pipeline avec faux glf-update (tous les codes), tests de robustesse §5.8 ; `check-architecture` vert ; corpus réel en place (`configuration.nix`, `flake.nix`, `customConfig/default.nix` de l'installeur, anonymisés) |
| **J1 — Pare-feu et Processeur** | Portage de nix-firewall-mngt (valide le pipeline différé) et de glf-scx (valide les réglages immédiats et les actions du helper hors reconstruction) | Parité fonctionnelle ; `firewall.nix` existants relus, noms de règles conservés ; `/var/lib/glf-scx/config.toml` existant relu ; les deux panneaux ajoutés sans toucher au socle (sinon le contrat `panel-api` est corrigé avant J2) |
| **J2 — Disques** | Portage de nix-disk, formatage via le helper, module `disks.nix` | Parité ; migration depuis `hardware-configuration.nix` testée ; plus de terminal |
| **J3 — Partages réseau** | Portage Python → Rust de glfos-nix-samba | Parité, tests du domaine portés ; découverte mDNS fonctionnelle |
| **J4 — Personnalisation, Utilisateurs, À propos** | Intégration de glf-customizer, déplacement de `--apply` dans le helper | Parité ; formats `customized.nix` et état inchangés ; les ~110 tests existants portés ou classés obsolètes avec raison (`apply_dry_run` compris) |
| **J5 — Transition** | Fusion des traductions, `.desktop` par panneau, alias, intégration glf-os (dont le remplacement de la policy de `glf-scx-boot` par celle du helper), retrait des anciennes applications | Les cinq applications sont retirées de glf-os |

Aucun jalon ne dépend d'une modification de glf-update (§5.5). Seule l'intégration finale (J5) touche au dépôt glf-os : remplacement des paquets, policy polkit, module de glf-scx.

---

## 11. Questions ouvertes

1. **Mode de reconstruction des partages Samba** : nix-samba impose `boot` ; est-ce encore nécessaire, ou `switch` suffit-il hors comptes dédiés ?
2. **Découpage de glf-customizer** en trois panneaux (Personnalisation, Utilisateurs, À propos) ou un seul panneau ?
3. **Évolutions de glf-update** (non bloquantes, §5.5) : lesquelles proposer à l'équipe glf-os, et à quelle échéance ?
4. **Historique Git** : importer l'historique des cinq dépôts (`git subtree`) ou repartir d'un historique neuf en référençant les dépôts d'origine ?
5. **Ordonnanceur au démarrage** : garder `/var/lib/glf-scx/config.toml` (chemin lu par le module glf-os via `/etc/scx_loader/config.toml`) ou le renommer avec une migration côté glf-os ? **Tranché (2026-12-19) : chemin gardé, aucune migration.**
6. **Découverte SMB** : `smbclient` (dépendance système) ou crate native ?
7. **Données en JSON** (§4.5) : valider `GLF-Apps/<id>/settings.json` comme source de vérité, avec le `.nix` généré à côté et son empreinte dans le JSON pour décider s'il faut le relire. Alternative : pas de JSON, et relecture systématique du `.nix` par son arbre syntaxique. C'est plus lent, et les métadonnées sans équivalent Nix (noms de règles) retournent dans des commentaires.
8. **Réseau en `--apply-config`** (§5.5) : glf-update 1.5.0 attend Internet jusqu'à 10 min même pour une modification locale. Le proposer comme évolution à l'équipe glf-os ? En attendant, l'interface prévient avant d'appliquer.
