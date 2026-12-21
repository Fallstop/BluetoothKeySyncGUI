//! Optional handoff to a desktop's pairing panel. Only the user-facing process
//! can launch it. No device identifier, file or pairing data goes to the panel.
use std::{
    env, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) struct Panel {
    path: PathBuf,
    args: &'static [&'static str],
}

impl Panel {
    pub fn discover() -> Option<Self> {
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        Self::find(&desktop, Path::new("/usr/bin"))
    }

    fn find(desktop: &str, bin: &Path) -> Option<Self> {
        let desktops = desktop.split(':').map(str::to_ascii_lowercase);
        let native = desktops.filter_map(|desktop| match desktop.as_str() {
            "kde" | "plasma" => Some(("systemsettings", &["kcm_bluetooth"][..])),
            "gnome" => Some(("gnome-control-center", &["bluetooth"][..])),
            _ => None,
        });
        native.chain([("blueman-manager", &[][..])]).find_map(|(name, args)| {
            let path = bin.join(name);
            let meta = path.metadata().ok()?;
            (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(Self { path, args })
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.path);
        command.args(self.args).stdin(Stdio::null());
        command
    }

    pub fn open(&self) -> io::Result<()> {
        let mut panel = self.command().spawn()?;
        // The panel can outlive Keyway. Reap it without blocking the UI or
        // holding a thread in GPUI's shared executor for its entire lifetime.
        std::thread::spawn(move || {
            let _ = panel.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn launches_only_the_desktop_panel_with_its_fixed_arguments() {
        let bin = tempfile::tempdir().unwrap();
        let resolve = |desktop| Panel::find(desktop, bin.path());
        assert!(resolve("KDE").is_none());
        for name in ["systemsettings", "gnome-control-center", "blueman-manager"] {
            symlink("/bin/echo", bin.path().join(name)).unwrap();
        }
        for (desktop, expected) in
            [("KDE", "kcm_bluetooth"), ("ubuntu:GNOME", "bluetooth"), ("unknown", "")]
        {
            let output = resolve(desktop).unwrap().command().output().unwrap();
            assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
        }
    }
}
