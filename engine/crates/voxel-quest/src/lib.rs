//! Quest chain Q01–Q18 and the open-ended chapter 3.
//!
//! The contract is `docs/gameplay/STORY_AND_PROGRESSION.md`, sections 1–4.
//! Keep one [`QuestLog`] per save (host-owned in coop). Each tick call
//! [`QuestLog::step`] with the events since the last call and a fresh
//! [`WorldStatus`], apply the returned [`QuestOutput`]s, and draw
//! [`QuestLog::view`].
//!
//! Milestones are latched as they are seen, whichever quest is active, so
//! work done early counts. A quest whose goal can no longer be reached (for
//! example mowing a ploughed field) completes instead of blocking the chain.

use serde::{Deserialize, Serialize};

/// One-time bonus on the first sale (£250).
pub const FIRST_DELIVERY_BONUS_PENCE: i64 = 25_000;
/// Wallet needed to open chapter 2 (£2 500, low end of the contract range).
pub const WHEAT_CHAPTER_WALLET_PENCE: i64 = 250_000;
/// Fraction of a field that counts as done (mow, plough, sow, …).
pub const FIELD_DONE: f32 = 0.95;
/// Fill fraction that counts as a full trailer or tank.
pub const FULL: f32 = 0.98;
/// Past this much ploughed or sown, a field can no longer be mown to 95 %.
const FIELD_BROKEN: f32 = 0.05;

pub const ALPHA_MODAL_TEXT: &str = "Welcome to Voxel Farm! This build is an ALPHA test. \
Things are rough, features are missing, and your save may break. \
Thanks for helping us grow the farm!";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestId {
    #[default]
    Q01,
    Q02,
    Q03,
    Q04,
    Q05,
    Q06,
    Q07,
    Q08,
    Q09,
    Q10,
    Q11,
    Q12,
    Q13,
    Q14,
    Q15,
    Q16,
    Q17,
    Q18,
    /// Chapter 3+: hints only, never completes.
    Expansion,
}

impl QuestId {
    pub const ALL: [QuestId; 19] = {
        use QuestId::*;
        [
            Q01, Q02, Q03, Q04, Q05, Q06, Q07, Q08, Q09, Q10, Q11, Q12, Q13, Q14, Q15, Q16, Q17,
            Q18, Expansion,
        ]
    };

    fn next(self) -> Option<QuestId> {
        Self::ALL.get(self as usize + 1).copied()
    }

    pub fn chapter(self) -> u8 {
        use QuestId::*;
        match self {
            Q01 => 0,
            Q02 | Q03 | Q04 | Q05 | Q06 | Q07 | Q08 | Q09 | Q10 => 1,
            Q11 | Q12 | Q13 | Q14 | Q15 | Q16 | Q17 | Q18 => 2,
            Expansion => 3,
        }
    }

    pub fn title(self) -> &'static str {
        use QuestId::*;
        match self {
            Q01 => "Welcome",
            Q02 => "Grandpa's tractor",
            Q03 => "Fit the mower",
            Q04 => "Grandpa's field",
            Q05 => "Your first real cut",
            Q06 => "Put it away",
            Q07 => "Gear up",
            Q08 => "Collect the grass",
            Q09 => "First delivery",
            Q10 => "Save up for wheat",
            Q11 => "Buy wheat seed",
            Q12 => "Plough",
            Q13 => "Sow",
            Q14 => "Feed the crop",
            Q15 => "Let it grow",
            Q16 => "Harvest",
            Q17 => "Unload",
            Q18 => "The big payday",
            Expansion => "Grow the farm",
        }
    }

    pub fn objective(self) -> &'static str {
        use QuestId::*;
        match self {
            Q01 => "Read the welcome message and press OK",
            Q02 => "Get in grandpa's tractor",
            Q03 => "Attach the mower head parked by the tractor",
            Q04 => "Mow grandpa's field",
            Q05 => "Mow field 2",
            Q06 => "Park the mower head back beside the barn",
            Q07 => "Lease a grass collector and a trailer at the attachment store",
            Q08 => "Mow and collect grass, then empty the hopper into the trailer until full",
            Q09 => "Haul the trailer to the silo and dump it",
            Q10 => "Keep selling grass until you have £2,500",
            Q11 => "Get a trailer and buy a load of wheat seed at the seed shop",
            Q12 => "Lease or buy a plough and plough both fields",
            Q13 => "Lease or buy a seed drill and sow both fields",
            Q14 => "Buy fertilizer, refill the sprayer from the trailer and fertilize field 2",
            Q15 => "Wait until the wheat is ripe (sleep or fast-forward)",
            Q16 => "Lease the starter harvester and harvest the wheat",
            Q17 => "Open the unloading auger and fill the trailer",
            Q18 => "Sell the wheat at the grain depot",
            Expansion => "Buy a neighbouring plot when you are ready",
        }
    }
}

/// One-off things the game reports to [`QuestLog::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestEvent {
    /// OK pressed on the alpha modal.
    AlphaModalOk,
    /// Grass was sold at the silo/depot (send only for more than 0 L).
    GrassSold,
    /// Wheat was sold at the grain depot (send only for more than 0 L).
    WheatSold,
    /// A plot was bought.
    PlotBought,
}

/// Current state of one starter field. Fractions are 0..1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FieldStatus {
    pub mowed: f32,
    pub ploughed: f32,
    pub sown_wheat: f32,
    pub fertilized: f32,
    /// Wheat growth stage, 0 with no wheat.
    pub growth_stage: u8,
    /// Ripe stage number, 0 with no wheat.
    pub growth_stages: u8,
    /// Wheat harvested (not grass cut).
    pub wheat_harvested: f32,
}

impl FieldStatus {
    fn ripe(&self) -> bool {
        self.growth_stages > 0 && self.growth_stage >= self.growth_stages
    }
}

/// Polled world state. Levels, not events: report what is true now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldStatus {
    pub seated_in_tractor: bool,
    pub front_mower_hitched: bool,
    /// Detached and back on its spot beside the barn.
    pub front_mower_parked: bool,
    /// Leased or owned.
    pub has_grass_collector: bool,
    /// Leased or owned.
    pub has_grass_trailer: bool,
    pub trailer_grass_l: f32,
    pub trailer_wheat_l: f32,
    pub trailer_capacity_l: f32,
    pub wheat_seed_aboard: bool,
    pub harvester_tank_l: f32,
    pub harvester_capacity_l: f32,
    pub wallet_pence: i64,
    /// `[field 1, field 2]`.
    pub fields: [FieldStatus; 2],
}

/// What the game must act on, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestOutput {
    Completed(QuestId),
    /// Add to the shared wallet. Emitted at most once per save.
    PayBonus {
        pence: i64,
    },
    /// Milestone line after Q04.
    GrandpaNod,
    ChapterStarted(u8),
    ExpansionUnlocked,
}

/// Quest HUD contents.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestView {
    pub id: QuestId,
    pub chapter: u8,
    pub title: &'static str,
    pub objective: &'static str,
    /// 0..1.
    pub progress: f32,
    /// Short progress text, empty when there is nothing to count.
    pub label: String,
}

/// Per-field milestones, latched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct FieldFlags {
    mowed: bool,
    broken: bool,
    ploughed: bool,
    sown: bool,
    fertilized: bool,
    ripe: bool,
    harvested: bool,
}

/// The saved quest state, one per save.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestLog {
    active: QuestId,
    alpha_modal_shown: bool,
    first_delivery_bonus_paid: bool,
    grass_sold: bool,
    wheat_sold: bool,
    trailer_filled_with_grass: bool,
    wallet_target_reached: bool,
    seed_bought: bool,
    trailer_loaded_with_wheat: bool,
    plots_bought: u32,
    fields: [FieldFlags; 2],
}

impl QuestLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(&self) -> QuestId {
        self.active
    }

    pub fn alpha_modal_shown(&self) -> bool {
        self.alpha_modal_shown
    }

    pub fn first_delivery_bonus_paid(&self) -> bool {
        self.first_delivery_bonus_paid
    }

    /// Record events and world state, then advance as far as they allow.
    pub fn step(&mut self, events: &[QuestEvent], world: &WorldStatus) -> Vec<QuestOutput> {
        let mut out = Vec::new();
        for event in events {
            match event {
                QuestEvent::AlphaModalOk => self.alpha_modal_shown = true,
                QuestEvent::GrassSold => {
                    self.grass_sold = true;
                    self.pay_first_delivery(&mut out);
                }
                QuestEvent::WheatSold => {
                    self.wheat_sold = true;
                    self.pay_first_delivery(&mut out);
                }
                QuestEvent::PlotBought => self.plots_bought = self.plots_bought.saturating_add(1),
            }
        }
        self.latch(world);
        while self.satisfied(world) {
            let Some(next) = self.active.next() else {
                break;
            };
            let done = self.active;
            out.push(QuestOutput::Completed(done));
            if done == QuestId::Q04 {
                out.push(QuestOutput::GrandpaNod);
            }
            if next.chapter() != done.chapter() {
                out.push(QuestOutput::ChapterStarted(next.chapter()));
            }
            if next == QuestId::Expansion {
                out.push(QuestOutput::ExpansionUnlocked);
            }
            self.active = next;
        }
        out
    }

    fn pay_first_delivery(&mut self, out: &mut Vec<QuestOutput>) {
        if !self.first_delivery_bonus_paid {
            self.first_delivery_bonus_paid = true;
            out.push(QuestOutput::PayBonus {
                pence: FIRST_DELIVERY_BONUS_PENCE,
            });
        }
    }

    fn latch(&mut self, w: &WorldStatus) {
        for (flags, field) in self.fields.iter_mut().zip(&w.fields) {
            flags.mowed |= field.mowed >= FIELD_DONE;
            flags.broken |= field.ploughed > FIELD_BROKEN || field.sown_wheat > FIELD_BROKEN;
            flags.sown |= field.sown_wheat >= FIELD_DONE;
            // Drilling may clear the ploughed marks, so sown implies ploughed.
            flags.ploughed |= field.ploughed >= FIELD_DONE || flags.sown;
            flags.fertilized |= field.fertilized >= FIELD_DONE;
            flags.ripe |= field.ripe();
            flags.harvested |= field.wheat_harvested >= FIELD_DONE;
        }
        self.trailer_filled_with_grass |=
            full(w.trailer_grass_l, w.trailer_capacity_l.min(QUEST_LOAD_L));
        self.wallet_target_reached |= w.wallet_pence >= WHEAT_CHAPTER_WALLET_PENCE;
        self.seed_bought |= w.wheat_seed_aboard;
        // Loaded once the tank has been emptied into it, or it can take no more.
        self.trailer_loaded_with_wheat |= w.trailer_wheat_l > 0.0
            && (w.harvester_tank_l < 1.0 || full(w.trailer_wheat_l, w.trailer_capacity_l));
    }

    /// Both fields are ploughed up, so there is no grass left to sell.
    fn no_grass_left(&self) -> bool {
        self.fields.iter().all(|f| f.ploughed)
    }

    /// Every sown field has been harvested (and at least one was).
    fn all_wheat_harvested(&self) -> bool {
        self.fields.iter().any(|f| f.harvested)
            && self.fields.iter().all(|f| f.harvested || !f.sown)
    }

    fn satisfied(&self, w: &WorldStatus) -> bool {
        use QuestId::*;
        let [one, two] = &self.fields;
        match self.active {
            Q01 => self.alpha_modal_shown,
            Q02 => w.seated_in_tractor,
            Q03 => w.front_mower_hitched,
            Q04 => one.mowed || one.broken,
            Q05 => two.mowed || two.broken,
            Q06 => w.front_mower_parked && !w.front_mower_hitched,
            Q07 => {
                (w.has_grass_collector && w.has_grass_trailer)
                    || self.trailer_filled_with_grass
                    || self.no_grass_left()
            }
            Q08 => self.trailer_filled_with_grass || self.no_grass_left(),
            Q09 => self.grass_sold || (self.no_grass_left() && w.trailer_grass_l <= 0.0),
            // A player already spending on wheat has made it to chapter 2.
            Q10 => {
                self.wallet_target_reached
                    || self.no_grass_left()
                    || self.fields.iter().any(|f| f.sown)
                    || self.wheat_sold
            }
            Q11 => self.seed_bought || self.fields.iter().any(|f| f.sown) || self.wheat_sold,
            Q12 => (one.ploughed && two.ploughed) || self.wheat_sold,
            Q13 => (one.sown && two.sown) || self.wheat_sold,
            // A ripe or harvested crop can no longer be fertilized.
            Q14 => two.fertilized || two.ripe || two.harvested || self.wheat_sold,
            Q15 => self.fields.iter().any(|f| f.ripe || f.harvested) || self.wheat_sold,
            // Two starter fields (~3 600 L) do not fill a ~5 000 L tank, so a
            // finished harvest counts as well as a full tank.
            Q16 => {
                full(w.harvester_tank_l, w.harvester_capacity_l)
                    || self.all_wheat_harvested()
                    || self.wheat_sold
            }
            Q17 => self.trailer_loaded_with_wheat || self.wheat_sold,
            Q18 => self.wheat_sold,
            Expansion => false,
        }
    }

    /// HUD contents for the active quest.
    pub fn view(&self, w: &WorldStatus) -> QuestView {
        use QuestId::*;
        let id = self.active;
        let [one, two] = &w.fields;
        let both = |a: f32, b: f32| {
            let [fa, fb] = [a, b].map(|x| x.clamp(0.0, 1.0));
            let done = (fa.min(FIELD_DONE) + fb.min(FIELD_DONE)) / (2.0 * FIELD_DONE);
            (
                done,
                format!("field 1 {} %, field 2 {} %", percent(fa), percent(fb)),
            )
        };
        let field = |x: f32| (ratio(x, FIELD_DONE), format!("{} %", percent(x)));
        let litres = |l: f32, cap: f32| (ratio(l, cap * FULL), format!("{l:.0} / {cap:.0} L"));
        let none = || (0.0, String::new());
        let (progress, label) = match id {
            Q04 => field(one.mowed),
            Q05 => field(two.mowed),
            Q07 => {
                let n = u8::from(w.has_grass_collector) + u8::from(w.has_grass_trailer);
                (f32::from(n) / 2.0, format!("{n} of 2 leased"))
            }
            Q08 => litres(w.trailer_grass_l, w.trailer_capacity_l.min(QUEST_LOAD_L)),
            Q10 => (
                ratio(w.wallet_pence as f32, WHEAT_CHAPTER_WALLET_PENCE as f32),
                format!(
                    "£{} / £{}",
                    w.wallet_pence / 100,
                    WHEAT_CHAPTER_WALLET_PENCE / 100
                ),
            ),
            Q12 => both(one.ploughed, two.ploughed),
            Q13 => both(one.sown_wheat, two.sown_wheat),
            Q14 => field(two.fertilized),
            Q15 => match w.fields.iter().max_by_key(|f| f.growth_stage) {
                Some(f) if f.growth_stages > 0 => (
                    ratio(f32::from(f.growth_stage), f32::from(f.growth_stages)),
                    format!("stage {} of {}", f.growth_stage, f.growth_stages),
                ),
                _ => none(),
            },
            Q16 => litres(w.harvester_tank_l, w.harvester_capacity_l),
            Q17 => litres(w.trailer_wheat_l, w.trailer_capacity_l),
            Expansion => (0.0, format!("{} plots bought", self.plots_bought)),
            _ => none(),
        };
        let objective = match (id, self.plots_bought) {
            (Expansion, 1) => "Try carrot, potato, sunflower or sugarcane on your new land",
            (Expansion, 2..) => "Upgrade your machines or buy a bigger tractor",
            _ => id.objective(),
        };
        QuestView {
            id,
            chapter: id.chapter(),
            title: id.title(),
            objective,
            progress,
            label,
        }
    }
}

/// `value / target` clamped to 0..1, 0 for an empty target.
fn ratio(value: f32, target: f32) -> f32 {
    if target > 0.0 {
        (value / target).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A delivery worth quest credit. The trailer holds far more than the two
/// starter fields yield, so quests ask for this much, not a full box.
pub const QUEST_LOAD_L: f32 = 3_500.0;

fn full(litres: f32, capacity: f32) -> bool {
    capacity > 0.0 && litres >= capacity * FULL
}

/// Whole percent, rounded down so 95 never shows early.
fn percent(fraction: f32) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0) as u32
}

#[cfg(test)]
mod tests;
