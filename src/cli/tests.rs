use super::*;
use crate::{
    Address,
    Direction::{ToLinux, ToWindows},
    Setting,
    session::fixture,
};

fn open(write: bool) -> Result<Session> {
    let Opening::Ready(session) = fixture(false, write)? else {
        bail!("Unexpected unlock prompt.");
    };
    Ok(session)
}

fn export(report: &Report, path: &Path, options: &str) -> Result<()> {
    let args = parse(&format!("export-config placeholder.json {options}"))?;
    export_config(report, path, &args, args.device.as_deref())
}

fn parse(input: &str) -> Result<Args> {
    let args: Vec<_> = shlex::split(input).unwrap().into_iter().map(OsString::from).collect();
    Args::parse(&args)
}

#[test]
fn command_line_is_strict_and_no_flag_can_apply_a_preview() -> Result<()> {
    for input in [
        "apply",
        "apply --add-windows",
        "review --yes --to-linux Mouse",
        "undo -y",
        "show",
        "show A B",
        "review --set-linux Mouse raw=aa",
        "review --set-linux Mouse blocked=maybe",
        "apply --set-windows X class=0x1000000",
        "list --to-linux Mouse",
        "list --apply",
        "apply --set-linux X alias=",
        "list --drive --json",
        "shell --json",
        "list --drive A -d B",
        "review --pair-linux X nope",
        "drives --drive /dev/foo",
        "--demo",
        "list --password text",
        "apply --set-linux X 'name=A\n[Section]'",
    ] {
        assert!(parse(input).is_err(), "{input}");
    }
    let cmd = parse("--drive 'my folder' --json review --set-linux 'MX Mouse' 'alias=Studio = Hi'")?;
    assert!(cmd.json);
    assert_eq!(cmd.drive.as_deref(), Some(Path::new("my folder")));
    let args::Change::Set(device, ToLinux, Setting::Alias, Some(value)) = &cmd.changes[0] else {
        panic!()
    };
    assert_eq!((device.as_str(), value.as_str()), ("MX Mouse", "Studio = Hi"));
    assert!(parse("undo --apply --yes")?.restore);
    assert_eq!(parse("apply --help")?.command, Command::Help);
    assert!(!handles(&["/media/Windows".into()]));
    assert!(handles(&["--json".into(), "list".into()]));
    Ok(())
}

#[test]
fn ambiguous_names_and_same_address_on_two_adapters_require_explicit_selection() -> Result<()> {
    let mut report = open(true)?.report.clone();
    let selector = "02:10:20:30:40:50/C2:B0:34:17:00:01";
    let id = plan::resolve(&report, "mx master 3s", None)?;
    assert_eq!(id, plan::resolve(&report, selector, Some(ToLinux))?);
    assert_eq!(id, plan::resolve(&report, "c2b034170001", None)?);
    assert!(plan::resolve(&report, "MX Keys Mini", None).is_err());
    assert!(plan::resolve(&report, "MX Keys Mini", Some(ToWindows)).is_ok());
    assert!(plan::resolve(&report, "Master", None).is_err());
    let mut other = report.device(id, ToLinux)?.clone();
    other.id.adapter = "02:10:20:30:40:59".parse::<Address>().unwrap();
    report.linux_only.push(other);
    for selector in ["mx master 3s", "c2b034170001"] {
        assert!(plan::resolve(&report, selector, None).is_err());
    }
    assert_eq!(id, plan::resolve(&report, selector, None)?);
    Ok(())
}

#[test]
fn mixed_queue_preview_is_inert_and_apply_and_restore_use_one_worker() -> Result<()> {
    let mut session = open(true)?;
    let before = session.report.clone();
    let cmd = parse(
        r#"review --to-linux "Keychron K2" --to-windows "MX Master 3S"
        --add-windows "Bose SoundLink" --add-linux "Surface Mouse"
        --match "MX Keys Mini" "MX Keys Mini"
        --set-linux WH-1000XM5 "alias=Studio headphones"
        --set-windows WH-1000XM5 "name=Studio output"
        --remove-linux "Xbox Wireless Controller" --remove-windows "Xbox Wireless Controller""#,
    )?;
    let mut batch = Batch::default();
    batch.stage(&session.report, &cmd.changes)?;
    assert_eq!(batch.len(), 9);
    execute(&mut session, &mut batch, false, false, true)?;
    assert!(execute(&mut session, &mut batch, true, false, true).is_err());
    session.refresh()?;
    assert_eq!(before, session.report);
    let rows = view::lines(&batch, &session.report)?;
    let json = serde_json::to_value(rows)?;
    assert_eq!(json[0]["system"], "linux");
    assert_eq!(json[1]["system"], "windows");
    assert_eq!(json[2]["operation"], "match");
    assert_eq!(json[7]["field"], "alias");
    assert_eq!(json[7]["values"], json!([null, "Studio headphones"]));
    assert!(!json.to_string().contains(&"01".repeat(16)));
    execute(&mut session, &mut batch, true, true, true)?;
    assert_eq!(batch.len(), 0);
    let id = plan::resolve(&session.report, "Studio headphones", None)?;
    assert_eq!(session.report.device(id, ToWindows)?.settings.values[&Setting::Name], "Studio output");
    let history = session.report.undo.as_ref().unwrap();
    assert_eq!(view::undo_lines(history).len(), 9);
    let after = session.report.clone();
    undo(&mut session, false, false, true)?;
    assert_eq!(after, session.report);
    undo(&mut session, true, true, true)?;
    assert_eq!(before, session.report);
    Ok(())
}

#[test]
fn last_connection_is_reviewed_with_its_preference_and_can_be_undone() -> Result<()> {
    let mut session = open(true)?;
    let before = session.report.clone();
    let id = plan::resolve(&before, "WH-1000XM5", Some(ToLinux))?;
    let mut batch = Batch::default();
    batch.stage(&before, &parse("review --set-linux WH-1000XM5 last-bearer=le")?.changes)?;
    assert!(batch.review(&before).unwrap_err().to_string().contains("bearer=last-used"));
    batch.stage(&before, &parse("review --set-linux WH-1000XM5 bearer=last-used")?.changes)?;
    batch.review(&before)?;
    let mut partial = batch.clone();
    partial.drop_at(&before, 1)?;
    assert_eq!(partial.len(), 1);
    partial.review(&before)?;
    let mut linked = batch.clone();
    linked.drop_at(&before, 2)?;
    assert_eq!(linked.len(), 0);
    execute(&mut session, &mut batch, true, true, true)?;
    let values = &session.report.device(id, ToLinux)?.settings.values;
    assert_eq!(values[&Setting::Bearer], "last-used");
    assert_eq!(values[&Setting::LastBearer], "le");
    undo(&mut session, true, true, true)?;
    assert_eq!(session.report, before);
    Ok(())
}

#[test]
fn failed_staging_keeps_edits_and_drop_uses_the_display_order() -> Result<()> {
    let session = open(false)?;
    let report = &session.report;
    let mut batch = Batch::default();
    batch.stage(report, &parse("review --set-linux WH-1000XM5 alias=Audio")?.changes)?;
    let preserved = batch.plan.clone();
    for input in [
        "review --add-linux 'Surface Mouse' --add-windows 'Bose SoundLink'",
        "review --remove-linux WH-1000XM5",
        "review --to-windows WH-1000XM5",
        "review --set-windows WH-1000XM5 name=Desk",
        "review --set-linux 'Keychron K2' bearer=le",
    ] {
        assert!(batch.stage(report, &parse(input)?.changes).is_err(), "{input}");
        assert_eq!(batch.plan, preserved);
    }
    batch.stage(report, &parse("review --all-to-linux --add-linux 'Surface Mouse'")?.changes)?;
    assert_eq!(batch.len(), 5);
    assert!(batch.drop_at(&session.report, 0).is_err());
    assert!(batch.drop_at(&session.report, 6).is_err());
    batch.drop_at(&session.report, 4)?;
    assert!(batch.plan.actions.is_empty());
    batch.drop_at(&session.report, 1)?;
    batch.drop_at(&session.report, 3)?;
    assert_eq!(batch.plan.links.len(), 2);
    assert!(batch.plan.settings.is_empty());
    batch.review(report)?;
    Ok(())
}

#[test]
fn explicit_address_match_is_fixed_during_bulk_direction_changes() -> Result<()> {
    let session = open(true)?;
    let report = &session.report;
    let mut batch = Batch::default();
    batch.stage(report, &parse("review --match 'MX Keys Mini' 'MX Keys Mini'")?.changes)?;
    let moved = batch.plan.links[0];
    batch.plan.select_all(report);
    batch.plan.set_direction(ToWindows);
    assert_eq!(batch.plan.links.len(), 4);
    assert_eq!(batch.plan.target(moved), ToLinux);
    assert!(batch.plan.links[1..].iter().all(|&link| batch.plan.target(link) == ToWindows));
    batch.review(report)?;
    batch.plan.set_direction(ToLinux);
    assert_eq!(batch.plan.target(moved), ToLinux);
    batch.drop_at(&session.report, 1)?;
    batch.review(report)?;
    assert!(batch.plan.reversed.is_empty());
    Ok(())
}

#[test]
fn exporting_with_edits_waits_for_confirmation_and_undo_only_restores_records() -> Result<()> {
    if !crate::companion::bundled() {
        return Ok(());
    }
    let folder = tempfile::tempdir()?;
    let output = folder.path().join(crate::companion::FILE);
    let mut session = open(true)?;
    let before = session.report.clone();
    let mut batch = Batch::default();
    let mut changes = parse("review --set-linux WH-1000XM5 alias=Studio")?.changes;
    changes.push(args::Change::Save(output.clone()));
    batch.stage(&before, &changes)?;
    execute(&mut session, &mut batch, false, false, true)?;
    assert_eq!(session.report, before);
    assert!(!output.exists());
    execute(&mut session, &mut batch, true, true, true)?;
    assert_eq!(batch.len(), 0);
    assert!(plan::resolve(&session.report, "Studio", Some(ToLinux)).is_ok());
    let exported = std::fs::read(&output)?;
    assert!(!exported.is_empty());
    undo(&mut session, true, true, true)?;
    assert_eq!(session.report, before);
    assert_eq!(std::fs::read(output)?, exported);
    Ok(())
}

#[test]
fn follow_up_actions_wait_and_cannot_overwrite_or_conflict() -> Result<()> {
    let mut session = open(true)?;
    let mut batch = Batch::default();
    batch.stage(
        &session.report,
        &parse("review --pair-linux 'Surface Mouse' 02:10:20:30:40:59")?.changes,
    )?;
    execute(&mut session, &mut batch, false, false, false)?;
    batch.stage(&session.report, &parse("review --add-linux 'Surface Mouse'")?.changes)?;
    assert!(batch.review(&session.report).is_err());
    batch.drop_at(&session.report, 2)?;
    assert!(batch.extras.pairings.is_empty());
    batch.drop_at(&session.report, 1)?;
    if crate::companion::bundled() {
        let folder = tempfile::tempdir()?;
        let exe = folder.path().join(crate::companion::FILE);
        batch.stage(&session.report, &[args::Change::Save(exe.clone())])?;
        execute(&mut session, &mut batch, false, false, true)?;
        assert!(!exe.exists());
        execute(&mut session, &mut batch, true, true, true)?;
        assert!(exe.is_file());
        batch.stage(&session.report, &[args::Change::Save(exe.clone())])?;
        assert!(batch.review(&session.report).is_err());
        assert!(session.report.undo.is_none());
    }
    Ok(())
}

#[test]
#[ignore = "run through a private terminal with scripts/check-cli.sh"]
fn interactive_session() -> Result<()> {
    ensure!(std::io::stdin().is_terminal(), "Run the terminal test script.");
    let mut session = open(true)?;
    let before = session.report.clone();
    super::shell::run(&mut session)?;
    ensure!(before == session.report, "The terminal test did not restore the complete session.");
    Ok(())
}

#[test]
fn new_devices_can_be_configured_in_the_batch_that_creates_them() -> Result<()> {
    let mut session = open(true)?;
    let before = session.report.clone();
    let mut batch = Batch::default();
    let cmd = parse(
        r#"review --set-linux "Surface Mouse" alias="Travel mouse"
        --set-windows "Bose SoundLink" name="Desk speaker"
        --add-linux "Surface Mouse" --add-windows "Bose SoundLink"
        --set-linux "Surface Mouse" wake=on --set-windows "Bose SoundLink" class=0x240414"#,
    )?;
    batch.stage(&before, &cmd.changes)?;
    assert_eq!(batch.len(), 6);
    batch.review(&before)?;
    assert_eq!(view::lines(&batch, &before)?.len(), 6);
    let mut partial = batch.clone();
    partial.drop_at(&session.report, 1)?;
    assert_eq!(partial.len(), 3);
    assert!(partial.plan.settings.iter().all(|e| e.target == ToWindows));
    partial.review(&before)?;
    let mut tampered = batch.plan.clone();
    tampered.actions.clear();
    assert!(before.review(&tampered).is_err());
    execute(&mut session, &mut batch, true, true, true)?;
    let linux = plan::resolve(&session.report, "Travel mouse", Some(ToLinux))?;
    let windows = plan::resolve(&session.report, "Desk speaker", Some(ToWindows))?;
    assert_eq!(session.report.device(linux, ToLinux)?.settings.values[&Setting::Wake], "true");
    assert_eq!(
        session.report.device(windows, ToWindows)?.settings.values[&Setting::Class],
        0x240414.to_string()
    );
    assert_eq!(view::undo_lines(session.report.undo.as_ref().unwrap()).len(), 2);
    undo(&mut session, true, true, true)?;
    assert_eq!(before, session.report);
    Ok(())
}

#[test]
fn bulk_sync_respects_exact_overrides_removals_and_address_moves_in_any_order() -> Result<()> {
    let session = open(true)?;
    for changes in [
        "review --all-to-windows --match 'MX Keys Mini' 'MX Keys Mini' --remove-linux 'MX Master 3S' --to-linux WH-1000XM5",
        "review --to-linux WH-1000XM5 --remove-linux 'MX Master 3S' --match 'MX Keys Mini' 'MX Keys Mini' --all-to-windows",
    ] {
        let mut batch = Batch::default();
        batch.stage(&session.report, &parse(changes)?.changes)?;
        batch.review(&session.report)?;
        assert_eq!(batch.len(), 4);
        for &link in &batch.plan.links {
            let target = if link.linux == plan::resolve(&session.report, "Keychron K2", None)? {
                ToWindows
            } else {
                ToLinux
            };
            assert_eq!(batch.plan.target(link), target);
        }
    }
    Ok(())
}

#[test]
fn configuration_is_portable_and_restores_only_reviewed_settings() -> Result<()> {
    use crate::configuration::Configuration;
    let mut session = open(true)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Keyway.json");
    let initial = session.report.clone();
    export(&initial, &path, "--json")?;
    let file = std::fs::read_to_string(&path)?;
    let doc: serde_json::Value = serde_json::from_str(&file)?;
    for system in ["linux", "windows"] {
        let rows = doc[system].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0]["adapter"], "02:10:20:30:40:50");
        assert_eq!(rows[0]["address"], "C2:B0:34:17:00:01");
        assert_eq!(rows[0]["settings"]["address-type"], "static");
        assert!(rows[0]["settings"].get("address").is_none());
    }
    for excluded in
        ["LTK", "IRK", "LinkKey", "passkey", "PIN", "backup", "undo", "facts", "identity", "ERand"]
    {
        assert!(!file.contains(excluded));
    }
    assert!(!file.contains("\"keys\"") && !file.contains(&"52".repeat(16)));
    assert_eq!(doc["version"], 1);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&path)?.permissions().mode() & 0o077, 0);
    assert!(export(&initial, &path, "").is_err());
    let mut batch = Batch::default();
    batch.stage(&initial, &parse("apply --set-windows WH-1000XM5 name=Studio --set-linux WH-1000XM5 alias=Desk --set-linux WH-1000XM5 wake=on")?.changes)?;
    session.sync(batch.plan)?;
    let mut restore = Batch::default();
    restore.stage(&session.report, &[args::Change::Import(path.clone())])?;
    assert_eq!(restore.plan.len(), 3);
    assert!(restore.plan.actions.is_empty() && restore.plan.links.is_empty() && restore.plan.mixed());
    let changed = session.report.clone();
    execute(&mut session, &mut restore, false, false, true)?;
    assert_eq!(session.report, changed);
    session.sync(restore.plan)?;
    assert_eq!(Configuration::capture(&session.report, false).len(), 12);
    assert_eq!(session.report.pairs, initial.pairs);
    session.undo()?;
    assert_eq!(session.report.pairs, changed.pairs);
    let single = dir.path().join("one.json");
    export(&initial, &single, "--os linux --device WH-1000XM5")?;
    let only = Configuration::load(&single)?;
    assert!(only.windows.is_empty() && only.linux.len() == 1 && only.linux[0].name == "WH-1000XM5");
    Ok(())
}

#[test]
fn configuration_files_reject_invalid_inputs_and_do_not_override_user_edits() -> Result<()> {
    use crate::configuration::Configuration;
    let report = open(true)?.report.clone();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("valid.json");
    Configuration::capture(&report, false).save(&path)?;
    let text = std::fs::read_to_string(&path)?;
    let invalid = dir.path().join("bad.json");
    for (key, replacement) in [
        (r#""version": 1"#, r#""version": 100"#),
        (r#""alias": null"#, r#""alias": "One", "alias": "Two""#),
        (r#""alias": null"#, r#""alias": "Desk\nFoo""#),
        (r#""alias": null"#, r#""pairing-key": "invalid""#),
        (r#""alias": null"#, r#""address": "C2:B0:34:17:00:77""#),
        (r#""address-type": "static""#, r#""address-type": null"#),
        ("C2:B0:34:17:00:01", "C2:B0:34:17:00:02"),
        ("02:10:20:30:40:50", "bad-address"),
    ] {
        assert!(text.contains(key), "{key}");
        std::fs::write(&invalid, text.replacen(key, replacement, 1))?;
        assert!(Configuration::load(&invalid).is_err(), "{key}");
    }
    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&path, &link)?;
    assert!(Configuration::load(&link).is_err());
    assert!(Configuration::capture(&report, false).save(&link).is_err());
    assert_eq!(std::fs::read_to_string(&path)?, text);
    assert!(Configuration::load(dir.path()).is_err());
    std::fs::File::create(&invalid)?.set_len(9 * 1024 * 1024)?;
    assert!(Configuration::load(&invalid).is_err());
    let mut batch = Batch::default();
    batch.stage(&report, &parse("review --set-linux 'MX Master 3S' alias=First")?.changes)?;
    let snapshot = batch.plan.clone();
    std::fs::write(&invalid, text.replacen(r#""alias": null"#, r#""alias": "Second""#, 1))?;
    assert!(batch.stage(&report, &[args::Change::Import(invalid)]).is_err());
    assert_eq!(batch.plan, snapshot);
    let mut locked = report;
    locked.read_only = Some("Locked".into());
    let restore = Configuration::load(&path)?.restore(&locked, &crate::Selection::default())?;
    assert_eq!((restore.skipped.len(), restore.unchanged), (6, 6));
    assert!(restore.plan.is_empty());
    Ok(())
}

#[test]
fn configuration_and_address_commands_have_strict_scope() -> Result<()> {
    for bad in [
        "export-config",
        "export-config test.json other.json",
        "list --os windows",
        "export-config x.json --os apple",
        "export-config y.json --yes",
        "export-config --to-linux x test.json",
        "review --set-linux Mouse address=invalid",
        "review --set-windows Mouse address-type=temporary",
        "apply --import-config",
        "list --import-config file.json",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let export = parse("export-config 'BT settings.json' --device 'MX Master 3S' --os linux")?;
    assert_eq!(export.os, Some(ToLinux));
    assert_eq!(export.device.as_deref(), Some("MX Master 3S"));
    assert!(export.read_only);
    let edits = parse("review --set-windows 'MX Master 3S' address=d21020304050")?;
    let mut batch = Batch::default();
    let report = open(true)?.report.clone();
    batch.stage(&report, &edits.changes)?;
    assert_eq!(batch.plan.settings[0].value.as_deref(), Some("D2:10:20:30:40:50"));
    Ok(())
}

#[test]
fn a_partial_configuration_matches_both_addresses_and_skips_different_transports() -> Result<()> {
    use crate::configuration::Configuration;
    let mut session = open(true)?;
    let before = session.report.clone();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("subset.keyway.json");
    let record = |adapter: &str, address: &str, transport: &str, settings: serde_json::Value| json!({"name":"Reused", "adapter":adapter, "address":address, "transport":transport, "settings":settings});
    let adapter = "02:10:20:30:40:50";
    let mouse = "C2:B0:34:17:00:01";
    let mut doc = json!({
        "format":"keyway.bluetooth", "version":1,
        "windows": [record(adapter, mouse, "Classic", json!({"friendly-name":"Wrong transport"}))],
        "linux":[
            record("02:10:20:30:40:51", mouse, "LowEnergy", json!({"alias":"Wrong adapter"})),
            record(adapter, "C2:B0:34:17:00:FF", "LowEnergy", json!({"alias":"Wrong device"})),
            record(adapter, mouse, "LowEnergy", json!({"alias":"Desk mouse"}))
        ]
    });
    std::fs::write(&path, serde_json::to_vec(&doc)?)?;
    let queue = crate::Selection::default();
    let restored = Configuration::load(&path)?.restore(&before, &queue)?;
    assert_eq!(restored.skipped.len(), 3);
    assert_eq!(restored.plan.len(), 1);
    let id = restored.plan.settings[0].id;
    assert_eq!(id.address.to_string(), mouse);
    assert_eq!(id.adapter.to_string(), adapter);
    let mut expected = before.device(id, ToLinux)?.settings.clone();
    expected.values.insert(Setting::Alias, "Desk mouse".into());
    session.sync(restored.plan)?;
    assert_eq!(session.report.device(id, ToLinux)?.settings, expected);
    session.undo()?;
    assert_eq!(session.report, before);
    // An unsupported null override must be rejected even when already unset.
    doc["linux"][2]["settings"] = json!({"friendly-name": null});
    std::fs::write(&path, serde_json::to_vec(&doc)?)?;
    assert!(Configuration::load(&path)?.restore(&before, &queue).is_err());
    Ok(())
}

#[test]
fn pairing_keys_stay_masked_until_asked_for_and_restore_from_a_file() -> Result<()> {
    use crate::configuration::Configuration;
    use std::os::unix::fs::PermissionsExt;
    for bad in ["settings --keys", "review --keys --to-linux Mouse", "undo --keys", "drives --keys"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let mut session = open(true)?;
    let initial = session.report.clone();
    let id = plan::resolve(&initial, "WH-1000XM5", None)?;
    let saved = initial.device(id, ToLinux)?;
    let ltk = saved.settings.values[&Setting::LongTermKey].clone();
    let hidden = view::device_json(saved, ToLinux, false).to_string();
    assert!(!hidden.contains(&ltk) && hidden.contains(r#""ltk""#) && hidden.contains("key-size"));
    assert_eq!(view::device_json(saved, ToLinux, true)["settings"]["ltk"], ltk.as_str());

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Keys.keyway.json");
    export(&initial, &path, "--keys")?;
    assert_eq!(std::fs::metadata(&path)?.permissions().mode() & 0o077, 0);
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    assert_eq!(doc["version"], 2);
    let headphones = &doc["linux"][1];
    assert_eq!(headphones["keys"]["ltk"], ltk.as_str());
    assert_eq!(headphones["keys"]["link-key-type"], "4");
    assert!(headphones["keys"]["local-csrk"].is_null() && headphones["settings"].get("ltk").is_none());
    assert!(doc["windows"][1]["keys"]["link-key"].is_string());

    // Edit keys from the command line. The review never repeats a whole key.
    let new = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
    let mut batch = Batch::default();
    batch.stage(
        &initial,
        &parse(&format!(
            "apply --set-linux WH-1000XM5 ltk={new} --reset-linux WH-1000XM5 irk
             --set-windows WH-1000XM5 link-key=0x{new} --remove-linux 'Bose SoundLink'
             --remove-windows 'Surface Mouse'"
        ))?
        .changes,
    )?;
    let rows = serde_json::to_string(&view::lines(&batch, &initial)?)?;
    assert!(!rows.contains(new) && !rows.contains(&ltk) && rows.contains("A1B2…8F90"));
    assert!(batch.stage(&initial, &parse("review --reset-linux WH-1000XM5 ltk")?.changes).is_err());
    assert!(batch.stage(&initial, &parse("review --to-linux WH-1000XM5")?.changes).is_ok());
    assert!(batch.review(&initial).unwrap_err().to_string().contains("before editing its keys"));
    batch.drop_at(&initial, 1)?;
    execute(&mut session, &mut batch, true, true, true)?;
    let edited = session.report.device(id, ToLinux)?;
    assert_eq!(edited.settings.values[&Setting::LongTermKey], new);
    assert!(!edited.settings.values.contains_key(&Setting::IdentityKey));
    assert_eq!(session.report.linux_only.len(), initial.linux_only.len() - 1);

    assert_eq!(session.report.windows_only.len(), initial.windows_only.len() - 1);

    // The file puts back the edited keys and rebuilds both removed pairings.
    let mut restore = Batch::default();
    restore.stage(&session.report, &[args::Change::Import(path.clone())])?;
    assert_eq!((restore.plan.settings.len(), restore.plan.creations.len()), (3, 2));
    let rows = view::lines(&restore, &session.report)?;
    let json = serde_json::to_value(&rows)?;
    assert_eq!((&json[0]["operation"], &json[0]["name"]), (&json!("create"), &json!("Surface Mouse")));
    assert_eq!((&json[1]["system"], &json[1]["name"]), (&json!("linux"), &json!("Bose SoundLink")));
    assert!(!json.to_string().contains(&ltk));
    let mut dropped = restore.clone();
    dropped.drop_at(&session.report, 1)?;
    assert!(dropped.plan.creations.len() == 1 && dropped.plan.settings.len() == 3);
    execute(&mut session, &mut restore, true, true, true)?;
    assert_eq!(session.report.pairs, initial.pairs);
    assert_eq!(session.report.linux_only, initial.linux_only);
    assert_eq!(session.report.windows_only, initial.windows_only);
    assert_eq!(view::undo_lines(session.report.undo.as_ref().unwrap()).len(), 5);
    let again = Configuration::load(&path)?.restore(&session.report, &crate::Selection::default())?;
    assert!(again.plan.is_empty() && again.skipped.is_empty());
    undo(&mut session, true, true, true)?;
    assert_eq!(session.report.linux_only.len(), initial.linux_only.len() - 1);

    // Without keys a file can only describe a pairing, never rebuild one.
    let plain = dir.path().join("Plain.keyway.json");
    export(&initial, &plain, "")?;
    let restore =
        Configuration::load(&plain)?.restore(&session.report, &crate::Selection::default())?;
    assert!(restore.plan.creations.is_empty());
    assert!(restore.skipped.values().any(|reason| *reason == "Missing"));
    let text = std::fs::read_to_string(&path)?;
    for (from, to) in [
        (r#""irk": ""#, r#""irk": "0000000000000000000000000000000"#),
        (r#""key-size": "16""#, r#""key-size": null"#),
        (r#""settings": {"#, r#""settings": {"ltk": "A1B2C3D4E5F60718293A4B5C6D7E8F90","#),
        (r#""keys": {"#, r#""keys": {"alias": "Desk","#),
    ] {
        assert!(text.contains(from), "{from}");
        std::fs::write(&plain, text.replacen(from, to, 1))?;
        assert!(Configuration::load(&plain).is_err(), "{from}");
    }
    Ok(())
}
