use anyhow::{Context, Result, ensure};
use std::{io::Write, path::Path};
use tempfile::NamedTempFile;

const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/BluetoothKeySync.exe"));
#[cfg(any(feature = "desktop", test))]
pub(crate) const FILE: &str = "BluetoothKeySync.exe";
pub(crate) fn bundled() -> bool {
    !APP.is_empty()
}

pub(crate) fn check_destination(path: &Path) -> Result<()> {
    ensure!(bundled(), "The Windows app is missing from this build.");
    ensure!(
        path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
        "Save the app with its .exe extension."
    );
    ensure!(!path.try_exists()?, "Choose a new filename for the Windows app.");
    ensure!(parent(path)?.is_dir(), "Choose an existing folder for the Windows app.");
    Ok(())
}

fn parent(path: &Path) -> Result<&Path> {
    let folder = path.parent().context("Choose a folder for the Windows app.")?;
    Ok(if folder.as_os_str().is_empty() { Path::new(".") } else { folder })
}

pub(crate) fn save_companion(path: &Path) -> Result<()> {
    save(path, APP)
}

fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    ensure!(!bytes.is_empty(), "This build does not include the Windows app.");
    ensure!(
        path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
        "Save the Windows app with its .exe extension."
    );
    let message = "Choose a writable folder on a USB stick or a drive you can open in Windows.";
    let mut tmp = NamedTempFile::new_in(parent(path)?).context(message)?;
    tmp.write_all(bytes).context(message)?;
    tmp.as_file().sync_all().context(message)?;
    tmp.persist_noclobber(path)
        .context("Could not save the Windows app. Choose a new filename on a writable drive.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_never_overwrites_or_attaches_data() -> Result<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join(FILE);
        let fixture = b"MZ test";
        save(&destination, fixture)?;
        assert!(save(&destination, b"new file").is_err());
        assert_eq!(std::fs::read(destination)?, fixture);
        assert!(save(&root.path().join("other.txt"), fixture).is_err());
        assert!(save(&root.path().join("other.exe"), b"").is_err());
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
}
