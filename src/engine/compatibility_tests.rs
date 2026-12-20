//! Exercise service variants and value layouts with independent synthetic hives.
use super::*;
use crate::{Change, Transport};
use regf_rs::{
    Hive,
    RegValue::{self, Binary, Dword, Qword, Sz},
};
use tempfile::TempDir;

const ADAPTER: &str = "021020304050";
const DEVICE: &str = "c2b034170001";
const LE: &str = r"ControlSet003\Services\BTHLE\Parameters\Keys\021020304050\c2b034170001";
const PORT: &str = r"ControlSet003\Services\BTHPORT\Parameters";
const WINDOWS_NONCE: u64 = 0xfedc_ba98_7654_3210;
const LINUX_NONCE: u64 = u64::MAX;
const NAME: &str = "テストマウス 🎧";

fn example() -> Result<Hive> {
    let mut hive = Hive::new_empty("SYSTEM");
    hive.create_key("Select")?;
    hive.set_value("Select", "Current", Dword(3))?;
    let inactive = LE.replace("003", "001");
    hive.create_key(&inactive)?;
    hive.set_value(&inactive, "LTK", Binary(vec![0; 16]))?;
    let cache = format!(r"{PORT}\Devices\{DEVICE}");
    hive.create_key(&cache)?;
    hive.set_value(&cache, "Name", Sz(NAME.to_string()))?;
    hive.set_value(&cache, "LEAddressType", Dword(1))?;
    hive.create_key(LE)?;
    for (field, value) in [
        ("LTK", Binary((1..=16).collect())),
        ("IRK", Binary((17..=32).collect())),
        ("EDIV", Dword(65535)),
        ("ERand", Binary(WINDOWS_NONCE.to_le_bytes().to_vec())),
        ("KeyLength", Dword(16)),
        ("Authenticated", Dword(1)),
        ("CSRK", Binary(vec![65; 16])),
        ("Counter", Dword(12)),
    ] {
        hive.set_value(LE, field, value)?;
    }
    Ok(hive)
}

fn id() -> Id {
    Id { adapter: ADAPTER.parse().unwrap(), address: DEVICE.parse().unwrap() }
}

fn fixture(mut hive: Hive) -> Result<(Engine, TempDir)> {
    let (old, temp) = fixtures::create()?;
    let site = old.site;
    fs::write(temp.path().join("SYSTEM"), hive.to_bytes())?;
    let info = format!(
        "[General]\nName={NAME}\nAddressType=static\nTrusted=true\n\n[LongTermKey]\nKey={}\nAuthenticated=1\nEncSize=16\nEDiv=257\nRand={LINUX_NONCE}\n\n[IdentityResolvingKey]\nKey={}\n[RemoteSignatureKey]\nCounter=49\n",
        "AA".repeat(16),
        "BB".repeat(16)
    );
    fs::write(bluez::device_path(&site.root, id()).join("info"), info)?;
    Ok((Engine::open(site)?, temp))
}

#[test]
fn legacy_le_round_trips_nonzero_fields_and_preserves_signing_state() -> Result<()> {
    for direction in [Direction::ToLinux, Direction::ToWindows] {
        let (mut engine, _temp) = fixture(example()?)?;
        let pair = &engine.report.pairs[0];
        assert_eq!(pair.windows.name, NAME);
        assert_eq!(pair.changes, [Change::LowEnergy, Change::Identity]);
        assert!(pair.can_sync(direction));
        let first = hive_bytes(&engine.site.file)?;
        let original = engine.current_info(id())?;
        engine.sync(Selection::one_way(direction, vec![pair.link()]))?;
        let after = engine.refresh()?;
        assert!(after.report.pairs[0].changes.is_empty());
        let linux = after.current_info(id())?;
        assert!(linux.ends_with("[RemoteSignatureKey]\nCounter=49\n"));
        let current = hive_bytes(&after.site.file)?;
        if direction == Direction::ToLinux {
            assert!(first == current);
            assert!(linux.contains(&format!("EDiv=65535\nRand={WINDOWS_NONCE}")));
            assert!(linux.contains("Key=1112131415161718191A1B1C1D1E1F20"));
        } else {
            assert!(linux == original);
            let independent = Hive::from_bytes(current.to_vec())?;
            let read = |name: &str| independent.get_value(LE, name);
            assert!(read("EDIV")? == Dword(257));
            assert!(read("ERand")? == Binary(LINUX_NONCE.to_le_bytes().to_vec()));
            assert!(read("IRK")? == Binary(vec![0xbb; 16]));
            assert!(read("CSRK")? == Binary(vec![65; 16]));
            assert_eq!(read("Counter")?, Dword(12));
        }
        after.undo()?;
        let restored = after.refresh()?;
        assert!(restored.current_info(id())? == original);
        assert!(hive_bytes(&restored.site.file)? == first);
    }
    Ok(())
}

#[test]
fn incomplete_records_are_visible_and_blocked() -> Result<()> {
    for (field, incoming) in [
        ("ERand", None),
        ("LTK", None),
        ("KeyLength", Some(Dword(17))),
        ("EDIV", Some(Dword(65536))),
        ("Authenticated", Some(Dword(4))),
        ("LTK", Some(Binary(vec![0; 16]))),
        ("ERand", Some(RegValue::Sz("0".into()))),
    ] {
        let mut hive = example()?;
        if let Some(value) = incoming {
            hive.set_value(LE, field, value)?;
        } else {
            hive.delete_value(LE, field)?;
        }
        let (engine, _temp) = fixture(hive)?;
        let pairing = &engine.report.pairs[0];
        assert!(pairing.windows.problem.is_some(), "{field}");
        assert!(pairing.blocked.is_some());
        assert!(!pairing.can_sync(Direction::ToLinux) && !pairing.can_sync(Direction::ToWindows));
        assert_eq!(pairing.windows.transport, Transport::Unknown);
    }
    let (engine, _temp) = fixture(example()?)?;
    let info = bluez::device_path(&engine.site.root, id()).join("info");
    fs::write(info, "[General]\nName=Test\n[LongTermKey]\nEDiv=0\nRand=0\n")?;
    let engine = engine.refresh()?;
    assert_eq!(engine.report.pairs[0].linux.name, "Test");
    assert!(engine.report.pairs[0].linux.problem.is_some());
    assert!(engine.report.pairs[0].blocked.is_some());
    Ok(())
}

#[test]
fn multiple_adapters_are_kept_separate_and_conflicting_services_are_blocked() -> Result<()> {
    let mut hive = example()?;
    let other_radio = format!(r"{PORT}\Keys\021020304051");
    hive.create_key(&other_radio)?;
    hive.set_value(&other_radio, DEVICE, Binary(vec![4; 16]))?;
    let other_service = format!(r"{PORT}\Keys\{ADAPTER}\{DEVICE}");
    hive.create_key(&other_service)?;
    hive.set_value(&other_service, "LTK", Binary(vec![5; 16]))?;
    for (name, value) in [("KeyLength", Dword(16)), ("EDIV", Dword(0)), ("ERand", Qword(0))] {
        hive.set_value(&other_service, name, value)?;
    }
    let (engine, _temp) = fixture(hive)?;
    let report = engine.report;
    assert_eq!(report.pairs.len(), 1);
    assert_eq!(report.pairs[0].windows.id, id());
    assert!(report.pairs[0].blocked.is_some());
    assert_eq!(report.windows_only.len(), 1);
    assert_ne!(report.windows_only[0].id.adapter, id().adapter);
    assert!(report.suggestions.is_empty());
    Ok(())
}

#[test]
fn authentication_and_encryption_size_mismatches_require_pairing_again() -> Result<()> {
    for (name, replacement) in [("KeyLength", Dword(13)), ("Authenticated", Dword(0))] {
        let mut hive = example()?;
        hive.set_value(LE, name, replacement)?;
        let (engine, _temp) = fixture(hive)?;
        let pair = &engine.report.pairs[0];
        assert!(pair.blocked.is_some());
        assert!(!pair.can_sync(Direction::ToWindows));
        assert!(!pair.can_sync(Direction::ToLinux));
    }
    Ok(())
}
