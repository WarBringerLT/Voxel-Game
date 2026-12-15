//! Field crops as real types the rest of the game can hook later.
//!
//! Each [`CropKind`] has four growing stages. New-world generation assigns
//! every field plot a crop and a stage from the world seed.

/// Sellable / cuttable field crop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CropKind {
    Carrot,
    Wheat,
    Potato,
    /// Grass grown for hay.
    HayGrass,
    Sugarcane,
    Sunflower,
}

impl CropKind {
    pub const ALL: [Self; 6] = [
        Self::Carrot,
        Self::Wheat,
        Self::Potato,
        Self::HayGrass,
        Self::Sugarcane,
        Self::Sunflower,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Carrot => "carrot",
            Self::Wheat => "wheat",
            Self::Potato => "potato",
            Self::HayGrass => "hay_grass",
            Self::Sugarcane => "sugarcane",
            Self::Sunflower => "sunflower",
        }
    }

    pub fn from_index(i: u32) -> Self {
        Self::ALL[(i as usize) % Self::ALL.len()]
    }
}

/// Growth stage stamped into the field voxels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GrowthStage {
    Seedling,
    Growing,
    Mature,
    Ripe,
}

impl GrowthStage {
    pub const ALL: [Self; 4] = [Self::Seedling, Self::Growing, Self::Mature, Self::Ripe];

    pub fn name(self) -> &'static str {
        match self {
            Self::Seedling => "seedling",
            Self::Growing => "growing",
            Self::Mature => "mature",
            Self::Ripe => "ripe",
        }
    }

    pub fn from_index(i: u32) -> Self {
        Self::ALL[(i as usize) % Self::ALL.len()]
    }

    /// 0 = seedling … 3 = ripe.
    pub fn index(self) -> u32 {
        match self {
            Self::Seedling => 0,
            Self::Growing => 1,
            Self::Mature => 2,
            Self::Ripe => 3,
        }
    }
}

/// One plot's crop assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlotCrop {
    pub plot_id: u32,
    pub crop: CropKind,
    pub stage: GrowthStage,
}

/// Deterministic crop + stage for a plot on a new world. The rolled stage
/// is kept plausible for the 1 Jun start ([`start_stage`]).
pub fn assign_plot(plot_id: u32, seed: u64) -> PlotCrop {
    let crop_roll = mix(plot_id, seed, 0xC20F_51A1);
    let stage_roll = mix(plot_id, seed, 0x51A6_E001);
    let crop = CropKind::from_index(crop_roll);
    PlotCrop {
        plot_id,
        crop,
        stage: start_stage(crop, GrowthStage::from_index(stage_roll)),
    }
}

/// Clamps a rolled stage into what the crop looks like on 1 June, when a
/// new game starts (`docs/architecture/CROPS_AND_SEASONS.md`): winter
/// wheat is growing or mature (harvest Jul–Aug), spring-sown roots,
/// sugarcane and sunflowers are still young, grass can be at first cut.
pub fn start_stage(crop: CropKind, stage: GrowthStage) -> GrowthStage {
    use GrowthStage::*;
    match (crop, stage) {
        (CropKind::Wheat, Seedling) => Growing,
        (CropKind::Wheat, Ripe) => Mature,
        (
            CropKind::Carrot | CropKind::Potato | CropKind::Sugarcane | CropKind::Sunflower,
            Mature,
        )
        | (CropKind::Carrot | CropKind::Potato | CropKind::Sugarcane | CropKind::Sunflower, Ripe) => {
            Growing
        }
        (_, s) => s,
    }
}

fn mix(plot_id: u32, seed: u64, salt: u32) -> u32 {
    let mut h = (seed as u32).wrapping_mul(0x9E37_79B9) ^ plot_id.wrapping_mul(0x85EB_CA6B) ^ salt;
    h ^= (seed >> 32) as u32;
    h = (h ^ (h >> 16)).wrapping_mul(0x7FEB_352D);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// Voxel look of one crop column (walk-through flora above the soil).
/// Kept for callers that still read a column height; field plants are
/// stamped from [`PlantRecipe`].
#[derive(Debug, Clone, Copy)]
pub struct CropLook {
    pub stem: u16,
    pub stem_h: i32,
    pub head: u16,
    pub head_h: i32,
    /// Hollow the stem under the head on tall ripe crops (march cost).
    pub hollow: bool,
    /// Leaf / joint cube set into the stem every [`Self::node_every`] cubes
    /// so a column reads as a plant, not a stick (0 = plain stem).
    pub node: u16,
    pub node_every: i32,
    /// Block of the upper head cubes (0 = the whole head is `head`).
    pub cap: u16,
}

impl CropLook {
    /// Block of head cube `y` (1 = on the stem).
    pub fn head_at(&self, y: i32) -> u16 {
        if self.cap != 0 && y > self.head_h / 3 {
            self.cap
        } else {
            self.head
        }
    }

    /// Block of stem cube `y` (1 = on the soil).
    pub fn stem_at(&self, y: i32) -> u16 {
        if self.node != 0 && self.node_every > 1 && y > 2 && y % self.node_every == 0 {
            self.node
        } else {
            self.stem
        }
    }
}

/// Crop heights are authored as numbers below and stretched by this much
/// (owner, 2026-12-13: growing crops read too low, +30 %).
pub const CROP_HEIGHT_PERCENT: i32 = 130;

/// `h` cubes of authored crop height, stretched by [`CROP_HEIGHT_PERCENT`].
pub const fn taller(h: i32) -> i32 {
    (h * CROP_HEIGHT_PERCENT + 50) / 100
}

/// Highest crop cube above the soil (any stage, look or recipe). Field code
/// scans this far up a column to find / clear a plant.
pub const MAX_FLORA_HEIGHT: i32 = 128;

/// Most cubes one plant recipe may hold (stem, leaves, head).
pub const MAX_PLANT_CUBES: usize = 2600;

/// One cube of a plant, offset from the plant's soil column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlantCube {
    pub dx: i8,
    /// Cubes above the soil top. `1` sits on the ground.
    pub dy: u8,
    pub dz: i8,
    pub id: u16,
}

/// Data-driven shape of one crop plant at one growth stage.
#[derive(Debug, Clone, Copy)]
pub struct PlantRecipe {
    /// Candidate grid pitch in cubes. Plants do not fill every ground cube.
    pub spacing: i32,
    /// Previous pitch-cell keep rate. Scatter radii keep about this plant count.
    pub density: f32,
    pub cubes: [PlantCube; MAX_PLANT_CUBES],
    pub len: u16,
    /// Stem height in cubes, used for the hollow-interior collar.
    pub stem_h: i32,
    /// Hollow the stem under the head on tall crops deep inside a field.
    pub hollow: bool,
    pub stem: u16,
}

impl PlantRecipe {
    /// Pitch used when placing this crop. Wider for plants that must read
    /// as individuals (sunflowers), closer for cereals, never one plant
    /// per ground cube.
    pub fn spacing(kind: CropKind) -> i32 {
        match kind {
            CropKind::Sunflower => 11,
            CropKind::Potato => 8,
            CropKind::Sugarcane => 7,
            CropKind::HayGrass => 6,
            CropKind::Carrot => 5,
            CropKind::Wheat => 4,
        }
    }

    /// Fraction of pitch cells that grow a plant.
    pub fn density(kind: CropKind) -> f32 {
        match kind {
            CropKind::Wheat => 0.78,
            CropKind::HayGrass => 0.94,
            CropKind::Carrot => 0.86,
            _ => 0.90,
        }
    }

    /// Build the plant that grows on one site.
    ///
    /// `wobble` is 0..1 height noise. `face` is 0..3 and turns the plant.
    pub fn build(
        kind: CropKind,
        stage: GrowthStage,
        b: CropBlocks,
        wobble: f32,
        face: u32,
    ) -> Self {
        let mut recipe = Self::empty(kind, b);
        let extra = |span: i32| (wobble.clamp(0.0, 0.999) * span as f32) as i32;
        match kind {
            CropKind::Sunflower | CropKind::Sugarcane => {
                let h = CropLook::for_stage(kind, stage, b, wobble).stem_h;
                recipe.tall(kind, stage, b, h, face);
            }
            CropKind::Potato => recipe.potato(stage, b, extra, face),
            CropKind::Wheat => recipe.wheat(stage, b, extra, face),
            CropKind::HayGrass => recipe.hay(stage, b, extra, face),
            CropKind::Carrot => recipe.carrot(stage, b, extra, face),
        }
        recipe
    }

    /// A tall crop still growing, at growth fraction `progress` (0..1).
    pub fn growing_tall(
        kind: CropKind,
        progress: f32,
        b: CropBlocks,
        wobble: f32,
        face: u32,
    ) -> Self {
        let stage = if progress < 0.3 {
            GrowthStage::Seedling
        } else if progress < 0.6 {
            GrowthStage::Growing
        } else {
            GrowthStage::Mature
        };
        let h = CropLook::growing(kind, progress, b, wobble).stem_h;
        let mut recipe = Self::empty(kind, b);
        recipe.tall(kind, stage, b, h, face);
        recipe
    }

    fn tall(&mut self, kind: CropKind, stage: GrowthStage, b: CropBlocks, h: i32, face: u32) {
        match kind {
            // Heads always face the sunrise.
            CropKind::Sunflower => self.sunflower(stage, b, h.max(1), 0),
            _ => self.cane(stage, b, h.max(1), face),
        }
    }

    fn empty(kind: CropKind, b: CropBlocks) -> Self {
        Self {
            spacing: Self::spacing(kind),
            density: Self::density(kind),
            cubes: [PlantCube {
                dx: 0,
                dy: 1,
                dz: 0,
                id: 0,
            }; MAX_PLANT_CUBES],
            len: 0,
            stem_h: 1,
            hollow: false,
            stem: b.wheat_stem,
        }
    }

    fn push(&mut self, dx: i8, dy: i32, dz: i8, id: u16, face: u32) {
        // Tall sunflower stalks rise past the standing eye. The old cap of 60
        // cubes would clip those heads. `dy` is stored as `u8`.
        if self.len as usize >= MAX_PLANT_CUBES || !(1..=120).contains(&dy) || id == 0 {
            return;
        }
        let (dx, dz) = rotate(dx, dz, face);
        let cube = PlantCube {
            dx,
            dy: dy as u8,
            dz,
            id,
        };
        if self.cubes[..self.len as usize].contains(&cube) {
            return;
        }
        self.cubes[self.len as usize] = cube;
        self.len += 1;
    }

    fn stem_column(&mut self, h: i32, id: u16, face: u32) {
        self.stem = id;
        self.stem_h = h.max(1);
        for dy in 1..=self.stem_h {
            self.push(0, dy, 0, id, face);
        }
    }

    /// Stalk, broad leaves and a flower head facing east at 45 degrees up.
    fn sunflower(&mut self, stage: GrowthStage, b: CropBlocks, h: i32, face: u32) {
        let s = stage.index() as usize;
        let green = b.sunflower_stem;
        self.stem_column(h, green, face);
        self.hollow = s >= 2 && h >= 16;
        if s >= 2 {
            for dy in 1..=h {
                self.push(1, dy, 0, green, face);
                self.push(0, dy, 1, green, face);
                self.push(1, dy, 1, green, face);
            }
        }
        // Heart-shaped leaves stepping round the stalk.
        let (count, reach) = [(2, 4), (4, 7), (7, 12), (7, 12)][s];
        for i in 0..count {
            let y = h * (i + 1) / (count + 2) + 2;
            self.sun_leaf(i as u32, y, reach - i / 3, green, face);
        }
        if s == 0 {
            self.push(0, h + 1, 0, green, face);
            return;
        }
        // Neck bending over into the back of the head.
        for (dx, dy) in [(0, 1), (1, 1), (1, 2), (2, 2), (3, 2)] {
            self.push(dx, h + dy, 0, green, face);
        }
        let (radius, seeds) = [(0, 0), (4, 0), (11, 5), (11, 7)][s];
        self.sun_head(h + 3, radius, seeds, b, face);
    }

    /// One broad drooping leaf toward side `dir` (0..4).
    fn sun_leaf(&mut self, dir: u32, y: i32, reach: i32, id: u16, face: u32) {
        for i in 1..=reach {
            let half = i.min(reach - i + 1).min(4);
            let droop = (i - reach / 2).max(0) * 2 / 3;
            for side in -half..=half {
                let (dx, dz) = rotate(i as i8, side as i8, dir + 1);
                self.push(dx, y + 1 - droop, dz, id, face);
            }
        }
    }

    /// Disc tilted 45 degrees: its face looks east and up. Brown seeds in the
    /// middle, scalloped yellow petals round them, green back.
    fn sun_head(&mut self, cy: i32, radius: i32, seeds: i32, b: CropBlocks, face: u32) {
        const CX: i32 = 3;
        const DIAG: f32 = std::f32::consts::FRAC_1_SQRT_2;
        for i in -radius..=radius {
            for j in -radius..=radius {
                // Steps along the facing direction (east + up).
                let depth = i + j;
                if !(-1..=2).contains(&depth) {
                    continue;
                }
                let across = (j - i) as f32 * DIAG;
                for k in -radius..=radius {
                    let r = across.hypot(k as f32);
                    let angle = (k as f32).atan2(across);
                    let edge = radius as f32 - 2.2 * (1.0 - (angle * 7.0).cos().abs());
                    if r > edge {
                        continue;
                    }
                    let inner = r <= seeds as f32;
                    let id = match depth {
                        2 if !inner || r > seeds as f32 - 2.0 => continue,
                        -1 if r <= (radius / 2) as f32 => b.sunflower_stem,
                        _ if inner => b.sunflower_center,
                        _ => b.sunflower_head,
                    };
                    self.push((CX + i) as i8, cy + j, k as i8, id, face);
                }
            }
        }
    }

    fn potato(&mut self, stage: GrowthStage, b: CropBlocks, extra: impl Fn(i32) -> i32, face: u32) {
        let s = stage.index();
        let h = taller([3, 6, 9, 11][s as usize]) + extra(3);
        self.stem = b.potato_leaf;
        self.stem_h = h;
        self.hollow = false;
        // Bent haulm: the stem leans as it rises, like potato tops.
        for dy in 1..=h {
            let lean = if dy > h / 2 { 1 } else { 0 };
            self.push(lean, dy, 0, b.potato_leaf, face);
        }
        if s >= 1 {
            self.push(2, h, 0, b.potato_leaf, face);
            self.push(1, h - 1, 1, b.potato_leaf, face);
        }
        if s >= 2 {
            self.push(-1, (h / 2).max(2), 0, b.potato_leaf, face);
        }
        // Small brown tuber showing at the soil so the field reads as potatoes.
        if s >= 2 {
            self.push(1, 1, 0, b.potato, face);
            if s >= 3 {
                self.push(0, 1, 1, b.potato, face);
            }
        }
    }

    fn wheat(&mut self, stage: GrowthStage, b: CropBlocks, extra: impl Fn(i32) -> i32, face: u32) {
        let s = stage.index();
        // Wide height spread so some stalks stick out of the stand.
        let h = taller([4, 11, 20, 26][s as usize]) + extra(if s >= 2 { 10 } else { 4 });
        let stem = if s < 3 { b.wheat_young } else { b.wheat_stem };
        self.stem_column(h, stem, face);
        self.hollow = s >= 2 && h >= 16;
        let head = if s >= 3 { b.wheat_ripe } else { b.wheat_young };
        let ear = taller([1, 2, 3, 5][s as usize]);
        for i in 1..=ear {
            self.push(0, h + i, 0, head, face);
        }
        // Awn / lean: ripe ears tip a cube sideways, not all the same way.
        if s >= 2 {
            self.push(1, h + ear, 0, head, face);
        }
        if s >= 3 && h % 2 == 0 {
            self.push(0, h + ear, 1, head, face);
        }
    }

    fn hay(&mut self, stage: GrowthStage, b: CropBlocks, extra: impl Fn(i32) -> i32, face: u32) {
        let s = stage.index();
        let base = taller([3, 7, 12, 16][s as usize]);
        let stem = if s >= 3 { b.hay_ripe } else { b.hay };
        let tip = if s >= 3 { b.hay_ripe } else { b.hay };
        self.stem = stem;
        self.hollow = s >= 3;
        // A small clump of blades, each a different height. Blades stay
        // inside the pitch cell so soil shows between clumps.
        let blades: [(i8, i8, i32); 4] = [(0, 0, 0), (1, 0, 2), (0, 1, 4), (-1, 0, 1)];
        let mut tallest = 1;
        for (i, &(dx, dz, salt)) in blades.iter().enumerate() {
            if s == 0 && i > 1 {
                continue;
            }
            let h = base + extra(6) - salt + (i as i32 % 3);
            let h = h.max(2);
            tallest = tallest.max(h);
            for dy in 1..=h {
                let id = if dy > h - 2 { tip } else { stem };
                self.push(dx, dy, dz, id, face);
            }
        }
        self.stem_h = tallest;
    }

    fn carrot(&mut self, stage: GrowthStage, b: CropBlocks, extra: impl Fn(i32) -> i32, face: u32) {
        let s = stage.index();
        let h = taller([2, 5, 8, 10][s as usize]) + extra(3);
        self.stem = b.carrot_leaf;
        self.stem_h = h;
        self.hollow = false;
        // Feathery tops: several short spikes, not one stick.
        let spikes: [(i8, i8, i32); 4] = [(0, 0, 0), (1, 0, 1), (-1, 0, 2), (0, 1, 1)];
        for (i, &(dx, dz, drop)) in spikes.iter().enumerate() {
            if s == 0 && i > 0 {
                continue;
            }
            if s == 1 && i > 2 {
                continue;
            }
            let top = (h - drop).max(2);
            for dy in 1..=top {
                self.push(dx, dy, dz, b.carrot_leaf, face);
            }
        }
        // Orange crown at the soil once the root has sized up.
        if s >= 2 {
            self.push(0, 1, 0, b.carrot, face);
        }
        if s >= 3 {
            self.push(1, 1, 0, b.carrot, face);
        }
    }

    /// A clump of thick jointed canes, each topped by long arching blades.
    fn cane(&mut self, stage: GrowthStage, b: CropBlocks, h: i32, face: u32) {
        let s = stage.index();
        let stalk = if s >= 3 { b.cane_ripe } else { b.cane };
        self.stem = stalk;
        self.stem_h = h;
        self.hollow = s >= 2 && h >= 16;
        // (x, z, how much shorter than the tallest, first blade direction)
        let canes: [(i8, i8, i32, usize); 4] =
            [(0, 0, 0, 0), (3, 1, 7, 3), (-1, 3, 4, 5), (-2, -3, 11, 6)];
        let count = [2, 3, 4, 4][s as usize];
        for &(x, z, drop, turn) in canes.iter().take(count) {
            let top = (h - drop * h / 48).max(3);
            for dy in 1..=top {
                let joint = s >= 2 && dy % 9 == 0;
                let id = if joint { b.cane_joint } else { stalk };
                for (ox, oz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    self.push(x + ox, dy, z + oz, id, face);
                }
            }
            let blades = [2, 3, 5, 5][s as usize];
            let reach = [5, 8, 11, 11][s as usize];
            for i in 0..blades {
                let y = top - (i as i32 % 3) * 3;
                self.blade(x, y.max(2), z, turn + i * 3, reach, b.cane_leaf);
            }
            // Young shoot standing straight up out of the crown.
            for dy in 1..=[2, 3, 5, 5][s as usize] {
                self.push(x, top + dy, z, b.cane_leaf, face);
            }
            // One dead leaf hanging down the ripe stalk.
            if s >= 3 {
                self.blade(x, top / 2 + drop, z, turn + 4, 6, b.cane_ripe);
            }
        }
    }

    /// Narrow leaf that rises, arches over and droops at the tip.
    fn blade(&mut self, x: i8, y: i32, z: i8, dir: usize, reach: i32, id: u16) {
        const DIRS: [(i8, i8); 8] = [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        let (sx, sz) = DIRS[dir % 8];
        let mut height = y;
        for i in 1..=reach {
            let rise = if i <= reach / 3 {
                1
            } else if i <= reach * 2 / 3 {
                0
            } else {
                -2
            };
            // Both ends of each step, so the blade has no holes.
            let next = height + rise;
            for dy in next.min(height)..=next.max(height) {
                self.push(x + sx * i as i8, dy, z + sz * i as i8, id, 0);
            }
            height = next;
        }
    }
}

/// Crops planted as spaced clumps with their own shapes (not one column of
/// voxels per planted field column).
pub fn is_tall_crop(kind: CropKind) -> bool {
    matches!(kind, CropKind::Sugarcane | CropKind::Sunflower)
}

/// Farthest a tall plant reaches from its root column.
pub const TALL_REACH: i32 = 22;
/// Height variants a tall crop comes in.
pub const TALL_VARIANTS: u8 = 4;

/// Root spacing of a tall crop.
pub fn tall_cell(kind: CropKind) -> i32 {
    match kind {
        CropKind::Sunflower => 18,
        _ => 13,
    }
}

/// One tall plant's root column and look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TallSite {
    pub x: i32,
    pub z: i32,
    pub variant: u8,
    pub face: u8,
}

/// The plant of grid cell `(cx, cz)`. Map generation and growth re-stamps
/// both use this, so plants never move as they grow.
pub fn tall_site(kind: CropKind, cx: i32, cz: i32) -> TallSite {
    let cell = tall_cell(kind);
    let roll = |salt| mix(cx as u32, (cz as u32).into(), salt);
    let jitter = |salt| (roll(salt) % 5) as i32 - 2;
    TallSite {
        x: cx * cell + cell / 2 + jitter(0x7A11_0001),
        z: cz * cell + cell / 2 + jitter(0x7A11_0002),
        variant: (roll(0x7A11_0003) % u32::from(TALL_VARIANTS)) as u8,
        // Sunflowers all face the sunrise.
        face: if kind == CropKind::Sunflower {
            0
        } else {
            (roll(0x7A11_0004) % 4) as u8
        },
    }
}

/// 0..1 height noise of a variant.
pub fn tall_wobble(variant: u8) -> f32 {
    (f32::from(variant) + 0.5) / f32::from(TALL_VARIANTS)
}

fn rotate(dx: i8, dz: i8, face: u32) -> (i8, i8) {
    match face % 4 {
        0 => (dx, dz),
        1 => (-dz, dx),
        2 => (-dx, -dz),
        _ => (dz, -dx),
    }
}

/// Block ids the crop looks resolve against.
#[derive(Debug, Clone, Copy)]
pub struct CropBlocks {
    pub wheat_young: u16,
    pub wheat_ripe: u16,
    pub wheat_stem: u16,
    pub carrot_leaf: u16,
    pub carrot: u16,
    pub potato_leaf: u16,
    pub potato: u16,
    pub hay: u16,
    pub hay_ripe: u16,
    pub cane: u16,
    pub cane_ripe: u16,
    pub cane_leaf: u16,
    pub cane_joint: u16,
    pub sunflower_stem: u16,
    pub sunflower_head: u16,
    pub sunflower_center: u16,
    pub vine: u16,
}

impl CropBlocks {
    /// Resolves the crop blocks by name (missing names give air, 0).
    pub fn from_table(table: &voxel_blocks::BlockTable) -> Self {
        let id = |name: &str| table.by_name(name).map(|b| b.id).unwrap_or(0);
        Self {
            wheat_young: id("crop_wheat_young"),
            wheat_ripe: id("crop_wheat_ripe"),
            wheat_stem: id("crop_gold"),
            carrot_leaf: id("crop_carrot_leaf"),
            carrot: id("crop_carrot"),
            potato_leaf: id("crop_potato_leaf"),
            potato: id("crop_potato"),
            hay: id("crop_hay"),
            hay_ripe: id("crop_hay_ripe"),
            cane: id("crop_cane"),
            cane_ripe: id("crop_cane_ripe"),
            cane_leaf: id("crop_cane_leaf"),
            cane_joint: id("crop_cane_joint"),
            sunflower_stem: id("crop_sunflower_stem"),
            sunflower_head: id("crop_sunflower_head"),
            sunflower_center: id("crop_sunflower_center"),
            vine: id("vine_green"),
        }
    }
}

impl CropLook {
    /// Look of a crop still growing, at growth fraction `progress` (0..1).
    /// Height rises smoothly between the stage looks. Colours are those of
    /// the stage reached, never the ripe ones, and it stays short of the
    /// ripe height so ripening is a visible change.
    pub fn growing(kind: CropKind, progress: f32, b: CropBlocks, wobble: f32) -> Self {
        use GrowthStage::*;
        let stage = |s| Self::for_stage(kind, s, b, wobble);
        let (seedling, young, mature, ripe) =
            (stage(Seedling), stage(Growing), stage(Mature), stage(Ripe));
        let halfway = |a: i32, z: i32| a + (z - a) / 2;
        // (growth fraction, stem height, head height) the plant passes through.
        let keys = [
            (0.08, (seedling.stem_h + 1) / 2, 1),
            (0.3, young.stem_h.min(seedling.stem_h * 2), seedling.head_h),
            (0.6, young.stem_h, young.head_h),
            (1.0, halfway(mature.stem_h, ripe.stem_h), mature.head_h),
        ];
        let mut look = if progress < 0.3 {
            seedling
        } else if progress < 0.6 {
            young
        } else {
            mature
        };
        let next = keys
            .iter()
            .position(|k| progress < k.0)
            .unwrap_or(keys.len() - 1)
            .max(1);
        let (from, to) = (keys[next - 1], keys[next]);
        let t = ((progress - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
        let lerp = |a: i32, z: i32| a + ((z - a) as f32 * t).round() as i32;
        look.stem_h = lerp(from.1, to.1).max(1);
        look.head_h = lerp(from.2, to.2).max(1);
        look
    }

    /// Stage look. Heights are inch cubes (stretched by [`taller`]); ripe
    /// wheat stands ~1 m. `wobble` (0..1) spreads heights in proportion to
    /// the crop so a stand has an uneven, natural top instead of a flat lid.
    pub fn for_stage(kind: CropKind, stage: GrowthStage, b: CropBlocks, wobble: f32) -> Self {
        let s = stage.index() as usize;
        let wobble = wobble.clamp(0.0, 0.999);
        // Up to ~2 cubes plus a fifth of the authored height.
        let spread = |base: i32| (wobble * (2.0 + base as f32 * 0.2)) as i32;
        let grown = |heights: [i32; 4]| taller(heights[s]) + spread(heights[s]);
        let plain = |stem: u16, stem_h: i32, head: u16, head_h: i32, hollow: bool| Self {
            stem,
            stem_h,
            head,
            head_h,
            hollow,
            node: 0,
            node_every: 0,
            cap: 0,
        };
        match kind {
            CropKind::Wheat => Self {
                // Green until it ripens, then the whole stand turns gold.
                node: 0,
                node_every: 0,
                ..plain(
                    if s < 3 { b.wheat_young } else { b.wheat_stem },
                    grown([4, 12, 22, 28]),
                    if s >= 3 { b.wheat_ripe } else { b.wheat_young },
                    taller([1, 2, 4, 6][s]),
                    s >= 2,
                )
            },
            CropKind::Carrot => plain(
                b.carrot_leaf,
                grown([2, 5, 8, 10]),
                if s >= 3 { b.carrot } else { b.carrot_leaf },
                if s == 0 { 1 } else { 2 },
                false,
            ),
            CropKind::Potato => plain(
                b.potato_leaf,
                grown([2, 6, 9, 11]),
                if s >= 3 { b.potato } else { b.potato_leaf },
                if s >= 2 { 2 } else { 1 },
                false,
            ),
            CropKind::HayGrass => Self {
                // Seed heads dotted up the blade once the grass is ripe.
                node: if s >= 3 { b.hay_ripe } else { 0 },
                node_every: 4,
                ..plain(
                    if s >= 3 { b.hay_ripe } else { b.hay },
                    grown([3, 8, 14, 18]),
                    if s >= 3 { b.hay_ripe } else { b.hay },
                    taller(2),
                    s >= 3,
                )
            },
            CropKind::Sugarcane => Self {
                // Green joints on the pale ripe cane, like the stock plants.
                node: if s >= 3 { b.cane } else { 0 },
                node_every: 6,
                ..plain(
                    if s >= 3 { b.cane_ripe } else { b.cane },
                    grown([8, 18, 40, 52]),
                    if s >= 3 { b.cane_ripe } else { b.cane },
                    taller(3),
                    s >= 2,
                )
            },
            // Tallest crop: small spread so the head stays in the scan range.
            CropKind::Sunflower => Self {
                // Ripe heads ripen to brown seed over a yellow collar.
                cap: if s >= 3 { b.sunflower_center } else { 0 },
                ..plain(
                    b.sunflower_stem,
                    taller([8, 20, 66, 72][s]) + (wobble * 3.0) as i32,
                    if s >= 2 {
                        b.sunflower_head
                    } else {
                        b.sunflower_stem
                    },
                    if s >= 3 {
                        25
                    } else if s >= 2 {
                        19
                    } else {
                        2
                    },
                    s >= 2,
                )
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_is_deterministic_and_covers_kinds() {
        let a = assign_plot(7, 0);
        let b = assign_plot(7, 0);
        assert_eq!(a, b);
        let mut kinds = [false; 6];
        let mut stages = [false; 4];
        for id in 0..64 {
            let p = assign_plot(id, 1);
            kinds[CropKind::ALL.iter().position(|&k| k == p.crop).unwrap()] = true;
            stages[p.stage.index() as usize] = true;
        }
        assert!(kinds.iter().all(|&k| k), "seed 1 should roll every crop");
        assert!(stages.iter().all(|&k| k), "seed 1 should roll every stage");
        for id in 0..64 {
            let p = assign_plot(id, 1);
            assert_eq!(start_stage(p.crop, p.stage), p.stage, "plausible on 1 Jun");
            if p.stage == GrowthStage::Ripe {
                assert_eq!(p.crop, CropKind::HayGrass, "only grass is ripe in June");
            }
        }
    }

    fn blocks() -> CropBlocks {
        CropBlocks {
            wheat_young: 12,
            wheat_ripe: 13,
            wheat_stem: 20,
            carrot_leaf: 33,
            carrot: 34,
            potato_leaf: 35,
            potato: 36,
            hay: 37,
            hay_ripe: 38,
            cane: 39,
            cane_ripe: 40,
            cane_leaf: 53,
            cane_joint: 54,
            sunflower_stem: 41,
            sunflower_head: 42,
            sunflower_center: 51,
            vine: 24,
        }
    }

    fn cubes(kind: CropKind, stage: GrowthStage, wobble: f32) -> PlantRecipe {
        PlantRecipe::build(kind, stage, blocks(), wobble, 0)
    }

    fn head_z_span(recipe: &PlantRecipe) -> i32 {
        let zs: Vec<i8> = recipe.cubes[..recipe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .map(|c| c.dz)
            .collect();
        match (zs.iter().min(), zs.iter().max()) {
            (Some(lo), Some(hi)) => i32::from(*hi) - i32::from(*lo),
            _ => 0,
        }
    }

    fn has(recipe: &PlantRecipe, id: u16, pred: impl Fn(&PlantCube) -> bool) -> bool {
        recipe.cubes[..recipe.len as usize]
            .iter()
            .any(|c| c.id == id && pred(c))
    }

    #[test]
    fn spacing_leaves_ground_between_plants() {
        for kind in CropKind::ALL {
            let recipe = cubes(kind, GrowthStage::Ripe, 0.4);
            assert!(
                recipe.spacing >= 4,
                "{} pitch {} fills the ground",
                kind.name(),
                recipe.spacing
            );
            assert!(recipe.density < 1.0, "{} plants every site", kind.name());
            assert!(recipe.len > 0);
            assert!(recipe.len as usize <= MAX_PLANT_CUBES);
        }
        assert!(PlantRecipe::spacing(CropKind::Sunflower) >= 8);
        assert!(PlantRecipe::spacing(CropKind::Potato) >= 6);
    }

    #[test]
    fn sunflower_has_stem_leaves_and_a_head() {
        let ripe = cubes(CropKind::Sunflower, GrowthStage::Ripe, 0.3);
        assert!(has(&ripe, 41, |c| c.dx == 0 && c.dz == 0 && c.dy >= 8));
        assert!(has(&ripe, 41, |c| c.dx.abs() + c.dz.abs() >= 2));
        assert!(has(&ripe, 42, |c| c.dy > ripe.stem_h as u8));
        let heads = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .count();
        assert!(
            heads >= 12,
            "ripe head should read as a petal ring, got {heads}"
        );
        let head_span = head_z_span(&ripe);
        assert!(
            (18..=24).contains(&head_span),
            "ripe head should stay wide but a bit smaller than the last pass, span {head_span}"
        );
        assert!(
            has(&ripe, 51, |c| c.dx >= 1),
            "ripe head needs a brown center"
        );
        // Layers along the facing direction (east + up).
        let layers: std::collections::HashSet<i32> = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 51)
            .map(|c| i32::from(c.dx) + i32::from(c.dy))
            .collect();
        assert!(
            layers.len() >= 3,
            "sunflower seed center should be at least 3 layers thick, got {}",
            layers.len()
        );
        let east = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .max_by_key(|c| c.dx)
            .unwrap();
        let west = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .min_by_key(|c| c.dx)
            .unwrap();
        assert!(
            west.dy > east.dy + 8,
            "ripe head should face east and up at 45 degrees, east y {} west y {}",
            east.dy,
            west.dy
        );
        let turned = PlantRecipe::build(CropKind::Sunflower, GrowthStage::Ripe, blocks(), 0.3, 2);
        let turned_east = turned.cubes[..turned.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .map(|c| c.dx)
            .max()
            .unwrap_or(0);
        assert!(
            turned_east >= 8,
            "sunflower heads still face east when the plant roll asks to turn, east {turned_east}"
        );
        let head_z: Vec<i8> = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .map(|c| c.dz)
            .collect();
        assert!(
            head_z.iter().max() > head_z.iter().min(),
            "ripe head should spread across the face"
        );
        let eye = voxel_bricks::meters_to_voxels(1.6);
        let mature = cubes(CropKind::Sunflower, GrowthStage::Mature, 0.0);
        assert!(
            mature.stem_h as f32 > eye,
            "mature stalk {} should stand just above the {eye} cube eye",
            mature.stem_h
        );
        assert!(
            ripe.stem_h as f32 > eye,
            "ripe stalk {} should stand just above the {eye} cube eye",
            ripe.stem_h
        );
        let seedling = cubes(CropKind::Sunflower, GrowthStage::Seedling, 0.2);
        let growing = cubes(CropKind::Sunflower, GrowthStage::Growing, 0.2);
        assert!(seedling.stem_h < mature.stem_h);
        assert!(growing.stem_h < mature.stem_h);
        assert!((seedling.stem_h as f32) < eye);
        assert!((growing.stem_h as f32) < eye);
        assert!(seedling.stem_h < ripe.stem_h);
        assert!(!has(&seedling, 42, |_| true));
        assert!(!has(&seedling, 51, |_| true));
        assert!(has(&growing, 42, |c| c.dx >= 1));
        let mature = cubes(CropKind::Sunflower, GrowthStage::Mature, 0.2);
        let mature_heads = mature.cubes[..mature.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .count();
        assert!(mature_heads > 4 && mature_heads < heads);
        let mature_span = head_z_span(&mature);
        assert!(
            (16..=20).contains(&mature_span),
            "mature head should stay wide but a bit smaller than the last pass, span {mature_span}"
        );
        assert!(
            ripe.len as usize > 12 && ripe.len as usize <= MAX_PLANT_CUBES,
            "ripe sunflower recipe length {}",
            ripe.len
        );
        let top = ripe.cubes[..ripe.len as usize]
            .iter()
            .filter(|c| c.id == 42 || c.id == 51)
            .map(|c| c.dy)
            .max()
            .unwrap_or(0);
        assert!(
            top > ripe.stem_h as u8 + 2,
            "ripe head was cut off before the top petals"
        );
    }

    #[test]
    fn potato_has_a_bent_stem_and_a_tuber() {
        let ripe = cubes(CropKind::Potato, GrowthStage::Ripe, 0.5);
        assert!(has(&ripe, 36, |c| c.dy == 1));
        let bent = ripe.cubes[..ripe.len as usize]
            .iter()
            .any(|c| c.id == 35 && (c.dx != 0 || c.dz != 0) && c.dy >= 3);
        assert!(bent, "potato haulm should lean out of the ground");
        let seedling = cubes(CropKind::Potato, GrowthStage::Seedling, 0.1);
        assert!(!has(&seedling, 36, |_| true));
        assert!(seedling.stem_h < ripe.stem_h);
    }

    #[test]
    fn wheat_and_hay_vary_in_height() {
        let short = cubes(CropKind::Wheat, GrowthStage::Ripe, 0.05);
        let tall = cubes(CropKind::Wheat, GrowthStage::Ripe, 0.95);
        assert!(
            tall.stem_h >= short.stem_h + 6,
            "wheat {} vs {}",
            short.stem_h,
            tall.stem_h
        );
        assert!(has(&tall, 13, |c| c.dy > tall.stem_h as u8));
        let hay_short = cubes(CropKind::HayGrass, GrowthStage::Ripe, 0.05);
        let hay_tall = cubes(CropKind::HayGrass, GrowthStage::Ripe, 0.95);
        assert!(hay_tall.stem_h >= hay_short.stem_h + 4);
        let heights: Vec<u8> = hay_tall.cubes[..hay_tall.len as usize]
            .iter()
            .filter(|c| c.dx == 0 && c.dz == 0)
            .map(|c| c.dy)
            .collect();
        let other: Vec<u8> = hay_tall.cubes[..hay_tall.len as usize]
            .iter()
            .filter(|c| c.dx != 0 || c.dz != 0)
            .map(|c| c.dy)
            .collect();
        assert!(!heights.is_empty() && !other.is_empty());
        assert_ne!(
            heights.iter().max(),
            other.iter().max(),
            "hay blades in one clump should not share one height"
        );
    }

    #[test]
    fn carrot_and_cane_stages_are_recognizable() {
        let carrot = cubes(CropKind::Carrot, GrowthStage::Ripe, 0.4);
        assert!(has(&carrot, 34, |c| c.dy == 1));
        assert!(has(&carrot, 33, |c| c.dy >= 4));
        let tops = carrot.cubes[..carrot.len as usize]
            .iter()
            .filter(|c| c.id == 33 && (c.dx != 0 || c.dz != 0))
            .count();
        assert!(tops >= 2, "carrot tops should fork, got {tops}");
        let young = cubes(CropKind::Carrot, GrowthStage::Seedling, 0.2);
        assert!(!has(&young, 34, |_| true));

        let cane = cubes(CropKind::Sugarcane, GrowthStage::Ripe, 0.6);
        let sprout = cubes(CropKind::Sugarcane, GrowthStage::Seedling, 0.2);
        assert!(cane.stem_h >= sprout.stem_h + 16);
        assert!(has(&cane, 53, |c| c.dx.abs() + c.dz.abs() >= 2));
        assert!(has(&cane, 40, |c| c.dx == 0 && c.dz == 0));
    }

    #[test]
    fn crop_looks_are_taller_and_stay_in_the_flora_scan() {
        for kind in CropKind::ALL {
            let mut prev = 0;
            for stage in GrowthStage::ALL {
                let low = CropLook::for_stage(kind, stage, blocks(), 0.0);
                let high = CropLook::for_stage(kind, stage, blocks(), 0.999);
                assert!(low.stem_h > prev, "{} {}", kind.name(), stage.name());
                assert!(high.stem_h >= low.stem_h);
                assert!(
                    high.stem_h + high.head_h <= MAX_FLORA_HEIGHT,
                    "{} {} top {}",
                    kind.name(),
                    stage.name(),
                    high.stem_h + high.head_h
                );
                prev = low.stem_h;
            }
        }
        let ripe = CropLook::for_stage(CropKind::Wheat, GrowthStage::Ripe, blocks(), 0.0);
        assert_eq!(ripe.stem_h, taller(28));
        assert_eq!(taller(10), 13);
    }

    #[test]
    fn growth_stages_get_taller() {
        for kind in CropKind::ALL {
            let mut prev = 0;
            for stage in GrowthStage::ALL {
                let h = cubes(kind, stage, 0.0).stem_h;
                assert!(
                    h > prev,
                    "{} {} height {h} did not rise past {prev}",
                    kind.name(),
                    stage.name()
                );
                prev = h;
            }
        }
    }
}
