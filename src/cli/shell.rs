use super::{Args, Batch, Command, Session, args::Change, execute, nearby, undo, view};
use crate::{Id, Report};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    io::{self, Write},
};

const GUIDE: &str = r#"Inspect     list    show DEVICE [--keys]    nearby DEVICE    settings
            export-config FILE.json [--os linux|windows] [--device DEVICE] [--keys]
Queue       sync linux|windows DEVICE|all    match WINDOWS LINUX
            import-config FILE.json
            add linux|windows DEVICE         remove linux|windows DEVICE
            set linux|windows DEVICE FIELD=VALUE
            reset linux|windows DEVICE FIELD
            pair DEVICE NEARBY_ADDRESS       save FILE.exe
            pair-pin DEVICE NEARBY_ADDRESS
            queue --to-linux DEVICE --set-linux DEVICE FIELD=VALUE ...
Edit        queue    drop NUMBER    clear
Finish      review    apply    undo    undo --apply    refresh    quit

Use @1 from list, an address or an exact name. Quote names with spaces.
Only apply and undo --apply ask for confirmation."#;

// Never reuse a shortcut for a different adapter or peer after a refresh.
// Resolve it to the full selector before calling the ordinary planner.
#[derive(Default)]
struct Shortcuts(Vec<Id>);

impl Shortcuts {
    fn number(&mut self, id: Id) -> usize {
        if let Some(index) = self.0.iter().position(|item| *item == id) {
            return index + 1;
        }
        self.0.push(id);
        self.0.len()
    }

    fn list(&mut self, report: &Report) {
        view::print_devices(report, |id| Some(self.number(id)));
    }

    fn selector(&self, value: &str) -> Result<String> {
        let Some(digits) =
            value.strip_prefix('@').filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        else {
            return Ok(value.to_owned());
        };
        let id = digits
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| self.0.get(i))
            .context("Unknown device number. Use list to see this session’s shortcuts.")?;
        Ok(format!("{}/{}", id.adapter, id.address))
    }

    fn expand(&self, changes: &mut [Change]) -> Result<()> {
        for change in changes {
            match change {
                Change::Match(windows, linux) => {
                    *windows = self.selector(windows)?;
                    *linux = self.selector(linux)?;
                }
                Change::Action(device, ..)
                | Change::Sync(device, ..)
                | Change::Set(device, ..)
                | Change::Pair(device, ..) => {
                    *device = self.selector(device)?;
                }
                Change::All(_) | Change::Save(_) | Change::Import(_) => {}
            }
        }
        Ok(())
    }
}

// The shell is a text shortcut for the option parser. It never runs commands.
fn additions(words: &[&str]) -> Result<Args> {
    let mut arguments = vec![OsString::from("review")];
    let (option, tail) = match words {
        ["queue", tail @ ..] => (String::new(), tail),
        ["match", tail @ ..] => ("--match".into(), tail),
        ["pair", tail @ ..] => ("--pair-linux".into(), tail),
        ["pair-pin", tail @ ..] => ("--pair-linux-pin".into(), tail),
        ["save", tail @ ..] => ("--save-windows".into(), tail),
        ["import-config", tail @ ..] => ("--import-config".into(), tail),
        ["sync", side @ ("linux" | "windows"), "all"] => (format!("--all-to-{side}"), &[][..]),
        [
            action @ ("sync" | "add" | "remove" | "set" | "reset"),
            side @ ("linux" | "windows"),
            tail @ ..,
        ] => {
            let verb = if *action == "sync" { "to" } else { action };
            (format!("--{verb}-{side}"), tail)
        }
        _ => bail!("Use help for commands. Choose linux or windows as the destination."),
    };
    if !option.is_empty() {
        arguments.push(option.into());
    }
    arguments.extend(tail.iter().map(OsString::from));
    let parsed = Args::parse(&arguments)?;
    ensure!(
        parsed.command == Command::Review
            && parsed.drive.is_none()
            && !parsed.read_only
            && !parsed.json
            && !parsed.verbatim,
        "Queue only changes here. Set session options when you open the shell."
    );
    Ok(parsed)
}

fn handle(
    session: &mut Session,
    batch: &mut Batch,
    devices: &mut Shortcuts,
    words: &[&str],
) -> Result<bool> {
    match words {
        [] => {}
        ["quit"] | ["exit"] => return Ok(false),
        ["help"] | ["?"] => println!("{GUIDE}"),
        ["list"] => devices.list(&session.report),
        ["settings"] => view::settings(false),
        ["export-config", ..] => {
            let args = Args::parse(&words.iter().map(OsString::from).collect::<Vec<_>>())?;
            ensure!(
                args.command == Command::ExportConfig
                    && args.drive.is_none()
                    && !args.verbatim
                    && !args.json,
                "Use export-config FILE.json [--os linux|windows] [--device DEVICE] [--keys]."
            );
            let device = args.device.as_deref().map(|s| devices.selector(s)).transpose()?;
            let file = args.export_file.as_deref().unwrap();
            super::export_config(&session.report, file, &args, device.as_deref())?;
        }
        ["show", selector] | ["show", selector, "--keys"] | ["show", "--keys", selector] => {
            let keys = words.len() == 3;
            view::show(&session.report, &devices.selector(selector)?, false, keys)?
        }
        ["nearby", selector] => nearby(&session.report, &devices.selector(selector)?, false)?,
        ["queue"] => view::print_lines(&view::lines(batch, &session.report)?, false, false),
        ["drop", row] => {
            let before = batch.len();
            batch
                .drop_at(&session.report, row.parse().context("Use drop followed by a row number.")?)?;
            let removed = before - batch.len();
            if removed > 1 {
                println!("Removed {removed} linked changes. Use queue to see the remaining rows.");
            }
        }
        ["clear"] => *batch = Batch::default(),
        ["refresh"] => {
            ensure!(batch.len() == 0, "Apply or clear your queue before refreshing.");
            session.refresh()?;
            devices.list(&session.report);
        }
        ["review"] | ["apply"] => execute(session, batch, words[0] == "apply", false, false)?,
        ["undo"] | ["undo", "--apply"] => {
            ensure!(batch.len() == 0, "Apply or clear your queue before undo.");
            undo(session, words.len() == 2, false, false)?;
        }
        _ => {
            let mut args = additions(words)?;
            devices.expand(&mut args.changes)?;
            batch.stage(&session.report, &args.changes)?;
        }
    }
    Ok(true)
}

pub(super) fn run(session: &mut Session) -> Result<()> {
    let mut batch = Batch::default();
    let mut devices = Shortcuts::default();
    devices.list(&session.report);
    println!("\nUse a device number like @1 or an exact name. Type help for commands.");
    println!("Queue changes, then review and apply. Quit discards the queue.");
    loop {
        print!("\nbks [{}] › ", batch.len());
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let Some(tokens) = shlex::split(&line) else {
            eprintln!("Close both quotes around a device name or value.");
            continue;
        };
        let words: Vec<_> = tokens.iter().map(String::as_str).collect();
        match handle(session, &mut batch, &mut devices, &words) {
            Ok(false) => break,
            Err(e) if session.is_closed() => return Err(e),
            Err(e) => eprintln!("{e:#}"),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_numbers_survive_reordering_and_apply_only_to_selectors() -> Result<()> {
        let mut devices = Shortcuts::default();
        let id = Id {
            adapter: "02:10:20:30:40:50".parse().unwrap(),
            address: "C2:B0:34:17:00:01".parse().unwrap(),
        };
        let other = Id { adapter: "02:10:20:30:40:51".parse().unwrap(), ..id };
        assert_eq!(devices.number(id), 1);
        assert_eq!(devices.number(other), 2);
        assert_eq!(devices.number(other), 2);
        assert_eq!(devices.number(id), 1);
        assert_eq!(devices.selector("@1")?, "02:10:20:30:40:50/C2:B0:34:17:00:01");
        assert_eq!(devices.selector("@audio")?, "@audio");
        for number in ["@0", "@3", "@18446744073709551616"] {
            assert!(devices.selector(number).is_err());
        }
        let mut args = additions(&["queue", "--match", "@2", "@1", "--set-linux", "@1", "alias=@2"])?;
        devices.expand(&mut args.changes)?;
        let [Change::Match(w, l), Change::Set(target, _, _, Some(alias))] = &args.changes[..] else {
            panic!()
        };
        assert_eq!(w, "02:10:20:30:40:51/C2:B0:34:17:00:01");
        assert_eq!(l, &devices.selector("@1")?);
        assert_eq!(target, l);
        assert_eq!(alias, "@2");
        Ok(())
    }

    #[test]
    fn short_commands_never_execute_or_change_drives() {
        for words in [
            &["sync", "linux", "all"][..],
            &["set", "windows", "Audio", "name=Stereo"],
            &["match", "A", "B"],
            &["queue", "--to-linux", "A", "--add-windows", "B"],
        ] {
            assert_eq!(additions(words).unwrap().command, Command::Review);
        }
        for words in [
            &["set", "linux", "Audio"][..],
            &["queue", "--drive", "/bad", "--to-linux", "B"],
            &["queue", "--yes"],
            &["apply", "--yes"],
        ] {
            assert!(additions(words).is_err());
        }
    }
}
