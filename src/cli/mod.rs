//! The CLI is another unprivileged client of the same review and worker protocol.
mod args;
mod plan;
mod shell;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    Direction, Opening, Report, Session,
    discovery::{self, Source},
    radio,
    session::format_unlock,
};
use anyhow::{Context, Result, bail, ensure};
pub use args::HELP;
use args::{Args, Command};
use plan::Batch;
use serde_json::json;
use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
    path::Path,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub fn handles(args: &[OsString]) -> bool {
    args.len() > 1
        || args.first().is_some_and(|s| {
            s.as_encoded_bytes().starts_with(b"-") || s.to_str().is_some_and(args::is_command)
        })
}

fn source(path: Option<&Path>) -> Result<Source> {
    if let Some(path) = path {
        if path.is_file() || path.is_dir() {
            return Source::from_path(path);
        }
        return discovery::list()?
            .into_iter()
            .find(|s| matches!(s, Source::Volume{device,..} if path == device))
            .context("Choose an existing folder, SYSTEM file or a volume shown by drives.");
    }
    let mut sources = discovery::list()?;
    ensure!(
        sources.len() <= 1,
        "Multiple Windows drives found. Run drives and select one with --drive PATH."
    );
    sources
        .pop()
        .context("No Windows drive found. Use --drive PATH to select a Windows folder or SYSTEM file.")
}

fn connect(args: &Args) -> Result<Session> {
    ensure!(!rustix::process::geteuid().is_root(), "Start Keyway as your regular user.");
    let source = source(args.drive.as_deref())?;
    let terminal = io::stdin().is_terminal();
    let mut state = Session::connect_with_agent(&source, !args.read_only, terminal)?;
    loop {
        match state {
            Opening::Ready(session) => return Ok(session),
            Opening::Unlock(challenge) => {
                ensure!(terminal, "Unlock this BitLocker drive in an interactive terminal first.");
                if challenge.retry {
                    eprintln!("The drive is still locked. Check your password or recovery key.");
                }
                let value =
                    Zeroizing::new(rpassword::prompt_password("BitLocker password or recovery key  ")?);
                state = challenge.unlock(format_unlock(value, args.verbatim))?;
            }
        }
    }
}

fn nearby(report: &Report, selector: &str, machine: bool) -> Result<()> {
    let id = plan::resolve(report, selector, Some(Direction::ToWindows))?;
    let device =
        report.windows_only.iter().find(|d| d.id == id).context("Choose a Windows-only device.")?;
    if !machine {
        eprintln!("Looking for nearby devices for 8 seconds. Keep the accessory in pairing mode.");
    }
    let (_search, events) = radio::Search::start(device.clone())?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut found = Vec::new();
    while Instant::now() < deadline {
        match events.try_recv() {
            Ok(radio::Event::Results(items)) => found = items,
            Ok(radio::Event::Ended(message)) => bail!("{message}"),
            Err(async_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(100)),
            _ => bail!("Bluetooth search stopped."),
        }
    }
    let peers = found
        .iter()
        .map(|d| json!({"name":d.name,"address":d.address.to_string(),"same_name":d.same_name}))
        .collect::<Vec<_>>();
    view::output(machine, json!({"nearby":peers}), || {
        for d in &found {
            println!("{}   {}{}", d.address, d.name, if d.same_name { "  ·  same name" } else { "" });
        }
        if found.is_empty() {
            println!("No nearby accessories found. Check pairing mode and try again.");
        }
    });
    Ok(())
}

fn confirm(yes: bool, machine: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    ensure!(
        !machine && io::stdin().is_terminal() && io::stdout().is_terminal(),
        "Review the changes first. Non-interactive apply requires --yes."
    );
    io::stdout().flush()?;
    eprint!("Type apply to confirm, or press Enter to cancel  ");
    io::stderr().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    ensure!(line.trim() == "apply", "Cancelled. No changes applied.");
    Ok(())
}

fn standalone_export(opts: &Args, path: &Path) -> Result<()> {
    // A user-owned file needs neither a Windows drive nor the privileged worker.
    let report = Report::default();
    let mut batch = Batch::default();
    batch.stage(&report, &opts.changes)?;
    batch.review(&report)?;
    let rows = view::lines(&batch, &report)?;
    if opts.command == Command::Review || !opts.json {
        view::print_lines(&rows, false, opts.json);
    }
    if opts.command == Command::Apply {
        confirm(opts.yes, opts.json)?;
        crate::companion::save_companion(path)?;
        let done = crate::tasks::Outcome { exported: true, ..Default::default() };
        view::done(&done, &rows, opts.json);
    }
    Ok(())
}

fn export_config(report: &Report, path: &Path, opts: &Args, device: Option<&str>) -> Result<()> {
    let os = opts.os;
    let id = device.map(|s| plan::resolve(report, s, os)).transpose()?;
    let mut config = crate::configuration::Configuration::capture(report, opts.keys);
    config.retain(|side, peer| os.is_none_or(|target| side == target) && id.is_none_or(|v| v == peer));
    config.save(path)?;
    let windows = config.windows.len();
    let linux = config.linux.len();
    let keys = config.has_keys();
    view::output(opts.json, json!({"file":path,"windows":windows,"linux":linux,"keys":keys}), || {
        println!("{windows} Windows · {linux} Linux · {}", path.display());
    });
    if keys {
        eprintln!(
            "This file contains pairing keys. Anyone who reads it can impersonate these devices."
        );
    }
    Ok(())
}

fn execute(
    session: &mut Session,
    batch: &mut Batch,
    apply: bool,
    yes: bool,
    machine: bool,
) -> Result<()> {
    batch.review(&session.report)?;
    let rows = view::lines(batch, &session.report)?;
    if !apply || !machine {
        view::print_lines(&rows, false, machine);
    }
    if !apply {
        return Ok(());
    }
    if batch.extras.pairings.iter().any(|p| p.manual_pin) {
        ensure!(
            !machine && io::stdin().is_terminal(),
            "Enter pairing codes in an interactive terminal."
        );
    }
    confirm(yes, machine)?;
    let outcome = batch.extras.apply(session, batch.plan.clone(), |request| {
        let prompt = format!(
            "{} · {} · {} ({})  ",
            request.name,
            request.peer,
            if request.numeric { "Passkey" } else { "PIN" },
            request.hint()
        );
        if let Ok(text) = rpassword::prompt_password(prompt) {
            request.respond(Zeroizing::new(text));
        }
    })?;
    // Live pairing and exporting a file can fail after the stores have been
    // committed. The same queue must never run a second time on retry.
    *batch = Batch::default();
    view::done(&outcome, &rows, machine);
    ensure!(
        outcome.errors.is_empty(),
        "Some follow-up actions failed. Check the result before retrying."
    );
    Ok(())
}

fn undo(session: &mut Session, apply: bool, yes: bool, machine: bool) -> Result<()> {
    let history = session
        .report
        .undo
        .as_ref()
        .context("No matching backup is available for this drive and access mode.")?;
    let rows = view::undo_lines(history);
    if !apply || !machine {
        view::print_lines(&rows, true, machine);
    }
    if !apply {
        return Ok(());
    }
    confirm(yes, machine)?;
    let receipt = session.undo()?;
    view::output(machine, json!({"restored":receipt,"changes":rows}), || {
        println!("Restored and verified. Backup  {}", receipt.backup);
        if let Some(message) = receipt.warning {
            eprintln!("{message}");
        }
    });
    Ok(())
}

pub fn run(arguments: &[OsString]) -> Result<()> {
    let opts = Args::parse(arguments)?;
    use Command::*;
    match opts.command {
        Help => println!("{HELP}"),
        Settings => view::settings(opts.json),
        Drives => view::drives(&discovery::list()?, opts.json),
        Shell if !io::stdin().is_terminal() || !io::stdout().is_terminal() => {
            bail!("Open shell in a terminal. Use review or apply for scripts.")
        }
        Apply | Undo
            if !opts.yes
                && (opts.command == Apply || opts.restore)
                && (opts.json || !io::stdin().is_terminal() || !io::stdout().is_terminal()) =>
        {
            bail!("Review the changes first. Non-interactive apply requires --yes.")
        }
        command => {
            if let [args::Change::Save(path)] = opts.changes.as_slice() {
                return standalone_export(&opts, path);
            }
            let mut session = connect(&opts)?;
            match command {
                List => view::list(&session.report, opts.json, opts.keys),
                Show => {
                    let device = opts.device.as_deref().unwrap();
                    view::show(&session.report, device, opts.json, opts.keys)?
                }
                ExportConfig => export_config(
                    &session.report,
                    opts.export_file.as_deref().unwrap(),
                    &opts,
                    opts.device.as_deref(),
                )?,
                Nearby => nearby(&session.report, opts.device.as_deref().unwrap(), opts.json)?,
                Shell => shell::run(&mut session)?,
                Review | Apply => {
                    let mut batch = Batch::default();
                    batch.stage(&session.report, &opts.changes)?;
                    execute(&mut session, &mut batch, command == Apply, opts.yes, opts.json)?;
                }
                Undo => undo(&mut session, opts.restore, opts.yes, opts.json)?,
                _ => unreachable!(),
            }
        }
    }
    Ok(())
}
