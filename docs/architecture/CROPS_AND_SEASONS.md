# Crops and seasons (crop calendar, growth, withering)

Crop growth runs on the game calendar (`docs/architecture/GAME_TIME.md`: 12 months × 3 days, one game day = 40 real minutes, so **one month = 2 real hours**). Farming Simulator style: each seed has a sowing window, grows month by month, is ready in its harvest window, and withers if left too long. Decision row: `AI/DECISIONS.md` D43.

Code:

* Data: [`assets/crops.toml`](../../assets/crops.toml), embedded in voxel-field.
* Calendar maths: `engine/crates/voxel-field/src/calendar.rs` (`CropCalendar`, `CropState`).
* Sowings, stage stamps and save format: `engine/crates/voxel-field/src/growth.rs`.
* Game glue (load, tick, save, notices): `game/src/crop_growth.rs`. HUD: `game/src/field_hud.rs`, `hud.rs`. Shop strip: `game/src/shop.rs`.

## Crop calendar

| Crop | Best sowing (100 %) | Late sowing (penalised) | Growth by month | Growth needed | Ready (best sowing) | Ripe for | Withers over |
|---|---|---|---|---|---|---|---|
| Wheat (winter + spring) | Sep, Oct, Mar | Nov, Apr (80 %) | Mar–Aug 1, Sep–Oct 0.5, Nov–Feb 0 | 5 months | Jul–Aug | 1 month | 1 month |
| Carrots | Apr, May | Mar, Jun (80 %) | Apr–Sep 1, Mar/Oct 0.5, Nov–Feb 0 | 4 | Aug–Oct | 2 | 1 |
| Potatoes | Apr | Mar, May (80 %) | Apr–Sep 1, Mar/Oct 0.5, Nov–Feb 0 | 4 | Aug–Oct | 2 | 1 |
| Grass (hay) | Mar, Apr, Aug | May, Sep (80 %) | Mar–Oct 1, Nov–Feb 0 | 2 | May–Jul, Oct | 2 | 2 |
| Sugarcane | Mar, Apr | May (80 %) | Mar–Nov 1, Dec–Feb 0 | 7 | Oct–Nov | 1 | 1 |
| Sunflowers | Apr, May | Jun (80 %) | Apr–Oct 1, Mar 0.5, Nov–Feb 0 | 5 | Sep–Oct | 1 | 1 |

Examples: wheat sown 1 Sep is ready **1 Jul** (Sep + Oct give 1 month of growth, winter is dormant, Mar–Jun give 4); wheat sown 1 Mar is ready 1 Aug; potatoes sown 1 Apr are ready 1 Aug. A unit test checks that every best-window sowing (first and last moment of the month) ripens inside the crop's harvest months.

### Sowing rule and yield curve

* **Best month**: sowing factor 1.0.
* **Late month**: 1.0 − **0.20 per month** of distance to the nearest best month (around the year), floor 0.40. With today's table every late month is one month away, so 80 %.
* **Any other month: refused.** The seed drill does not sow (the soil stays ploughed / cultivated) and the HUD notice says e.g. "Wheat can't be sown in June — sow Mar, Sep, Oct (late Apr, Nov)". Pressing G on the seed drill also warns when the chosen seed is out of season.
* **Withering**: a ripe crop keeps its full yield for `ripe_months`, then the yield falls linearly to 0 over `wither_months`; at 0 the field is **withered** (HUD "Withered", harvest gives nothing). Withering counts elapsed game time, winter included. The plants keep the ripe look (no withered block yet).
* **Yield %** shown on the HUD = sowing factor × withering factor. Harvest output = yield % when ripe, or yield % × growth fraction when cut early. Today the only harvest that produces something is grass: collected hay liters per column are multiplied by it. Fertilizer does not change growth or yield yet (the old fake "fertilizer shortens stages" countdown is gone).
* **Winter**: months with growth 0 are dormant (HUD "(dormant)"). No frost kill: a summer crop left in the field over winter just stops growing and withers by time. Kept simple on purpose.

## Growth model

* Each sown area remembers a **sowing**: crop, calendar day of sowing, the clock's **elapsed** game days at sowing, and the sowing factor. Growth at any moment = Σ (month growth rate × time spent in that month) from the sowing date for (elapsed now − elapsed at sowing) days, walking the crop's own calendar on from its sowing date.
* Only **elapsed** time counts (`GameClock::game_days_elapsed`): play and the time skips (`add_days`, `add_months`, `--skip-days`) grow crops; calendar jumps (`set_date`, `--date`) and backwards date sets change nothing and never un-grow a crop; a paused clock (pause menu, dev pause) grows nothing.
* Looks: below 8 % the drilled seed rows stay. From there to ripe the plants grow taller in 32 small steps (`CropState::visual_step`, `CropLook::growing`), taking the seedling, growing (≥ 30 %) and mature (≥ 60 %) colours on the way. Ripening is a separate final form (`CropLook::for_stage(.., Ripe, ..)`): taller, with its ripe colours (wheat turns from green to gold). The HUD shows "stage n of m · p%" with each crop's own stage count (`stages` in the table: grass 3, wheat / potato 4, carrot / sunflower 5, sugarcane 6); the last stage is reserved for ripe, which reads "Stage: Ready to harvest".

### Storage and stamping

* Field columns live in 16 × 16-column tiles (`FieldMap`). A tile with sown / growing columns points at one sowing; columns sown in the same game hour share one sowing (`SAME_SOWING_DAYS`), so a whole field is a handful of sowings. Re-sowing part of a tile later resets that 40 cm tile's sowing (a seam effect only).
* Every sim step the game feeds the clock (`crop_growth::tick`). At most every 15 game minutes the sowings are re-evaluated; a sowing whose visual step changed queues its tiles. The queued tile **nearest the player** is always stamped next, across all sowings, and the order follows the player as they move.
* `FieldMap::stamp_budgeted` (the existing per-tick stamp path) stamps 2 growth tiles (≈ 512 columns) per tick after the tool stamps, and while tiles within about 30 m are waiting, up to 12 more within 3 ms. A sown column emerges as plants on the drilled rows (the row slot and its neighbours, ~70 %); stock columns keep the generator's planting pattern, and leaves or heads overhanging from a neighbour are cleared, not turned into stalks. Deep inside a field (≥ 56 cubes from its edge) tall crops are hollowed under the head like the generator does; the existing fill keeps them full next to worked ground.
* A big skip (or a Continue far into the season) re-stamps whole fields: the area around the spawn is stamped on the loading screen (`LOAD_GROWTH_TILES` = 20 000 tiles), the rest streams in during play.

## Start state (1 Jun 2026)

The generator clamps each rolled plot stage to what the crop plausibly looks like on 1 June (`voxel_walkable_map::start_stage`, generator version 18; 19 once merged with the field-edge fix):

| Crop | Stages on 1 Jun |
|---|---|
| Wheat | growing or mature (seedling → growing, ripe → mature) |
| Carrots, potatoes, sugarcane, sunflowers | seedling or growing (mature / ripe → growing) |
| Grass | any (the two tutorial grass fields stay ripe: first cut) |

At load, every growing tile inside a numbered plot gets a **stock sowing** whose growth matches its generated stage on 1 Jun with no time played (seedling 12 %, growing 35 %, mature 70 %, ripe 100 %), back-solved through the calendar (mature winter wheat → sown 1 Oct, ready mid July). So the farm looks exactly as generated at the start and then grows on. Columns outside numbered plots stay static.

## Save (`fields.bin`)

`fields.bin` sits in the save folder beside `clock.json` (`profile::save_dir()`), written with the clock (every 60 real seconds of play and when play ends; never on test runs). Binary, little-endian, because it holds per-column covers:

```
"VXFS"  u16 version = 3
u32 sowings; each: u8 crop, u8 stock, f32 factor, f64 sown_elapsed_days, f64 sown_calendar_day
u32 tiles;   each: i32 tile_x, i32 tile_z, u32 sowing (1-based, 0 = none),
             u16 len, len bytes of run-length pairs (count 1–255, meta byte) for the 256 columns,
             then (version 2) u16 len and run-length pairs of the residue byte
             (kind in bits 0–3: 0 none, 1 grass, 2 hay, 3 straw; amount in bits 4–5),
             then (version 3) f64 grass mow time in elapsed days (not finite = none)

Version-1 and -2 files still load: covers and sowings as before; version 1 has residue all zero, and neither has a mow time (regrowth starts at load). Continue restamps residue from the loaded bytes.
```

Only tiles changed since the map scan are written (tools, sowing, emergence). The column meta byte is the in-memory one: crop (bits 0–2), cover (bits 3–5), fertilized (bit 6), rows along X (bit 7). Continue scans the stock map, re-creates the stock sowings, applies the save (worked covers are stamped back on the loading screen, sowings restored), then evaluates growth for the saved clock. New Game ignores the file (overwritten at the next save). A truncated or foreign file is rejected whole and logged.

## Launch arguments (tests)

| Argument | Effect |
|---|---|
| `--date YYYY-MM-DD` | Calendar jump (sowing windows / shop strip follow; crops do not grow) |
| `--skip-days N` | Skip N game days after loading (counts as elapsed: crops grow) |
| `--time-scale X` | Faster clock |

All are test-only and never saved.

## UI

* **Field HUD** (looked-at or stood-on column): crop, "Stage n of m · p%" (or "Sown"), "Ready in N days" / "Withered" (a ripe crop reads "Stage: Ready to harvest" instead, also while the swath in front is already cut) (+ "(dormant)" in a no-growth month), "Yield p%", fertilized.
* **Seed shop**: each seed row has a 12-month strip (top half sowing: green best, pale green late; bottom half harvest: gold), the current month framed, and "Sow now" / "Not now".
