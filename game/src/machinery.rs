//! Tractor + towed implements in play: hitching (H), folding (X), towing,
//! and working the fields.
//!
//! Fields change only where an unfolded implement is pulled across them:
//! the plough turns any field over (standing crops too, like Farming
//! Simulator), the seed drill sows ploughed or cultivated soil, the sprayer
//! fertilizes. Each tick the implement's tool bar sweeps from where it was
//! to where it is now, and every field column under that sweep changes.

use voxel_bricks::{BrickMap, VOXEL_SIZE_M};
use voxel_engine::app::StepContext;
use voxel_field::{AttachmentKind, FieldMap};
use voxel_vehicle::{
    Articulated, ImplementKind, ImplementSpec, ImplementState, ToolEffect, TowLoad, YawBox,
    implement, implement_boxes,
};
use voxel_walkable_map::SpawnPose;

use crate::drive::Tractor;
use crate::settings::{BindAction, ControlBinds};

/// Drawbar eye within this of the tractor hitch (cubes, ≈ 1.1 m) attaches.
pub const HITCH_REACH: f32 = 44.0;
/// Within this (≈ 6 m) the HUD guides the reverse.
pub const HITCH_GUIDE: f32 = 236.0;

/// One implement in the world.
#[derive(Debug, Clone)]
pub struct Implement {
    pub spec: ImplementSpec,
    pub state: ImplementState,
    /// Hectares this implement has worked this session.
    pub worked_ha: f32,
}

/// Everything with wheels on the farm.
pub struct Machinery {
    pub tractor: Tractor,
    pub implements: Vec<Implement>,
    /// Parts (geometry) per implement — for tool bar positions.
    parts: Vec<Articulated>,
    /// HUD message from the last action (e.g. "Plough attached").
    pub notice: Option<(String, f32)>,
    /// Parking spot of each implement (machinery park).
    pub parks: Vec<SpawnPose>,
    /// What the seed drill sows (G cycles).
    pub seed: voxel_field::CropKind,
}

/// Implement status for the HUD.
#[derive(Debug, Clone, PartialEq)]
pub struct ImplementHud {
    pub name: &'static str,
    pub state: String,
    pub working: bool,
    pub width_m: f32,
    pub limit_kmh: f32,
    pub worked_ha: f32,
    pub effect: &'static str,
    /// Seed drill only: the crop it sows.
    pub seed: Option<&'static str>,
}

impl Machinery {
    pub fn new(tractor_spawn: SpawnPose, implement_spawns: &[SpawnPose; 3]) -> Self {
        let mut implements = Vec::new();
        let mut parts = Vec::new();
        for (kind, pose) in ImplementKind::ALL.iter().zip(implement_spawns) {
            let (a, spec) = implement(*kind);
            let state = ImplementState::parked(*kind, pose.position_voxels, pose.yaw_radians);
            implements.push(Implement {
                spec,
                state,
                worked_ha: 0.0,
            });
            parts.push(a);
        }
        Self {
            tractor: Tractor::new(tractor_spawn),
            implements,
            parts,
            notice: None,
            parks: implement_spawns.to_vec(),
            seed: voxel_field::CropKind::Wheat,
        }
    }

    /// Puts implement `k` on the hitch in place (tour / tests): the
    /// implement keeps its fold and is moved so its eye meets the hitch.
    pub fn hitch_in_place(&mut self, k: usize, fold: f32) {
        let hitch = self.hitch_world();
        let yaw = self.tractor.state.yaw;
        for i in &mut self.implements {
            i.state.attached = false;
            i.state.last_bar = None;
        }
        let i = &mut self.implements[k];
        let (s, c) = yaw.sin_cos();
        let e = i.spec.hitch;
        // Frame → world: x' = x cos + z sin, z' = -x sin + z cos.
        i.state.yaw = yaw;
        i.state.pos = [
            hitch[0] - (e[0] * c + e[2] * s),
            i.state.pos[1].max(self.tractor.state.pos[1]),
            hitch[2] - (-e[0] * s + e[2] * c),
        ];
        i.state.fold = fold;
        i.state.fold_target = fold.round();
        i.state.attached = true;
    }

    /// Sends implement `k` back to its parking spot, folded.
    pub fn park(&mut self, k: usize) {
        let p = self.parks[k];
        let i = &mut self.implements[k];
        i.state = ImplementState::parked(i.spec.kind, p.position_voxels, p.yaw_radians);
    }

    /// Index of the hitched implement.
    pub fn hitched(&self) -> Option<usize> {
        self.implements.iter().position(|i| i.state.attached)
    }

    /// Tractor hitch point (world).
    pub fn hitch_world(&self) -> [f32; 3] {
        self.tractor.state.to_world(voxel_vehicle::tractor_hitch())
    }

    /// Nearest unhitched implement's drawbar distance from the hitch.
    pub fn nearest_unhitched(&self) -> Option<(usize, f32)> {
        let h = self.hitch_world();
        self.implements
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.state.attached)
            .map(|(k, i)| {
                let e = i.state.eye_world(&i.spec);
                let d = ((e[0] - h[0]).powi(2) + (e[2] - h[2]).powi(2)).sqrt();
                let dy = (e[1] - h[1]).abs();
                (k, d + dy.max(0.0) * 0.5)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Collision boxes for the player (tractor + implements).
    pub fn boxes(&self) -> Vec<YawBox> {
        let mut out: Vec<YawBox> = self.tractor.boxes().to_vec();
        for (i, parts) in self.implements.iter().zip(&self.parts) {
            out.extend(implement_boxes(parts, &i.state));
        }
        out
    }

    fn notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::info!("{text}");
        self.notice = Some((text, 3.0));
    }

    /// One tick. `controls` is `Some` while the player drives.
    pub fn tick(
        &mut self,
        controls: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        fields: &mut FieldMap,
        dt: f32,
    ) -> Option<String> {
        if let Some((_, t)) = &mut self.notice {
            *t -= dt;
            if *t <= 0.0 {
                self.notice = None;
            }
        }
        let mut prompt = None;
        let driving = controls.is_some() && self.tractor.occupied;
        if let Some((step, binds, _)) = controls.filter(|_| driving) {
            // H: attach / detach.
            if step.input.key_pressed(binds.key(BindAction::Hitch)) {
                if let Some(k) = self.hitched() {
                    if self.tractor.state.speed.abs() < 0.5 {
                        self.implements[k].state.attached = false;
                        self.implements[k].state.last_bar = None;
                        let name = self.implements[k].spec.kind.name();
                        self.notice(format!("{name} detached"));
                    } else {
                        self.notice("Stop before detaching");
                    }
                } else if let Some((k, d)) = self.nearest_unhitched() {
                    if d <= HITCH_REACH && self.tractor.state.speed.abs() < 1.0 {
                        self.implements[k].state.attached = true;
                        let name = self.implements[k].spec.kind.name();
                        self.notice(format!("{name} attached — X folds / unfolds"));
                    } else {
                        self.notice("Reverse the hitch up to an implement's drawbar");
                    }
                }
            }
            // X: fold / unfold the hitched implement.
            if step.input.key_pressed(binds.key(BindAction::Fold)) {
                match self.hitched() {
                    Some(k) => {
                        let i = &mut self.implements[k];
                        let open = i.state.toggle_fold() > 0.5;
                        let name = i.spec.kind.name();
                        self.notice(format!(
                            "{name}: {}",
                            if open { "unfolding" } else { "folding" }
                        ));
                    }
                    None => self.notice("Nothing attached to fold"),
                }
            }
            // G: seed type, while the seed drill is on.
            if step.input.key_pressed(binds.key(BindAction::SeedType)) {
                match self.hitched() {
                    Some(k) if self.implements[k].spec.kind == ImplementKind::Seeder => {
                        let seeds = voxel_field::CropKind::SEEDS;
                        let at = seeds.iter().position(|&c| c == self.seed).unwrap_or(0);
                        self.seed = seeds[(at + 1) % seeds.len()];
                        self.notice(format!("Seed drill: {}", self.seed.label()));
                    }
                    _ => self.notice("Attach the seed drill to choose seed"),
                }
            }
            if self.hitched().is_none()
                && let Some((k, d)) = self.nearest_unhitched()
            {
                let name = self.implements[k].spec.kind.name();
                if d <= HITCH_REACH {
                    prompt = Some(format!("Press H to attach the {}", name.to_lowercase()));
                } else if d <= HITCH_GUIDE {
                    prompt = Some(format!(
                        "Reverse to the {} drawbar: {:.1} m",
                        name.to_lowercase(),
                        d * VOXEL_SIZE_M
                    ));
                }
            }
        }

        // Tractor (with the hitched implement's load), then the implement.
        let hitched = self.hitched();
        let load = match hitched {
            Some(k) => {
                let i = &self.implements[k];
                let working = i.state.working_pose() && self.tractor.state.speed > 0.1;
                i.spec.load(i.state.fold, working)
            }
            None => TowLoad::NONE,
        };
        let tractor_before = self.tractor.state.clone();
        self.tractor
            .tick(controls.filter(|_| driving), world, dt, &load);
        if let Some(k) = hitched {
            let hitch = self.hitch_world();
            let yaw = self.tractor.state.yaw;
            let parts = &self.parts[k];
            let i = &mut self.implements[k];
            let before = i.state.clone();
            let hits = before.body_hits(parts, world);
            i.state.follow(&i.spec, hitch, yaw, world, dt);
            if i.state.body_hits(parts, world) > hits {
                // The implement would go into a wall: the whole train stops.
                let fuel = self.tractor.state.fuel_l;
                self.tractor.state = tractor_before;
                self.tractor.state.fuel_l = fuel;
                self.tractor.state.speed = 0.0;
                self.tractor.state.bumped = true;
                i.state = before;
            }
        }
        // Fold animations and parked implements on their stands.
        for (k, i) in self.implements.iter_mut().enumerate() {
            i.state.animate(&i.spec, dt);
            if !i.state.attached {
                i.state.settle(&i.spec, None, world, dt);
            }
            let _ = k;
        }
        // Field work.
        if let Some(k) = hitched {
            let parts = &self.parts[k];
            let i = &mut self.implements[k];
            let moving_forward = self.tractor.state.speed > 0.05;
            if i.state.working_pose() && moving_forward {
                let bar = i.state.bar_world(&i.spec, parts);
                if let Some(last) = i.state.last_bar {
                    let kind = match i.spec.kind.effect() {
                        ToolEffect::Plough => AttachmentKind::Plough,
                        ToolEffect::Seed => AttachmentKind::Seeder,
                        ToolEffect::Fertilize => AttachmentKind::Fertilizer,
                    };
                    let seed = (kind == AttachmentKind::Seeder).then_some(self.seed);
                    fields.set_seed_crop(seed);
                    let report = fields.work_bar(last, bar, kind, i.state.yaw);
                    fields.set_seed_crop(None);
                    i.worked_ha += report.converted as f32 * VOXEL_SIZE_M * VOXEL_SIZE_M / 10_000.0;
                }
                i.state.last_bar = Some(bar);
            } else {
                i.state.last_bar = None;
            }
        }
        prompt
    }

    /// HUD block for the hitched implement.
    pub fn implement_hud(&self) -> Option<ImplementHud> {
        let k = self.hitched()?;
        let i = &self.implements[k];
        let s = &i.state;
        let state = if s.moving() {
            format!(
                "{} {:.0}%",
                if s.fold_target > 0.5 {
                    "Unfolding"
                } else {
                    "Folding"
                },
                s.fold * 100.0
            )
        } else if s.working_pose() {
            "Unfolded".to_string()
        } else {
            "Folded (transport)".to_string()
        };
        let working = s.working_pose() && self.tractor.state.speed > 0.05;
        Some(ImplementHud {
            name: i.spec.kind.name(),
            state,
            working,
            width_m: i.spec.working_width_m(&self.parts[k]),
            limit_kmh: if s.fold > 0.001 {
                i.spec.max_kmh_open
            } else {
                i.spec.max_kmh_closed
            },
            worked_ha: i.worked_ha,
            seed: (i.spec.kind == ImplementKind::Seeder).then(|| self.seed.label()),
            effect: match i.spec.kind.effect() {
                ToolEffect::Plough => "Ploughing",
                ToolEffect::Seed => "Sowing",
                ToolEffect::Fertilize => "Fertilizing",
            },
        })
    }
}
