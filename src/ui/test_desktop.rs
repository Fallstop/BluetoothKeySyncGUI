//! Test-only OS boundaries for the Xvfb regression suite. Only the test
//! executable has these devices, a mock unlock, and temporary stores.
use crate::{Opening, discovery::Source};
use anyhow::{Result, ensure};

pub(super) fn list() -> Result<Vec<Source>> {
    Ok(vec![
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
    ])
}

pub(super) fn paired_count() -> Option<usize> {
    None
}

pub(super) fn connect(source: &Source, write: bool) -> Result<Opening> {
    ensure!(list()?.contains(source), "Expected an isolated test volume");
    crate::session::fixture(source.locked(), write)
}

#[test]
#[ignore = "driven by scripts/check-ui.sh and scripts/capture.sh under Xvfb"]
fn rendered_window() -> Result<()> {
    ensure!(!rustix::process::geteuid().is_root(), "The UI test must run unprivileged.");
    ensure!(
        std::env::var_os("BKS_UI_TEST_DIR")
            .is_some_and(|dir| std::path::Path::new(&dir) == std::env::temp_dir()),
        "Use the UI test scripts."
    );
    crate::ui::run(None)
}
