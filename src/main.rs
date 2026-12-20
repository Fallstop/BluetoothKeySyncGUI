#![forbid(unsafe_code)]

use anyhow::{Result, bail};
use bluetooth_key_sync::{
    cli::{self, HELP},
    discovery, run_worker,
};
use std::{env, path::Path};

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--worker" => run_worker(false),
        [arg] if arg == "--volume-worker" => run_worker(true),
        [arg] if arg == "--version" || arg == "-V" => {
            println!("bluetooth-key-sync {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        #[cfg(not(feature = "desktop"))]
        [] => {
            println!("{HELP}");
            Ok(())
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{HELP}");
            Ok(())
        }
        [arg] if arg == "--check" => {
            let drives = discovery::list()?;
            println!("Windows drive candidates  {}", drives.len());
            println!(
                "Paired Linux devices       {}",
                discovery::paired_count()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "unavailable".into())
            );
            println!(
                "UDisks2 service            {}",
                if discovery::udisks_available().unwrap_or(false) {
                    "available"
                } else {
                    "unavailable"
                }
            );
            for tool in ["pkexec", "bluetoothctl", "lsblk"] {
                let present = Path::new("/usr/bin").join(tool).is_file();
                println!("{tool:26} {}", if present { "available" } else { "missing" });
            }
            Ok(())
        }
        [arg, path] if arg == "--check" => {
            let counts = discovery::check(Path::new(path))?;
            println!(
                "Windows pairings  {} Classic, {} Low Energy, {} dual-mode, {} incomplete",
                counts.classic, counts.low_energy, counts.dual, counts.incomplete
            );
            Ok(())
        }
        args if cli::handles(args) => {
            if let Err(error) = cli::run(args) {
                if args.iter().any(|s| s == "--json") {
                    eprintln!("{}", serde_json::json!({"error":format!("{error:#}")}));
                } else {
                    eprintln!("Error  {error:#}");
                }
                std::process::exit(1);
            }
            Ok(())
        }
        #[cfg(feature = "desktop")]
        [] | [_] => {
            let path = args.first().map(std::path::PathBuf::from);
            anyhow::ensure!(
                !rustix::process::geteuid().is_root(),
                "Start the app as your desktop user."
            );
            bluetooth_key_sync::run_desktop(path)
        }
        _ => bail!("{HELP}"),
    }
}
