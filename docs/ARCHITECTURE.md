# Architecture du GLF OS Control Center

Vue d'ensemble pour se repérer vite. La spécification (`docs/SPECIFICATIONS.md`)
fait foi ; les paragraphes cités (§) y renvoient.

## Crates

```
crates/
├── panel-api/        glfos-panel-api      contrat des panneaux, sans GTK, sans feature (§4.3, §4.4, §5.3)
│   └── view/         glfos-panel-view     partie GTK du contrat : PanelView, ViewContext
├── core/             glfos-core           entity/ : plan, protocole, SystemPaths
│                                          contract/ : ports (traits) ; usecase/ : pipeline (§4.2)
├── nix/              glfos-nix            lecture/génération Nix, import ./GLF-Apps, régions, flake (§4.5, §4.6)
├── system/           glfos-system         adaptateurs des ports (fichiers, nix, pkexec, glf-update, D-Bus…)
├── customized/       glfos-customized     customized.nix et glf-customizer-state.nix (§6.4)
├── panel-testkit/    glfos-panel-testkit  doublures des ports, suite de contrat (§8.2)
├── registry/         glfos-registry       liste des panneaux (src/panels.rs), registres sans GTK (§4.7)
│   └── views/        glfos-registry-views views() : vues GTK des panneaux
├── ui-kit/           glfos-ui-kit         widgets communs GTK/Adw (§7)
├── helper/           glfos-control-center-helper   binaire root, sans GTK (§5.2)
└── app/              glfos-control-center          binaire GTK, racine de composition (§3)
panels/<id>/
├── core/             glfos-panel-<id>     métier du panneau, sans GTK
├── ui/               glfos-panel-<id>-ui  pages GTK
└── README.md
xtask/                cargo xtask : new-panel, new-feature, check-architecture, desktop, i18n
docs/protocol/        protocole interface ↔ helper (plan, secrets, événements, codes de sortie)
```

Panneaux v1 : `customization`, `users`, `about`, `firewall`, `network-shares`,
`disks`, `scheduler`, plus `demo`, panneau de démonstration qui implémente
tout le contrat (modèle et cible de test, non livré).

## Règle de dépendance

```
              app ──────────────▶ registry-views ──▶ panels/*/ui ──▶ panel-view ──▶ gtk4, libadwaita
               │                        │                 │
               ▼                        ▼                 ▼
 helper ──▶ registry ─────────────▶ panels/*/core ──▶ core ──▶ panel-api
   │                                      │            ▲
   └──────────────────────────────────────┴──▶ nix, system, customized
```

- `ui → usecase → domain ← infrastructure` (§4.1) : le domaine ne lit aucun
  fichier, ne lance aucun processus, ne dépend pas de GTK. Les E/S passent par
  les ports de `glfos_core::contract`, implémentés par `glfos-system`.
- **Aucune crate GTK sous le helper**, même quand tout le workspace est
  compilé ensemble. C'est pourquoi la partie GTK du contrat et `views()` sont
  des **crates séparées** (`panel-view`, `registry-views`) et non des features
  `gtk` : Cargo unifie les features d'un même build, et le helper était lié à
  `libgtk-4` avec une feature (constaté à la vague 0). Vérification :
  `readelf -d target/debug/glfos-control-center-helper | grep NEEDED` ne
  montre que `libc` et `libgcc_s`.
- Un panneau ne dépend d'aucun autre panneau ; seule `registry-views` dépend
  des crates `ui` (garde-fous de §4.7, `cargo xtask check-architecture`).
- Dans un panneau, une fonctionnalité = un module (`core/src/<f>/domain`,
  `core/src/<f>/infrastructure`, `ui/src/<f>`), pas d'accès direct entre
  fonctionnalités (§4.8).

## Contrat d'un panneau

| Où | Quoi |
|---|---|
| crate `core` | `pub fn descriptor() -> &'static PanelDescriptor` ; `pub type Backend` (impl `PanelBackend`) ; `pub fn backend(&Ports) -> Backend` ; `pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>>` |
| crate `ui` | `pub fn view(Rc<RefCell<core::Backend>>) -> Box<dyn PanelView>` |
| `crates/registry/src/panels.rs` | une ligne `#[cfg(feature = "<id>")] <id> => <crate core>, <crate ui>;` |
| `crates/registry/Cargo.toml`, `views/Cargo.toml` | la feature `<id>` et les dépendances optionnelles |

La macro `glfos_panels!` vérifie ces conventions à la compilation ;
`check_registry()` vérifie la cohérence des identifiants et des descripteurs.
Modèle complet : `panels/demo/`.

Écarts assumés avec les croquis de §4.3, à valider par INTEG-00 :
- `PanelBackend::on_load_failed(PanelError)` : la fenêtre remet au backend
  l'erreur d'une `LoadJob`, qui passe en `Degraded` (jamais d'état vide) ;
- `PanelDescriptor::legacy_files` : anciens fichiers que les migrations du
  panneau peuvent supprimer, pour que la liste blanche du helper reste
  dérivée du registre (§4.7, §5.2) ;
- `Contribution::secrets` : secrets référencés par les actions, transmis au
  helper à part du plan (§5.2) ;
- `PanelView`, `ViewContext` dans `glfos-panel-view`, `views()` dans
  `glfos-registry-views` (voir plus haut).

## Flux d'une application (§3.3, §5.1)

```
fenêtre (thread GTK)                              thread de travail          helper (root)
────────────────────                              ─────────────────          ─────────────
ouverture d'un panneau ── load_job() ───────────▶ lecture via les ports
on_loaded() / on_load_failed() ◀──────────────── Loaded / PanelError
édition → cas d'usage du backend → pending_changed()
« Appliquer » :
  validate() de chaque panneau
  contribution() de chaque panneau
  usecase : fusion → ApplyPlan (+ wiring, migrations)
  vérifications (disque, réseau, check_wiring, glf-update §5.9)
  PrivilegedExecutor::execute ───────────────────▶ pkexec helper apply ───▶ revalidation, pré-évaluation,
                                                                           transaction, glf-update,
  dialogue de reconstruction ◀── événements JSON Lines ◀─────────────────── actions, `result`
  succès → rechargement de tous les panneaux (load_job)
```

Réglages immédiats (§3.3, §5.6) : le panneau construit une `ApplyRequest`
`immediate` (sans fichier ni reconstruction) et la confie à
`ports.executor`, hors du thread GTK, ou parle directement à son service
(D-Bus) via un port qui lui est propre.

## Où ajouter quoi

| Besoin | Où |
|---|---|
| Un nouveau panneau | `cargo xtask new-panel <id> --group <groupe>` (§4.7), puis `panels/<id>/` |
| Une fonctionnalité d'un panneau | `cargo xtask new-feature <panneau> <f>` (§4.8) |
| Une action root | le `PrivilegedHandler` du panneau ; rien à changer dans le helper ni la policy (§4.4) |
| Un accès système partagé | un port dans `crates/core/src/contract/` (INTEG-00), son adaptateur dans `crates/system/` |
| Un accès système propre à un panneau | un port et son adaptateur dans le panneau (`<f>/domain`, `<f>/infrastructure`) |
| Une génération ou lecture Nix commune | `crates/nix/` |
| Un widget commun | `crates/ui-kit/` |
| Un chemin système | un champ de `SystemPaths` (`crates/core/src/entity/paths.rs`), jamais en dur (§8.3) |
| Un changement du contrat ou du protocole | demande à INTEG-00 ; `PANEL_API_VERSION` / `PROTOCOL_VERSION` |

## Construire et tester

Tout passe par l'environnement Nix du dépôt :

```
nix develop -c cargo build --workspace
nix develop -c cargo fmt --all --check
nix develop -c cargo clippy --workspace --all-targets -- -D warnings
nix develop -c cargo test --workspace
nix build                       # paquet (package.nix)
```

Bac à sable : `SystemPaths::from_env` lit `GLFOS_CC_ROOT` (déplace `/etc/nixos`,
`/var/lib`, `/run`…), `GLFOS_CC_GLF_UPDATE`, `GLFOS_CC_PKEXEC`,
`GLFOS_CC_HELPER`. Le helper ne les accepte que compilé avec la feature
`testing` (§8.3).
