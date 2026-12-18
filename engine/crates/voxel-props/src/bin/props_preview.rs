//! Renders structure contact sheets to PNGs for visual QA (no GPU).
//!
//! ```text
//! cargo run -p voxel-props --bin props-preview            # every structure
//! cargo run -p voxel-props --bin props-preview -- outhouse # one structure
//! cargo run -p voxel-props --bin props-preview -- --out target/sheets --cell 240
//! ```
//!
//! Output: one PNG per structure (3×2 sheet: front, back, west, east, top,
//! iso), default `target/props-preview/<name>.png`.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = PathBuf::from("target/props-preview");
    let mut cell = 160u32;
    let mut names: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).expect("--out needs a path"));
            }
            "--cell" => {
                i += 1;
                cell = args
                    .get(i)
                    .expect("--cell needs a size")
                    .parse()
                    .expect("--cell needs a positive integer");
            }
            other => names.push(other.to_string()),
        }
        i += 1;
    }

    let selected: Vec<String> = if names.is_empty() {
        voxel_props::model_names()
            .into_iter()
            .map(String::from)
            .collect()
    } else {
        names
    };

    std::fs::create_dir_all(&out).expect("create output dir");
    for name in &selected {
        let model = voxel_props::build(name);
        let sheet = voxel_props::preview::contact_sheet(&model, cell);
        let path = out.join(format!("{name}.png"));
        voxel_props::preview::write_png(&path, &sheet, cell * 3, cell * 2)
            .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        println!("{}", path.display());
    }
}
