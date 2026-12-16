//! Game glue for crop growth on the calendar
//! (`docs/architecture/CROPS_AND_SEASONS.md`): gives the stock map's
//! pre-grown fields a sowing that matches their 1 Jun look, restores the
//! save's field state (`fields.bin` beside `clock.json`), feeds the clock
//! each sim step, and writes the save.

use std::fs;
use std::path::PathBuf;

use voxel_bricks::BrickMap;
use voxel_field::{CropKind, FieldMap, GrowthNow, StampBudget};
use voxel_time::GameClock;
use voxel_walkable_map::{PlotLayout, start_stage};

use crate::menu::MenuAction;

/// Growth tiles stamped on the loading screen (nearest the spawn first);
/// the rest follow in play under the per-tick budget.
pub const LOAD_GROWTH_TILES: usize = 20_000;

fn fields_path() -> PathBuf {
    crate::profile::save_dir().join("fields.bin")
}

/// Loader step, after the field scan and before the GPU upload: stock
/// growth, the save (Continue only), the clock, then stamps near `spawn`.
pub fn prepare(
    fields: &mut FieldMap,
    world: &mut BrickMap,
    plots: &PlotLayout,
    frontier: Option<&voxel_walkable_map::FrontierLayout>,
    clock: &GameClock,
    action: MenuAction,
    spawn: [f32; 3],
) {
    let started = std::time::Instant::now();
    // Stock fields look like 1 Jun 2026 with no time played.
    let start = GrowthNow::from_clock(&GameClock::default());
    let stock = fields.seed_stock_growth(start, |x, z, crop| {
        if !voxel_walkable_map::in_core(x, z) {
            // Open-world fields built round the spawn (the farm's plot
            // raster clamps outside its own area).
            return crate::frontier::stock_stage(frontier?, x, z, crop);
        }
        let plot = plots.plot_at(x as f32, z as f32)?;
        Some(start_stage(crop.map_crop(), plot.stage).index())
    });
    if action == MenuAction::Continue {
        load_into(fields);
    }
    fields.set_clock(clock);
    fields.set_growth_focus(spawn[0], spawn[2]);
    let queued = fields.update_growth();
    // Worked covers from the save come back in full; growth stages near
    // the spawn too, the rest stream in during play.
    while fields.dirty_len() > 0 || fields.fill_pending() > 0 {
        fields.stamp_budgeted(world, StampBudget { max_columns: 8192 });
    }
    fields.stamp_growth_tiles(world, LOAD_GROWTH_TILES);
    log::info!(
        "crop growth: {stock} stock tiles, {} sowings, {queued} tiles to re-stamp ({} left for play) in {:.1?}",
        fields.sowings().len(),
        fields.growth_pending(),
        started.elapsed()
    );
}

fn load_into(fields: &mut FieldMap) {
    let path = fields_path();
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    match fields.load_growth_bytes(&bytes) {
        Ok(stats) => log::info!(
            "fields.bin: {} tiles, {} columns, {} sowings",
            stats.tiles,
            stats.columns,
            stats.sowings
        ),
        Err(error) => log::warn!("fields.bin ignored: {error}"),
    }
}

/// Each sim step while the world runs: growth reads the clock (elapsed
/// game time only, so a paused clock grows nothing).
pub fn tick(fields: &mut FieldMap, clock: &GameClock, focus: [f32; 3]) {
    fields.set_clock(clock);
    fields.set_growth_focus(focus[0], focus[2]);
    fields.update_growth();
}

/// Writes `fields.bin` beside the clock, unless this is a test run.
pub fn save(fields: &FieldMap) {
    if crate::clock::saving_disabled() {
        return;
    }
    write(fields);
}

fn write(fields: &FieldMap) {
    let path = fields_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("bin.tmp");
    let bytes = fields.save_growth_bytes();
    if let Err(error) = fs::write(&tmp, &bytes).and_then(|_| fs::rename(&tmp, &path)) {
        log::warn!("could not save fields: {error}");
    }
}

/// "Sow Sep, Oct, Mar · late Nov, Apr" for notices and the shop.
pub fn sowing_hint(crop: CropKind) -> String {
    let cal = voxel_field::calendar(crop);
    let best = voxel_field::CropCalendar::months_label(cal.sow);
    if cal.late_sow == 0 {
        format!("sow {best}")
    } else {
        format!(
            "sow {best} (late {})",
            voxel_field::CropCalendar::months_label(cal.late_sow)
        )
    }
}

/// Notice for a refused sowing.
pub fn refusal_notice(crop: CropKind, month: u8) -> String {
    format!(
        "{} can't be sown in {} — {}",
        crop.label(),
        voxel_time::month_name(month),
        sowing_hint(crop)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_field::{AttachmentKind, Cover};

    #[test]
    fn fields_round_trip_through_the_save_folder() {
        crate::profile::with_temp_saves(|| {
            let mut clock = GameClock::default();
            clock.set_date(2026, 4, 1).unwrap();
            let mut f = FieldMap::from_builtin();
            for z in 0..32 {
                for x in 0..32 {
                    f.register_column(x, z, CropKind::Wheat, Cover::Ploughed);
                }
            }
            f.set_clock(&clock);
            f.set_seed_crop(Some(CropKind::Potato));
            for z in 0..32 {
                for x in 0..32 {
                    f.apply_tool(x, z, AttachmentKind::Seeder, 0.0);
                }
            }
            write(&f);
            let mut g = FieldMap::from_builtin();
            for z in 0..32 {
                for x in 0..32 {
                    g.register_column(x, z, CropKind::Wheat, Cover::Ploughed);
                }
            }
            load_into(&mut g);
            clock.add_months(2);
            g.set_clock(&clock);
            let st = g.crop_status(4, 4).expect("restored sowing");
            assert_eq!(st.crop, CropKind::Potato);
            assert_eq!(st.state.visual_stage(), 2);
        });
    }

    #[test]
    fn refusal_names_the_months() {
        let text = refusal_notice(CropKind::Wheat, 6);
        assert!(text.contains("June"), "{text}");
        assert!(text.contains("Sep"), "{text}");
    }
}
