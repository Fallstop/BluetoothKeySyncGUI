use crate::{
    Address,
    Direction::{self, ToLinux, ToWindows},
    Operation::{self, Add, Remove},
    Setting,
};
use anyhow::{Context, Result, bail, ensure};
use std::{ffi::OsString, path::PathBuf};

pub const HELP: &str = r#"Keyway

  bluetooth-key-sync [PATH]             Open the desktop, a Windows volume or settings file
  bluetooth-key-sync COMMAND [OPTIONS]

Inspect
  drives                                Find Windows drives and SYSTEM files
  list                                  Compare devices on the two systems
  show DEVICE [--keys]                  Inspect both records and editable settings
  settings                              List setting names and accepted values
  export-config FILE.json               Save both systems’ settings
    [--os linux|windows] [--device DEVICE] [--keys]
  nearby DEVICE                         Scan for a Windows accessory in pairing mode
  --check [PATH]                        Check local support or count Windows pairings

Change
  shell                                 Keep one session open and build a queue
  review CHANGES                        Show exactly what would change
  apply CHANGES                         Review and confirm one batch
  undo [--apply]                        Preview the last backup or confirm restore

Changes can be combined in any order
  --to-linux DEVICE                     Keep Windows, update Linux
  --to-windows DEVICE                   Keep Linux, update Windows
  --all-to-linux | --all-to-windows     Sync every eligible exact match
  --match WINDOWS LINUX                 Confirm a suggested address move to Linux
  --add-linux DEVICE                    Copy a Windows pairing to Linux
  --add-windows DEVICE                  Copy a Linux pairing to Windows
  --remove-linux DEVICE                 Forget only the Linux pairing
  --remove-windows DEVICE               Forget only the Windows pairing
  --set-linux DEVICE FIELD=VALUE        Edit a Linux preference or pairing key
  --set-windows DEVICE FIELD=VALUE      Edit the Windows cache or a pairing key
  --reset-linux DEVICE FIELD            Remove a saved override or optional key
  --reset-windows DEVICE FIELD          Remove a cached field or optional key
  --pair-linux DEVICE NEARBY_ADDRESS    Request live pairing after saved changes
  --pair-linux-pin DEVICE ADDRESS       Prompt for a PIN if the device asks
  --save-windows FILE.exe               Save the Windows pairing app
  --import-config FILE.json             Restore settings and keys on matching records,
                                        and create missing pairings the file has keys for

Options
  -d, --drive PATH                      Mounted folder, SYSTEM file or listed volume
  --read-only                           Disallow Windows writes
  --json                                Machine-readable output
  --keys                                Print or export full pairing keys (list, show, export-config)
  -y, --yes                             Confirm apply or undo --apply without a prompt
  --verbatim-password                   Treat a 48-digit password literally
  -h, --help                            Show this guide
  -V, --version                         Show the version

DEVICE is an exact name, MAC address or ADAPTER/MAC. Quote names with spaces.
A single detected drive is selected automatically. Unlock prompts use the terminal.
Pairing keys are shown as a short fingerprint unless --keys is given. A file exported
with --keys can unlock these devices. Keep it private.

Examples
  bluetooth-key-sync list --json
  bluetooth-key-sync review --add-linux "Mouse" --to-windows "Keyboard"
  bluetooth-key-sync apply --set-linux "Mouse" alias="Desk mouse" --set-linux "Mouse" wake=on
  bluetooth-key-sync shell --drive /dev/nvme0n1p3"#;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    #[default]
    Help,
    Drives,
    List,
    Show,
    Settings,
    ExportConfig,
    Nearby,
    Shell,
    Review,
    Apply,
    Undo,
}

#[derive(Debug, Clone)]
pub(super) enum Change {
    Sync(String, Direction),
    All(Direction),
    Action(String, Direction, Operation),
    Match(String, String),
    Set(String, Direction, Setting, Option<String>),
    Pair(String, Address, bool),
    Save(PathBuf),
    Import(PathBuf),
}
#[derive(Default, Debug)]
pub(super) struct Args {
    pub command: Command,
    pub drive: Option<PathBuf>,
    pub device: Option<String>,
    pub export_file: Option<PathBuf>,
    pub os: Option<Direction>,
    pub changes: Vec<Change>,
    pub read_only: bool,
    pub json: bool,
    pub keys: bool,
    pub yes: bool,
    pub restore: bool,
    pub verbatim: bool,
}

pub(super) fn is_command(s: &str) -> bool {
    matches!(
        s,
        "help"
            | "drives"
            | "list"
            | "show"
            | "settings"
            | "export-config"
            | "nearby"
            | "shell"
            | "review"
            | "apply"
            | "undo"
    )
}

impl Args {
    pub fn parse(args: &[OsString]) -> Result<Self> {
        let mut options = Self::default();
        let mut command = None;
        let mut input = args.iter();
        while let Some(arg) = input.next() {
            let s = arg.to_str().context("Use UTF-8 for command names and device selectors.")?;
            let mut next = || {
                input
                    .next()
                    .filter(|v| !v.is_empty() && !v.as_encoded_bytes().starts_with(b"--"))
                    .with_context(|| format!("Missing value after {s}."))
            };
            let mut text =
                || next()?.to_str().map(str::to_owned).context("Use UTF-8 for the device or value.");
            let target = if s.ends_with("-linux") { ToLinux } else { ToWindows };
            let change = match s {
                "-h" | "--help" | "help" => return Ok(Self::default()),
                "-d" | "--drive" => {
                    ensure!(options.drive.is_none(), "Choose a single Windows drive.");
                    options.drive = Some(next()?.into());
                    continue;
                }
                "--read-only" => {
                    options.read_only = true;
                    continue;
                }
                "--os" => {
                    ensure!(options.os.is_none(), "Choose one system or omit --os for both.");
                    options.os = Some(match text()?.as_str() {
                        "windows" => ToWindows,
                        "linux" => ToLinux,
                        _ => bail!("Choose linux or windows."),
                    });
                    continue;
                }
                "--device" if command == Some(Command::ExportConfig) => {
                    ensure!(options.device.is_none(), "Choose one device or omit --device for all.");
                    options.device = Some(text()?);
                    continue;
                }
                "--verbatim-password" => {
                    options.verbatim = true;
                    continue;
                }
                "--json" => {
                    options.json = true;
                    continue;
                }
                "--keys" => {
                    options.keys = true;
                    continue;
                }
                "--yes" | "-y" => {
                    options.yes = true;
                    continue;
                }
                "--apply" => {
                    options.restore = true;
                    continue;
                }
                "--to-linux" | "--to-windows" => Change::Sync(text()?, target),
                "--all-to-linux" | "--all-to-windows" => Change::All(target),
                "--add-linux" | "--add-windows" => Change::Action(text()?, target, Add),
                "--remove-linux" | "--remove-windows" => Change::Action(text()?, target, Remove),
                "--match" => Change::Match(text()?, text()?),
                "--pair-linux" | "--pair-linux-pin" => Change::Pair(
                    text()?,
                    text()?
                        .parse()
                        .map_err(|()| anyhow::anyhow!("Provide the nearby Bluetooth address."))?,
                    s == "--pair-linux-pin",
                ),
                "--save-windows" => Change::Save(next()?.into()),
                "--import-config" => Change::Import(next()?.into()),
                "--set-linux" | "--set-windows" | "--reset-linux" | "--reset-windows" => {
                    let selector = text()?;
                    let raw = text()?;
                    let (field, value) = if s.starts_with("--reset-") {
                        (Setting::parse(&raw)?, None)
                    } else {
                        let (name, value) =
                            raw.split_once('=').context("Use FIELD=VALUE, for example wake=on.")?;
                        let field = Setting::parse(name)?;
                        (field, Some(field.normalize(value)?))
                    };
                    Change::Set(selector, target, field, value)
                }
                _ if s.starts_with('-') => bail!("Unknown option. Use --help for the command list."),
                _ if command.is_none() => {
                    command = Some(match s {
                        "drives" => Command::Drives,
                        "list" => Command::List,
                        "show" => Command::Show,
                        "settings" => Command::Settings,
                        "export-config" => Command::ExportConfig,
                        "nearby" => Command::Nearby,
                        "shell" => Command::Shell,
                        "review" => Command::Review,
                        "apply" => Command::Apply,
                        "undo" => Command::Undo,
                        _ => bail!("Unknown command. Use --help for the command list."),
                    });
                    continue;
                }
                _ if command == Some(Command::ExportConfig) && options.export_file.is_none() => {
                    options.export_file = Some(arg.into());
                    continue;
                }
                _ if matches!(command, Some(Command::Show | Command::Nearby))
                    && options.device.is_none() =>
                {
                    options.device = Some(s.into());
                    continue;
                }
                _ => bail!("Unexpected argument. Use --help for examples."),
            };
            options.changes.push(change);
        }
        options.command = command.context("Choose a command. Use --help for examples.")?;
        use Command::*;
        ensure!(
            options.os.is_none() || options.command == ExportConfig,
            "Use --os with export-config."
        );
        if options.command == ExportConfig {
            ensure!(options.export_file.is_some(), "Choose a .json file for the export.");
            options.read_only = true;
        }
        ensure!(
            !options.keys || matches!(options.command, List | Show | ExportConfig),
            "Use --keys with list, show or export-config."
        );
        ensure!(!options.restore || options.command == Undo, "Use --apply only with undo.");
        ensure!(
            !options.yes || options.command == Apply || options.restore,
            "--yes needs apply or undo --apply."
        );
        ensure!(
            !matches!(options.command, Show | Nearby) || options.device.is_some(),
            "Choose a device by name or address."
        );
        ensure!(
            options.changes.is_empty() || matches!(options.command, Apply | Review),
            "Use review or apply with changes."
        );
        ensure!(
            !matches!(options.command, Apply | Review) || !options.changes.is_empty(),
            "Add at least one change. See --help."
        );
        ensure!(
            options.command != Shell || !options.json,
            "Use list, show, review or apply with --json."
        );
        ensure!(
            !matches!(options.command, Settings | Drives)
                || options.drive.is_none() && !options.read_only && !options.verbatim,
            "This command does not take drive options."
        );
        Ok(options)
    }
}
