// Official packages embed the small Windows pairing companion produced by
// scripts/build-windows.sh. Cargo-only builds can still use Windows Settings.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=BKS_WINDOWS_EXE");
    let app = env::var_os("BKS_WINDOWS_EXE").map(PathBuf::from).unwrap_or_else(|| {
        let target = env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
        PathBuf::from(target).join("windows/BluetoothKeySync.exe")
    });
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("BluetoothKeySync.exe");
    println!("cargo:rerun-if-changed={}", app.display());
    if app.is_file() || env::var_os("BKS_WINDOWS_EXE").is_some() {
        let bytes = fs::read(app).expect("Build the companion with scripts/build-windows.sh");
        assert!(bytes.starts_with(b"MZ") && bytes.len() < 1024 * 1024);
        fs::write(dest, bytes).unwrap();
    } else {
        fs::write(dest, []).unwrap();
    }
}
