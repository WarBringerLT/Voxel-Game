# VG-50 — Marcher skip wins

Off `#58` / `204d74f`. Look lock: primary LOD 384/288 unchanged; art target `08-user-farm-look-target.png`.

## Shipped

1. Up-facing shadow rays: always 4× LOD start; column-max heightfield after ~96 cubes (video grass-column max). Medium near DDA 2400→768.
2. Off-map / leave-world air: jump to height-grid XZ entry (GPU + CPU).
3. Far macro-AO early-out (large footprint).

Rejected: 16×16 air tiles (tree-poisoned; standing slower).

## Lavapipe proxy (960×540, same 787756-brick map)

| View | Before | After |
|---|---|---|
| aerial | 315.0 | 258.2 (−18%) |
| standing | 182.6 | 164.1 (−10%) |
| farmyard | 275.6 | 194.1 (−30%) |
| road | 301.9 | 233.7 (−23%) |
| mean | 268.8 | 212.5 (−21%) |

CPU: off-map approach brick steps 52→26.

## Verify media

`media/window-verify/march-skip-{before,after}-*.png`, `march-skip-*-bench.log`, `march-skip-stats.txt`.
