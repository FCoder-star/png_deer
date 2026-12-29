//! Export actual core previews for independent orientation/color checks.
use pngdeer_desktop_core::{preview, read_preview_original, scan, Settings};
use std::{fs, path::Path};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 3, "usage: preview_smoke INPUT OUTPUT");
    let out = Path::new(&args[2]);
    fs::create_dir_all(out).unwrap();
    for task in scan(&[args[1].clone()], &Settings::default()).unwrap() {
        if task.status != "waiting" {
            continue;
        }
        fs::write(
            out.join(format!("{}.full.png", task.name)),
            read_preview_original(&task.path).expect("full preview"),
        )
        .unwrap();
        fs::write(
            out.join(format!("{}.thumb.png", task.name)),
            preview(&task.path, 96).expect("thumbnail"),
        )
        .unwrap();
    }
}
