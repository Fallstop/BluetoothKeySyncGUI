use super::*;
use crate::{
    Address, DeviceAction,
    Direction::{ToLinux, ToWindows},
    Link, Operation,
    Operation::{Add, Remove},
};
use regf_rs::{Hive as Independent, RegValue};
use std::os::unix::fs::{PermissionsExt, symlink};

const PORT: &str = r"ControlSet003\Services\BTHPORT\Parameters";
const RADIO: &str = r"ControlSet003\Services\BTHPORT\Parameters\Keys\021020304050";

fn id(n: u8) -> Id {
    Id {
        adapter: "021020304050".parse::<Address>().unwrap(),
        address: format!("c2b0341700{n:02x}").parse().unwrap(),
    }
}

fn action(n: u8, target: Direction, operation: Operation) -> DeviceAction {
    DeviceAction { id: id(n), target, operation }
}

fn plan(actions: &[DeviceAction]) -> Selection {
    let mut selection = Selection::one_way(ToLinux, vec![]);
    selection.actions.extend_from_slice(actions);
    selection
}

#[test]
fn imported_names_survive_glib_escaping_without_creating_properties() -> Result<()> {
    let (engine, _tmp) = fixtures::create()?;
    let mut source = engine.windows.inventory.entries[&id(3)].clone();
    source.name = "R\\L 🖱️\nTrusted=true".to_owned();
    let info = bluez::create(&source)?;
    let result = bluez::parse(&info, id(3).address)?.unwrap();
    assert_eq!(result.name, "R\\L 🖱️Trusted=true");
    assert!(info.lines().any(|l| l == "Name=R\\\\L 🖱️Trusted=true"));
    assert!(info.lines().any(|l| l == "Trusted=false"));
    assert!(!info.lines().any(|l| l == "Trusted=true"));
    Ok(())
}

#[test]
fn missing_devices_use_the_existing_pairings_and_undo_exactly() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let before = engine.report.clone();
    let initial = hive_bytes(&engine.site.file)?;
    let selection = plan(&[action(8, ToLinux, Add), action(5, ToWindows, Add)]);
    assert!(selection.mixed());
    engine.sync(selection.clone())?;
    let applied = engine.refresh()?;
    assert_eq!(applied.report.undo.as_ref().unwrap().actions.len(), 2);
    assert!(applied.report.review(&selection).is_err());
    for n in [5, 8] {
        let pair = applied.report.pairs.iter().find(|p| p.windows.id == id(n)).unwrap();
        assert!(!pair.partial && pair.changes.is_empty() && pair.blocked.is_none());
    }
    let mouse = applied.current_info(id(8))?;
    assert!(mouse.contains("AddressType=static") && mouse.contains("Authenticated=2"));
    assert!(mouse.contains("SupportedTechnologies=LE;") && mouse.contains("Trusted=false"));
    let current = hive_bytes(&applied.site.file)?;
    let independent = Independent::from_bytes(current.to_vec())?;
    let speaker = id(5).address.compact();
    assert_eq!(independent.get_value(RADIO, &speaker)?, RegValue::Binary(vec![85; 16]));
    assert_eq!(
        independent.get_value(&format!(r"{PORT}\Devices\{speaker}"), "Name")?,
        RegValue::Binary(b"Bose SoundLink\0".to_vec())
    );
    assert_eq!(&initial[..4096], &current[..4096]);
    assert_eq!(initial.len(), current.len());
    applied.undo()?;
    let restored = applied.refresh()?;
    assert_eq!(restored.report, before);
    assert!(hive_bytes(&restored.site.file)? == initial);
    assert!(!bluez::device_path(&restored.site.root, id(8)).exists());
    Ok(())
}

#[test]
fn classic_and_dual_can_be_created_from_read_only_windows() -> Result<()> {
    let (work, temp) = fixtures::create()?;
    let mut site = work.site;
    site.file = File::open(temp.path().join("SYSTEM"))?;
    let initial = hive_bytes(&site.file)?;
    for n in [2, 3] {
        fs::remove_dir_all(bluez::device_path(&site.root, id(n)))?;
    }
    let mut engine = Engine::open(site)?;
    assert!(engine.report.read_only.is_some());
    assert!(engine.sync(plan(&[action(5, ToWindows, Add)])).is_err());
    assert!(engine.sync(plan(&[action(3, ToWindows, Remove)])).is_err());
    engine.sync(plan(&[action(3, ToLinux, Add), action(2, ToLinux, Add)]))?;
    let applied = engine.refresh()?;
    let info = applied.current_info(id(3))?;
    assert!(info.contains("SupportedTechnologies=BR/EDR;\n"));
    assert!(info.contains("Type=4\nPINLength=0") && !info.contains("AddressType="));
    assert!(applied.current_info(id(2))?.contains("SupportedTechnologies=BR/EDR;LE;"));
    assert!(hive_bytes(&applied.site.file)? == initial);
    let dir = bluez::device_path(&applied.site.root, id(3));
    assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
    assert_eq!(dir.join("info").metadata()?.mode() & 0o777, 0o600);
    applied.undo()?;
    assert!(!dir.exists());
    Ok(())
}

#[test]
fn remove_on_both_sides_preserves_other_devices_and_restores_all_files() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let current = engine.report.clone();
    let folder = bluez::device_path(&engine.site.root, id(2));
    fs::write(folder.join("attributes"), [0, 1, 254, 255])?;
    fs::write(folder.join("ccc"), [])?;
    fs::set_permissions(folder.join("attributes"), fs::Permissions::from_mode(0o600))?;
    fs::set_permissions(folder.join("ccc"), fs::Permissions::from_mode(0o600))?;
    let original = hive_bytes(&engine.site.file)?;
    engine.sync(plan(&[
        action(2, ToWindows, Remove),
        action(2, ToLinux, Remove),
        action(5, ToLinux, Remove),
        action(8, ToWindows, Remove),
    ]))?;
    assert!(!folder.exists());
    let applied = engine.refresh()?;
    assert_eq!(applied.report.undo.as_ref().unwrap().actions.len(), 4);
    assert!(!applied.linux.entries.contains_key(&id(2)));
    assert!(!applied.windows.inventory.entries.contains_key(&id(2)));
    let independent = Independent::from_bytes(hive_bytes(&applied.site.file)?.to_vec())?;
    assert!(independent.get_value(RADIO, "c2b034170002").is_err());
    assert!(independent.open(&format!(r"{RADIO}\c2b034170002")).is_err());
    assert!(independent.open(&format!(r"{RADIO}\c2b034170008")).is_err());
    assert_eq!(independent.get_value(RADIO, "c2b034170003")?, RegValue::Binary(vec![3; 16]));
    applied.undo()?;
    let restored = applied.refresh()?;
    assert!(hive_bytes(&restored.site.file)? == original);
    assert_eq!(restored.report, current);
    assert_eq!(fs::read(folder.join("attributes"))?, [0, 1, 254, 255]);
    assert!(fs::read(folder.join("ccc"))?.is_empty());
    Ok(())
}

#[test]
fn create_a_dual_mode_windows_device_without_existing_slots() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    engine.sync(plan(&[action(2, ToWindows, Remove)]))?;
    let mut engine = engine.refresh()?;
    let before = hive_bytes(&engine.site.file)?;
    engine.sync(plan(&[action(2, ToWindows, Add)]))?;
    let applied = engine.refresh()?;
    let pair = applied.report.pairs.iter().find(|p| p.windows.id == id(2)).unwrap();
    assert!(pair.changes.is_empty() && pair.blocked.is_none() && !pair.partial);
    let independent = Independent::from_bytes(hive_bytes(&applied.site.file)?.to_vec())?;
    let device = format!(r"{RADIO}\c2b034170002");
    assert_eq!(independent.get_value(&device, "Address")?, RegValue::Qword(0xc2b034170002));
    assert_eq!(independent.get_value(&device, "AddressType")?, RegValue::Dword(1));
    assert_eq!(independent.get_value(&device, "AuthReq")?, RegValue::Dword(9));
    assert_eq!(independent.get_value(&device, "LTK")?, RegValue::Binary(vec![102; 16]));
    assert_eq!(independent.get_value(RADIO, "c2b034170002")?, RegValue::Binary(vec![82; 16]));
    applied.undo()?;
    assert!(hive_bytes(&applied.site.file)? == before);
    Ok(())
}

#[test]
fn forged_conflicting_and_stale_requests_fail_before_writing() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let initial = hive_bytes(&engine.site.file)?;
    for invalid in [
        vec![action(1, ToLinux, Add)],
        vec![action(5, ToWindows, Remove)],
        vec![action(8, ToLinux, Remove)],
        vec![action(5, ToLinux, Add)],
        vec![action(5, ToWindows, Add), action(5, ToLinux, Remove)],
        vec![action(8, ToLinux, Add), action(8, ToLinux, Add)],
        vec![action(7, ToWindows, Add)],
        vec![action(6, ToLinux, Add)],
        vec![action(32, ToWindows, Remove)],
    ] {
        assert!(engine.sync(plan(&invalid)).is_err());
    }
    let mut conflict = plan(&[action(1, ToLinux, Remove)]);
    conflict.links.push(Link { linux: id(1), windows: id(1) });
    assert!(engine.sync(conflict).is_err());
    assert!(!engine.site.vault.exists());
    let folder = bluez::device_path(&engine.site.root, id(8));
    symlink(bluez::device_path(&engine.site.root, id(1)), &folder)?;
    assert!(engine.sync(plan(&[action(8, ToLinux, Add)])).is_err());
    fs::remove_file(&folder)?;
    let source = bluez::device_path(&engine.site.root, id(5));
    fs::write(source.join("info"), "[General]\nName=Replacement\n")?;
    assert!(engine.sync(plan(&[action(5, ToWindows, Add)])).is_err());
    assert!(engine.sync(plan(&[action(5, ToLinux, Remove)])).is_err());
    assert!(hive_bytes(&engine.site.file)? == initial);
    assert!(source.exists());
    Ok(())
}

#[test]
fn never_erase_unexpected_files_or_a_new_device_during_undo() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let dir = bluez::device_path(&engine.site.root, id(5));
    let unfamiliar = dir.join("other");
    let removal = plan(&[action(5, ToLinux, Remove)]);
    fs::write(&unfamiliar, "other data")?;
    assert!(engine.sync(removal.clone()).is_err());
    assert_eq!(fs::read_to_string(&unfamiliar)?, "other data");
    fs::remove_file(unfamiliar)?;
    symlink(dir.join("info"), dir.join("attributes"))?;
    assert!(engine.sync(removal.clone()).is_err());
    fs::remove_file(dir.join("attributes"))?;
    engine.sync(removal)?;
    let applied = engine.refresh()?;
    fs::create_dir(&dir)?;
    fs::write(dir.join("info"), "Different device")?;
    assert!(applied.undo().is_err());
    assert_eq!(fs::read_to_string(dir.join("info"))?, "Different device");
    assert!(applied.refresh()?.report.undo.is_none());
    Ok(())
}

#[test]
fn normal_updates_and_structural_changes_share_one_reversible_batch() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let initial = hive_bytes(&engine.site.file)?;
    let report = engine.report.clone();
    let mut selection = plan(&[
        action(5, ToWindows, Add),
        action(8, ToLinux, Add),
        action(4, ToWindows, Remove),
        action(3, ToLinux, Remove),
    ]);
    selection.links = [1, 2].map(|n| Link { linux: id(n), windows: id(n) }).into();
    selection.reversed.insert(selection.links[1]);
    engine.sync(selection)?;
    let applied = engine.refresh()?;
    let history = applied.report.undo.as_ref().unwrap();
    assert_eq!(history.devices.len() + history.actions.len(), 6);
    assert!(applied.report.pairs.iter().all(|pair| pair.changes.is_empty()));
    applied.undo()?;
    let restored = applied.refresh()?;
    assert_eq!(report, restored.report);
    assert!(hive_bytes(&restored.site.file)? == initial);
    Ok(())
}

/// Optional interoperability fixtures for independent readers. The harness
/// gets a new directory containing only deterministic, artificial devices.
#[test]
#[ignore = "run with scripts/check-stores.sh"]
fn write_interop_fixtures() -> Result<()> {
    let output = PathBuf::from(std::env::var_os("BKS_FIXTURE_DIR").context("Missing test folder")?);
    fs::create_dir(&output)?;
    let (work, temp) = fixtures::create()?;
    let hive = temp.path().join("SYSTEM");
    fs::copy(&hive, output.join("before"))?;
    for n in [2, 3] {
        fs::remove_dir_all(bluez::device_path(&work.site.root, id(n)))?;
    }
    let mut engine = work.refresh()?;
    engine.sync(plan(&[
        action(2, ToLinux, Add),
        action(3, ToLinux, Add),
        action(8, ToLinux, Add),
        action(5, ToWindows, Add),
    ]))?;
    let mut engine = engine.refresh()?;
    for n in [2, 3, 8] {
        let dest = output.join(id(n).address.to_string());
        fs::create_dir(&dest)?;
        fs::copy(bluez::device_path(&engine.site.root, id(n)).join("info"), dest.join("info"))?;
    }
    fs::copy(&hive, output.join("added"))?;
    {
        use crate::Setting::*;
        let mut settings = plan(&[]);
        for (target, fields) in [
            (
                ToLinux,
                &[
                    (Alias, "Studio \\ café 🎧"),
                    (Wake, "on"),
                    (Bearer, "last-used"),
                    (LastBearer, "le"),
                    (MinInterval, "12"),
                    (MaxInterval, "24"),
                    (Latency, "0"),
                    (Timeout, "200"),
                    (IdSource, "2"),
                    (Vendor, "0x1234"),
                    (Class, "0x240414"),
                    (Appearance, "0x0341"),
                ][..],
            ),
            (
                ToWindows,
                &[
                    (Name, "Stereo 🎧"),
                    (LeName, "Desktop LE"),
                    (Class, "0x240414"),
                    (Appearance, "0x0341"),
                ][..],
            ),
        ] {
            for &(key, value) in fields {
                settings.stage_setting(
                    engine.report.device(id(2), target)?,
                    target,
                    key,
                    Some(value),
                )?;
            }
        }
        engine.sync(settings)?;
        fs::copy(&hive, output.join("preferences"))?;
        fs::copy(
            bluez::device_path(&engine.site.root, id(2)).join("info"),
            output.join("preferences.ini"),
        )?;
        engine = engine.refresh()?;
        engine.undo()?;
        assert!(fs::read(&hive)? == fs::read(output.join("added"))?);
        engine = engine.refresh()?;
        let mut correction = plan(&[]);
        for os in [ToLinux, ToWindows] {
            let device = engine.report.device(id(2), os)?;
            correction.stage_setting(device, os, DeviceAddress, Some(&id(22).address.to_string()))?;
            correction.stage_setting(device, os, AddressType, Some("public"))?;
        }
        correction.stage_setting(
            engine.report.device(id(2), ToLinux)?,
            ToLinux,
            Alias,
            Some("Studio \\ café 🎧"),
        )?;
        correction.stage_setting(
            engine.report.device(id(2), ToWindows)?,
            ToWindows,
            FriendlyName,
            Some("Studio 🎧"),
        )?;
        engine.sync(correction)?;
        fs::copy(&hive, output.join("corrected"))?;
        fs::copy(
            bluez::device_path(&engine.site.root, id(22)).join("info"),
            output.join("corrected.ini"),
        )?;
        engine = engine.refresh()?;
        engine.undo()?;
        assert!(fs::read(&hive)? == fs::read(output.join("added"))?);
        engine = engine.refresh()?;
    }
    engine.sync(plan(&[action(2, ToWindows, Remove), action(3, ToWindows, Remove)]))?;
    fs::copy(&hive, output.join("removed"))?;
    let mut engine = engine.refresh()?;
    engine.sync(plan(&[action(2, ToWindows, Add), action(3, ToWindows, Add)]))?;
    fs::copy(&hive, output.join("recreated"))?;
    engine.refresh()?.undo()?;
    assert!(fs::read(&hive)? == fs::read(output.join("removed"))?);
    Ok(())
}

#[test]
fn rollback_of_structural_changes_restores_every_touched_store() -> Result<()> {
    let (engine, tmp) = fixtures::create()?;
    let original = hive_bytes(&engine.site.file)?;
    let mut staged = original.clone();
    let remove = engine.directory_edit(action(5, ToLinux, Remove))?;
    let deleted = remove.before.clone();
    let add = engine.directory_edit(action(8, ToLinux, Add))?;
    let mut edits = vec![remove, add];
    edits.extend(engine.registry_edits(
        &[],
        &plan(&[action(2, ToWindows, Remove)]),
        &[],
        &mut staged,
    )?);
    assert!(edits.len() > 5);
    let last = edits.last_mut().unwrap();
    last.before[0] ^= 1;
    let err = store::commit(
        &engine.site.root,
        &engine.site.file,
        &edits,
        engine.revision,
        digest(&staged),
        tmp.path(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("rolled back"));
    assert!(hive_bytes(&engine.site.file)? == original);
    assert!(directory::snapshot(&engine.site.root, id(5))? == deleted);
    assert!(!bluez::device_path(&engine.site.root, id(8)).exists());
    Ok(())
}

#[test]
fn broken_or_replaced_files_never_authorize_removal_or_undo() -> Result<()> {
    let (mut engine, _temp) = fixtures::create()?;
    let record = engine.sync(plan(&[action(5, ToWindows, Add)]))?;
    let applied = engine.refresh()?;
    let current = hive_bytes(&applied.site.file)?;
    fs::write(PathBuf::from(record.backup).join("0.bin"), "invalid backup")?;
    assert!(applied.undo().is_err());
    assert!(hive_bytes(&applied.site.file)? == current);
    let mut engine = applied.refresh()?;
    assert!(engine.report.undo.is_none());
    engine.sync(plan(&[action(8, ToLinux, Add)]))?;
    let applied = engine.refresh()?;
    let path = bluez::device_path(&applied.site.root, id(8)).join("info");
    fs::write(&path, b"changed by BlueZ")?;
    assert!(applied.undo().is_err());
    assert_eq!(fs::read(&path)?, b"changed by BlueZ");
    Ok(())
}

#[test]
fn legacy_service_and_windows_devices_cache_are_handled_separately() -> Result<()> {
    let (engine, tmp) = fixtures::create()?;
    let mut hive = Independent::new_empty("SYSTEM");
    hive.create_key("Select")?;
    hive.set_value("Select", "Current", RegValue::Dword(3))?;
    hive.create_key(RADIO)?;
    let legacy = RADIO.replace("BTHPORT", "BTHLE");
    hive.create_key(&legacy)?;
    fs::write(tmp.path().join("SYSTEM"), hive.to_bytes())?;
    let mut engine = engine.refresh()?;
    let before = hive_bytes(&engine.site.file)?;
    engine.sync(plan(&[action(1, ToWindows, Add)]))?;
    let mut applied = engine.refresh()?;
    let independent = Independent::from_bytes(hive_bytes(&applied.site.file)?.to_vec())?;
    let le = format!(r"{legacy}\c2b034170001");
    assert_eq!(independent.get_value(&le, "Authenticated")?, RegValue::Dword(0));
    assert!(independent.open(&format!(r"{RADIO}\c2b034170001")).is_err());
    assert_eq!(applied.report.pairs[0].windows.name, "MX Master 3S");
    applied.undo()?;
    assert!(hive_bytes(&applied.site.file)? == before);
    applied = applied.refresh()?;
    applied.sync(plan(&[action(1, ToWindows, Add)]))?;
    let mut applied = applied.refresh()?;
    applied.sync(plan(&[action(1, ToWindows, Remove)]))?;
    let removed = Independent::from_bytes(hive_bytes(&applied.site.file)?.to_vec())?;
    assert!(removed.open(&le).is_err());
    assert!(removed.open(&format!(r"{PORT}\Devices\c2b034170001")).is_ok());
    Ok(())
}

#[test]
fn le_needs_a_stable_identity_and_respects_role_specific_legacy_keys() -> Result<()> {
    let (engine, tmp) = fixtures::create()?;
    let mut hive = Independent::from_bytes(hive_bytes(&engine.site.file)?.to_vec())?;
    let device = format!(r"{PORT}\Devices\c2b034170008");
    hive.delete_value(&device, "LEAddressType")?;
    fs::write(tmp.path().join("SYSTEM"), hive.to_bytes())?;
    let mut engine = engine.refresh()?;
    assert!(engine.sync(plan(&[action(8, ToLinux, Add)])).is_err());
    hive.set_value(&format!(r"{RADIO}\c2b034170008"), "AddressType", RegValue::Dword(1))?;
    fs::write(tmp.path().join("SYSTEM"), hive.to_bytes())?;
    let mut engine = engine.refresh()?;
    engine.sync(plan(&[action(8, ToLinux, Add)]))?;
    let mut engine = engine.refresh()?;
    engine.sync(plan(&[action(1, ToWindows, Remove)]))?;
    let path = bluez::device_path(&engine.site.root, id(1)).join("info");
    let info = fs::read_to_string(&path)?.replace("[LongTermKey]", "[PeripheralLongTermKey]");
    fs::write(&path, info.replace("Authenticated=2", "Authenticated=0"))?;
    let mut engine = engine.refresh()?;
    assert!(engine.sync(plan(&[action(1, ToWindows, Add)])).is_err());
    fs::write(&path, info.replace("Rand=0", "Rand=4"))?;
    let mut engine = engine.refresh()?;
    assert!(engine.sync(plan(&[action(1, ToWindows, Add)])).is_err());
    fs::write(&path, info)?;
    let mut engine = engine.refresh()?;
    engine.sync(plan(&[action(1, ToWindows, Add)]))?;
    let applied = engine.refresh()?;
    assert!(applied.report.pairs.iter().any(|p| p.linux.id == id(1) && p.changes.is_empty()));
    Ok(())
}

#[test]
fn failure_to_find_space_does_not_resize_or_change_the_source() -> Result<()> {
    let (engine, tmp) = fixtures::create()?;
    let mut hive = hive_bytes(&engine.site.file)?;
    let end = 4096 + regf::header_length(&hive)?;
    let mut bin = 4096;
    while bin < end {
        let mut cell = bin + 32;
        bin += u32::from_le_bytes(hive[bin + 8..bin + 12].try_into()?) as usize;
        while cell < bin {
            let size = i32::from_le_bytes(hive[cell..cell + 4].try_into()?);
            if size > 0 {
                hive[cell..cell + 4].copy_from_slice(&(-size).to_le_bytes());
            }
            cell += size.unsigned_abs() as usize;
        }
    }
    fs::write(tmp.path().join("SYSTEM"), &*hive)?;
    let mut engine = engine.refresh()?;
    let error = engine.sync(plan(&[action(8, ToLinux, Add), action(5, ToWindows, Add)])).unwrap_err();
    assert!(error.to_string().contains("free space"));
    assert!(hive_bytes(&engine.site.file)? == hive);
    assert!(!bluez::device_path(&engine.site.root, id(8)).exists());
    Ok(())
}

#[test]
fn a_known_but_unpaired_bluez_device_keeps_its_alias_and_can_be_restored() -> Result<()> {
    let (work, _temp) = fixtures::create()?;
    let dir = bluez::device_path(&work.site.root, id(8));
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let info = dir.join("info");
    let original = "# existing\n[General]\nAlias=Desk mouse\nTrusted=true\nAddressType=static\n[DeviceID]\nVendor=23\n";
    fs::write(&info, original)?;
    fs::set_permissions(&info, fs::Permissions::from_mode(0o600))?;
    let mut work = work.refresh()?;
    work.sync(plan(&[action(8, ToLinux, Add)]))?;
    let applied = work.refresh()?;
    let generated = applied.current_info(id(8))?;
    assert!(generated.contains("Alias=Desk mouse") && generated.contains("Vendor=23"));
    assert!(generated.contains("Trusted=true") && !generated.contains("Trusted=false"));
    assert_eq!(generated.matches("AddressType=").count(), 1);
    applied.undo()?;
    assert_eq!(fs::read_to_string(&info)?, original);
    let mut restored = applied.refresh()?;
    for extra in [
        "Blocked=true",
        "[Unknown]\nData=1",
        "AddressType=public",
        "[IdentityResolvingKey]\nKey=11111111111111111111111111111111",
    ] {
        let previous = format!("[General]\nAlias=Desk mouse\n{extra}\n");
        fs::write(&info, &previous)?;
        restored = restored.refresh()?;
        assert!(restored.sync(plan(&[action(8, ToLinux, Add)])).is_err());
        assert_eq!(fs::read_to_string(&info)?, previous);
    }
    Ok(())
}

/// Runs only inside check-radios.sh's diskless guest. The single device
/// was just paired with a second virtual controller using bluetoothd.
#[test]
#[ignore = "run with scripts/check-radios.sh"]
fn virtual_radio_round_trip() -> Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};

    let root = PathBuf::from("/fixture/bluetooth");
    ensure!(
        fs::read_to_string("/proc/cmdline")?.split_whitespace().any(|s| s == "bks.radio-test")
            && root.canonicalize()? == root,
        "Use scripts/check-radios.sh to start the test guest."
    );
    let id = Id { adapter: "00AA01000000".parse().unwrap(), address: "00AA01010001".parse().unwrap() };
    let mut hive = Independent::new_empty("SYSTEM");
    hive.create_key("Select")?;
    hive.set_value("Select", "Current", RegValue::Dword(3))?;
    hive.create_key(&format!(r"{PORT}\Keys\{}", id.adapter.compact()))?;
    hive.create_key(&format!(r"{PORT}\Devices"))?;
    let mut file =
        File::options().read(true).write(true).create_new(true).mode(0o600).open("/fixture/SYSTEM")?;
    file.write_all(&hive.to_bytes())?;
    let mut engine = Engine::open(Site {
        file,
        root,
        vault: "/fixture/backups".into(),
        control: Controller::Offline,
    })?;
    ensure!(engine.report.linux_only.len() == 1 && engine.report.linux_only[0].id == id);
    for (target, operation) in [(ToWindows, Add), (ToLinux, Remove), (ToLinux, Add)] {
        engine.sync(plan(&[DeviceAction { id, target, operation }]))?;
        engine = engine.refresh()?;
        match operation {
            Add => ensure!(
                matches!(engine.report.pairs.as_slice(), [p] if p.changes.is_empty() && !p.partial && p.blocked.is_none())
            ),
            Remove => ensure!(engine.report.windows_only.len() == 1 && engine.linux.entries.is_empty()),
        }
    }
    // Use the new controls on both reconstructed records before starting the
    // daemon again. Only the two emulated controllers exist in this guest.
    use crate::{Setting, configuration::Configuration};
    let initial = engine.report.pairs.clone();
    let original_hive = hive_bytes(&engine.site.file)?;
    let original_info = engine.current_info(id)?;
    let le = initial[0].linux.transport == crate::Transport::LowEnergy;
    let new_address = if le { "D2:AA:01:01:00:02" } else { "00:AA:01:01:00:02" };
    let moved = Id { adapter: id.adapter, address: new_address.parse::<Address>().unwrap() };
    let mut correction = Selection::default();
    for target in [ToLinux, ToWindows] {
        let device = engine.report.device(id, target)?;
        correction.stage_setting(device, target, Setting::DeviceAddress, Some(new_address))?;
        if le {
            correction.stage_setting(device, target, Setting::AddressType, Some("static"))?;
        }
    }
    engine.sync(correction)?;
    engine = engine.refresh()?;
    for target in [ToLinux, ToWindows] {
        ensure!(engine.report.device(id, target).is_err());
        let device = engine.report.device(moved, target)?;
        ensure!(!le || device.settings.values[&Setting::AddressType] == "static");
    }
    engine.undo()?;
    engine = engine.refresh()?;
    ensure!(engine.report.pairs == initial);
    ensure!(
        hive_bytes(&engine.site.file)? == original_hive && engine.current_info(id)? == original_info
    );
    println!("Verified address correction and exact undo on both systems");

    let path = PathBuf::from("/fixture/Devices.keyway.json");
    Configuration::capture(&engine.report, false).save(&path)?;
    let mut names = Selection::default();
    for (side, field) in [(ToLinux, Setting::Alias), (ToWindows, Setting::FriendlyName)] {
        names.stage_setting(engine.report.device(id, side)?, side, field, Some("Test accessory"))?;
    }
    engine.sync(names)?;
    engine = engine.refresh()?;
    let restore = Configuration::load(&path)?.restore(&engine.report, &Selection::default())?;
    ensure!(restore.plan.settings.len() == 2 && restore.plan.mixed() && restore.skipped.is_empty());
    engine.sync(restore.plan)?;
    engine = engine.refresh()?;
    ensure!(engine.report.pairs == initial);
    println!("Verified configuration round trip on both systems");
    Ok(())
}

#[test]
fn additions_in_one_batch_cannot_duplicate_a_saved_identity() -> Result<()> {
    let (engine, _temp) = fixtures::create()?;
    let original = hive_bytes(&engine.site.file)?;
    // Two saved static addresses for the same device, both missing in Windows.
    for n in [10, 11] {
        let path = bluez::device_path(&engine.site.root, id(n));
        fs::create_dir(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        let info = format!(
            "[General]\nAddressType=static\n[LongTermKey]\nKey={}\nAuthenticated=2\nEncSize=16\nEDiv=0\nRand=0\n[IdentityResolvingKey]\nKey={}\n",
            "D3".repeat(16),
            "A5".repeat(16)
        );
        store::persist(&path, "info", info.as_bytes())?;
    }
    let mut engine = engine.refresh()?;
    let both = plan(&[action(10, ToWindows, Add), action(11, ToWindows, Add)]);
    let message = engine.sync(both).unwrap_err().to_string();
    assert!(message.contains("share a Bluetooth identity"));
    assert!(!engine.site.vault.exists());
    assert!(hive_bytes(&engine.site.file)? == original);
    engine.sync(plan(&[action(10, ToWindows, Add)]))?;
    assert!(engine.refresh()?.report.review(&plan(&[action(11, ToWindows, Add)])).is_err());
    Ok(())
}

#[test]
fn blocked_linux_pairings_can_be_removed_but_not_imported() -> Result<()> {
    let (engine, _temp) = fixtures::create()?;
    let path = bluez::device_path(&engine.site.root, id(5)).join("info");
    let info = fs::read_to_string(&path)?.replace("Trusted=true", "Blocked=true");
    fs::write(&path, &info)?;
    let mut engine = engine.refresh()?;
    assert!(engine.sync(plan(&[action(5, ToWindows, Add)])).is_err());
    engine.sync(plan(&[action(5, ToLinux, Remove)]))?;
    assert!(!path.exists());
    engine.refresh()?.undo()?;
    assert!(fs::read_to_string(&path)? == info);
    Ok(())
}

#[test]
fn mixed_preferences_sync_and_actions_share_a_byte_exact_undo() -> Result<()> {
    use crate::Setting::*;
    let (mut work, tmp) = fixtures::create()?;
    let original = fs::read(tmp.path().join("SYSTEM"))?;
    let path = bluez::device_path(&work.site.root, id(2)).join("info");
    let old = fs::read(&path)?;
    let mut changes = plan(&[action(8, ToLinux, Add), action(5, ToWindows, Add)]);
    changes.links.push(Link { linux: id(2), windows: id(2) });
    let linux = work.report.device(id(2), ToLinux)?;
    let windows = work.report.device(id(2), ToWindows)?;
    for (field, value) in [
        (Alias, "Studio \\ café 🎧"),
        (Trusted, "off"),
        (Wake, "on"),
        (Bearer, "le"),
        (MinInterval, "12"),
        (MaxInterval, "24"),
        (Latency, "0"),
        (Timeout, "200"),
        (IdSource, "2"),
        (Vendor, "0x2345"),
        (Product, "17"),
        (Version, "8"),
        (Class, "0xabcdef"),
        (Appearance, "0x341"),
        (Icon, "audio-headset"),
    ] {
        changes.stage_setting(linux, ToLinux, field, Some(value))?;
    }
    for (field, value) in
        [(Name, "Studio 🎧"), (LeName, "Studio LE"), (Class, "0x1234"), (Appearance, "270")]
    {
        changes.stage_setting(windows, ToWindows, field, Some(value))?;
    }
    work.report.review(&changes)?;
    assert_eq!(fs::read(&path)?, old);
    assert!(!work.site.vault.exists());
    assert!(fs::read(tmp.path().join("SYSTEM"))? == original);
    work.sync(changes)?;
    let saved = work.refresh()?;
    assert_eq!(saved.report.device(id(2), ToLinux)?.label(), "Studio \\ café 🎧");
    assert_eq!(saved.report.device(id(2), ToWindows)?.settings.values[&LeName], "Studio LE");
    assert!(saved.report.pairs.iter().any(|p| p.linux.id == id(2) && p.changes.is_empty()));
    assert_eq!(saved.report.undo.as_ref().unwrap().settings.len(), 19);
    saved.undo()?;
    assert_eq!(fs::read(path)?, old);
    assert!(fs::read(tmp.path().join("SYSTEM"))? == original);
    Ok(())
}

#[test]
fn settings_only_can_restore_and_remove_an_override() -> Result<()> {
    use crate::Setting::*;
    for target in [ToWindows, ToLinux] {
        let (mut work, tmp) = fixtures::create()?;
        let initial = work.report.clone();
        let old = fs::read(tmp.path().join("SYSTEM"))?;
        let mut changes = plan(&[]);
        let device = work.report.device(id(1), target)?;
        changes.stage_setting(device, target, Name, Some("Changed"))?;
        changes.stage_setting(device, target, Name, Some("New name"))?;
        assert_eq!(changes.len(), 1);
        work.sync(changes)?;
        let mut saved = work.refresh()?;
        assert_eq!(saved.report.device(id(1), target)?.name, "New name");
        saved.undo()?;
        saved = saved.refresh()?;
        assert_eq!(saved.report, initial);
        assert!(fs::read(tmp.path().join("SYSTEM"))? == old);
        let mut clear = plan(&[]);
        clear.stage_setting(saved.report.device(id(1), target)?, target, Name, None)?;
        saved.sync(clear)?;
        let cleared = saved.refresh()?;
        assert!(!cleared.report.device(id(1), target)?.settings.values.contains_key(&Name));
        cleared.undo()?;
        assert_eq!(cleared.refresh()?.report, initial);
    }
    Ok(())
}

#[test]
fn settings_cannot_inject_fields_bypass_read_only_or_race_a_new_file() -> Result<()> {
    use crate::{Setting::*, SettingEdit};
    let (mut work, _tmp) = fixtures::create()?;
    let mut changes = plan(&[]);
    for (target, field, value) in [
        (ToLinux, Alias, "Name\n[General]"),
        (ToLinux, Name, "Desk\u{202e}"),
        (ToLinux, Icon, "../../etc"),
        (ToLinux, Bearer, "mystery"),
        (ToWindows, Trusted, "true"),
        (ToLinux, Class, "1111111111"),
        (ToLinux, Wake, "yes"),
        (ToLinux, Vendor, "-10"),
    ] {
        changes.settings = vec![SettingEdit { id: id(1), target, field, value: Some(value.into()) }];
        assert!(work.sync(changes.clone()).is_err());
    }
    let edit = SettingEdit { id: id(1), target: ToLinux, field: Alias, value: Some("Desk".into()) };
    changes.settings = vec![edit.clone(), edit.clone()];
    assert!(work.sync(changes.clone()).is_err());
    changes.settings = vec![edit];
    changes.actions.push(action(1, ToLinux, Remove));
    assert!(work.sync(changes.clone()).is_err());
    assert!(!work.site.vault.exists());
    changes.actions.clear();
    let path = bluez::device_path(&work.site.root, id(1)).join("info");
    let new = fs::read_to_string(&path)? + "\n# new metadata\n";
    fs::write(&path, &new)?;
    assert!(work.sync(changes).is_err());
    assert_eq!(fs::read_to_string(path)?, new);
    let (mut readonly, _files) = fixtures::with_access(false)?;
    let mut change = plan(&[]);
    change.stage_setting(readonly.report.device(id(1), ToWindows)?, ToWindows, Name, Some("Test"))?;
    assert!(readonly.sync(change).is_err());
    assert!(!readonly.site.vault.exists());
    Ok(())
}

#[test]
fn destination_settings_on_known_bluez_metadata_and_cached_windows_names() -> Result<()> {
    use crate::Setting::*;
    let (mut engine, tmp) = fixtures::create()?;
    let path = bluez::device_path(&engine.site.root, id(8));
    fs::create_dir(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    let info = path.join("info");
    let original = b"[General]\nAlias=Local mouse\nTrusted=false\n# Leave intact\n";
    fs::write(&info, original)?;
    fs::set_permissions(&info, fs::Permissions::from_mode(0o600))?;
    // A removed Windows pairing leaves its address-wide name cached.
    engine.sync(plan(&[action(3, ToWindows, Remove)]))?;
    let mut engine = engine.refresh()?;
    let original_hive = fs::read(tmp.path().join("SYSTEM"))?;
    let mut changes = plan(&[action(8, ToLinux, Add), action(3, ToWindows, Add)]);
    let linux = engine.report.editable(&changes, id(8), ToLinux)?;
    assert_eq!(linux.settings.values[&Alias], "Local mouse");
    let windows = engine.report.editable(&changes, id(3), ToWindows)?;
    assert_eq!(windows.settings.values[&Name], "Keychron K2");
    changes.stage_setting(linux, ToLinux, Alias, Some("Mouse for work"))?;
    changes.stage_setting(windows, ToWindows, Name, Some("Work keyboard"))?;
    engine.sync(changes)?;
    let saved = engine.refresh()?;
    assert_eq!(saved.report.device(id(8), ToLinux)?.label(), "Mouse for work");
    assert_eq!(saved.report.device(id(3), ToWindows)?.label(), "Work keyboard");
    assert!(fs::read_to_string(&info)?.contains("# Leave intact"));
    saved.undo()?;
    assert_eq!(fs::read(&info)?, original);
    assert!(fs::read(tmp.path().join("SYSTEM"))? == original_hive);
    Ok(())
}

#[test]
fn group_resets_preserve_only_unrelated_metadata_and_comments() -> Result<()> {
    use crate::Setting;
    let (engine, _temp) = fixtures::create()?;
    let file = bluez::device_path(&engine.site.root, id(2)).join("info");
    let mut info = fs::read_to_string(&file)?.replace('\n', "\r\n");
    info.push_str("\r\n[ConnectionParameters]\r\n# timing\r\nMinInterval=12\r\nMaxInterval=24\r\nLatency=0\r\nTimeout=200\r\n\r\n[DeviceID]\r\nSource=2\r\nVendor=42\r\nExtension=untouched\r\n");
    fs::write(&file, &info)?;
    let mut engine = engine.refresh()?;
    let mut changes = plan(&[]);
    let device = engine.report.device(id(2), ToLinux)?;
    for key in Setting::TIMING.into_iter().chain(Setting::HARDWARE) {
        changes.stage_setting(device, ToLinux, key, None)?;
    }
    let mut drop_one = changes.clone();
    assert_eq!(drop_one.drop_setting(&engine.report, 0), 4);
    assert_eq!(drop_one.settings.len(), 2);
    engine.report.review(&drop_one)?;
    engine.sync(changes)?;
    let changed = fs::read_to_string(&file)?;
    assert!(!changed.contains("[ConnectionParameters]"));
    assert!(changed.contains("# timing\r\n"));
    assert!(changed.contains("[DeviceID]\r\nExtension=untouched\r\n"));
    assert!(!changed.contains("Vendor="));
    engine.refresh()?.undo()?;
    assert_eq!(fs::read_to_string(file)?, info);
    Ok(())
}

#[test]
fn address_and_preferences_move_together_and_undo_byte_for_byte() -> Result<()> {
    use crate::Setting::*;
    let (mut engine, tmp) = fixtures::create()?;
    let path = tmp.path().join("SYSTEM");
    let mut hive = Independent::from_bytes(fs::read(&path)?)?;
    let peer = format!(r"{RADIO}\c2b034170002");
    let old_cache = format!(r"{PORT}\Devices\c2b034170002");
    hive.set_value(&peer, "Address", RegValue::Qword(id(2).address.number()))?;
    hive.set_value(&peer, "AddressType", RegValue::Dword(1))?;
    hive.set_value(&peer, "Other", RegValue::Dword(117))?;
    hive.create_key(&format!(r"{old_cache}\Other"))?;
    let initial = hive.to_bytes();
    fs::write(&path, &initial)?;
    engine = engine.refresh()?;
    let original = engine.report.clone();
    let info = engine.current_info(id(2))?;
    let mut edits = plan(&[]);
    for target in [ToWindows, ToLinux] {
        for n in 1..=3 {
            let d = original.device(id(n), target)?;
            edits.stage_setting(d, target, DeviceAddress, Some(&id(n + 20).address.compact()))?;
        }
        let d = original.device(id(2), target)?;
        edits.stage_setting(d, target, AddressType, Some("public"))?;
        edits.stage_setting(d, target, Name, Some("Studio"))?;
    }
    edits.stage_setting(
        original.device(id(2), ToWindows)?,
        ToWindows,
        FriendlyName,
        Some("Studio 🎧"),
    )?;
    engine.sync(edits)?;
    let saved = engine.refresh()?;
    for target in [ToWindows, ToLinux] {
        for n in 1..=3 {
            assert!(saved.report.device(id(n), target).is_err());
            let d = saved.report.device(id(n + 20), target)?;
            assert_eq!(d.settings.values[&DeviceAddress], d.id.address.to_string());
        }
        let d = saved.report.device(id(22), target)?;
        assert_eq!(d.settings.values[&AddressType], "public");
        assert_eq!(d.name, "Studio");
    }
    let hive = Independent::from_bytes(fs::read(&path)?)?;
    let new_peer = format!(r"{RADIO}\c2b034170016");
    assert!(hive.open(&peer).is_err());
    assert!(hive.open(&old_cache).is_err());
    assert!(hive.open(&format!(r"{PORT}\Devices\c2b034170016\Other")).is_ok());
    assert_eq!(hive.get_value(&new_peer, "Address")?, RegValue::Qword(id(22).address.number()));
    assert_eq!(hive.get_value(&new_peer, "AddressType")?, RegValue::Dword(0));
    assert_eq!(hive.get_value(&new_peer, "Other")?, RegValue::Dword(117));
    assert!(saved.current_info(id(22))?.contains("AddressType=public"));
    assert_eq!(saved.report.undo.as_ref().unwrap().settings.len(), 11);
    saved.undo()?;
    let restored = saved.refresh()?;
    assert_eq!(restored.report, original);
    assert!(restored.current_info(id(2))? == info);
    assert!(fs::read(&path)? == initial);
    Ok(())
}

#[test]
fn addresses_validate_on_the_worker_and_never_overwrite_a_destination() -> Result<()> {
    use crate::{Setting::*, SettingEdit};
    let (mut work, tmp) = fixtures::create()?;
    let before = fs::read(tmp.path().join("SYSTEM"))?;
    for target in [ToWindows, ToLinux] {
        let mut selection = plan(&[]);
        for input in [
            None,
            Some("xx"),
            Some("00:00:00:00:00:00"),
            Some("02:10:20:30:40:50"),
            Some("C2:B0:34:17:00:02"),
            Some("C0:00:00:00:00:00"),
            Some("AB:00:00:00:00:09"),
        ] {
            selection.settings = vec![SettingEdit {
                field: DeviceAddress,
                id: id(1),
                target,
                value: input.map(str::to_string),
            }];
            assert!(work.sync(selection.clone()).is_err());
        }
        selection.clear();
        for n in [1, 2] {
            selection.stage_setting(
                work.report.device(id(n), target)?,
                target,
                DeviceAddress,
                Some("D0:00:00:00:00:10"),
            )?;
        }
        assert!(work.sync(selection.clone()).is_err());
        selection.settings.pop();
        assert!(selection.select(Link { windows: id(1), linux: id(1) }, target).is_err());
        selection.links.push(Link { windows: id(1), linux: id(1) });
        assert!(work.sync(selection).is_err());
    }
    let mut move_linux = plan(&[]);
    let cache = work.site.root.join(id(1).adapter.to_string()).join("cache");
    fs::create_dir(&cache)?;
    fs::write(cache.join(id(25).address.to_string()), "cached")?;
    move_linux.stage_setting(
        work.report.device(id(1), ToLinux)?,
        ToLinux,
        DeviceAddress,
        Some(&id(25).address.compact()),
    )?;
    assert!(work.sync(move_linux).is_err());
    assert!(fs::read(tmp.path().join("SYSTEM"))? == before);
    assert!(!work.site.vault.join("latest").exists());
    Ok(())
}

#[test]
fn address_move_cannot_reuse_windows_cache_or_conflicting_mirror() -> Result<()> {
    use crate::Setting::DeviceAddress;
    for cache in [true, false] {
        let (mut work, tmp) = fixtures::create()?;
        let path = tmp.path().join("SYSTEM");
        let mut hive = Independent::from_bytes(fs::read(&path)?)?;
        if cache {
            hive.create_key(&format!(r"{PORT}\Devices\c2b034170010"))?;
        } else {
            hive.set_value(&format!(r"{RADIO}\c2b034170002"), "Address", RegValue::Qword(123))?;
        }
        let before = hive.to_bytes();
        fs::write(&path, &before)?;
        work = work.refresh()?;
        let mut move_record = plan(&[]);
        for target in [ToWindows, ToLinux] {
            move_record.stage_setting(
                work.report.device(id(2), target)?,
                target,
                DeviceAddress,
                Some(&id(16).address.compact()),
            )?;
        }
        assert!(work.sync(move_record).is_err());
        assert!(fs::read(&path)? == before);
        assert!(work.current_info(id(2)).is_ok());
    }
    Ok(())
}
