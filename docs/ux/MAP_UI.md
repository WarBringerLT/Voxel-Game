# Map UI — minimap & full map (`M`)

**Status:** Owner need — **LOCKED** intent.  
Realtime **minimap** + **full map on `M`** covering the **whole** stock map (`homestead_01`, **1280×1280 m**).

**Layout atlas source of truth for authorship:** [../art/refs/07-homestead-map-v1.png](../art/refs/07-homestead-map-v1.png).  
Plots: [../gameplay/PLOTS.md](../gameplay/PLOTS.md). Art: [../art/ART_DIRECTION.md](../art/ART_DIRECTION.md).

---

## v1 defaults (decisions)

| Topic | v1 default | Rationale |
|---|---|---|
| **Fog of war** | **Off** | See all for-sale land & collection hubs |
| Minimap | **On** | Orientation on large map |
| Full map key | **`M`** | Owner request |
| Map **art** decorations | **No** fence lines, **no** vehicles, **no** bottom legend baked into the image | Owner iteration on map-v1 |
| Plot labels | **Number + size** (ha; a and m² when zoomed) drawn as UI over the map (owner 2026-12-12, D39) | Clickable numbered plots |
| Runtime markers | Player / peers / owned vehicles **as UI sprites** OK | Distinct from baked map art |
| Pause under full map | Soft tick | SP feel |
| North | North-up full map; minimap follows yaw | Classic |

---

## Minimap (HUD)

| Trait | Spec |
|---|---|
| Corner | Bottom-right (flip later) |
| Rate | Realtime pose |
| Radius | ~150–200 m (scaled for 1280²) |
| Draws | Atlas tint, **asphalt**, owned/unowned plot **fills** (no fence strokes), self arrow, vehicle sprites, POI dots (home, stores, collection) |
| Perf | Prebaked atlas + sprites — never a second ray-march |

### Plot colours

| State | Fill | Stroke |
|---|---|---|
| Owned | Soft green `#3F7D3A` @ ~35% | Soft edge only (no fence art) |
| For sale | Gold `#EBB400` @ ~25% | Soft amber edge |
| Locked / forest | Grey-green | Muted |
| Selected | White pulse | — |

---

## Full map (`M`)

| Trait | Spec |
|---|---|
| Extent | Entire **1280×1280** envelope |
| Projection | Orthographic top-down |
| Layers | Atlas → roads → plot fills → buildings/collection POIs → **runtime** entity markers → selection |
| Side panel | Plot/POI stats + Buy (text lives **here**, never burned into atlas) |
| On-map text | **Forbidden** on atlas (no ha labels, no legend strip) |
| Legend | Optional **UI chrome** outside the atlas (settings); default **off** to match map-v1 |
| Zoom | Scroll; fit-all reset |

### Markers

**Baked into atlas / world:** buildings, sheds, silos, stores, roads, crops, trees, hills — **no vehicles**.  
**Runtime UI only:** player, coop peers, owned/leased vehicles, selection highlight.

POIs: farmhouse+barn (compact SE), commercial yard (SW), collection hubs (bunker/grass silos, wheat, beet, other), field sheds on mid/large plots.

---

## Data / performance

- Atlas for 1280 m: prefer **2048²–4096²** mips; soft OK.  
- Plot fills from polygon data, not fence geometry.  
- Auto-quality: shrink minimap RT before crop LOD.

## Settings

| Setting | Default |
|---|---|
| Minimap | On |
| Minimap size | Medium |
| Full map key | `M` |
| Fog of war | Off |
| Show map legend chrome | Off |
| Rotate minimap | On |

## WPs

WP-U06 map shell · WP-U07 panel · WP-C05 atlas bake from height + land-use (align to map-v1).

## Related

[MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [../gameplay/PLOTS.md](../gameplay/PLOTS.md) · [../gameplay/SHOPS_AND_UPGRADES.md](../gameplay/SHOPS_AND_UPGRADES.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
