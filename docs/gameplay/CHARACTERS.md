# Player characters

**Status:** PLANNED — contract + task list; no code yet (2026-12-13).
**Owner ask:** first-person voxel body when looking down; 4 male + 4 female
3D voxel farmers selectable at New World start (default character 1); easy
to add characters; accessory-ready (hats, shoes).

## Look + scale

- Locked art direction applies ([../art/ART_DIRECTION.md](../art/ART_DIRECTION.md)):
  golden-hour lighting, saturated pastoral palette, inch-scale voxels.
- 1 cube = 1 inch. Player ≈ 67 voxels tall (1.7 m, WP-P00 capsule); dense 3D
  bodies (torso cross-section ≈ 12×8 voxels) — deeper than Minecraft skins,
  "a bit more realistic" per owner.
- Farmer theme: work shirts, overalls/trousers, boots; straw hat is the first
  accessory candidate (baked into head models until the accessory system
  ships).

## Rendering approach (decision)

New crate `engine/crates/voxel-character`:

- Reuses `voxel-vehicle`'s `VoxelModel` / `Material` / `build_mesh` (proven
  face-culled mesh + palette pipeline) as a **dependency, not a fork**.
- Own rig + pose + drawer: `voxel-vehicle::Articulated` is fold-state driven
  (staged 0..1); a walk cycle needs continuous phase-driven limb rotation.
  This also keeps the WP-V lane (voxel-vehicle) untouched.
- `CharacterDrawer` mirrors `voxel-vehicle::draw::VehicleDrawer`: instanced
  per-part uniforms, drawn after the marcher into the same colour target,
  depth-tested against `voxel_march::MarchRenderer::depth_view`, same
  `SceneLighting` uniforms (sun / ambient / fog) → one consistent look.

## Model + rig contract

Parts (each a `VoxelModel` authored in character space — x right, y up,
z forward, pivot at the feet): head, torso, arm_l, arm_r, leg_l, leg_r.
Hands and boots are part of the arm/leg models.

`CharacterDef` — one data entry per character:

| Field | Notes |
|---|---|
| `id: u8` | 1..=8; **1 is the default** |
| `name` | display name |
| `sex` | Male / Female (proportions + catalog grouping) |
| `body` | `BodyParams`: height, shoulder/hip width, build, limb lengths |
| `palette` | skin, hair, shirt, trousers, boots, belt (sRGB, opaque) |
| `hair` | `HairStyle` variant baked into the head model |
| `accessories` | `Vec<AccessoryDef>` — empty for now (see sockets) |

`humanoid.rs` builds bodies parametrically from the voxel-vehicle authoring
helpers (`box`/`fill`/`mirror_x_left_to_right`). **Adding a character = one
catalog entry, no new code.**

## First-person body

- Camera sits at the eye (top of head); the head part is hidden in first
  person. Torso follows camera yaw; arms/legs swing with movement speed
  (phase from distance travelled, amplitude from speed); idle = subtle
  breathing sway.
- Body is anchored to the player's feet position, so looking down shows
  torso / arms / legs below the view.
- Drawn every frame by `MarchOverlayRenderer` (`game/src/overlay.rs`) after
  vehicles. Verify no near-plane clipping when looking straight down
  (`MARCH_DEPTH_NEAR` = 1.0 cube); tune torso/eye offset if needed.

## Character select + persistence

- New screen between menu **New Game** and world generation:
  `game/src/character_select.rs`. 4×2 grid (male row, female row), arrows +
  Enter, mouse click; default selection = character 1; confirm starts the
  game.
- Preview: the selected character rendered rotating with the same
  `CharacterDrawer` (one code path; 2D sprite fallback only if cost is a
  problem).
- Persistence:
  - `profile.json` gains `character_id` (serde default 1) — preselects the
    next New Game.
  - Save `meta.json` `player_summary` gains `character` — Continue loads it.
    Contract change: update [../ux/SAVES.md](../ux/SAVES.md).

## Accessory sockets (future-ready)

Sockets are anchors in rig space: `head_top`, `feet`, `back`, `hand_l`,
`hand_r`. `AccessoryDef { model: VoxelModel, socket }` draws as an extra
instance following its socket part's transform. Phase 1 defines the sockets
and ships an empty list; the straw hat validates the system first.

## Task list

### P0 — contract + scaffolding
- [x] Claim a new **WP-CH** lane in [../WORK_PACKAGES.md](../WORK_PACKAGES.md)
      (paths: `engine/crates/voxel-character`, `game/src/character*.rs`,
      `game/src/profile.rs`, `game/src/overlay.rs`; must not touch:
      `server/`, voxel-vehicle internals).
- [x] Crate skeleton `engine/crates/voxel-character` (workspace member; deps:
      voxel-vehicle, voxel-bricks, voxel-march, voxel-engine, glam, wgpu,
      bytemuck).
- [x] Link this doc from [README.md](README.md) (gameplay index).

### P1 — model + rig + mesh (crate)
- [x] `CharacterDef` + `BodyParams` + `CharacterPalette` + `Sex` types.
- [x] `humanoid.rs`: parametric body builder (head/torso/arms/legs from
      box/fill/mirror helpers); pivot at feet; per-part authoring frame.
- [x] `CharacterRig`: part list + hinge/anchor points (neck, shoulders,
      hips) in character space.
- [x] `CharacterPose`: walk phase, swing amplitude, speed, pitch lean, idle
      sway → per-part `Mat4`.
- [x] Mesh cache: `build_mesh` per part at start-up (like tractors),
      `MeshId` per part.
- [x] `CharacterDrawer`: instanced pass mirroring `VehicleDrawer` (frame
      uniforms + per-part instance uniforms; depth test vs march depth;
      `SceneLighting`).
- [x] Unit tests: pose math (symmetric swing, zero at idle), mesh build
      (vertices > 0, normals), rig anchors inside part bounds.
- [ ] `cargo fmt` / `clippy -D warnings` / `test` green for the crate.

### P2 — 8 character designs
- [x] Palette contract: 4 male + 4 female skin/hair/clothing sets (diverse
      skin tones; earth/denim/plaid clothing; golden-hour saturation) —
      cross-check ART_DIRECTION.md.
- [x] Catalog `characters.rs`: `CharacterCatalog::ALL` — 8 `CharacterDef`
      entries; character 1 = default male farmer.
- [x] `HairStyle` variants (≥4: short, cap-cut, bun/ponytail, long) baked
      into the head model.
- [x] Body parameter spread: heights ≈ 64–70 voxels, builds slim↔sturdy,
      female proportions per owner ask.
- [ ] Debug preview screen (hidden key or menu entry) rendering all 8
      rotating via `CharacterDrawer` for visual sign-off.
      (Crate-side helper done: `CharacterPreview` in
      `voxel-character/src/preview.rs` draws all 8 rotating; screen
      wiring is a later phase.)
- [ ] Owner visual review of the 8 designs (screenshot pass).

### P3 — first-person body in game
- [x] Session holds the selected `CharacterDef` (from profile/save); passes
      it to the overlay.
- [x] `MarchOverlayRenderer`: add `CharacterDrawer`; upload the selected
      character's meshes at session start.
- [x] Per frame: build pose from player velocity + camera yaw/pitch; draw
      the body after vehicles.
- [ ] Hide head in first person; verify no clipping looking straight down;
      tune torso/eye offset.
- [ ] Walk animation tuning on foot: swing frequency/amplitude vs speed;
      idle sway; optional jump leg-tuck.
- [ ] Verify the body doesn't clip through the world on slopes (feet anchor
      follows the controller).
- [ ] Perf check on the 3060: F3 shows no regression (one character ≈ 6–12
      instances).

### P4 — character select + persistence
- [ ] `game/src/character_select.rs`: screen state between New Game and
      loading; 4×2 grid UI (reuse `settings_ui` / `ui_draw` patterns).
- [ ] Input: arrows / Enter / Esc, mouse click; default = character 1;
      confirm → `MenuAction::NewGame` carries the id.
- [ ] Rotating 3D preview of the selected character.
- [ ] `profile.json`: `character_id` field (serde default 1); preselect in
      the select screen.
- [ ] Save `meta.json`: `player_summary.character`; write on New World;
      read on Continue.
- [ ] Update [../ux/SAVES.md](../ux/SAVES.md) meta.json contract.
- [ ] Menu tests: select-screen entry/action tests mirroring `menu.rs`.

### P5 — accessory system (future-ready)
- [ ] `Socket` enum + socket anchors on the rig (`head_top`, `feet`, `back`,
      `hand_l`, `hand_r`).
- [ ] `AccessoryDef { model, socket }`; drawer draws accessories as extra
      instances following the socket part.
- [ ] Test accessory: straw hat on `head_top` (validates the system).
- [ ] Note for later: shop integration (WP-G08) can grant accessories — out
      of scope here.

### P6 — polish + docs
- [ ] F3/perf: character instance + draw-call counters (`voxel-prof` scope).
- [ ] Lighting cross-check: body under golden-hour sun/ambient/fog matches
      the world (screenshot pass).
- [ ] Third-person note: rig/drawer supports a chase camera later — not in
      this plan's scope.
- [ ] Docs: WORK_PACKAGES.md WP-CH entries complete; ART_DIRECTION
      cross-link; CHANGELOG + HANDOFF updates.
- [ ] Pre-push suite green (fmt, clippy, cargo test, python unittests).

## WP mapping (proposal)

| WP | Scope |
|---|---|
| WP-CH01 | P0 + P1 — crate: model, rig, pose, mesh, drawer |
| WP-CH02 | P2 — 8 character designs + debug preview |
| WP-CH03 | P3 — first-person body in session/overlay |
| WP-CH04 | P4 — character select screen + persistence |
| WP-CH05 | P5 — accessory sockets + straw hat |
| WP-CH06 | P6 — polish, perf, docs |

## Perf notes (RTX 3060 6 GB)

- One character ≈ 6 parts × a few hundred visible voxels; meshes built once
  at start-up (same pattern as the tractor catalog). Per frame: ~6–12
  instances in one instanced pass — negligible next to the 2.6 M-brick
  marcher. No shadows for the player body initially (vehicle ground shadow
  can be reused later).
