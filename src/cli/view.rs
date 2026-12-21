use super::plan::{Batch, resolve};
use crate::{
    Control, Device,
    Direction::{self, ToLinux, ToWindows},
    History, Id, Operation, Report, Setting, SettingEdit,
    discovery::Source,
    tasks::Outcome,
};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};

pub(super) fn output(machine: bool, data: Value, human: impl FnOnce()) {
    if machine {
        println!("{data}");
    } else {
        human();
    }
}

fn side(target: Direction) -> &'static str {
    if target == ToLinux { "linux" } else { "windows" }
}

fn path_text(text: &str) -> String {
    text.chars().flat_map(char::escape_debug).collect()
}

pub(super) fn drives(sources: &[Source], machine: bool) {
    let data = sources
        .iter()
        .map(|s| {
            json!({"name":s.title(),"path":s.location(),
        "locked":s.locked(),"supports_updates":s.supports_updates()})
        })
        .collect::<Vec<_>>();
    output(machine, json!({"drives":data}), || {
        if sources.is_empty() {
            println!("No Windows drives found. Pass --drive PATH to select a folder or SYSTEM file.");
        }
        for source in sources {
            let state = if source.locked() {
                "BitLocker"
            } else if source.supports_updates() {
                "Windows"
            } else {
                "Read-only"
            };
            println!(
                "{state:<12} {:<27} {}",
                crate::clean_name(&source.title()),
                path_text(&source.location())
            );
        }
    });
}

fn setting_type(field: Setting) -> String {
    match field.control() {
        Control::Text => "text".into(),
        Control::Switch => "on | off".into(),
        Control::Choice(choices) => choices.iter().map(|(v, _)| *v).collect::<Vec<_>>().join(" | "),
        Control::Number(low, high) => format!("{low}–{high}"),
        Control::Key => "32 hex digits".into(),
    }
}
pub(super) fn settings(machine: bool) {
    let data = Setting::ALL
        .into_iter()
        .map(|field| {
            json!({"key":field.key(),"label":field.label(),
        "input":setting_type(field),"description":field.hint()})
        })
        .collect::<Vec<_>>();
    output(machine, json!({"settings":data}), || {
        println!("{:<19} {:<13} Meaning", "Field", "Input");
        for field in Setting::ALL {
            let input = setting_type(field);
            if input.chars().count() > 13 {
                println!("{:<19} {input}", field.key());
                println!("{:33} {}", "", field.hint());
            } else {
                println!("{:<19} {input:<13} {}", field.key(), field.hint());
            }
        }
        println!("\nUse show DEVICE for each system’s fields. Numbers accept decimal or 0x hex.");
    });
}

/// Without `keys`, the 128-bit values stay out of the output entirely.
pub(super) fn device_json(device: &Device, target: Direction, keys: bool) -> Value {
    let fields: Vec<_> = Setting::ALL.into_iter().filter(|k| k.supports(target, device)).collect();
    let mut device = device.clone();
    device.settings.values.retain(|field, _| keys || !field.is_secret());
    let device = &device;
    json!({"adapter":device.id.adapter.to_string(),"address":device.id.address.to_string(),
        "selector":format!("{}/{}",device.id.adapter,device.id.address),"system":side(target),
        "name":device.label(),"transport":device.transport.label(),"problem":device.problem,
        "import_issue":device.import_issue,"settings":device.settings.values,"fields":fields,
        "settings_issue":device.settings.unavailable,"details":device.settings.facts})
}

pub(super) fn list(report: &Report, machine: bool, keys: bool) {
    if !machine {
        return print_devices(report, |_| None);
    }
    let device_json = |device: &Device, target| device_json(device, target, keys);
    let pair_json = |p: &crate::Pair| {
        json!({"windows":device_json(&p.windows,ToWindows),
        "linux":device_json(&p.linux,ToLinux),"changes":p.changes,"blocked":p.blocked,
        "partial":p.partial,"same_identity":p.same_identity})
    };
    let data = json!({"pairs":report.pairs.iter().map(pair_json).collect::<Vec<_>>(),
        "suggestions":report.suggestions.iter().map(pair_json).collect::<Vec<_>>(),
        "windows_only":report.windows_only.iter().map(|d|device_json(d,ToWindows)).collect::<Vec<_>>(),
        "linux_only":report.linux_only.iter().map(|d|device_json(d,ToLinux)).collect::<Vec<_>>(),
        "read_only":report.read_only,"skipped":report.skipped,"undo_available":report.undo.is_some()});
    println!("{data}");
}

pub(super) fn print_devices(report: &Report, mut number: impl FnMut(Id) -> Option<usize>) {
    let mut print = |d: &Device, status: &str| {
        let shortcut = number(d.id).map(|n| format!("@{n:<3} ")).unwrap_or_default();
        println!("{shortcut}{status:<16} {}/{}  {}", d.id.adapter, d.id.address, d.label());
    };
    for pair in &report.pairs {
        let label = if pair.blocked.is_some() {
            "Check pairing"
        } else if pair.changes.is_empty() {
            if pair.partial { "Shared match" } else { "In sync" }
        } else {
            "Different"
        };
        print(&pair.linux, label);
    }
    for (items, label) in [(&report.windows_only, "Windows only"), (&report.linux_only, "Linux only")] {
        for item in items {
            print(item, label);
        }
    }
    if report.pairs.is_empty() && report.windows_only.is_empty() && report.linux_only.is_empty() {
        println!("No saved devices found.");
    }
    for pair in &report.suggestions {
        let endpoints = match (number(pair.windows.id), number(pair.linux.id)) {
            (Some(windows), Some(linux)) => format!("match @{windows} @{linux}"),
            _ => format!("{} → {}", pair.linux.id.address, pair.windows.id.address),
        };
        println!(
            "Check match      {endpoints}  {}  ({})",
            pair.label(),
            if pair.same_identity { "same saved identity" } else { "name only" }
        );
    }
    if report.skipped > 0 {
        println!("Skipped {} unreadable devices.", report.skipped);
    }
    if report.read_only.is_some() {
        println!("Windows is open read-only.");
    }
}

pub(super) fn show(report: &Report, selector: &str, machine: bool, keys: bool) -> Result<()> {
    let id = resolve(report, selector, None)?;
    let device_json = |device: &Device, target| device_json(device, target, keys);
    let entries: Vec<_> = [ToWindows, ToLinux]
        .into_iter()
        .filter_map(|os| report.device(id, os).ok().map(|d| (os, d)))
        .collect();
    let additions: Vec<_> =
        report.additions.iter().filter(|(_, d)| d.id == id).map(|(os, d)| (*os, d)).collect();
    let data = json!({"additions":additions.iter().map(|&(os,d)|device_json(d,os)).collect::<Vec<_>>(),
        "records":entries.iter().map(|&(os,d)|device_json(d,os)).collect::<Vec<_>>(),
        "read_only":report.read_only});
    output(machine, data, || {
        for (os, d) in entries.into_iter().chain(additions) {
            if report.device(id, os).is_err() {
                println!("Defaults if added to {}", os.target());
            }
            println!(
                "{}   {}  ·  {}\n  {}/{}",
                os.target(),
                d.label(),
                d.transport.label(),
                id.adapter,
                id.address
            );
            for message in [&d.problem, &d.import_issue, &d.settings.unavailable].into_iter().flatten()
            {
                println!("  {message}");
            }
            for k in Setting::ALL.into_iter().filter(|k| k.supports(os, d)) {
                let saved = d.settings.values.get(&k).map(String::as_str);
                let value = match saved {
                    Some(key) if keys && k.is_secret() => key.to_owned(),
                    _ => k.display(saved),
                };
                println!("  {:<21} {value}", k.key());
            }
            if !d.settings.facts.is_empty() {
                println!("  Pairing details");
            }
            for (key, value) in &d.settings.facts {
                println!("    {key:<19} {value}");
            }
            println!();
        }
    });
    Ok(())
}

#[derive(Serialize, Debug)]
pub(super) struct Line {
    operation: &'static str,
    system: &'static str,
    name: String,
    selector: String,
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<Setting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    values: Option<[Option<String>; 2]>,
}

fn line(op: &'static str, target: Direction, id: Id, name: String, detail: String) -> Line {
    Line {
        operation: op,
        system: side(target),
        name,
        selector: format!("{}/{}", id.adapter, id.address),
        detail,
        field: None,
        values: None,
    }
}
fn preference(device: &Device, edit: &SettingEdit, undo: bool) -> Line {
    let key = edit.field;
    let mut values = [device.settings.values.get(&key).cloned(), edit.value.clone()];
    if undo {
        values.reverse();
    }
    let detail = format!(
        "{}   {} → {}",
        key.key(),
        key.display(values[0].as_deref()),
        key.display(values[1].as_deref())
    );
    let mut row = line("set", edit.target, edit.id, device.label(), detail);
    row.field = Some(key);
    // A review names a key by its fingerprint. `show --keys` prints all of it.
    row.values = Some(if key.is_secret() {
        values.map(|value| value.map(|v| key.display(Some(&v))))
    } else {
        values
    });
    row
}

pub(super) fn lines(batch: &Batch, report: &Report) -> Result<Vec<Line>> {
    let mut rows = vec![];
    for &link in &batch.plan.links {
        let pair = report
            .pairs
            .iter()
            .chain(&report.suggestions)
            .find(|p| p.link() == link)
            .context("A selected pair is missing.")?;
        let target = batch.plan.target(link);
        let (op, detail) = if link.moves_address() {
            (
                "match",
                format!(
                    "{} → {} · {}",
                    link.linux.address,
                    link.windows.address,
                    if pair.same_identity {
                        "same saved identity"
                    } else {
                        "name only, verify the device"
                    }
                ),
            )
        } else {
            ("sync", pair.changes.iter().map(|c| c.label()).collect::<Vec<_>>().join(", "))
        };
        rows.push(line(
            op,
            target,
            if target == ToLinux { link.linux } else { link.windows },
            pair.label(),
            detail,
        ));
    }
    for &action in &batch.plan.actions {
        let device = report.action_device(action)?;
        rows.push(line(
            if action.operation == Operation::Add { "add" } else { "remove" },
            action.target,
            action.id,
            device.label(),
            device.transport.label().into(),
        ));
    }
    for creation in &batch.plan.creations {
        let device = creation.device();
        rows.push(line(
            "create",
            creation.target,
            creation.id,
            device.label(),
            format!("{} · from the imported file", device.transport.label()),
        ));
    }
    for edit in &batch.plan.settings {
        rows.push(preference(report.editable(&batch.plan, edit.id, edit.target)?, edit, false));
    }
    for pair in &batch.extras.pairings {
        let device = report.device(pair.source, ToWindows)?;
        rows.push(line(
            if pair.manual_pin { "pair-pin" } else { "pair" },
            ToLinux,
            pair.source,
            device.label(),
            format!("Nearby {} · live pairing cannot be undone", pair.address),
        ));
    }
    if let Some(file) = &batch.extras.export {
        rows.push(Line {
            operation: "save",
            system: "file",
            name: "Windows app".into(),
            selector: String::new(),
            detail: path_text(&file.display().to_string()),
            field: None,
            values: None,
        });
    }
    Ok(rows)
}

pub(super) fn undo_lines(history: &History) -> Vec<Line> {
    let mut rows = vec![];
    for (device, target) in &history.devices {
        rows.push(line("restore", *target, device.id, device.label(), "Previous pairing".into()));
    }
    for (device, action) in &history.actions {
        rows.push(line(
            if action.operation == Operation::Add { "remove" } else { "restore" },
            action.target,
            action.id,
            device.label(),
            String::new(),
        ));
    }
    for (device, target) in &history.creations {
        rows.push(line("remove", *target, device.id, device.label(), "Created from a file".into()));
    }
    for (device, edit) in &history.settings {
        rows.push(preference(device, edit, true));
    }
    rows
}
pub(super) fn print_lines(rows: &[Line], undo: bool, machine: bool) {
    output(machine, json!({"undo":undo,"changes":rows}), || {
        println!(
            "{}  ·  {} change{}",
            if undo { "Restore backup" } else { "Review" },
            rows.len(),
            if rows.len() == 1 { "" } else { "s" }
        );
        if !rows.is_empty() {
            println!("   #  Action   Target   Device and adapter/address");
        }
        for (i, row) in rows.iter().enumerate() {
            println!(
                "  {:>2}  {:<8} {:<8} {}  {}",
                i + 1,
                row.operation,
                row.system,
                row.name,
                row.selector
            );
            if !row.detail.is_empty() {
                println!("      {}", row.detail);
            }
        }
        if rows.iter().any(|r| r.system == "linux" && r.operation != "pair") {
            println!("Linux Bluetooth will disconnect briefly.");
        }
        if rows.iter().any(|r| r.system == "windows") {
            println!("Windows must be fully shut down.");
        }
    });
}

pub(super) fn done(outcome: &Outcome, rows: &[Line], machine: bool) {
    output(machine, json!({"applied":outcome,"changes":rows}), || {
        if let Some(receipt) = &outcome.receipt {
            println!("Saved and verified. Backup  {}", receipt.backup);
            if let Some(warning) = &receipt.warning {
                eprintln!("{warning}");
            }
        }
        if outcome.exported {
            println!("Windows app saved.");
        }
        if outcome.paired > 0 {
            println!(
                "{} paired in Linux. Test the device before syncing back to Windows.",
                outcome.paired
            );
        }
        for message in &outcome.errors {
            eprintln!("{message}");
        }
    })
}
