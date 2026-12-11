# Repository layout and ownership

Stage 0: markdown + empty scaffolding only.

```
Voxel-Game/
├── README.md
├── CONTRIBUTING.md
├── AI/                         # Agent session cache (required updates)
│   ├── README.md
│   ├── CHANGELOG.md
│   ├── DECISIONS.md
│   ├── HANDOFF.md
│   └── NOTES.md
├── docs/
│   ├── VISION.md
│   ├── ROADMAP.md
│   ├── WORK_PACKAGES.md
│   ├── architecture/           # ENGINE, PERFORMANCE, STREAMING, WORLD_AND_SAVES, …
│   ├── ux/
│   ├── gameplay/
│   ├── content/
│   ├── art/                    # ART_DIRECTION, MAP_IMAGE_GEN_PROMPT, refs/
│   └── multiplayer/            # Coop architecture, protocol, UX
├── assets/
│   ├── blocks.toml             # Block table (WP-C01); read by engine/crates/voxel-blocks and tools
│   ├── maps/                   # homestead_01 (future)
│   ├── models/ textures/ audio/ voxel-sources/
├── engine/                     # Rust + wgpu (future)
├── game/                       # Rust game + net client (future)
├── server/                     # Python MP server (future)
├── tools/
├── scripts/
│   └── windows/                # pull_latest.bat, build_release.bat, README
└── saves/                      # Dev only; gitignored data
```

Research summaries: `docs/research/`.

## Ownership

| Path | Lane | Packages |
|---|---|---|
| `engine/` | Engine/graphics | WP-E*, WP-S* (engine) |
| `game/` | Gameplay + client net + UI | WP-G*, WP-U*, WP-V*, WP-N03+ |
| `server/` | Python server | WP-N01–N02 |
| `assets/` | Content | WP-C*, WP-T* |
| `docs/` | Design | WP-D* |
| `AI/` | All agents | update on meaningful change |

`game` → `engine`. `engine` ↛ `game`. `server` ↛ voxel crates (protocol only).

## Related

- [../WORK_PACKAGES.md](../WORK_PACKAGES.md) · [../../AI/README.md](../../AI/README.md)
