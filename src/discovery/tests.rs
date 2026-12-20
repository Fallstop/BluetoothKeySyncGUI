use super::*;

#[test]
fn validate_a_file_or_folder_before_offering_to_compare() -> Result<()> {
    let (_engine, temp) = crate::engine::fixtures::create()?;
    let file = temp.path().join("SYSTEM");
    let expected = Source::Hive(file.clone());
    assert_eq!(Source::from_path(temp.path())?, expected);
    assert_eq!(Source::from_path(&file)?, expected);
    fs::write(&file, b"")?;
    assert!(Source::from_path(&file).is_err());
    fs::write(&file, [0; 8192])?;
    assert!(Source::from_path(temp.path()).is_err());
    Ok(())
}

#[test]
fn detects_mixed_case_roots_and_refuses_writes_when_hibernated() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("WINDOWS/system32/Config");
    fs::create_dir_all(&folder)?;
    let hive = folder.join("SySTEM");
    fs::write(&hive, b"fixture")?;
    assert_eq!(find_hive(&folder)?, hive);
    assert_eq!(find_hive(temp.path())?, hive);
    let volume = Block {
        path: "/dev/sdd2".into(),
        pkname: None,
        label: None,
        uuid: None,
        fstype: Some("ntfs".into()),
        size: 50_000_000_000,
        mountpoints: vec![Some(temp.path().into())],
    };
    assert_eq!(sources(vec![volume]), vec![Source::Hive(hive.clone())]);
    assert!(rustix::fs::fcntl_getfl(open(&hive, true)?)?.contains(OFlags::RDWR));
    let source = Source::Hive(hive.clone());
    assert!(source.supports_updates());
    assert!(!rustix::fs::fcntl_getfl(open(&hive, false)?)?.contains(OFlags::RDWR));
    fs::write(temp.path().join("Hiberfil.sys"), [4; 4096])?;
    assert!(!rustix::fs::fcntl_getfl(open(&hive, true)?)?.contains(OFlags::RDWR));
    let copy = temp.path().join("SYSTEM");
    fs::write(&copy, b"standalone")?;
    assert!(!rustix::fs::fcntl_getfl(open(&copy, true)?)?.contains(OFlags::RDWR));
    assert!(!Source::Hive(copy).supports_updates());
    Ok(())
}

fn test_volume(path: &str, kind: &str) -> Block {
    Block {
        path: path.into(),
        pkname: None,
        label: None,
        uuid: None,
        fstype: Some(kind.into()),
        size: 41_000_000_000,
        mountpoints: vec![None],
    }
}

#[test]
fn bitlocker_is_selectable_and_already_unlocked_volumes_are_not_duplicated() {
    let locked = || test_volume("/dev/vda2", "BitLocker");
    let items = sources(vec![locked()]);
    assert_eq!(items.len(), 1);
    assert!(items[0].locked() && items[0].supports_updates());
    assert_eq!(items[0].title(), "BitLocker drive · 41 GB");
    assert!(sources(vec![test_volume("/dev/vda3", "crypto_LUKS")]).is_empty());

    for parent in ["vda2", "/dev/vda2"] {
        let mut decrypted = test_volume("/dev/mapper/clear", "ntfs");
        decrypted.pkname = Some(parent.into());
        let items = sources(vec![locked(), decrypted]);
        assert_eq!(items.len(), 1);
        assert!(!items[0].locked());
        assert_eq!(items[0].location(), "/dev/mapper/clear");
    }
}
