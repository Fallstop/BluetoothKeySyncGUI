use super::*;
use crate::{
    Address, Creation,
    Direction::{ToLinux, ToWindows},
    Link, Setting,
    Setting::*,
    SettingEdit, Values,
};
use regf_rs::{Hive as Independent, RegValue};

const RADIO: &str = r"ControlSet003\Services\BTHPORT\Parameters\Keys\021020304050";

fn id(n: u8) -> Id {
    Id {
        adapter: "021020304050".parse::<Address>().unwrap(),
        address: format!("c2b0341700{n:02x}").parse().unwrap(),
    }
}

fn key(byte: u8) -> String {
    format!("{byte:02X}").repeat(16)
}

fn values(fields: &[(Setting, &str)]) -> Values {
    fields.iter().map(|&(field, value)| (field, value.to_owned())).collect()
}

fn creation(n: u8, target: Direction, fields: &[(Setting, &str)]) -> Selection {
    let record = Creation { id: id(n), target, values: values(fields), resets: vec![] }.with_defaults();
    Selection { creations: vec![record], ..Selection::default() }
}

#[test]
fn both_systems_report_every_saved_key() -> Result<()> {
    let (work, _temp) = fixtures::create()?;
    let linux = &work.report.device(id(2), ToLinux)?.settings.values;
    for (field, value) in [
        (LinkKey, key(82)),
        (LinkKeyType, "4".into()),
        (PinLength, "0".into()),
        (LongTermKey, key(102)),
        (KeySize, "16".into()),
        (Ediv, "0".into()),
        (Rand, "0".into()),
        (LeSecurity, "2".into()),
        (IdentityKey, key(42)),
    ] {
        assert_eq!(linux.get(&field), Some(&value), "{field:?}");
    }
    let windows = &work.report.device(id(2), ToWindows)?.settings.values;
    for (field, value) in [
        (LinkKey, key(2)),
        (LongTermKey, key(22)),
        (KeySize, "16".into()),
        (Ediv, "0".into()),
        (Rand, "0".into()),
        (IdentityKey, key(42)),
    ] {
        assert_eq!(windows.get(&field), Some(&value), "{field:?}");
    }
    assert!(!windows.contains_key(&LinkKeyType) && !windows.contains_key(&LeSecurity));
    assert!(!work.report.device(id(3), ToLinux)?.settings.values.contains_key(&LongTermKey));
    Ok(())
}

#[test]
fn key_edits_save_on_either_system_and_undo_byte_for_byte() -> Result<()> {
    for target in [ToWindows, ToLinux] {
        let (mut work, temp) = fixtures::create()?;
        let initial = work.report.clone();
        let hive = fs::read(temp.path().join("SYSTEM"))?;
        let path = bluez::device_path(&work.site.root, id(2)).join("info");
        let info = fs::read(&path)?;
        let device = work.report.device(id(2), target)?;
        let mut changes = Selection::default();
        let mut wanted = vec![
            (LinkKey, Some("0xa1a2a3a4a5a6a7a8a9aaabacadaeaf01")),
            (LongTermKey, Some("b1:b2:b3:b4:b5:b6:b7:b8:b9:ba:bb:bc:bd:be:bf:02")),
            (KeySize, Some("7")),
            (Ediv, Some("0x1234")),
            (Rand, Some("0xff00000000000001")),
            (IdentityKey, None),
            (LocalCsrk, Some("C1C2C3C4C5C6C7C8C9CACBCCCDCECF03")),
            (LocalCounter, Some("41")),
        ];
        wanted.extend(match target {
            ToLinux => [(LocalAuthenticated, Some("on")), (LeSecurity, Some("1"))],
            ToWindows => {
                [(RemoteCsrk, Some("D1D2D3D4D5D6D7D8D9DADBDCDDDEDF04")), (AuthRequest, Some("5"))]
            }
        });
        for &(field, value) in &wanted {
            changes.stage_setting(device, target, field, value)?;
        }
        assert_eq!(changes.len(), wanted.len());
        work.report.review(&changes)?;
        work.sync(changes)?;
        let saved = work.refresh()?;
        let now = &saved.report.device(id(2), target)?.settings.values;
        assert_eq!(now[&LinkKey], "A1A2A3A4A5A6A7A8A9AAABACADAEAF01");
        assert_eq!(now[&LongTermKey], "B1B2B3B4B5B6B7B8B9BABBBCBDBEBF02");
        assert_eq!(now[&Rand], 0xff00_0000_0000_0001u64.to_string());
        assert_eq!((now[&KeySize].as_str(), now[&Ediv].as_str()), ("7", "4660"));
        assert_eq!((now[&LocalCounter].as_str(), now.get(&IdentityKey)), ("41", None));
        assert_eq!(saved.report.undo.as_ref().unwrap().settings.len(), wanted.len());
        if target == ToWindows {
            let independent = Independent::from_bytes(fs::read(temp.path().join("SYSTEM"))?)?;
            let child = format!(r"{RADIO}\c2b034170002");
            assert_eq!(independent.get_value(&child, "EDIV")?, RegValue::Dword(0x1234));
            assert_eq!(independent.get_value(&child, "ERand")?, RegValue::Qword(0xff00_0000_0000_0001));
            assert_eq!(independent.get_value(&child, "OutboundSignCounter")?, RegValue::Qword(41));
            assert_eq!(independent.get_value(&child, "AuthReq")?, RegValue::Dword(5));
            assert!(independent.get_value(&child, "IRK").is_err());
            assert_eq!(fs::read(&path)?, info);
        } else {
            let text = fs::read_to_string(&path)?;
            assert!(text.contains("Rand=18374686479671623681") && text.contains("EDiv=4660"));
            assert!(text.contains("[LocalSignatureKey]") && text.contains("Authenticated=true"));
            assert!(!text.contains("[IdentityResolvingKey]") && text.contains("Trusted=true"));
            assert!(fs::read(temp.path().join("SYSTEM"))? == hive);
        }
        saved.undo()?;
        assert_eq!(saved.refresh()?.report, initial);
        assert_eq!(fs::read(&path)?, info);
        assert!(fs::read(temp.path().join("SYSTEM"))? == hive);
    }
    Ok(())
}

#[test]
fn key_edits_are_validated_before_anything_is_written() -> Result<()> {
    let (mut work, _temp) = fixtures::create()?;
    let linux = work.report.device(id(2), ToLinux)?.clone();
    let windows = work.report.device(id(2), ToWindows)?.clone();
    let mut plan = Selection::default();
    for (device, target, field, value) in [
        (&linux, ToLinux, LongTermKey, Some("1234")),
        (&linux, ToLinux, LongTermKey, Some(&*"00".repeat(16))),
        (&linux, ToLinux, LongTermKey, Some(&*"FF".repeat(16))),
        (&linux, ToLinux, LongTermKey, None),
        (&linux, ToLinux, LinkKey, None),
        (&linux, ToLinux, KeySize, Some("17")),
        (&linux, ToLinux, Ediv, Some("65536")),
        (&linux, ToLinux, AuthRequest, Some("1")),
        (&linux, ToLinux, PeripheralKey, Some(&*key(9))),
        (&windows, ToWindows, LeSecurity, Some("2")),
        (&windows, ToWindows, LinkKeyType, Some("4")),
    ] {
        assert!(plan.stage_setting(device, target, field, value).is_err(), "{field:?}");
    }
    assert!(plan.is_empty());

    // The worker repeats every check for a request built without the editor.
    let forge = |field, value: Option<&str>, target| Selection {
        settings: vec![SettingEdit { id: id(2), target, field, value: value.map(str::to_owned) }],
        ..Selection::default()
    };
    for request in [
        forge(LongTermKey, None, ToLinux),
        forge(LongTermKey, Some("b1b2"), ToWindows),
        forge(LocalCounter, Some("4"), ToLinux),
        forge(RemoteAuthenticated, Some("on"), ToLinux),
        forge(PeripheralKey, Some(&key(9)), ToLinux),
        forge(AuthRequest, Some("1"), ToLinux),
    ] {
        assert!(work.sync(request).is_err());
    }
    let mut busy = forge(LongTermKey, Some(&key(9)), ToLinux);
    busy.links.push(Link { linux: id(2), windows: id(2) });
    assert!(work.sync(busy).unwrap_err().to_string().contains("before editing its keys"));
    assert!(!work.site.vault.exists());
    Ok(())
}

#[test]
fn a_missing_pairing_is_created_from_values_and_removed_by_undo() -> Result<()> {
    let (mut work, temp) = fixtures::create()?;
    let initial = work.report.clone();
    let hive = fs::read(temp.path().join("SYSTEM"))?;
    let mut plan = creation(
        8,
        ToLinux,
        &[
            (LongTermKey, &key(0xA1)),
            (IdentityKey, &key(0xA2)),
            (AddressType, "static"),
            (Name, "Travel mouse"),
            (Trusted, "true"),
            (RemoteCsrk, &key(0xA3)),
            (RemoteCounter, "7"),
            (RemoteAuthenticated, "false"),
        ],
    );
    plan.creations.extend(
        creation(5, ToWindows, &[(LinkKey, &key(0xB1)), (Name, "Kitchen speaker"), (Class, "2360340")])
            .creations,
    );
    assert_eq!((plan.len(), plan.mixed()), (2, true));
    work.report.review(&plan)?;
    work.sync(plan.clone())?;
    let saved = work.refresh()?;
    assert!(saved.report.review(&plan).is_err());
    let mouse = saved.report.device(id(8), ToLinux)?;
    assert_eq!((mouse.name.as_str(), mouse.transport), ("Travel mouse", crate::Transport::LowEnergy));
    for (field, value) in [
        (LongTermKey, key(0xA1)),
        (LeSecurity, "2".into()),
        (KeySize, "16".into()),
        (IdentityKey, key(0xA2)),
        (RemoteCounter, "7".into()),
        (Trusted, "true".into()),
    ] {
        assert_eq!(mouse.settings.values.get(&field), Some(&value), "{field:?}");
    }
    let text = saved.current_info(id(8))?;
    assert!(text.contains("AddressType=static") && text.contains("[RemoteSignatureKey]"));
    let speaker = saved.report.device(id(5), ToWindows)?;
    assert_eq!(speaker.settings.values[&LinkKey], key(0xB1));
    assert_eq!(speaker.name, "Kitchen speaker");
    let independent = Independent::from_bytes(fs::read(temp.path().join("SYSTEM"))?)?;
    assert_eq!(independent.get_value(RADIO, "c2b034170005")?, RegValue::Binary(vec![0xB1; 16]));
    let history = saved.report.undo.as_ref().unwrap();
    assert_eq!(history.creations.len(), 2);
    assert!(!format!("{history:?}").contains(&key(0xA1)));
    saved.undo()?;
    let restored = saved.refresh()?;
    assert_eq!(restored.report, initial);
    assert!(fs::read(temp.path().join("SYSTEM"))? == hive);
    assert!(!bluez::device_path(&restored.site.root, id(8)).exists());
    Ok(())
}

#[test]
fn creations_cannot_replace_a_pairing_or_skip_a_required_field() -> Result<()> {
    let (mut work, _temp) = fixtures::create()?;
    let le = [(LongTermKey, "A1A1A1A1A1A1A1A1A1A1A1A1A1A1A1A1"), (AddressType, "static")];
    let mut elsewhere = creation(8, ToLinux, &le);
    elsewhere.creations[0].id.adapter = "021020304051".parse::<Address>().unwrap();
    let mut twice = creation(8, ToLinux, &le);
    twice.creations.push(twice.creations[0].clone());
    let mut bare = creation(8, ToLinux, &le);
    bare.creations[0].values.remove(&KeySize);
    let mut both = creation(8, ToLinux, &le);
    both.actions.push(crate::DeviceAction {
        id: id(8),
        target: ToLinux,
        operation: crate::Operation::Add,
    });
    for (request, reason) in [
        (creation(2, ToLinux, &le), "already has this pairing"),
        (elsewhere, "no Bluetooth adapter"),
        (twice, "only be created once"),
        (bare, "needs key size"),
        (both, ""),
        (creation(8, ToLinux, &[(LongTermKey, le[0].1)]), "address type"),
        (creation(8, ToLinux, &[(Name, "Only a name")]), "link key or a long-term key"),
        (creation(8, ToLinux, &[(LinkKey, "00000000000000000000000000000000")]), "Invalid"),
        (creation(8, ToLinux, &[le[0], le[1], (AuthRequest, "1")]), "cannot be set"),
        (creation(5, ToWindows, &[(LinkKey, le[0].1), (LinkKeyType, "4")]), "cannot be set"),
        // The same identity key already belongs to another saved address.
        (creation(8, ToLinux, &[le[0], le[1], (IdentityKey, &key(42))]), "already saved"),
    ] {
        let error = work.sync(request).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
        assert!(!work.site.vault.exists(), "{error}");
    }
    assert!(!work.site.vault.exists());
    Ok(())
}
