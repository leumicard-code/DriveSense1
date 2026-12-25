// ============================================================================
// main.rs — DriveSense (GTK 4 + libadwaita GUI & CLI Disk Health Suite)
// ============================================================================

use anyhow::Result;
use clap::{Parser, Subcommand};
use drivesense::{bench, gui, smart, treemap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(
    name = "drivesense",
    version,
    about = "Modern GTK 4 + libadwaita Disk Health (S.M.A.R.T.), Space Treemap, Benchmark & Fake USB Verifier"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch the DriveSense GTK 4 / libadwaita GUI
    Gui,
    /// List all detected physical disks with live S.M.A.R.T. health & temperature
    List,
    /// Print a full Markdown S.M.A.R.T. health report
    Report,
    /// Scan a directory and print top space consumers
    Scan { path: PathBuf },
    /// Run a non-destructive storage benchmark in a directory
    Bench {
        path: PathBuf,
        #[arg(short, long, default_value_t = 128)]
        size_mb: u64,
    },
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 1 {
        gui::run_gui();
        return Ok(());
    }

    let cli = Cli::parse();
    match cli.command {
        None | Some(Commands::Gui) => {
            gui::run_gui();
        }
        Some(Commands::List) => {
            let drives = smart::discover_drives()?;
            println!(
                "{:<14} {:<10} {:<10} {:<8} {:<12} MODEL",
                "DEVICE", "TYPE", "SIZE", "TEMP", "HEALTH"
            );
            println!("{}", "-".repeat(82));
            for d in drives {
                let temp = d
                    .smart
                    .temperature_c
                    .map(|c| format!("{c:.0}°C"))
                    .unwrap_or_else(|| "—".into());
                let health = d
                    .health_score
                    .map(|s| format!("{s}%"))
                    .unwrap_or_else(|| "N/A".into());
                println!(
                    "{:<14} {:<10} {:<10} {:<8} {:<12} {}",
                    d.device,
                    d.kind.badge(),
                    smart::format_decimal_capacity(d.size_bytes),
                    temp,
                    health,
                    d.display_title()
                );
            }
        }
        Some(Commands::Report) => {
            let drives = smart::discover_drives()?;
            print!("{}", smart::export_markdown_report(&drives, false));
        }
        Some(Commands::Scan { path }) => {
            let cancel = AtomicBool::new(false);
            let res = treemap::scan_directory(&path, &cancel, |_| {})?;
            println!(
                "Scanned {} ({} files, {} total) in {} ms:",
                res.root.path.display(),
                res.root.file_count,
                smart::format_bytes(res.root.size),
                res.elapsed_ms
            );
            for child in res.root.children.iter().take(15) {
                println!(
                    "  {:>10}  {}{}",
                    smart::format_bytes(child.size),
                    child.name,
                    if child.is_dir { "/" } else { "" }
                );
            }
        }
        Some(Commands::Bench { path, size_mb }) => {
            let cancel = AtomicBool::new(false);
            let res = bench::run_benchmark(&path, size_mb, &cancel, |p| {
                eprintln!("[{:>3.0}%] {} ({:.1} MB/s)", p.fraction * 100.0, p.phase, p.live_mb_s);
            })?;
            println!("SEQ1M Read:  {:>8.1} MB/s", res.seq_read_mb_s);
            println!("SEQ1M Write: {:>8.1} MB/s", res.seq_write_mb_s);
            println!(
                "RND4K Read:  {:>8.1} MB/s ({:.0} IOPS)",
                res.rnd4k_read_mb_s, res.rnd4k_read_iops
            );
            println!(
                "RND4K Write: {:>8.1} MB/s ({:.0} IOPS)",
                res.rnd4k_write_mb_s, res.rnd4k_write_iops
            );
        }
    }
    Ok(())
}
