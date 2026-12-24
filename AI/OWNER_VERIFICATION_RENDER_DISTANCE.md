# Owner verification package — render-distance overhaul (CP5)

**What this is:** the manual-verification pass for the render-distance /
LOD residency overhaul (Phases 1–3, 2026-12-23 … 2026-12-24). Everything
below runs on your PC (RTX 3060 Laptop 6 GB). No coding needed — settings
clicks, one terminal, and what to look for.

**State of the tree:** all changes are **uncommitted** on branch
`feat/voxel-props` (base commit `155ee47`). You handle git — nothing here
asks you to commit. PR #133 is untouched by this work.

---

## 0. Build and launch (so the logs are visible)

Open PowerShell in `D:\Programming\Voxel-Game` and run:

```
cargo build --release -p voxel_game
target\release\voxel_game.exe
```

(If you already built after 2026-12-24 ~14:53, the exe is current — the
build includes Phases 1–3 plus the Extreme loading fix.)

Launching from a terminal matters: the eviction/macro log lines below
print to that window. The F3 overlay is **on by default**; press **F3** to
hide/show it. **F4** = ray-step heatmap, **F5** = shadow technique.

---

## 1. Settings walkthrough (Video tab)

1. Open **Settings → Video**. Confirm the old **"Render distance"** row is
   **gone**. In its place:
   - **"View distance"** — slider, 50–200 %, step 5 %. This is the scale.
   - **"Distance presets"** — cycle button: Near → Mid → Normal → Far →
     VeryFar → Extreme. Clicking a preset also resets the scale to 100 %.
2. Click through **all six presets**. Each click changes both the streaming
   budget and the trace distance together; the F3 **RAM** row may step up at
   Far and beyond (the macro tier lives in system RAM, ≤ ~727 MiB at
   Extreme — normal).
3. **Save migration:** load any save created before 2026-12-23. The old
   render-distance value loads silently as the new View distance scale
   (one-way, no data loss). You should not notice anything except the new
   rows.
4. Your machine auto-picks **Normal** (6 GiB VRAM). That is the intended
   default — the auto table never goes below Normal.

**Expected:** no errors, no console spam at startup, settings persist after
restart.

---

## 2. F3 rows to read while playing

| Row | What "good" looks like |
|---|---|
| **FPS** | ≥ 60 at Normal farm play; at Extreme expect the tail to be bounded, not a 20-FPS collapse |
| **Frame** (mean ms) | Stable; brief spikes while new land streams are OK |
| **Low (1% avg)** | The row that mattered before — worst 1 % of frames should no longer crater at big presets |
| **RAM** | Steps up at Far+ (macro tier), then plateaus — it must not climb forever |
| **GPU util / VRAM** | VRAM plateaus (atlas cap); no runaway growth |

---

## 3. Log greps (the terminal window)

Look for these exact strings (Ctrl+F in the terminal, or scroll):

| Grep for | Meaning / expected |
|---|---|
| `GPU window:` | At **Extreme** the first number must be **≤ 3,565,158** (e.g. `GPU window: 3563010 of 5242540 bricks within 143 m`). If you ever see a request above ~3.57 M, the cap is broken — report it. |
| `Loading done → play` | **The loading screen finished.** Before the fix, Extreme hung here forever. This is the headline check. |
| `draining toward` | Eviction working (`voxel-upload: resident … above high water …; draining toward …`). Info-level, occasional — fine. |
| `full after eviction; dropped` | Bricks dropped because the atlas is truly full. At **Normal** this should be **absent or extremely rare**. At Extreme it may appear during fast motion — see §5 watch item. |
| `simulation could not keep up` | The sim stalled (e.g. `100.0 ms of wall time was dropped`). Absent = good; one-off during Extreme churn = note it, don't panic. |
| `macro summaries:` | Printed when the world closes (Drop). Format: `macro summaries: N blocks (X MiB), … mounts, … evicts, … resyncs, … aliases (grid side S)`. **`aliases` must be 0** — any non-zero count means two far blocks collided in the GPU grid; report it with the whole line. `grid side` should be 360 at Extreme, 192 at Normal. |
| `MAX_RESIDENT_BRICKS` | Should **never** appear as a warning/drop line anymore (the old spam source). |

---

## 4. Fly-through scenes (what to do, what to expect)

1. **Normal, new game:** load in, walk the farm, drive the tractor.
   *Expect:* no drop-spam, no void ring at the horizon, no visible
   popping/seams as land streams in.
2. **Extreme, load:** Settings → Video → Distance presets → click to
   **Extreme** → load a world (new game or existing save).
   *Expect:* the loading screen **completes** (this hung before the fix —
   that was the bug). Then fly/walk around: horizon renders to the haze,
   no black ring where bricks stop.
3. **Extreme, motion stress:** at Extreme, drive/fast-walk in circles for
   ~1 minute near the map edge.
   *Expect:* some `dropped` lines and possibly one `simulation could not
   keep up` during heavy churn — this is the **known zero-headroom watch
   item** (§6c). If it feels smooth, great; if it hitches, note when.
4. **Mid, load + play:** switch to **Mid**, load, play a round.
   *Expect:* same clean behaviour; Mid is the new intermediate preset.
5. **Preset switch mid-session:** while playing at Normal, cycle presets a
   few times. *Expect:* the view distance adapts without a crash or a
   stuck loading state.

---

## 5. Expected-results summary (pass/fail)

| # | Check | Pass |
|---|---|---|
| 1 | No `Render distance` row; View distance slider + Distance presets present | settings |
| 2 | Old save loads (migrated scale) | migration |
| 3 | **Extreme load completes — no hang** (`Loading done → play`) | **T1.10 — the headline** |
| 4 | No `MAX_RESIDENT_BRICKS` drop spam at Normal | Phase 1 |
| 5 | No void ring / seams / popping at the horizon | Phases 2–3 |
| 6 | `aliases: 0` in the macro Drop line | Phase 2 grid |
| 7 | FPS ≥ 60 at Normal; Extreme tail bounded | Phase 3 (probe numbers were within noise — your run is the real test) |
| 8 | Extreme motion: note any hitching (watch item §6c) | informational |

---

## 6. Owner decision list (your calls, no rush)

- **(a) T5.4 ladder extension.** One more intermediate preset between Mid
  and Far (drop ≈ 13 k cubes): GPU word grid 0.69 MiB, ~1.0 GiB RAM. Fits
  every existing clamp. Yes/no.
- **(b) Macro-first fallback reorder.** The far-band sampling chain
  currently checks fine bricks first, then the coarse tier. Reordering
  (macro first) was deferred at CP3 — the conservative chain ships and the
  tint-probe oracle proved the macro word is a safety net, not a daily
  path. Revisit only if you see far-band artifacts.
- **(c) Zero-headroom churn.** At Extreme the resident window sits exactly
  at the eviction high water, so heavy motion drains and refills it
  (observed once as ~135 k dropped bricks + a 100 ms stall during an
  automated probe). Your Normal auto-path has ~27 % headroom and never
  trips it. **If check #8 above shows hitching**, the concrete follow-up
  is a headroom margin (window ≤ high water × ~0.95) — a small change.
  Your call whether to do it.
- **(d) Your manual Extreme + Mid run** — that is this package (§4.2–4.4).

---

## 7. Rollback note

Everything is **uncommitted** on `feat/voxel-props` (`155ee47`). To undo:

- Individual files: `git checkout -- <path>` from `D:\Programming\Voxel-Game`.
- Whole feature set: `git stash` (yours) or ask the orchestrator for the
  exact path list — the changed files are all under `engine/crates/`,
  `game/src/`, `docs/`, and the `AI/` memory files.
- **Never commit** the untracked root junk: `artifacts/`, `*.bundle`,
  `*.patch`, `renders/`, `releases/`, `open-world-vehicles.patch` — those
  are not part of this work and must stay out of any commit.
- The three pre-existing git stashes are not part of this work.

---

## 8. Where the automated evidence lives (paths only — temp storage)

- Captures + probe logs:
  `C:\Users\WarBringerLT\AppData\Local\Temp\opencode\t3_evidence\`
  (`before\` / `after\`: color, steps, 8-phase jitter, probe logs)
- Binary snapshots (pre / pre+cap / post):
  `C:\Users\WarBringerLT\AppData\Local\Temp\opencode\t3_backup\`
- Numbers + decisions: `AI\PR_RENDER_DISTANCE_TASKS.md` (SSOT) and
  `docs\architecture\PERFORMANCE.md` (measured-results section).

*Temp storage gets cleaned eventually — if you want the captures kept,
copy the two folders somewhere durable before that happens.*