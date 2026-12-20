use super::*;
use std::fs;

#[test]
fn write_preflight_requires_an_offline_installation_with_a_clean_hive() -> Result<()> {
    let (_engine, temp) = crate::engine::fixtures::create()?;
    let root = temp.path().join("volume");
    let config = root.join("Windows/System32/config");
    fs::create_dir_all(&config)?;
    let hive = config.join("SYSTEM");
    std::os::unix::fs::symlink(temp.path().join("SYSTEM"), &hive)?;
    let dir = open_root(&root)?;
    assert!(inspect(&dir, false).is_err());
    fs::remove_file(&hive)?;
    fs::copy(temp.path().join("SYSTEM"), &hive)?;
    assert!(inspect(&dir, false)?.1);
    let hiber = root.join("hiberFIL.SYS");
    fs::write(&hiber, [0xff; 4096])?;
    assert!(!inspect(&dir, false)?.1);
    fs::write(&hiber, [0; 32])?;
    assert!(!inspect(&dir, false)?.1);
    fs::write(&hiber, [0; 4096])?;
    assert!(inspect(&dir, false)?.1);
    fs::write(&hive, [0; 8192])?;
    assert!(inspect(&dir, false).is_err());
    Ok(())
}

// Mount IDs are deliberately absent in this harness. No system disk or
// UDisks command is used, even during error cleanup.
#[test]
fn mount_write_consent_is_scoped_and_shutdown_is_rechecked() -> Result<()> {
    let (_engine, fixtures) = crate::engine::fixtures::create()?;
    let root = fixtures.path().join("volume");
    let config = root.join("Windows/System32/config");
    fs::create_dir_all(&config)?;
    fs::copy(fixtures.path().join("SYSTEM"), config.join("SYSTEM"))?;
    let hiber = root.join("hiberfil.sys");
    let mounted = || Mount { dir: open_root(&root).unwrap(), owner: None };
    for allow in [false, true] {
        let mut requests = vec![];
        let (input, _mount) = with_mount(allow, |write| {
            requests.push(write);
            Ok(mounted())
        })?;
        assert_eq!(requests, if allow { vec![false, true] } else { vec![false] });
        assert_eq!(rustix::fs::fcntl_getfl(&input)?.contains(OFlags::RDWR), allow);
    }
    fs::write(&hiber, [1; 4096])?;
    let mut requests = vec![];
    let (file, _) = with_mount(true, |write| {
        requests.push(write);
        Ok(mounted())
    })?;
    assert!(!rustix::fs::fcntl_getfl(file)?.contains(OFlags::RDWR));
    assert_eq!(requests, [false]);
    fs::remove_file(&hiber)?;
    for declined in [true, false] {
        let mut requests = vec![];
        let (file, _) = with_mount(true, |write| {
            requests.push(write);
            if write {
                ensure!(!declined, "UDisks declined");
                fs::write(&hiber, [1; 4096])?;
            }
            Ok(mounted())
        })?;
        assert_eq!(requests, [false, true, false]);
        assert!(!rustix::fs::fcntl_getfl(file)?.contains(OFlags::RDWR));
    }
    Ok(())
}

// Synthetic devices only. The test image and bus live inside the disposable
// QEMU guest. Do not run this against the build host's system bus.
#[test]
#[ignore = "run inside the isolated drive-test VM"]
fn virtual_windows_drives() -> Result<()> {
    ensure!(
        fs::read_to_string("/proc/cmdline")?.split_whitespace().any(|p| p == "bks.drive_test=1")
            && fs::read_to_string("/sys/block/vda/serial")?.trim() == "BKS-SYNTHETIC",
        "Drive test VM required."
    );
    fn spec(device: &str, encrypted: bool, write: bool) -> Result<VolumeRequest> {
        let block = blocks()?.into_iter().find(|b| b.path == Path::new(device)).context(CHANGED)?;
        let number = block.path.metadata()?.rdev();
        Ok(VolumeRequest {
            number,
            sequence: disk_sequence(number),
            uuid: block.uuid,
            size: block.size,
            encrypted,
            write,
        })
    }
    fn filesystem(file: &File) -> Result<String> {
        let id = mount_id(file).context("missing mount ID")?;
        let info = fs::read_to_string("/proc/self/mountinfo")?;
        let entry = info.lines().find(|row| row.starts_with(&format!("{id} "))).context(CHANGED)?;
        Ok(entry
            .split_once(" - ")
            .context(CHANGED)?
            .1
            .split_whitespace()
            .next()
            .context(CHANGED)?
            .to_owned())
    }
    let request = |write| spec("/dev/vda", false, write);
    let mut mismatch = request(true)?;
    mismatch.number += 100;
    assert!(mismatch.resolve().is_err());
    let mut stale = request(true)?;
    stale.sequence = Some(u64::MAX);
    assert!(Drive::connect(Path::new("/dev/vda"), &stale).is_err());
    for write in [false, true] {
        let (file, lease) =
            open_volume(request(write)?, |_| anyhow::bail!("Unexpected unlock request"))?;
        let rw = rustix::fs::fcntl_getfl(&file)?.contains(OFlags::RDWR);
        assert_eq!(rw, write);
        assert!(crate::engine::check_windows(&file)?.classic > 0);
        assert!(request(write)?.resolve().is_err(), "borrowed an existing mount");
        let driver = filesystem(&file)?;
        drop(file);
        drop(lease);
        request(write)?.resolve().context("drive still mounted")?;
        println!("Verified NTFS open, comparison and unmount ({driver}, writable = {write})");
    }
    ensure!(
        fs::read_to_string("/sys/block/vdb/serial")?.trim() == "BKS-BITLOCKER",
        "Expected virtual BitLocker fixture."
    );
    assert!(udisks_available()?);
    // The public interoperability image is smaller than a Windows installation.
    // Connect to that specific virtual disk without relaxing the discovery limit.
    let drive = Drive::connect(Path::new("/dev/vdb"), &spec("/dev/vdb", true, false)?)?;
    assert!(drive.unlock(false, |_| anyhow::bail!("cancel")).is_err());
    assert!(!Path::new("/sys/block/dm-0").exists());
    for write in [false, true] {
        let input = if write { "recovery" } else { "input" };
        let (clear, guard) = drive.unlock(write, |retry| {
            ensure!(!retry, "UDisks declined the fixture input.");
            Ok(Zeroizing::new(fs::read_to_string(format!("/fixture/bitlocker-{input}"))?))
        })?;
        assert!(drive.unlock(false, |_| panic!("borrowed an existing mapping")).is_err());
        let (file, mount) = with_mount(write, |mode| clear.mount(mode))?;
        assert_eq!(rustix::fs::fcntl_getfl(&file)?.contains(OFlags::RDWR), write);
        assert!(crate::engine::check_windows(&file)?.classic > 0);
        let driver = filesystem(&file)?;
        drop(file);
        drop(mount);
        drop(guard);
        assert!(!Path::new("/sys/block/dm-0").exists());
        println!("Verified BitLocker {input}, comparison and relock ({driver}, writable = {write})");
    }
    Ok(())
}

#[test]
fn mounted_volume_does_not_follow_links_out_of_the_selected_drive() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (_engine, temp) = crate::engine::fixtures::create()?;
    let root = temp.path().join("disk");
    let other = temp.path().join("other");
    fs::create_dir_all(other.join("System32/config"))?;
    fs::copy(temp.path().join("SYSTEM"), other.join("System32/config/SYSTEM"))?;
    fs::create_dir(&root)?;
    symlink(&other, root.join("Windows"))?;
    let dir = open_root(&root)?;
    assert!(inspect(&dir, true).is_err());
    fs::remove_file(root.join("Windows"))?;
    fs::rename(&other, root.join("wINDows"))?;
    symlink(temp.path().join("SYSTEM"), root.join("Hiberfil.SYS"))?;
    let (file, safe) = inspect(&dir, true)?;
    assert!(!safe && !rustix::fs::fcntl_getfl(&file)?.contains(OFlags::RDWR));
    Ok(())
}
