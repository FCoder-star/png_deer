//! Reproducible real-core smoke runner; output goes to a separate, required directory.
//! cargo run -p pngdeer-desktop-core --example smoke -- INPUT_FOLDER OUTPUT_FOLDER
use pngdeer_desktop_core::{process, scan, Settings};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: smoke INPUT_FOLDER OUTPUT_FOLDER");
        std::process::exit(2);
    }
    let settings = Settings {
        output_dir: Some(args[2].clone()),
        ..Default::default()
    };
    let tasks = scan(&[args[1].clone()], &settings).expect("scan failed");
    let (mut completed, mut rejected, mut failed) = (0, 0, 0);
    for task in tasks {
        if task.status != "waiting" {
            rejected += 1;
            println!(
                "{}\t{}\t{}",
                task.status,
                task.name,
                task.error.as_deref().unwrap_or("")
            );
            continue;
        }
        match process(&task, &settings) {
            Ok(done) => {
                completed += 1;
                println!(
                    "completed\t{}\t{} -> {} bytes\t{}\t{} ms",
                    done.name,
                    done.bytes,
                    done.output_bytes.unwrap_or(0),
                    done.outcome.as_deref().unwrap_or(""),
                    done.elapsed_ms.unwrap_or(0)
                );
            }
            Err(error) => {
                failed += 1;
                println!("failed\t{}\t{}", task.name, error);
            }
        }
    }
    println!("summary: completed={completed}, rejected={rejected}, unexpected_failures={failed}");
    if failed > 0 || completed == 0 {
        std::process::exit(1);
    }
}
