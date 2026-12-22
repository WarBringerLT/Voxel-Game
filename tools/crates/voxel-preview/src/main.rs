//! `voxel-preview` — render voxel models to PNGs without launching the game.
//!
//! The offscreen rasteriser in [`render`] is the CPU twin of the game's
//! instanced character pass: it draws the same part models, rig and pose into
//! a z-buffered image with a flat Lambert + ambient sun, so skins, proportions
//! and shapes can be reviewed as images. It exists for quick "show me X" turns
//! during model work — no window, no Vulkan adapter, no `game` dependency.
//!
//! Usage (from the repo root):
//!
//! ```text
//! cargo run -p voxel-preview -- --list
//! cargo run -p voxel-preview -- cody                 # one 45° panel
//! cargo run -p voxel-preview -- cody --sheet         # front/side/back/iso sheet
//! cargo run -p voxel-preview -- cody --walk          # 8-phase walk-cycle strip
//! cargo run -p voxel-preview --                      # contact sheet of all 8
//! cargo run -p voxel-preview -- cody --angle 90,30 --out /tmp/cody.png
//! ```
//!
//! Default camera is a 45° yaw / 20° pitch three-quarter view so depth reads
//! and more than one face shows. Output defaults to `renders/preview/` next to
//! the repo root (resolved from `CARGO_MANIFEST_DIR`, so the working
//! directory does not matter).

mod render;

use std::path::{Path, PathBuf};

use voxel_character::{CharacterCatalog, CharacterDef, CharacterPose, CharacterRig, build_parts};

use glam::Vec3;

use render::{
    Img, RenderItem, View, contact_sheet, fit_bounds, items_bounds, render_panel,
    render_panel_fixed, save_png, slug,
};

/// Default panel size (matches the signed-off character sheets).
const DEFAULT_W: usize = 140;
const DEFAULT_H: usize = 310;
/// Default camera: 45° around Y, 20° above the horizon.
const DEFAULT_YAW: f32 = 45.0;
const DEFAULT_PITCH: f32 = 20.0;
/// Gap between panels in a sheet.
const GAP: usize = 10;
/// Phases sampled across one stride in `--walk` strips.
const WALK_FRAMES: usize = 8;
/// Leg-swing amplitude of a walk stride (radians; a sprint kicks higher).
const WALK_SWING: f32 = 0.5;

/// Parsed command line.
struct Options {
    /// Target name / id, or `all`.
    target: String,
    yaw: f32,
    pitch: f32,
    /// Emit a multi-view sheet instead of a single panel.
    sheet: bool,
    /// Emit a walk-cycle strip (one panel per [`WALK_FRAMES`] phase).
    walk: bool,
    list: bool,
    out: Option<PathBuf>,
    w: usize,
    h: usize,
}

const USAGE: &str = "\
voxel-preview — render voxel models to PNGs

USAGE:
    voxel-preview [TARGET] [OPTIONS]

TARGET:
    character name or id (e.g. cody, 1), or 'all' (default: all)

OPTIONS:
    -a, --angle <YAW,PITCH>   camera orbit in degrees (default: 45,20)
    -o, --out <PATH>          output PNG path
    -s, --sheet               multi-view sheet (front/side/back/iso)
    -w, --walk                walk-cycle strip (8 phases of one stride)
    -l, --list                list renderable targets and exit
        --size <W,H>          panel size in pixels (default: 140,310)
    -h, --help                print this help";

fn main() {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("voxel-preview: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(&opts) {
        eprintln!("voxel-preview: {e}");
        std::process::exit(1);
    }
}

fn run(opts: &Options) -> Result<(), String> {
    if opts.list {
        for d in CharacterCatalog::all() {
            println!("{}\t(id {})", d.name, d.id);
        }
        println!("all");
        return Ok(());
    }
    let defs = resolve_target(&opts.target)?;
    let out_dir = default_out_dir();
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    if opts.walk {
        return walk_strips(&defs, opts, &out_dir);
    }

    // Render every selected subject into its panels.
    let mut subjects: Vec<(String, Vec<Img>)> = Vec::new();
    for def in &defs {
        let items = character_items(def, &CharacterPose::default());
        let views = view_set(opts.yaw, opts.pitch, opts.sheet);
        let panels: Vec<Img> = views
            .iter()
            .map(|v| render_panel(&items, v, opts.w, opts.h))
            .collect();
        subjects.push((slug(def.name), panels));
    }

    if subjects.len() == 1 {
        // One subject: lay its panels out side by side (1 panel = a single
        // view, 4 panels = the sheet) and save as one file. Sheets get a
        // `_sheet` suffix so they never clobber the single-panel render.
        let (name, panels) = subjects.remove(0);
        let refs: Vec<&Img> = panels.iter().collect();
        let sheet = contact_sheet(&refs, refs.len(), GAP);
        let suffix = if opts.sheet { "_sheet" } else { "" };
        let out = opts
            .out
            .clone()
            .unwrap_or_else(|| out_dir.join(format!("{name}{suffix}.png")));
        save_png(&out, &sheet).map_err(|e| e.to_string())?;
        println!("wrote {}", out.display());
        return Ok(());
    }

    // Many subjects ("all").
    if opts.sheet {
        // One sheet file per subject (matches the single-subject sheet name).
        for (name, panels) in &subjects {
            let refs: Vec<&Img> = panels.iter().collect();
            let sheet = contact_sheet(&refs, refs.len(), GAP);
            let out = out_dir.join(format!("{name}_sheet.png"));
            save_png(&out, &sheet).map_err(|e| e.to_string())?;
            println!("wrote {}", out.display());
        }
    } else {
        // A single contact sheet of every subject's first (iso) panel.
        let refs: Vec<&Img> = subjects.iter().map(|(_, p)| &p[0]).collect();
        let cols = refs.len().clamp(1, 4);
        let sheet = contact_sheet(&refs, cols, GAP);
        let out = opts.out.clone().unwrap_or_else(|| out_dir.join("all.png"));
        save_png(&out, &sheet).map_err(|e| e.to_string())?;
        println!("wrote {} ({} subjects)", out.display(), refs.len());
    }
    Ok(())
}

/// The ten posed parts of one character as render items.
fn character_items(def: &CharacterDef, pose: &CharacterPose) -> Vec<RenderItem> {
    let parts = build_parts(def);
    let rig = CharacterRig::from_def(def);
    let mats = pose.part_matrices(&rig);
    let models = [
        parts.head,
        parts.torso,
        parts.arm_l_upper,
        parts.arm_l_fore,
        parts.arm_r_upper,
        parts.arm_r_fore,
        parts.leg_l_thigh,
        parts.leg_l_shin,
        parts.leg_r_thigh,
        parts.leg_r_shin,
    ];
    models
        .into_iter()
        .zip(mats)
        .map(|(model, matrix)| RenderItem { model, matrix })
        .collect()
}

/// Renders one walk-cycle strip per target: [`WALK_FRAMES`] evenly spaced
/// phases of one stride at the walking amplitude, side by side.
fn walk_strips(
    defs: &[&'static CharacterDef],
    opts: &Options,
    out_dir: &Path,
) -> Result<(), String> {
    let view = View::new(opts.yaw, opts.pitch);
    for def in defs {
        let frames: Vec<Vec<RenderItem>> = (0..WALK_FRAMES)
            .map(|k| {
                let pose = CharacterPose {
                    walk_phase: k as f32 * std::f32::consts::TAU / WALK_FRAMES as f32,
                    swing_amplitude: WALK_SWING,
                    ..Default::default()
                };
                character_items(def, &pose)
            })
            .collect();
        // One camera fit for the whole strip — the union of every phase's
        // bounds — so the character keeps a constant size across frames.
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for frame in &frames {
            let (flo, fhi) = items_bounds(frame);
            lo = lo.min(flo);
            hi = hi.max(fhi);
        }
        let (center, scale) = fit_bounds((lo, hi), &view, opts.w, opts.h);
        let panels: Vec<Img> = frames
            .iter()
            .map(|items| render_panel_fixed(items, &view, opts.w, opts.h, center, scale))
            .collect();
        let refs: Vec<&Img> = panels.iter().collect();
        let sheet = contact_sheet(&refs, WALK_FRAMES, GAP);
        let name = format!("{}_walk.png", slug(def.name));
        let out = if defs.len() == 1 {
            opts.out.clone().unwrap_or_else(|| out_dir.join(name))
        } else {
            out_dir.join(name)
        };
        save_png(&out, &sheet).map_err(|e| e.to_string())?;
        println!("wrote {}", out.display());
    }
    Ok(())
}

/// The views to render: a single iso panel, or the front/side/back/iso sheet.
fn view_set(yaw: f32, pitch: f32, sheet: bool) -> Vec<View> {
    if sheet {
        vec![
            View::new(0.0, 0.0),
            View::new(90.0, 0.0),
            View::new(180.0, 0.0),
            View::new(yaw, pitch),
        ]
    } else {
        vec![View::new(yaw, pitch)]
    }
}

/// Resolve a target spec to catalog defs: `all`, a numeric id, or a name
/// (case-insensitive).
fn resolve_target(spec: &str) -> Result<Vec<&'static CharacterDef>, String> {
    if spec.eq_ignore_ascii_case("all") {
        return Ok(CharacterCatalog::all().iter().collect());
    }
    if let Ok(id) = spec.parse::<u8>() {
        return CharacterCatalog::def(id)
            .map(|d| vec![d])
            .ok_or_else(|| format!("no character with id {id}"));
    }
    CharacterCatalog::all()
        .iter()
        .find(|d| d.name.eq_ignore_ascii_case(spec))
        .map(|d| vec![d])
        .ok_or_else(|| format!("unknown target '{spec}' (use --list)"))
}

fn default_out_dir() -> PathBuf {
    repo_root().join("renders/preview")
}

/// Walks up from this crate's manifest directory to the workspace root (the
/// first `Cargo.toml` containing a `[workspace]` table). Returns the manifest
/// directory itself if no workspace root is found, so the tool still works
/// outside the repo.
fn repo_root() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        if std::fs::read_to_string(p.join("Cargo.toml")).is_ok_and(|c| c.contains("[workspace]")) {
            return p;
        }
        if !p.pop() {
            return PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        }
    }
}

fn parse_args() -> Result<Options, String> {
    let mut target: Option<String> = None;
    let mut yaw = DEFAULT_YAW;
    let mut pitch = DEFAULT_PITCH;
    let mut sheet = false;
    let mut walk = false;
    let mut list = false;
    let mut out: Option<PathBuf> = None;
    let mut w = DEFAULT_W;
    let mut h = DEFAULT_H;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-l" | "--list" => list = true,
            "-s" | "--sheet" => sheet = true,
            "-w" | "--walk" => walk = true,
            "-a" | "--angle" => {
                let v = args.next().ok_or("--angle needs a value 'yaw,pitch'")?;
                let (y, p) = split_pair(&v)?;
                yaw = y;
                pitch = p;
            }
            "-o" | "--out" => {
                out = Some(PathBuf::from(args.next().ok_or("--out needs a value")?));
            }
            "--size" => {
                let v = args.next().ok_or("--size needs a value 'w,h'")?;
                let (sw, sh) = split_pair(&v)?;
                w = sw as usize;
                h = sh as usize;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option '{other}' (use --help)"));
            }
            other => {
                if target.is_some() {
                    return Err("more than one target given".to_string());
                }
                target = Some(other.to_string());
            }
        }
    }

    Ok(Options {
        target: target.unwrap_or_else(|| "all".to_string()),
        yaw,
        pitch,
        sheet,
        walk,
        list,
        out,
        w,
        h,
    })
}

/// Parses `"a,b"` into two floats.
fn split_pair(s: &str) -> Result<(f32, f32), String> {
    let mut it = s.split(',');
    let a: f32 = it
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("'{s}' is not 'a,b'"))?;
    let b: f32 = it
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("'{s}' is not 'a,b'"))?;
    if it.next().is_some() {
        return Err(format!("'{s}' has too many parts"));
    }
    Ok((a, b))
}
