# Repository layout and ownership

Stage 1 has started: the root is a Cargo workspace (WP-E01). Directories marked "future" are still scaffolding.

```
Voxel-Game/
├── README.md
├── CONTRIBUTING.md
├── Cargo.toml                  # Cargo workspace root (members: see below)
├── Cargo.lock                  # Committed; shared by every crate
├── rust-toolchain.toml         # Stable channel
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
│   ├── maps/                   # stock ids (homestead_01 README; bricks via voxel-homestead)
│   ├── models/ textures/ audio/ voxel-sources/
├── engine/                     # Crate `voxel_engine`: Rust + wgpu (Vulkan)
│   └── crates/                 # Engine-side leaf crates, one directory each (voxel-blocks, …)
├── game/                       # Crate `voxel_game`: the executable; net client later
├── server/                     # Python MP server (`vxmp_server/`, WP-N01+)
├── tools/
│   ├── blender/ voxelize/      # Non-Rust tools (voxelize: Python, WP-T01)
│   └── crates/                 # Rust tools, one directory each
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
| `assets/` | Content data | WP-C* |
| `tools/` | Offline tools (Python + `tools/crates/*`) | WP-T* |
| `docs/` | Design | WP-D* |
| `AI/` | All agents | update on meaningful change |

`game` → `engine`. `engine` ↛ `game`. `server` ↛ voxel crates (protocol only).

A crate under `engine/crates/` or `tools/crates/` belongs to the package that created it, not to the lane of the directory it sits in. Example: `engine/crates/voxel-blocks` is Content (WP-C01).

## Cargo workspace

The root `Cargo.toml` is a virtual workspace owned by the engine lane (WP-E01):

```toml
members = ["engine", "game", "engine/crates/*", "tools/crates/*"]
```

| Crate | Path | Builds |
|---|---|---|
| `voxel_engine` | `engine/` | Engine library |
| `voxel_game` | `game/` | `target/release/voxel_game.exe` |
| leaf crates | `engine/crates/<name>/` | Libraries the engine or game may depend on |
| Rust tools | `tools/crates/<name>/` | Offline tool binaries |

**Adding a crate:** create `engine/crates/<name>/` or `tools/crates/<name>/` with its own `Cargo.toml`. The glob picks it up; do not edit the root `Cargo.toml`.

Rules:

- Every subdirectory of `engine/crates/` and `tools/crates/` must be a Cargo package. Cargo fails every command in the workspace when a glob match has no `Cargo.toml`. That is why the globs are not `tools/*` or `assets/*`: non-Rust tools and data live there.
- Keep the `README.md` in each of the two glob directories. Cargo also rejects a glob that matches nothing, and the README keeps an empty glob directory valid.
- No `[workspace]` table and no second lockfile in a member crate.
- `Cargo.lock` is committed and is the one file every crate shares. When a rebase conflicts on it, take `main`'s copy and run `cargo build` to regenerate your entries.
- Toolchain: `rust-toolchain.toml` selects stable; the minimum compiler is `rust-version` in the root `Cargo.toml`. New crates can inherit it with `rust-version.workspace = true` (also `edition`, `version`, `publish`).
- Build and test from the root: `cargo build --release`, `cargo test --workspace`.

## Related

- [../WORK_PACKAGES.md](../WORK_PACKAGES.md) · [../../AI/README.md](../../AI/README.md)
