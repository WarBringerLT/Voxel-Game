# Repository layout and ownership

Stage 0 commits only markdown, empty scaffolding, and placeholders.

## Approach

Keep empty **`engine/`** and **`game/`** with READMEs for stable ownership (see root README).

## Intended tree

```
Voxel-Game/
├── README.md
├── CONTRIBUTING.md
├── .gitignore
│
├── docs/
│   ├── README.md
│   ├── VISION.md
│   ├── ROADMAP.md
│   ├── WORK_PACKAGES.md
│   ├── architecture/
│   │   ├── README.md
│   │   ├── ENGINE.md
│   │   ├── PERFORMANCE.md
│   │   ├── STREAMING.md
│   │   ├── WORLD_AND_SAVES.md
│   │   ├── DATA.md
│   │   ├── PHYSICS.md
│   │   └── REPO_LAYOUT.md
│   ├── ux/
│   │   ├── README.md
│   │   ├── MENUS_AND_FLOW.md
│   │   ├── SAVES.md
│   │   └── SETTINGS.md
│   ├── gameplay/
│   │   ├── README.md
│   │   └── FARMING_SIM_LOOP.md
│   └── content/
│       ├── README.md
│       └── BLOCKS.md
│
├── assets/
│   ├── README.md
│   ├── maps/                 # *(future)* stock maps by stock_map_id
│   ├── models/
│   ├── textures/
│   ├── audio/
│   └── voxel-sources/
│
├── engine/                   # *(future)* — recommend Rust/wgpu
│   └── README.md
│
├── game/                     # *(future)* menus, sim, deltas I/O
│   └── README.md
│
├── tools/
│   ├── README.md
│   └── blender/
│       └── README.md
│
└── saves/                    # Dev only; gitignored data
    ├── README.md
    └── .gitignore
```

### Later additions

```
assets/maps/starter_homestead/
assets/maps/blank_farm/
engine/src/...
game/src/...
game/content/tables/blocks.toml
tests/
.github/workflows/
```

## Ownership

| Area | Focus | Must not |
|---|---|---|
| `docs/**` | Design | Executable code |
| `engine/**` | WP-E*, WP-S* (engine side) | Economy / menu copy |
| `game/**` | WP-U*, WP-G*, WP-V* | Reimplement tracer |
| `assets/maps/**` | WP-C* stock maps | Duplicate into saves |
| `assets/**` (other) | Content | Unlicensed binaries |
| `tools/**` | WP-T* | Depend on `game` runtime |
| `saves/**` | Local dev | Commit player saves |

`game` → `engine`. `engine` ↛ `game`.

## Runtime saves

OS user data dir; delta-only — [../ux/SAVES.md](../ux/SAVES.md), [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md).
