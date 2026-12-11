# Repository layout and ownership

Intended tree for Voxel-Game. Paths marked *(future)* must not gain real source until a claimed work package says so. Stage 0 commits only markdown, empty scaffolding, and placeholders.

## Approach

Keep top-level **`engine/`** and **`game/`** directories now (empty + README) so ownership is stable. Justification also lives in the root README.

## Intended tree

```
Voxel-Game/
├── README.md                 # Pitch, nav, docs-only notice
├── CONTRIBUTING.md           # Docs conventions, claiming packages
├── .gitignore
│
├── docs/                     # Design contracts (this tree)
│   ├── README.md
│   ├── VISION.md
│   ├── ROADMAP.md
│   ├── WORK_PACKAGES.md
│   ├── architecture/
│   │   ├── README.md
│   │   ├── ENGINE.md
│   │   ├── DATA.md
│   │   ├── PHYSICS.md
│   │   └── REPO_LAYOUT.md
│   ├── ux/
│   │   ├── README.md
│   │   ├── MENUS_AND_FLOW.md
│   │   └── SAVES.md
│   ├── gameplay/
│   │   ├── README.md
│   │   └── FARMING_SIM_LOOP.md
│   └── content/
│       ├── README.md
│       └── BLOCKS.md
│
├── assets/                   # Authored binaries + sources (placeholders)
│   ├── README.md
│   ├── models/               # Built .vmodel (gitkeep until pipeline exists)
│   ├── textures/             # Optional detail maps later
│   ├── audio/                # SFX/music placeholders
│   └── voxel-sources/        # .blend / intermediate authoring
│
├── engine/                   # *(future)* cube-first engine crate/lib
│   └── README.md
│
├── game/                     # *(future)* game loop, sim, UI, content hooks
│   └── README.md
│
├── tools/                    # Offline utilities
│   ├── README.md
│   └── blender/              # Voxelize scripts (future)
│       └── README.md
│
└── saves/                    # Dev convenience only — NOT shipping path
    ├── README.md
    └── .gitignore            # Ignore real save blobs
```

### Possible later additions (do not create until needed)

```
engine/src/...
game/src/...
game/content/tables/blocks.toml   # machine-readable palette export
tests/                            # engine golden traces, save migrations
.github/workflows/                # CI when code exists
```

## Ownership boundaries (agents)

| Area | Owner focus | Must not |
|---|---|---|
| `docs/**` | Design agents / Stage 0 | Invent executable code |
| `engine/**` | Engine packages WP-E* | Embed farm economy or menu copy |
| `game/**` | Gameplay / UX packages WP-G*, WP-U* | Reimplement brick tracer |
| `assets/**` | Content packages WP-C* | Commit unlicensed binaries |
| `tools/**` | Pipeline packages WP-T* | Depend on `game` runtime |
| `saves/**` | Local dev only | Commit player saves to git |

Shared contracts live in `docs/architecture/*`. If engine and game disagree, **docs win** until a docs PR changes them.

## Runtime save location (shipping)

Shipping builds write saves to the OS user data dir (see [../ux/SAVES.md](../ux/SAVES.md)), not to the repo `saves/` folder. Repo `saves/` is optional for developers and is gitignored for data files.

## Module split (future code)

```
engine  →  rendering, bricks, LOD, uploads, collision queries
game    →  menus, saves I/O, inventory, economy, vehicles rules, tools
tools   →  Blender voxelize, palette lint, brick compress
```

`game` depends on `engine`. `engine` must not depend on `game`.
