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
