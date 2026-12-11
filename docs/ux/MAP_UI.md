# Map UI — minimap & full map (`M`)

**Status:** Owner need — **LOCKED** intent.  
Realtime **minimap** + **full map on `M`** covering the **whole stock map** (`homestead_01`, 640×640 m).

English UI. Art/readability: [../art/ART_DIRECTION.md](../art/ART_DIRECTION.md). Plots: [../gameplay/PLOTS.md](../gameplay/PLOTS.md).

---

## v1 defaults (decisions)

| Topic | v1 default | Rationale |
|---|---|---|
| **Fog of war** | **Off** — entire stock map visible | Players must see for-sale land & shops; FoW fights FS fantasy. Optional FoW = Stage 6+ setting default Off |
| Minimap | **On** | Always-on orientation |
| Full map key | **`M`** toggle | Owner request |
| Pause under full map | Soft — world sim keeps ticking; vehicles optional hold | Avoid menu-feel disconnect on SP |
| North | North-up on full map; minimap rotates with yaw | Classic hybrid |

---

## Minimap (HUD)

| Trait | Spec |
|---|---|
| Corner | Bottom-right (Settings flip L/R later) |
| Rate | **Realtime** pose (every frame or ≤20 Hz if budgeted) |
| Radius | ~100–140 m visible (scales with 640 m world) |
| Draws | Coarse terrain tint, **roads**, plot outlines (owned vs unowned colours), self arrow, driven vehicle, coop peers, POI dots (house, silo, stores) |
| Input | No click-through; `M` opens full map |
| Perf | **Prebaked map atlas** + sprites — never a second ray-march |

Hide on splash / main menu; hide or freeze on ESC pause (default **hide**).

### Plot colours (minimap + full map)

| State | Fill (approx) | Outline |
|---|---|---|
| Owned by farm | Soft green `#3F7D3A` @ 35% | Bright green |
| Unowned / for sale | Warm gold wash `#EBB400` @ 25% | Amber |
| Locked / non-sale | Grey `#7A7A7A` @ 20% | Dark grey |
| Selected | White pulse | White |
| A★ objective (if unowned styling N/A) | Same as owned + star icon | — |

Player = white chevron; other vehicles = dark chevrons; shops = distinct POI glyphs.

---

## Full map (`M`) — whole stock map

| Trait | Spec |
|---|---|
| Extent | **Entire** playable envelope (640×640), not a cropped region |
| Projection | Orthographic top-down; pixel art / atlas friendly |
| Toggle | `M` open/close; **ESC** closes map before opening pause |
| Layers (bottom→top) | Atlas terrain → roads → plot fills → buildings → POIs → entities → selection |
| Panel | Click plot or POI → side panel (name, tier, area, rectangularity, £, Buy) |
| Legend | Owned / For sale / Locked / Stores / Silo / Home |
| Zoom | Scroll zoom; double-click reset to fit-all |
| Filter toggles | Plots · Vehicles · Shops (Stage 3+) |

### Markers (**required**)

- **Player** (and passenger note if any)  
- **All farm vehicles** (owned/leased) with type tint  
- **Shop POIs:** vehicle store, attachment store, mechanic  
- **Landmarks:** farmhouse, barn(s), sheds, bunker silo  
- Coop **peers**

---

## Data / rendering contract

1. Ship a **map atlas** texture (or streamed mips) authored from height + land-use — regenerate when stock map changes.  
2. Plot polygons from plot data overlay in UI space.  
3. Entity markers from sim transforms (host-auth in coop).  
4. No FoW mask texture in v1 (keep the hook: `fog_mask` optional later).

### Performance

- Atlas ≤ 2048² for 640 m (~0.3 m/px) acceptable; 1028² OK if soft.  
- Dynamic overlay is vector/SDF or CPU raster to a small RT.  
- Auto-quality: shrink minimap RT before killing crop LOD.

---

## Settings

| Setting | Default |
|---|---|
| Minimap | On |
| Minimap size | Medium |
| Full map key | `M` |
| Fog of war | **Off** (hidden until Stage 6+) |
| Rotate minimap with player | On |

---

## Work package hooks

- **WP-U06** — Minimap + `M` full map shell + colours  
- **WP-U07** — Plot select / buy panel wiring (depends shop + plots data)  
- **WP-C05** — Map atlas bake tool stub  

## Related

[MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [../gameplay/PLOTS.md](../gameplay/PLOTS.md) · [../gameplay/SHOPS_AND_UPGRADES.md](../gameplay/SHOPS_AND_UPGRADES.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
