use super::*;
use crate::{Change, Link};
use std::os::unix::fs::FileExt;

fn changed(report: &Report) -> Vec<Link> {
    report.pairs.iter().filter(|p| p.can_sync(Direction::ToLinux)).map(Pair::link).collect()
}

#[test]
fn round_trip_in_both_directions() -> Result<()> {
    for direction in [Direction::ToLinux, Direction::ToWindows] {
        let (mut work, _temp) = fixtures::create()?;
        let initial = work.report.clone();
        assert_eq!(initial.pairs.len(), 4);
        let links = changed(&initial);
        assert_eq!(links.len(), 3);
        assert!(initial.pairs.iter().any(|p| p.changes == [Change::Classic, Change::LowEnergy]));
        let bytes = hive_bytes(&work.site.file)?;
        let linux: Vec<_> =
            links.iter().map(|link| work.current_info(link.linux)).collect::<Result<_>>()?;
        let receipt = work.sync(Selection::one_way(direction, links.clone()))?;
        assert!(receipt.warning.is_none());
        let saved = PathBuf::from(&receipt.backup);
        assert_eq!(saved.metadata()?.mode() & 0o777, 0o700);
        assert_eq!(saved.join("0.bin").metadata()?.mode() & 0o777, 0o600);
        let check = work.refresh()?;
        assert!(changed(&check.report).is_empty());
        assert_eq!(check.report.undo.as_ref().unwrap().devices.len(), 3);
        let current = hive_bytes(&check.site.file)?;
        if direction == Direction::ToWindows {
            assert_eq!(current.len(), bytes.len());
            assert!(current != bytes);
            let independent = regf_rs::Hive::from_bytes(current.to_vec())?;
            let slot = independent.get_value(
                r"ControlSet003\Services\BTHPORT\Parameters\Keys\021020304050\c2b034170001",
                "LTK",
            )?;
            assert!(slot == regf_rs::RegValue::Binary(vec![101; 16]));
        } else {
            assert!(current == bytes);
        }
        check.undo()?;
        let restored = check.refresh()?;
        assert_eq!(restored.report, initial);
        assert!(hive_bytes(&restored.site.file)? == bytes);
        for (link, original) in links.iter().zip(linux) {
            assert!(restored.current_info(link.linux)? == original);
        }
    }
    Ok(())
}

#[test]
fn manual_move_requires_selection_and_is_reversible() -> Result<()> {
    let (mut work, _temp) = fixtures::create()?;
    let report = work.report.clone();
    assert_eq!(report.suggestions.len(), 1);
    let suggested = &report.suggestions[0];
    assert!(suggested.changes.contains(&Change::Address));
    let link = suggested.link();
    let original = bluez::device_path(&work.site.root, link.linux);
    let destination = bluez::device_path(&work.site.root, link.windows);
    assert!(work.sync(Selection::one_way(Direction::ToWindows, vec![link])).is_err());
    let request = Selection::one_way(Direction::ToLinux, vec![link]);
    fs::create_dir(&destination)?;
    assert!(work.sync(request.clone()).is_err());
    fs::remove_dir(&destination)?;
    work.sync(request)?;
    assert!(!original.exists() && destination.is_dir());
    let updated = work.refresh()?;
    assert!(updated.report.suggestions.is_empty());
    assert_eq!(updated.report.pairs.len(), 5);
    updated.undo()?;
    assert!(!destination.exists() && original.is_dir());
    assert_eq!(updated.refresh()?.report, report);
    Ok(())
}

#[test]
fn reject_forged_or_stale_requests_and_undo() -> Result<()> {
    let (mut work, _temp) = fixtures::create()?;
    let links = changed(&work.report);
    let pair = links[0];
    let forged = Link { windows: pair.windows, linux: links[1].linux };
    for invalid in [vec![], vec![forged], vec![pair, pair]] {
        assert!(work.sync(Selection::one_way(Direction::ToLinux, invalid)).is_err());
    }
    let request = Selection::one_way(Direction::ToLinux, links);
    let path = bluez::device_path(&work.site.root, pair.linux).join("info");
    let original = fs::read_to_string(&path)?;
    fs::write(&path, original.replace("Name=", "Name=Updated "))?;
    assert!(work.sync(request.clone()).is_err());
    fs::write(&path, original)?;
    work.sync(request)?;
    let now = work.refresh()?;
    fs::write(&path, "[General]\nName=Other\n")?;
    assert!(now.undo().is_err());
    assert!(now.refresh()?.report.undo.is_none());
    Ok(())
}

#[test]
fn stale_hive_and_read_only_fail_closed() -> Result<()> {
    let (mut work, temp) = fixtures::create()?;
    let request = Selection::one_way(Direction::ToWindows, changed(&work.report));
    work.site.file.write_all_at(b"modified", 900)?;
    assert!(work.sync(request.clone()).is_err());
    work.site.file = File::open(temp.path().join("SYSTEM"))?;
    let mut read_only = work.refresh()?;
    assert!(read_only.report.read_only.is_some());
    assert!(read_only.sync(request).is_err());
    Ok(())
}

#[test]
fn rolls_back_a_partially_applied_linux_batch() -> Result<()> {
    let (work, temp) = fixtures::create()?;
    let selection = Selection::one_way(Direction::ToLinux, changed(&work.report));
    let pairs = work.report.review(&selection)?;
    let mut edits = work.prepare_linux(&pairs)?;
    // A conflicting destination appears between preflight and the second rename.
    edits[1].target = Target::Linux { from: pairs[1].linux.id, to: pairs[0].linux.id };
    let result = store::commit(
        &work.site.root,
        &work.site.file,
        &edits,
        work.revision,
        work.revision,
        temp.path(),
    );
    assert!(result.unwrap_err().to_string().contains("rolled back"));
    for pair in pairs {
        work.current_info(pair.linux.id)?;
    }
    Ok(())
}

#[test]
fn reports_carry_pairing_keys_but_never_print_them() -> Result<()> {
    let (work, _temp) = fixtures::create()?;
    let wire = serde_json::to_string(&work.report)?;
    assert!(wire.contains(&"15".repeat(16)));
    let printed = format!("{:?}", work.report);
    let mut secrets = 0;
    for side in [Direction::ToWindows, Direction::ToLinux] {
        for device in work.report.devices(side) {
            for (field, value) in &device.settings.values {
                if field.is_secret() {
                    secrets += 1;
                    assert!(!printed.contains(value.as_str()), "{field:?}");
                }
            }
        }
    }
    assert!(secrets > 8);
    Ok(())
}

#[test]
fn rolls_back_windows_fields_on_mid_batch_and_verification_failure() -> Result<()> {
    let (work, temp) = fixtures::create()?;
    let before = hive_bytes(&work.site.file)?;
    let mut after = before.clone();
    let selection = Selection::one_way(Direction::ToWindows, changed(&work.report));
    let pairs = work.report.review(&selection)?;
    let mut edits = work.prepare_windows(&pairs, &mut after)?;
    assert!(edits.len() > 2);

    // Force the final read-back to disagree after every field has been written.
    let apply = |changes: &[Edit], expected| {
        store::commit(&work.site.root, &work.site.file, changes, work.revision, expected, temp.path())
    };
    let result = apply(&edits, [0; 32]);
    assert!(result.unwrap_err().to_string().contains("rolled back"));
    assert!(hive_bytes(&work.site.file)? == before);

    // A stale field already contains the proposed bytes. Only the earlier
    // fields belong to this transaction. Leave the stale field alone.
    let last = edits.last_mut().unwrap();
    std::mem::swap(&mut last.before, &mut last.after);
    let result = apply(&edits, digest(&after));
    assert!(result.unwrap_err().to_string().contains("rolled back"));
    assert!(hive_bytes(&work.site.file)? == before);
    Ok(())
}

#[test]
fn lock_conflict_does_not_touch_either_store() -> Result<()> {
    let (mut work, temp) = fixtures::create()?;
    let links = changed(&work.report);
    let file = File::options().read(true).write(true).open(temp.path().join("SYSTEM"))?;
    file.try_lock()?;
    for direction in [Direction::ToWindows, Direction::ToLinux] {
        let selection = Selection::one_way(direction, links.clone());
        assert!(work.sync(selection).unwrap_err().to_string().contains("busy"));
    }
    file.unlock()?;
    let _app_lock = backup::lock(&work.site.vault)?;
    let selection = Selection::one_way(Direction::ToLinux, links.clone());
    assert!(work.sync(selection).unwrap_err().to_string().contains("Another sync"));
    assert_eq!(work.revision, digest(&hive_bytes(&work.site.file)?));
    for link in links {
        work.current_info(link.linux)?;
    }
    Ok(())
}

#[test]
fn corrupted_backup_and_reused_addresses_disable_restore() -> Result<()> {
    let (mut work, _temp) = fixtures::create()?;
    let link = work.report.suggestions[0].link();
    let saved = work.sync(Selection::one_way(Direction::ToLinux, vec![link]))?;
    let work = work.refresh()?;
    let history = work.report.undo.as_ref().context("Expected Undo")?;
    assert_eq!(history.devices[0].0.id, link.windows);
    let original = bluez::device_path(&work.site.root, link.linux);
    fs::create_dir(&original)?;
    assert!(work.undo().is_err());
    fs::remove_dir(&original)?;
    fs::write(PathBuf::from(saved.backup).join("0.bin"), b"truncated")?;
    assert!(work.undo().is_err());
    work.current_info(link.windows)?;
    assert!(work.refresh()?.report.undo.is_none());
    Ok(())
}

#[test]
fn decline_untrusted_files_and_symlinked_backup_locations() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (mut work, temp) = fixtures::create()?;
    let destination = temp.path().join("another-directory");
    fs::create_dir(&destination)?;
    symlink(&destination, &work.site.vault)?;
    let links = changed(&work.report);
    let request = Selection::one_way(Direction::ToLinux, links.clone());
    assert!(work.sync(request).is_err());
    assert!(fs::read_dir(&destination)?.next().is_none());
    let id = links[0].linux;
    let path = bluez::device_path(&work.site.root, id).join("info");
    let copy = destination.join("info");
    fs::rename(&path, &copy)?;
    symlink(&copy, &path)?;
    assert!(work.current_info(id).is_err());
    fs::remove_file(&path)?;
    fs::hard_link(&copy, &path)?;
    assert!(work.current_info(id).is_err());
    Ok(())
}

#[test]
fn mix_directions_and_undo_in_one_batch() -> Result<()> {
    for default in [Direction::ToWindows, Direction::ToLinux] {
        let (mut work, _temp) = fixtures::create()?;
        let original = work.report.clone();
        let before = hive_bytes(&work.site.file)?;
        let mut request = Selection::one_way(default, changed(&work.report));
        let to_reverse = request.links[1];
        request.reversed.insert(to_reverse);
        let moved = work.report.suggestions[0].link();
        request.links.push(moved);
        if default == Direction::ToWindows {
            request.reversed.insert(moved);
        }
        let linux =
            request.links.iter().map(|l| work.current_info(l.linux)).collect::<Result<Vec<_>>>()?;
        assert!(request.mixed());
        work.sync(request.clone())?;
        let latest = work.refresh()?;
        assert!(changed(&latest.report).is_empty() && latest.report.suggestions.is_empty());
        assert!(hive_bytes(&latest.site.file)? != before);
        let history = latest.report.undo.as_ref().unwrap();
        assert!(history.writes(Direction::ToLinux) && history.writes(Direction::ToWindows));
        for ((link, original), (device, direction)) in
            request.links.iter().zip(&linux).zip(&history.devices)
        {
            assert_eq!(*direction, request.target(*link));
            assert_eq!(device.id, link.windows);
            assert_eq!(
                latest.current_info(device.id)? == *original,
                *direction == Direction::ToWindows
            );
        }
        latest.undo()?;
        let restored = latest.refresh()?;
        assert_eq!(restored.report, original);
        assert!(hive_bytes(&restored.site.file)? == before);
        for (link, original) in request.links.iter().zip(&linux) {
            assert!(restored.current_info(link.linux)? == *original);
        }
    }
    Ok(())
}

#[test]
fn stale_last_windows_field_rolls_back_both_stores() -> Result<()> {
    let (work, temp) = fixtures::create()?;
    let pairs = &work.report.pairs;
    let mut bytes = hive_bytes(&work.site.file)?;
    let initial = bytes.clone();
    let mut changes = work.prepare_linux(&[&pairs[0]])?;
    changes.extend(work.prepare_windows(&[&pairs[1], &pairs[2]], &mut bytes)?);
    assert!(changes.len() >= 3);
    let last = changes.last_mut().unwrap();
    std::mem::swap(&mut last.before, &mut last.after);
    let error = store::commit(
        &work.site.root,
        &work.site.file,
        &changes,
        work.revision,
        digest(&bytes),
        temp.path(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("rolled back"));
    work.current_info(pairs[0].linux.id)?;
    assert!(hive_bytes(&work.site.file)? == initial);
    Ok(())
}

#[test]
fn directions_are_authorized_per_link_and_old_journals_still_load() -> Result<()> {
    let (mut work, temp) = fixtures::create()?;
    let links = changed(&work.report);
    let legacy = serde_json::json!({"links":links,"direction":"ToLinux"});
    let mut plan: Selection = serde_json::from_value(legacy.clone())?;
    assert_eq!(serde_json::to_value(&plan)?, legacy);
    let moved = work.report.suggestions[0].link();
    plan.reversed.insert(moved);
    assert!(work.sync(plan.clone()).is_err());
    plan.links.push(moved);
    assert!(work.sync(plan.clone()).is_err());
    plan.reversed.clear();
    plan.reversed.insert(links[0]);
    work.site.file = File::open(temp.path().join("SYSTEM"))?;
    let mut read_only = work.refresh()?;
    assert!(read_only.sync(plan).is_err());
    assert!(!read_only.site.vault.exists());
    Ok(())
}
