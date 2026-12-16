//! Story glue (`docs/gameplay/STORY_AND_PROGRESSION.md` §1–6): feeds the
//! quest chain from game state, charges lease rent, sells trailer loads,
//! refuels, refills the sprayer, and saves it all to `progress.json`.
//!
//! [`Story::fields`] and [`Story::crops`] hold the per-field progress the
//! quests and the Farm panel read; the harvester is saved here too.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use voxel_economy::{LeaseLedger, Produce, refuel, sale_payout_pence, tractor_fuel};
use voxel_field::{CropKind, FieldMap};
use voxel_quest::{
    ALPHA_MODAL_TEXT, FieldStatus, QuestEvent, QuestId, QuestLog, QuestOutput, QuestView,
    WorldStatus,
};
use voxel_time::GameClock;
use voxel_vehicle::ImplementKind;
use voxel_walkable_map::{shop_stands, starter_field_rects};

use crate::combine::{Combine, CombineSave, HeaderSave};
use crate::machinery::{Cargo, Machinery};
use crate::profile::{self, format_money};
use crate::shop::{Inventory, equipment_of};
use crate::theme::{self, Icon, Rect, State};
use crate::ui_draw::UiDraw;
use crate::ui_fx::{QUEST_STRIKE, QUEST_TICK, QuestCard};

/// Depth (cubes) of the field strip read each tick. A whole field is millions
/// of columns, so both fields are refreshed over about a second.
const STRIP_DEPTH: i32 = 64;
/// Fertilized columns are sampled every this many cubes.
const SAMPLE_STEP: usize = 8;
/// Trailer this close to the silo grate can dump (cubes, ≈ 8 m).
const DUMP_REACH: f32 = 320.0;
/// Tractor this close to the yard can refuel (cubes, ≈ 23 m).
const FARM_REACH: f32 = 900.0;
/// Tractor or trailer this close to a shop stand counts as "at the shop".
const SHOP_APRON: f32 = 700.0;
/// Sprayer this close to the trailer can be refilled (cubes, ≈ 10 m).
const REFILL_REACH: f32 = 400.0;
/// Vehicle this close to a petrol pump can refuel (cubes, ≈ 7 m).
const PUMP_REACH: f32 = 280.0;
/// At a petrol station any tank not (nearly) full offers a refuel.
const STATION_REFUEL_BELOW: f32 = 0.98;
/// Fuel below this share of the tank offers a refuel.
const REFUEL_BELOW: f32 = 0.7;
/// Delivered to a tractor that ran dry away from the pumps.
const JERRY_CAN_L: f32 = 10.0;

fn save_path() -> PathBuf {
    profile::save_dir().join("progress.json")
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SaveFile {
    quest: QuestLog,
    leases: LeaseLedger,
    trailer_l: f32,
    trailer: Cargo,
    collector_l: f32,
    sprayer_l: f32,
    drill_l: [f32; 2],
    harvester: Option<CombineSave>,
    /// Headers standing in the world.
    headers: Vec<HeaderSave>,
    /// Wear of every machine (`Machinery::condition_book` keys); missing
    /// entries (older saves) mean new.
    condition: std::collections::BTreeMap<String, f32>,
}

/// Deletes the story, wallet and inventory of the previous game.
pub fn reset_for_new_game() {
    if crate::clock::saving_disabled() {
        return;
    }
    let _ = fs::remove_file(save_path());
    let _ = fs::remove_file(profile::save_dir().join("inventory.json"));
    profile::save_money_pence(profile::STARTING_WALLET_PENCE);
}

/// Progress of one starter field, gathered strip by strip.
#[derive(Debug, Clone, Default)]
struct FieldPass {
    /// Where the next strip starts; `None` = the field's near edge.
    next_z: Option<i32>,
    columns: f64,
    mowed: f64,
    ploughed: f64,
    sown_wheat: f64,
    harvested: f64,
    samples: u32,
    fertilized: u32,
    growth: Option<(u8, u8)>,
    /// Sown columns per crop, and each crop's least advanced growth.
    sown_by_crop: [f64; 8],
    growth_by_crop: [Option<(u8, u8, Option<u8>)>; 8],
}

/// What the Farm panel shows beside [`FieldStatus`]: the main crop.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FieldCrop {
    pub crop: Option<CropKind>,
    /// Share of the field with a crop in the ground, 0..1.
    pub sown: f32,
    /// `(stage, stages, month ripe)`.
    pub growth: Option<(u8, u8, Option<u8>)>,
}

impl FieldPass {
    /// Reads the next strip; `Some` when the whole field has been read.
    fn advance(
        &mut self,
        fields: &FieldMap,
        [x0, z0, x1, z1]: [i32; 4],
    ) -> Option<(FieldStatus, FieldCrop)> {
        let from = self.next_z.unwrap_or(z0);
        let to = ((from.div_euclid(STRIP_DEPTH) + 1) * STRIP_DEPTH).min(z1);
        if let Some(p) = fields.field_progress([x0, from, x1, to]) {
            let n = p.columns as f64;
            self.columns += n;
            self.mowed += n * f64::from(p.mowed_pct);
            self.ploughed += n * f64::from(p.ploughed_pct);
            self.harvested += n * f64::from(p.harvested_pct);
            if let Some(crop) = p.crop {
                let k = crop as usize & 7;
                self.sown_by_crop[k] += n * f64::from(p.sown_pct);
                if let Some(g) = p.growth
                    && self.growth_by_crop[k].is_none_or(|(s, _, _)| g.stage < s)
                {
                    self.growth_by_crop[k] = Some((g.stage, g.stages, g.ready_month));
                }
            }
            if p.crop == Some(CropKind::Wheat) {
                self.sown_wheat += n * f64::from(p.sown_pct);
                if let Some(g) = p.growth {
                    let least = self.growth.map_or(g.stage, |(s, _)| s.min(g.stage));
                    self.growth = Some((least, g.stages));
                }
            }
        }
        for z in (from..to).step_by(SAMPLE_STEP) {
            for x in (x0..x1).step_by(SAMPLE_STEP) {
                if let Some(cell) = fields.cell(x, z) {
                    self.samples += 1;
                    self.fertilized += u32::from(cell.fertilized);
                }
            }
        }
        self.next_z = Some(to);
        if to < z1 {
            return None;
        }
        let done = std::mem::take(self);
        let share = |sum: f64| (sum / done.columns.max(1.0) / 100.0) as f32;
        let (growth_stage, growth_stages) = done.growth.unwrap_or_default();
        let main = (0..8u8)
            .max_by(|&a, &b| {
                done.sown_by_crop[a as usize].total_cmp(&done.sown_by_crop[b as usize])
            })
            .filter(|&k| done.sown_by_crop[k as usize] > 0.0);
        let crop = FieldCrop {
            crop: main.and_then(CropKind::from_u8),
            sown: share(done.sown_by_crop.iter().sum()),
            growth: main.and_then(|k| done.growth_by_crop[k as usize]),
        };
        let status = FieldStatus {
            mowed: share(done.mowed),
            ploughed: share(done.ploughed),
            sown_wheat: share(done.sown_wheat),
            fertilized: done.fertilized as f32 / done.samples.max(1) as f32,
            growth_stage,
            growth_stages,
            wheat_harvested: share(done.harvested),
        };
        Some((status, crop))
    }
}

/// Something `F` does here, ahead of getting out of the tractor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Sell,
    RefillSprayer,
    RefillDrill,
    Refuel(f32),
    /// Repair everything standing in the garage for this many pence.
    Repair(i64),
}

/// Quest HUD and alpha modal, copied into the render snapshot.
#[derive(Debug, Clone)]
pub struct StoryHud {
    pub quest: QuestView,
    pub modal: bool,
    pub ok_hover: bool,
    pub owed_pence: i64,
}

pub struct Story {
    pub log: QuestLog,
    pub leases: LeaseLedger,
    /// The sale message, shown with what the next quest step says.
    receipt: Option<String>,
    /// Events for the next quest step.
    pub events: Vec<QuestEvent>,
    /// `[field 1, field 2]`, refreshed about once a second.
    pub fields: [FieldStatus; 2],
    /// Main crop of each field, refreshed with [`Self::fields`].
    pub crops: [FieldCrop; 2],
    passes: [FieldPass; 2],
    scanning: usize,
    /// Latest status fed to the quest log.
    status: WorldStatus,
    /// The welcome modal is up (it takes all input).
    pub modal: bool,
    pub ok_hover: bool,
    /// Lock implements until leased or bought, and spend fertilizer (off in
    /// scripted and capture runs).
    gating: bool,
    silo_grate: [f32; 2],
    yard: [f32; 2],
    /// Petrol station pumps (open world), `(x, z)` cubes.
    pumps: Vec<[f32; 2]>,
    /// The mechanic garage's door; machines near it can be repaired.
    pub garage: Option<voxel_walkable_map::GarageDoorSpec>,
}

fn dist(a: [f32; 3], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[1])
}

fn near_shop(at: [f32; 3]) -> bool {
    shop_stands()
        .iter()
        .any(|s| dist(at, [s.feet[0], s.feet[2]]) <= SHOP_APRON)
}

impl Story {
    /// Loads `progress.json` and restores the loads onto `machinery`.
    /// `interactive` is false for scripted and capture runs.
    pub fn load(
        machinery: &mut Machinery,
        silo_grate: [f32; 2],
        yard: [f32; 2],
        interactive: bool,
    ) -> Self {
        let saved: Option<SaveFile> = fs::read_to_string(save_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        let first_run = saved.is_none();
        let saved = saved.unwrap_or_default();
        if let Some(t) = machinery.farm_unit_mut(ImplementKind::GrassTrailer) {
            t.hopper_l = saved.trailer_l;
            t.cargo = saved.trailer;
        }
        if let Some(c) = machinery.farm_unit_mut(ImplementKind::GrassCollector) {
            c.hopper_l = saved.collector_l;
        }
        if let Some(s) = machinery.farm_unit_mut(ImplementKind::Sprayer) {
            s.hopper_l = saved.sprayer_l;
        }
        if let Some(d) = machinery.farm_unit_mut(ImplementKind::Seeder) {
            d.seed_l = saved.drill_l;
        }
        machinery.combine = saved.harvester.map(Combine::restore);
        machinery.restore_headers(&saved.headers);
        machinery.apply_condition_book(&saved.condition);
        let status = WorldStatus::default();
        let story = Self {
            modal: interactive && !saved.quest.alpha_modal_shown(),
            log: saved.quest,
            leases: saved.leases,
            events: Vec::new(),
            receipt: None,
            fields: Default::default(),
            crops: Default::default(),
            passes: Default::default(),
            scanning: 0,
            status,
            ok_hover: false,
            gating: interactive,
            silo_grate,
            yard,
            pumps: Vec::new(),
            garage: None,
        };
        // A new farm (or a save from before the story) needs enough to lease
        // the first two attachments.
        if first_run && !crate::clock::saving_disabled() {
            if profile::money_pence() < profile::STARTING_WALLET_PENCE {
                profile::save_money_pence(profile::STARTING_WALLET_PENCE);
            }
            story.save(machinery);
        }
        story
    }

    pub fn save(&self, machinery: &Machinery) {
        if crate::clock::saving_disabled() {
            return;
        }
        let load = |kind| machinery.farm_unit(kind).map_or(0.0, |i| i.hopper_l);
        let file = SaveFile {
            quest: self.log.clone(),
            leases: self.leases.clone(),
            trailer_l: load(ImplementKind::GrassTrailer),
            trailer: machinery
                .farm_unit(ImplementKind::GrassTrailer)
                .map(|i| i.cargo)
                .unwrap_or_default(),
            collector_l: load(ImplementKind::GrassCollector),
            sprayer_l: load(ImplementKind::Sprayer),
            drill_l: machinery
                .farm_unit(ImplementKind::Seeder)
                .map(|i| i.seed_l)
                .unwrap_or_default(),
            harvester: machinery
                .combine
                .as_ref()
                .filter(|c| !c.dev)
                .map(Combine::save),
            headers: machinery.saved_headers(),
            condition: machinery.condition_book(),
        };
        let path = save_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let result = serde_json::to_string_pretty(&file)
            .map_err(std::io::Error::other)
            .and_then(|body| fs::write(&path, body));
        if let Err(error) = result {
            log::warn!("could not save progress: {error}");
        }
    }

    pub fn accept_modal(&mut self) {
        self.modal = false;
        self.events.push(QuestEvent::AlphaModalOk);
    }

    /// One sim step while the world runs.
    pub fn tick(
        &mut self,
        machinery: &mut Machinery,
        fields: &FieldMap,
        clock: &GameClock,
        inventory: &mut Inventory,
        money_pence: &mut i64,
    ) {
        let mut changed = false;
        let mut lines: Vec<String> = self.receipt.take().into_iter().collect();

        let k = self.scanning;
        if let Some((status, crop)) = self.passes[k].advance(fields, starter_field_rects()[k].1) {
            self.fields[k] = status;
            self.crops[k] = crop;
            self.scanning = 1 - k;
        }

        // Lease rent.
        let today = clock.game_days_elapsed().floor() as u64;
        let before = self.leases.clone();
        let charge = self.leases.charge(today, *money_pence);
        if charge.paid_pence > 0
            && let Some(next) = profile::try_spend(charge.paid_pence)
        {
            *money_pence = next;
            lines.push(format!("Lease rent {}", format_money(charge.paid_pence)));
        }
        changed |= self.leases != before;

        if self.gating {
            machinery.uses_supplies = true;
            machinery.locked = ImplementKind::ALL
                .into_iter()
                .filter(|&kind| !inventory.owns(kind) && !self.leases.is_leased(equipment_of(kind)))
                .collect();
        }

        // Running-cost balance (§6.6): a stock tank lasts 30–40 minutes.
        if let Some(fuel) = tractor_fuel(machinery.tractor.kind.id()) {
            machinery.tractor.spec.fuel_idle_lph = fuel.idle_lph();
            machinery.tractor.spec.fuel_full_lph = fuel.full_lph();
        }

        if let Some(line) = load_bags(machinery, inventory) {
            lines.push(line);
            changed = true;
        }

        self.status = self.world_status(machinery, *money_pence);
        let events = std::mem::take(&mut self.events);
        changed |= !events.is_empty();
        for out in self.log.step(&events, &self.status) {
            changed = true;
            match out {
                QuestOutput::Completed(id) => lines.push(format!("Done: {}", id.title())),
                QuestOutput::PayBonus { pence } => {
                    *money_pence = profile::add_money(pence);
                    lines.push(format!("First delivery bonus {}", format_money(pence)));
                }
                QuestOutput::GrandpaNod => lines.push("Grandpa gives you a proud nod".into()),
                QuestOutput::ChapterStarted(n) => lines.push(format!("Chapter {n}")),
                QuestOutput::ExpansionUnlocked => lines.push("Expansion unlocked".into()),
            }
        }
        if !lines.is_empty() {
            machinery.notice(lines.join(" · "));
        }
        if changed {
            self.save(machinery);
        }
    }

    fn world_status(&self, machinery: &Machinery, money_pence: i64) -> WorldStatus {
        let hitched =
            |kind: ImplementKind| machinery.farm_unit(kind).is_some_and(|i| i.state.attached);
        let has = |kind: ImplementKind| !machinery.locked.contains(&kind);
        let trailer = machinery.farm_unit(ImplementKind::GrassTrailer);
        let litres = |produce: Produce| {
            trailer
                .filter(|t| t.cargo.produce == Some(produce))
                .map_or(0.0, |t| t.hopper_l)
        };
        WorldStatus {
            seated_in_tractor: machinery.tractor.occupied,
            front_mower_hitched: hitched(ImplementKind::FrontMower),
            front_mower_parked: !hitched(ImplementKind::FrontMower)
                && machinery.is_parked(ImplementKind::FrontMower),
            has_grass_collector: self.gating && has(ImplementKind::GrassCollector),
            has_grass_trailer: self.gating && has(ImplementKind::GrassTrailer),
            trailer_grass_l: litres(Produce::Grass),
            trailer_wheat_l: litres(Produce::Wheat),
            trailer_capacity_l: trailer.map_or(0.0, |t| t.spec.capacity_l),
            wheat_seed_aboard: trailer.is_some_and(|t| t.cargo.seed_bags > 0),
            // The quests are about wheat: sunflower seed does not count.
            harvester_tank_l: machinery
                .combine
                .as_ref()
                .filter(|c| c.h.tank_crop() != Some(CropKind::Sunflower))
                .map_or(0.0, |c| c.h.tank_l),
            harvester_capacity_l: machinery.combine.as_ref().map_or(0.0, |c| c.h.spec.tank_l),
            wallet_pence: money_pence,
            fields: self.fields,
        }
    }

    /// What `F` would do here, with its prompt. `at` is the vehicle when
    /// `seated`, else the player's feet.
    pub fn action(
        &self,
        machinery: &Machinery,
        money_pence: i64,
        seated: bool,
        at: [f32; 3],
    ) -> Option<(Action, String)> {
        if let Some(t) = machinery.farm_unit(ImplementKind::GrassTrailer)
            && let Some(produce) = t.cargo.produce
            && t.hopper_l >= 1.0
            && dist(t.state.pos, self.silo_grate) <= DUMP_REACH
            && dist(at, self.silo_grate) <= DUMP_REACH * 2.0
        {
            let pay = sale_payout_pence(produce, t.hopper_l);
            let text = format!(
                "Press F to dump and sell {:.0} L for {}",
                t.hopper_l,
                format_money(pay)
            );
            return Some((Action::Sell, text));
        }
        if let Some((bags, pos)) = machinery.sprayer_refill()
            && dist(at, [pos[0], pos[2]]) <= REFILL_REACH
        {
            let text = format!("Press F to refill the sprayer ({bags} fertilizer bags)");
            return Some((Action::RefillSprayer, text));
        }
        if let Some((bags, crop, pos)) = machinery.drill_refill()
            && dist(at, [pos[0], pos[2]]) <= REFILL_REACH
        {
            let text = format!(
                "Press F to fill the seed drill ({bags} bags of {} seed)",
                crop.label()
            );
            return Some((Action::RefillDrill, text));
        }
        if let Some(inside) = self.garage_zone()
            && inside(at)
        {
            let bills = machinery.repairs(&inside);
            let total: i64 = bills.iter().map(|b| b.2).sum();
            if total > 0 {
                let what = if bills.len() == 1 {
                    format!("the {}", bills[0].0.to_lowercase())
                } else {
                    format!("{} machines", bills.len())
                };
                let worst = bills.iter().map(|b| b.1).fold(1.0, f32::min);
                let text = format!(
                    "Press F to repair {what} ({:.0}% → 100%) for {}",
                    worst * 100.0,
                    format_money(total)
                );
                return Some((Action::Repair(total), text));
            }
        }
        if !seated {
            return None;
        }
        let (tank, fuel) = machinery.driven_tank();
        let at_station = self.pumps.iter().any(|&p| dist(at, p) <= PUMP_REACH);
        let at_pump = dist(at, self.yard) <= FARM_REACH || near_shop(at);
        let below = if at_station {
            STATION_REFUEL_BELOW
        } else {
            REFUEL_BELOW
        };
        if (at_pump || at_station) && fuel < tank * below && money_pence > 0 {
            let fill = refuel(tank - fuel, money_pence);
            let text = format!(
                "Press F to refuel {:.0} L for {}",
                fill.litres,
                format_money(fill.cost_pence)
            );
            return Some((Action::Refuel(tank - fuel), text));
        }
        if fuel <= 0.01 {
            let text = "Out of fuel: press F for a jerry can".to_string();
            return Some((Action::Refuel(JERRY_CAN_L), text));
        }
        None
    }

    pub fn perform(&mut self, action: Action, machinery: &mut Machinery, money_pence: &mut i64) {
        match action {
            Action::Sell => {
                let Some((produce, litres)) = machinery.take_trailer_load() else {
                    return;
                };
                let pay = sale_payout_pence(produce, litres);
                *money_pence = profile::add_money(pay);
                let (name, event) = match produce {
                    Produce::Grass => ("grass", Some(QuestEvent::GrassSold)),
                    Produce::Wheat => ("wheat", Some(QuestEvent::WheatSold)),
                    Produce::Sunflower => ("sunflower seed", None),
                };
                self.events.extend(event);
                self.receipt = Some(format!(
                    "Sold {litres:.0} L of {name} for {}",
                    format_money(pay)
                ));
            }
            Action::RefillSprayer => {
                let bags = machinery.refill_sprayer();
                machinery.notice(format!("Sprayer refilled with {bags} bags"));
            }
            Action::RefillDrill => {
                if let Some((bags, crop)) = machinery.refill_drill() {
                    machinery.notice(format!(
                        "Seed drill filled with {bags} bags of {} seed",
                        crop.label()
                    ));
                }
            }
            Action::Refuel(wanted) => {
                let fill = refuel(wanted, *money_pence);
                // A penniless farmer still gets half a jerry can.
                let litres = if *money_pence <= 0 {
                    JERRY_CAN_L * 0.5
                } else {
                    if let Some(next) = profile::try_spend(fill.cost_pence) {
                        *money_pence = next;
                    } else {
                        return;
                    }
                    fill.litres
                };
                machinery.refuel_driven(litres);
                machinery.notice(format!("Refuelled {litres:.0} L"));
            }
            Action::Repair(cost) => {
                let Some(inside) = self.garage_zone() else {
                    return;
                };
                let Some(next) = profile::try_spend(cost) else {
                    machinery.notice(format!(
                        "Repairs cost {}: not enough money",
                        format_money(cost)
                    ));
                    return;
                };
                *money_pence = next;
                let n = machinery.repair_all(inside);
                machinery.notice(format!(
                    "Repaired {n} machine{} for {}",
                    if n == 1 { "" } else { "s" },
                    format_money(cost)
                ));
            }
        }
        self.save(machinery);
    }

    /// Petrol station refuel spots (cubes) from the open-world layout.
    pub fn set_pumps(&mut self, spots: &[[f32; 3]]) {
        self.pumps = spots.iter().map(|p| [p[0], p[2]]).collect();
    }

    /// Test for "standing at the garage" (the apron and the bay), when the
    /// map has one.
    fn garage_zone(&self) -> Option<impl Fn([f32; 3]) -> bool + use<>> {
        let door = self.garage?;
        Some(move |p: [f32; 3]| {
            let cx = (door.x0 + door.x1) as f32 * 0.5;
            // The door sits in the south wall; the bay runs toward +Z.
            let bay = [cx, door.z as f32 + crate::condition::GARAGE_REACH * 0.4];
            dist(p, bay) <= crate::condition::GARAGE_REACH
        })
    }

    pub fn hud(&self) -> StoryHud {
        StoryHud {
            quest: self.log.view(&self.status),
            modal: self.modal,
            ok_hover: self.ok_hover,
            owed_pence: self.leases.owed_pence(),
        }
    }
}

/// Moves wheat / grass seed and fertilizer bags from the inventory onto the trailer
/// while it stands at the seed shop.
fn load_bags(machinery: &mut Machinery, inventory: &mut Inventory) -> Option<String> {
    let seed = inventory.wheat_seed_bags();
    let grass = inventory.grass_seed_bags();
    let fert = inventory.fertilizer_bags;
    if seed + grass + fert == 0 || machinery.locked.contains(&ImplementKind::GrassTrailer) {
        return None;
    }
    let shop = shop_stands()
        .into_iter()
        .find(|s| s.id.ends_with("seeds"))?;
    let trailer = machinery.farm_unit_mut(ImplementKind::GrassTrailer)?;
    // Bags and loose produce never share the trailer.
    if trailer.hopper_l >= 1.0 || dist(trailer.state.pos, [shop.feet[0], shop.feet[2]]) > SHOP_APRON
    {
        return None;
    }
    trailer.cargo.seed_bags += seed;
    trailer.cargo.grass_bags += grass;
    trailer.cargo.fert_bags += fert;
    inventory.take_bags();
    inventory.save();
    Some(format!(
        "Loaded {seed} wheat seed, {grass} grass seed and {fert} fertilizer bags onto the trailer"
    ))
}

/// Whether a quest counts towards something. One-action quests (get in, attach,
/// drop off) show no progress bar.
fn has_progress(quest: &QuestView) -> bool {
    !quest.label.is_empty() && quest.id != QuestId::Expansion
}

/// Checkbox at `(x, y)`; `tick` 0..1 fills it and draws the mark.
fn checkbox(ui: &mut UiDraw, [x, y]: [f32; 2], size: f32, tick: f32, k: f32) {
    // A small pop while the mark is drawn.
    let pop = 1.0 + 0.3 * (tick * std::f32::consts::PI).sin();
    let s = size * pop;
    let (x, y) = (x - (s - size) * 0.5, y - (s - size) * 0.5);
    let rim = if tick > 0.0 {
        theme::GOOD
    } else {
        theme::MUTED
    };
    ui.rounded_rect(x, y, s, s, 4.0 * k, rim);
    let b = 2.0 * k;
    ui.rounded_rect(x + b, y + b, s - 2.0 * b, s - 2.0 * b, 3.0 * k, theme::WELL);
    if tick > 0.0 {
        let fill = theme::fade(theme::GOOD, tick);
        ui.rounded_rect(x + b, y + b, s - 2.0 * b, s - 2.0 * b, 3.0 * k, fill);
    }
    // Short stroke down, then the long stroke up.
    let at = |fx: f32, fy: f32| [x + s * fx, y + s * fy];
    let (from, knee, to) = (at(0.22, 0.52), at(0.42, 0.72), at(0.80, 0.28));
    let lerp =
        |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let width = 2.6 * k * pop;
    if tick > 0.0 {
        ui.line(
            from,
            lerp(from, knee, (tick / 0.4).min(1.0)),
            width,
            theme::WHITE,
        );
    }
    if tick > 0.4 {
        ui.line(
            knee,
            lerp(knee, to, ((tick - 0.4) / 0.6).min(1.0)),
            width,
            theme::WHITE,
        );
    }
}

/// Persistent quest panel, right side under the clock. `card` is the quest
/// being shown, which may still be the one just completed.
#[allow(clippy::too_many_arguments)]
pub fn draw_quest_hud(
    ui: &mut UiDraw,
    screen: (u32, u32),
    hud: &StoryHud,
    card: Option<&QuestCard>,
    shown: f32,
    time: f32,
    key: &str,
) {
    let k = theme::scale(screen);
    let q = card.map_or(&hud.quest, |c| &c.view);
    let done = card.and_then(|c| c.done);
    let tick = done.map_or(0.0, |t| (t / QUEST_TICK).clamp(0.0, 1.0));
    let strike = done.map_or(0.0, |t| ((t - QUEST_TICK) / QUEST_STRIKE).clamp(0.0, 1.0));
    let w = 330.0 * k;
    let pad = theme::PAD * k;
    let line = 20.0 * k;
    let size = 14.0 * k;
    let tick_box = 18.0 * k;
    let indent = tick_box + 10.0 * k;
    let body = theme::wrap(ui, false, size, q.objective, w - pad * 2.0 - indent);
    let mut extra = Vec::new();
    if !q.label.is_empty() {
        extra.push((q.label.clone(), theme::GOLD));
    }
    if hud.owed_pence > 0 {
        let text = format!("Unpaid rent {}", format_money(hud.owed_pence));
        extra.push((text, theme::BAD));
    }
    let bar_h = if has_progress(q) { 22.0 * k } else { 0.0 };
    let head = 38.0 * k;
    let h = head + line * (body.len() + extra.len()) as f32 + bar_h + 34.0 * k;
    let x = screen.0 as f32 - 18.0 * k - w;
    let y = 82.0 * k;
    ui.set_opacity(card.map_or(1.0, QuestCard::opacity));
    theme::card(ui, (x, y, w, h), k);
    theme::header(ui, (x, y, w, h), k, head, Icon::Flag, q.title);
    let mut cy = y + head + 8.0 * k + line * 0.5;
    checkbox(ui, [x + pad, cy - tick_box * 0.5], tick_box, tick, k);
    // The strike runs through the rows one after another.
    let widths: Vec<f32> = body
        .iter()
        .map(|row| ui.text_width(false, size, row))
        .collect();
    let mut left = strike * widths.iter().sum::<f32>();
    for (row, width) in body.iter().zip(widths) {
        let tx = x + pad + indent;
        let color = if strike > 0.0 {
            theme::MUTED
        } else {
            theme::INK
        };
        theme::text_left(ui, false, size, tx, cy, row, color);
        if left > 0.0 {
            ui.rect(tx, cy - k, left.min(width), (2.0 * k).max(1.0), theme::INK);
            left -= width;
        }
        cy += line;
    }
    for (row, color) in &extra {
        theme::text_left(ui, true, size, x + pad + indent, cy, row, *color);
        cy += line;
    }
    if has_progress(q) {
        let bar = (x + pad, cy - 4.0 * k, w - pad * 2.0, 10.0 * k);
        let frac = if done.is_some() { 1.0 } else { shown };
        theme::progress(ui, bar, frac, theme::GOOD, Some(time));
    }
    let hint = format!("{key}  quest log");
    theme::text_right(
        ui,
        false,
        12.0 * k,
        x + w - pad,
        y + h - 12.0 * k,
        &hint,
        theme::MUTED,
    );
    ui.set_opacity(1.0);
}

/// The whole quest chain: done, current and locked.
pub fn draw_quest_menu(
    ui: &mut UiDraw,
    screen: (u32, u32),
    quest: &QuestView,
    shown: f32,
    time: f32,
    key: &str,
) {
    const W: f32 = 760.0;
    const H: f32 = 580.0;
    /// Rows in the left column (prologue and chapter 1).
    const SPLIT: usize = 10;
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    // Readable on small windows, never larger than the window.
    let k = theme::scale(screen)
        .max(0.8)
        .min((sw - 32.0) / W)
        .min((sh - 32.0) / H);
    let (w, h) = (W * k, H * k);
    let (x, y) = ((sw - w) * 0.5, (sh - h) * 0.5);
    let pad = theme::PAD * k;
    theme::scrim(ui, screen, 0.35);
    theme::panel(ui, (x, y, w, h), k);
    theme::header(ui, (x, y, w, h), k, 58.0 * k, Icon::Flag, "Quest log");
    let active = QuestId::ALL
        .iter()
        .position(|&id| id == quest.id)
        .unwrap_or(0);
    let hint = format!("{active} of {} done", QuestId::ALL.len() - 1);
    theme::text_right(
        ui,
        true,
        15.0 * k,
        x + w - pad * 1.5,
        y + 31.0 * k,
        &hint,
        theme::MUTED,
    );
    let col_w = (w - pad * 3.0) * 0.5;
    let top = y + 72.0 * k;
    for (col, title) in ["Prologue and chapter 1", "Chapter 2 and beyond"]
        .iter()
        .enumerate()
    {
        let cx = x + pad + col as f32 * (col_w + pad);
        theme::text_left(ui, true, 13.0 * k, cx, top, title, theme::MUTED);
    }
    let row_h = 34.0 * k;
    for (i, id) in QuestId::ALL.into_iter().enumerate() {
        let (col, n) = if i < SPLIT { (0, i) } else { (1, i - SPLIT) };
        let rx = x + pad + col as f32 * (col_w + pad);
        let ry = top + 14.0 * k + n as f32 * row_h;
        let current = i == active;
        let (mark, color) = if i < active {
            (Icon::Check, theme::INK)
        } else if current {
            (Icon::Flag, theme::GOLD)
        } else {
            (Icon::Lock, theme::fade(theme::MUTED, 0.65))
        };
        let state = State {
            selected: current,
            ..State::default()
        };
        theme::row(ui, (rx, ry, col_w, row_h - 3.0 * k), k, state);
        let cy = ry + (row_h - 3.0 * k) * 0.5;
        theme::icon(ui, mark, [rx + 20.0 * k, cy], 20.0 * k);
        let name = theme::fit(ui, current, 16.0 * k, id.title(), col_w - 46.0 * k);
        theme::text_left(ui, current, 16.0 * k, rx + 38.0 * k, cy, &name, color);
    }
    // The current quest in full.
    let fy = y + h - 128.0 * k;
    let foot = (x + pad, fy, w - pad * 2.0, 96.0 * k);
    ui.rounded_rect(foot.0, foot.1, foot.2, foot.3, 8.0 * k, theme::WELL);
    let inner = foot.2 - pad * 2.0;
    let tx = foot.0 + pad;
    theme::text_left(
        ui,
        true,
        17.0 * k,
        tx,
        fy + 18.0 * k,
        quest.title,
        theme::GOLD,
    );
    let objective = theme::fit(ui, false, 14.0 * k, quest.objective, inner);
    theme::text_left(
        ui,
        false,
        14.0 * k,
        tx,
        fy + 42.0 * k,
        &objective,
        theme::INK,
    );
    if has_progress(quest) {
        theme::progress(
            ui,
            (tx, fy + 58.0 * k, inner, 12.0 * k),
            shown,
            theme::GOOD,
            Some(time),
        );
    }
    theme::text_left(
        ui,
        false,
        13.0 * k,
        tx,
        fy + 83.0 * k,
        &quest.label,
        theme::MUTED,
    );
    let close = format!("{key} or Esc closes");
    theme::text_center(
        ui,
        false,
        12.0 * k,
        [x + w * 0.5, y + h - 16.0 * k],
        &close,
        theme::MUTED,
    );
}

fn modal_box(screen: (u32, u32)) -> Rect {
    let w = 560.0f32.min(screen.0 as f32 - 40.0);
    let h = 280.0;
    (
        (screen.0 as f32 - w) * 0.5,
        (screen.1 as f32 - h) * 0.5,
        w,
        h,
    )
}

fn ok_button(screen: (u32, u32)) -> Rect {
    let (x, y, w, h) = modal_box(screen);
    (x + (w - 150.0) * 0.5, y + h - 70.0, 150.0, 40.0)
}

pub fn hit_ok(screen: (u32, u32), x: f32, y: f32) -> bool {
    let (bx, by, bw, bh) = ok_button(screen);
    x >= bx && x <= bx + bw && y >= by && y <= by + bh
}

/// The one-time alpha welcome.
pub fn draw_alpha_modal(ui: &mut UiDraw, screen: (u32, u32), hover: bool) {
    theme::scrim(ui, screen, 0.55);
    let r = modal_box(screen);
    let (x, y, w, _) = r;
    theme::panel(ui, r, 1.0);
    theme::header(ui, r, 1.0, 58.0, Icon::Wheat, "Alpha test build");
    let mut cy = y + 82.0;
    for row in theme::wrap(ui, false, 19.0, ALPHA_MODAL_TEXT, w - 72.0) {
        theme::text_left(ui, false, 19.0, x + 36.0, cy, &row, theme::INK);
        cy += 27.0;
    }
    let state = State {
        hover,
        selected: false,
        pressed: false,
    };
    theme::button(ui, ok_button(screen), 1.0, None, "OK", 20.0, state);
}
