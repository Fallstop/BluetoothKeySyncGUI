//! Test-only OS boundaries for Xvfb and the interactive sample. Only the test
//! executable has these devices, a mock unlock, and temporary stores.
use super::Action;
use crate::{Opening, discovery::Source};
use anyhow::{Result, ensure};

pub(in crate::ui) static SAMPLE: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| std::env::var_os("BKS_INTERACTIVE_SAMPLE").is_some());

pub(super) fn external(action: Action) -> bool {
    matches!(
        action,
        Action::Browse(_)
            | Action::BluetoothSettings
            | Action::RecoveryHelp(_)
            | Action::Search(_)
            | Action::SaveApp
    )
}

pub(super) fn list() -> Result<Vec<Source>> {
    let mut drives = vec![
        Source::Volume {
            device: "/dev/vda".into(),
            size: 256_000_000_000,
            label: "Windows".into(),
            uuid: None,
            sequence: None,
            encrypted: false,
        },
        Source::Volume {
            device: "/dev/vdb".into(),
            size: 512_000_000_000,
            label: String::new(),
            uuid: None,
            sequence: None,
            encrypted: true,
        },
    ];
    // A person exploring the shell should never see a request for a real
    // credential. The automated walkthrough still exercises the mock unlock.
    if *SAMPLE {
        drives.retain(|d| !d.locked());
    }
    Ok(drives)
}

pub(super) fn paired_count() -> Option<usize> {
    None
}

pub(super) fn connect(source: &Source, write: bool) -> Result<Opening> {
    ensure!(list()?.contains(source), "Expected an isolated test volume");
    crate::session::fixture(source.locked(), write)
}

#[test]
#[ignore = "driven by the desktop test, recording and sample scripts"]
fn rendered_window() -> Result<()> {
    ensure!(!rustix::process::geteuid().is_root(), "The UI test must run unprivileged.");
    ensure!(
        std::env::var_os("BKS_UI_TEST_DIR")
            .is_some_and(|dir| std::path::Path::new(&dir) == std::env::temp_dir()),
        "Use the UI test scripts."
    );
    let path = if *SAMPLE { std::env::var_os("BKS_SAMPLE_CONFIG").map(Into::into) } else { None };
    crate::ui::run(path)
}
