//! The two columns select independent saved records. An import becomes
//! ordinary edits and new pairings, so it shares review, queue removal and undo.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use gpui::{Context, Div, PathPromptOptions, Role, Toggled, prelude::*, px, rgb};

use super::{
    Action, Dashboard, Icon, Page, Row,
    controls::{Tip, column, heading, row, spacer, strong},
    pages::count,
    theme::{BLUE, GOLD, NAVY},
};
use crate::{
    Creation,
    Direction::{self, ToLinux, ToWindows},
    Id, Report, Selection, SettingEdit,
    configuration::Configuration,
};

const FILE: &str = "Devices.keyway.json";
const SYSTEMS: [Direction; 2] = [ToWindows, ToLinux];
pub(super) const EXPORT: Action = Action::Config(FileAction::Open(None));
pub(super) const IMPORT: Action = Action::Config(FileAction::Import);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileAction {
    Open(Option<Row>),
    Import,
    Detach,
    Column(Direction),
    Device(Id),
    Record(Direction, Id),
    All,
    Keys,
    Save,
    Review,
}

// Opening a settings file must never implicitly choose a volume, elevate,
// or change a pairing. Hold the parsed snapshot until comparison finishes.
pub(super) struct ImportFile {
    pub name: String,
    pub settings: Configuration,
}

impl ImportFile {
    pub fn matches(path: &Path) -> bool {
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let settings = Configuration::load(path)?;
        let name = crate::clean_name(&path.file_name().unwrap_or_default().to_string_lossy());
        Ok(Self { name, settings })
    }
}

enum Mode {
    /// The snapshot always holds the keys. The switch decides if they are saved.
    Export(Configuration, bool),
    Import(Vec<SettingEdit>, Vec<Creation>),
}

struct Entry {
    id: Id,
    label: String,
    icon: Icon,
}

pub(super) struct Sheet {
    mode: Mode,
    rows: Vec<Entry>,
    available: BTreeSet<(Direction, Id)>,
    selected: BTreeSet<(Direction, Id)>,
    names: BTreeMap<(Direction, Id), String>,
    skipped: BTreeMap<(Direction, Id), &'static str>,
}

impl Sheet {
    fn new(
        file: Configuration,
        report: &Report,
        queue: &Selection,
        import: bool,
    ) -> anyhow::Result<Self> {
        let mut entries = BTreeMap::new();
        let mut names = BTreeMap::new();
        for (side, records) in [(ToWindows, &file.windows), (ToLinux, &file.linux)] {
            for record in records {
                let id = record.id();
                let device = report.device(id, side).ok();
                let icon = device.and_then(|d| d.icon.as_deref());
                let label = device.map_or_else(
                    || {
                        if record.name.is_empty() {
                            id.address.to_string()
                        } else {
                            record.name.clone()
                        }
                    },
                    |d| d.label(),
                );
                names.insert((side, id), label.clone());
                entries.insert(id, Entry { id, icon: Icon::for_device(icon, &label), label });
            }
        }
        let mut rows: Vec<_> = entries.into_values().collect();
        rows.sort_by_cached_key(|d| d.label.to_lowercase());
        let (mode, available, skipped) = if import {
            let mut result = file.restore(report, queue)?;
            let edits = result.plan.settings.split_off(queue.settings.len());
            let creations = result.plan.creations.split_off(queue.creations.len());
            let enabled: BTreeSet<_> = edits
                .iter()
                .map(|e| (e.target, e.id))
                .chain(creations.iter().map(|c| (c.target, c.id)))
                .collect();
            (Mode::Import(edits, creations), enabled, result.skipped)
        } else {
            (Mode::Export(file, false), names.keys().copied().collect(), BTreeMap::new())
        };
        Ok(Self { mode, rows, selected: available.clone(), available, names, skipped })
    }

    pub(super) fn importing(&self) -> bool {
        matches!(self.mode, Mode::Import(..))
    }

    pub(super) fn totals(&self, os: Direction) -> (usize, usize) {
        let total = self.available.iter().filter(|(side, _)| *side == os).count();
        let chosen = self.selected.iter().filter(|(side, _)| *side == os).count();
        (chosen, total)
    }

    fn toggle(&mut self, side: Option<Direction>, device: Option<Id>) {
        let matches = |&(os, id): &(Direction, Id)| {
            side.is_none_or(|s| s == os) && device.is_none_or(|d| d == id)
        };
        let items = self.available.iter().filter(|item| matches(item));
        let all = items.clone().all(|item| self.selected.contains(item));
        if all {
            self.selected.retain(|item| !matches(item));
        } else {
            self.selected.extend(items.copied());
        }
    }

    fn edits(&self) -> impl Iterator<Item = &SettingEdit> {
        let changes = match &self.mode {
            Mode::Import(edits, _) => edits.as_slice(),
            Mode::Export(..) => &[],
        };
        changes.iter().filter(|e| self.selected.contains(&(e.target, e.id)))
    }

    fn creations(&self) -> impl Iterator<Item = &Creation> {
        let pairings = match &self.mode {
            Mode::Import(_, creations) => creations.as_slice(),
            Mode::Export(..) => &[],
        };
        pairings.iter().filter(|c| self.selected.contains(&(c.target, c.id)))
    }
}

impl Dashboard {
    pub(super) fn config_action(&mut self, action: FileAction, cx: &mut Context<Self>) {
        use FileAction::*;
        match action {
            Open(item) => {
                let mut file = Configuration::capture(&self.report, true);
                if let Some(item) = item {
                    let (d, p) = self.entry(item);
                    file.retain(|_, id| {
                        id == d.id || p.is_some_and(|p| p.linux.id == id || p.windows.id == id)
                    });
                }
                self.open_sheet(file, item, false);
            }
            Import => self.load_configuration(None, cx),
            Detach => self.import_file = None,
            _ => {
                let Some(sheet) = &mut self.config else { return };
                match action {
                    Record(os, id) if sheet.available.contains(&(os, id)) => {
                        if !sheet.selected.remove(&(os, id)) {
                            sheet.selected.insert((os, id));
                            self.motion.tap(os);
                        }
                    }
                    Device(id) => {
                        sheet.toggle(None, Some(id));
                        for side in SYSTEMS {
                            if sheet.available.contains(&(side, id)) {
                                self.motion.tap(side);
                            }
                        }
                    }
                    Column(side) if sheet.totals(side).1 > 0 => {
                        sheet.toggle(Some(side), None);
                        self.motion.tap(side);
                    }
                    All => sheet.toggle(None, None),
                    Keys => {
                        if let Mode::Export(_, keys) = &mut sheet.mode {
                            *keys = !*keys;
                        }
                    }
                    Review if !sheet.selected.is_empty() => {
                        let mut plan = self.queue.clone();
                        plan.settings.extend(sheet.edits().cloned());
                        plan.creations.extend(sheet.creations().cloned());
                        if let Err(e) = self.extras.validate(&self.report, &plan) {
                            self.notice(e);
                            return;
                        }
                        self.queue = plan;
                        self.navigate(Page::Review);
                    }
                    Save if !sheet.selected.is_empty() => {
                        let Mode::Export(file, keys) = &sheet.mode else { return };
                        let mut selected = file.clone();
                        selected.retain(|os, id| sheet.selected.contains(&(os, id)));
                        if !keys {
                            selected.strip_keys();
                        }
                        self.save_configuration(selected, cx);
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn open_sheet(&mut self, file: Configuration, item: Option<Row>, import: bool) {
        match Sheet::new(file, &self.report, &self.queue, import) {
            Ok(sheet) => {
                self.navigate(Page::Configuration(item));
                self.config = Some(sheet);
            }
            Err(e) => self.notice(e),
        }
    }

    fn save_configuration(&self, file: Configuration, cx: &mut Context<Self>) {
        let stamp = self.page_opened;
        let path = test_path();
        let dialog = path
            .is_none()
            .then(|| cx.prompt_for_new_path(&std::env::home_dir().unwrap_or_default(), Some(FILE)));
        cx.spawn(async move |this, cx| {
            let path = match dialog {
                Some(dialog) => match dialog.await {
                    Ok(Ok(Some(path))) => Some(path),
                    Ok(Ok(None)) => return,
                    _ => None,
                },
                None => path,
            };
            let result = cx
                .background_spawn(async move {
                    let mut path =
                        path.ok_or_else(|| anyhow::anyhow!("Couldn’t open the file chooser."))?;
                    if path.extension().is_none_or(|ext| ext.eq_ignore_ascii_case("keyway")) {
                        path.set_extension("keyway.json");
                    }
                    file.save(&path)?;
                    Ok::<_, anyhow::Error>(crate::clean_name(
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                    ))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.page_opened != stamp {
                    return;
                }
                match result {
                    Ok(name) => {
                        this.navigate(Page::Devices);
                        this.info = Some(super::Notice::Saved(format!("Saved {name}")));
                    }
                    Err(e) => this.notice(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_configuration(&self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let stamp = self.page_opened;
        let path = path.or_else(test_path);
        let dialog = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open Keyway settings".into()),
            })
        });
        cx.spawn(async move |this, cx| {
            let path = match dialog {
                Some(dialog) => match dialog.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    Ok(Ok(None)) => return,
                    _ => None,
                },
                None => path,
            };
            let file = cx
                .background_spawn(async move {
                    let path =
                        path.ok_or_else(|| anyhow::anyhow!("Drop a Keyway JSON file onto Devices."))?;
                    ImportFile::load(&path)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.page_opened != stamp || this.pending.is_some() {
                    return;
                }
                match file {
                    Ok(file) if this.page == Page::Drives => {
                        this.import_file = Some(file);
                        this.info = None;
                    }
                    Ok(file) => this.open_sheet(file.settings, None, true),
                    Err(e) => this.notice(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn configuration_page(&self, cx: &Context<Self>) -> Div {
        let Some(sheet) = &self.config else { return column() };
        let importing = sheet.importing();
        let with_keys = match sheet.mode {
            Mode::Export(_, keys) => Some(keys),
            Mode::Import(..) => None,
        };
        let p = self.palette;
        let width = if self.compact { 102. } else { 120. };
        let all = sheet.selected.len() == sheet.available.len();
        let mut header = row()
            .flex_none()
            .gap(px(5.))
            .pb(px(9.))
            .when(!sheet.available.is_empty(), |el| {
                el.child(self.text_button(
                    if all { "Clear all" } else { "Select all" },
                    None,
                    Action::Config(FileAction::All),
                    cx,
                ))
            })
            .when_some(with_keys, |el, on| {
                let tip = "Save link keys, long-term keys and identity keys in the file";
                el.child(
                    self.hit("file-keys", "Include pairing keys", Action::Config(FileAction::Keys), cx)
                        .role(Role::Switch)
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .tooltip(move |_, cx| cx.new(|_| Tip(tip.into())).into())
                        .h(px(36.))
                        .px(px(8.))
                        .gap(px(9.))
                        .flex_none()
                        .child(self.toggle("file-keys-knob", on))
                        .child(self.subtle(if self.compact { "Keys" } else { "Pairing keys" })),
                )
            })
            .child(spacer());
        for os in SYSTEMS {
            let linux = os == ToLinux;
            let (chosen, total) = sheet.totals(os);
            let active = chosen > 0;
            let ink =
                if active { if linux { rgb(NAVY).into() } else { gpui::white() } } else { p.muted };
            let icon = if linux { Icon::Linux } else { Icon::Windows };
            let label = format!("{} · {chosen} of {total}", os.target());
            header = header.child(
                self.button(
                    ("file-column", os as usize),
                    label.clone(),
                    Action::Config(FileAction::Column(os)),
                    cx,
                )
                .role(Role::CheckBox)
                .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
                .aria_toggled(if active && chosen == total {
                    Toggled::True
                } else if active {
                    Toggled::Mixed
                } else {
                    Toggled::False
                })
                .w(px(width))
                .h(px(32.))
                .gap(px(6.))
                .justify_center()
                .bg(if !active { p.hover } else { rgb(if linux { GOLD } else { BLUE }).into() })
                .when(total > 0, |el| el.hover(move |s| s.border_color(p.ink)))
                .when(total == 0, |el| el.tab_stop(false).cursor_default().opacity(0.6))
                .child(icon.draw(15., ink))
                .child(strong(os.target()).text_size(px(13.)).text_color(ink)),
            );
        }
        let mut list = self.focus_list(self.list("file-records"), cx);
        if sheet.rows.is_empty() {
            list = list.child(self.subtle("No saved devices").my(px(28.)));
        }
        let adapters: BTreeSet<_> = sheet.rows.iter().map(|r| r.id.adapter).collect();
        for (i, entry) in sheet.rows.iter().enumerate() {
            let id = entry.id;
            let address = if adapters.len() > 1 {
                format!("{} · {}", id.address, id.adapter.suffix())
            } else {
                id.address.to_string()
            };
            let icon = self.art.hardware(entry.icon, if self.compact { 30. } else { 37. }, p.accent);
            let label = column()
                .flex_1()
                .min_w(px(0.))
                .ml(px(10.))
                .child(strong(entry.label.clone()).truncate())
                .child(self.data(address));
            let count =
                |set: &BTreeSet<_>| SYSTEMS.iter().filter(|&&os| set.contains(&(os, id))).count();
            let available = count(&sheet.available);
            let selected = count(&sheet.selected);
            let mut line = row()
                .h(px(if self.compact { 50. } else { 54. }))
                .flex_none()
                .border_t_1()
                .border_color(p.line)
                .gap(px(5.));
            if available == 0 {
                line = line.child(row().flex_1().min_w(px(0.)).child(icon).child(label));
            } else {
                let name = format!("{} · {} · {}", entry.label, id.address, id.adapter);
                let adapter = format!("Adapter  {}", id.adapter);
                line = line.child(
                    self.hit(("file-device", i), name, Action::Config(FileAction::Device(id)), cx)
                        .role(Role::CheckBox)
                        .aria_toggled(if selected == available {
                            Toggled::True
                        } else if selected > 0 {
                            Toggled::Mixed
                        } else {
                            Toggled::False
                        })
                        .when(adapters.len() > 1, |el| {
                            el.tooltip(move |_, cx| cx.new(|_| Tip(adapter.clone().into())).into())
                        })
                        .flex_1()
                        .h(px(46.))
                        .min_w(px(0.))
                        .child(icon)
                        .child(label),
                );
            }
            for os in SYSTEMS {
                let selected = sheet.selected.contains(&(os, id));
                let key = 2 * i + os as usize;
                let slot = row().w(px(width)).flex_none().justify_center();
                if sheet.available.contains(&(os, id)) {
                    let label = format!("{} · {}", os.target(), sheet.names[&(os, id)]);
                    line = line.child(
                        slot.child(
                            self.hit(
                                ("file-record", key),
                                label.clone(),
                                Action::Config(FileAction::Record(os, id)),
                                cx,
                            )
                            .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
                            .w_full()
                            .h(px(42.))
                            .justify_center()
                            .role(Role::CheckBox)
                            .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                            .child(self.checkbox(key, selected)),
                        ),
                    );
                } else if let Some(reason) = sheet.skipped.get(&(os, id)) {
                    line = line.child(slot.child(self.subtle(*reason).text_size(px(12.))));
                } else if sheet.names.contains_key(&(os, id)) {
                    line = line.child(
                        slot.id(("unchanged", key))
                            .tooltip(|_, cx| cx.new(|_| Tip("Up to date".into())).into())
                            .child(Icon::Check.draw(16., p.ok)),
                    );
                } else {
                    line = line.child(slot.child(Icon::Minus.draw(14., p.muted)));
                }
            }
            list = list.child(self.present_row(line, i));
        }
        let (title, go, glyph, action, caption) = if importing {
            let mut caption = count(sheet.edits().count(), "edit");
            let pairings = sheet.creations().count();
            if pairings > 0 {
                caption.push_str(&format!(" · {}", count(pairings, "new pairing")));
            }
            if !sheet.skipped.is_empty() {
                caption.push_str(&format!(" · {} skipped", sheet.skipped.len()));
            } else if sheet.available.is_empty() {
                caption = "Up to date".into();
            }
            ("Import settings", "Review", Icon::Right, FileAction::Review, caption)
        } else {
            (
                "Export settings",
                "Export JSON",
                Icon::Export,
                FileAction::Save,
                match with_keys {
                    Some(true) => {
                        format!("{} · keep this file private", count(sheet.selected.len(), "record"))
                    }
                    _ => count(sheet.selected.len(), "record"),
                },
            )
        };
        column()
            .flex_1()
            .min_h(px(0.))
            .child(
                row()
                    .flex_none()
                    .h(px(if self.compact { 50. } else { 66. }))
                    .child(heading(title).when(self.compact, |e| e.text_size(px(23.))))
                    .child(spacer())
                    .when(!importing, |el| {
                        el.child(self.text_button("Import", Some(Icon::Import), IMPORT, cx))
                    })
                    .when(importing, |el| {
                        el.child(self.text_button("Open file", Some(Icon::Folder), IMPORT, cx))
                    }),
            )
            .child(header)
            .child(list)
            .child(
                self.bottom()
                    .child(self.text_button("Back", Some(Icon::Back), Action::Back, cx))
                    .child(spacer())
                    .child(
                        self.subtle(caption)
                            .min_w(px(0.))
                            .truncate()
                            .mr(px(6.))
                            .when(with_keys == Some(true), |el| el.text_color(p.warn)),
                    )
                    .when(!importing || !sheet.available.is_empty(), |el| {
                        el.child(self.primary(
                            go,
                            glyph,
                            (!sheet.selected.is_empty()).then_some(Action::Config(action)),
                            cx,
                        ))
                    }),
            )
    }
}

// The private display tests exercise actual file I/O in their disposable
// directory. Interactive builds always show the desktop's file chooser.
fn test_path() -> Option<PathBuf> {
    #[cfg(test)]
    if !*super::flow::desktop::SAMPLE && std::env::var_os("BKS_UI_TEST_DIR").is_some() {
        return Some(std::env::temp_dir().join(FILE));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Opening, Setting};

    #[test]
    fn device_and_column_selection_respect_missing_sides_and_partial_rows() -> anyhow::Result<()> {
        let Opening::Ready(session) = crate::session::fixture(false, true)? else {
            anyhow::bail!("Unexpected unlock prompt");
        };
        let report = &session.report;
        let queue = Selection::default();
        let mut sheet = Sheet::new(Configuration::capture(report, true), report, &queue, false)?;
        let both = report.pairs[0].windows.id;
        let one = report.windows_only[0].id;
        assert_eq!(sheet.rows.len(), 8);
        assert_eq!(sheet.totals(ToLinux), (6, 6));
        sheet.toggle(None, None);
        assert!(sheet.selected.is_empty());
        sheet.toggle(None, Some(one));
        assert_eq!(sheet.selected, BTreeSet::from([(ToWindows, one)]));
        sheet.toggle(Some(ToLinux), None);
        assert_eq!(sheet.totals(ToLinux), (6, 6));
        sheet.toggle(None, Some(both));
        assert_eq!(sheet.totals(ToLinux), (6, 6));
        assert_eq!(sheet.totals(ToWindows), (2, 6));
        sheet.toggle(None, Some(both));
        assert_eq!(sheet.totals(ToLinux), (5, 6));
        assert_eq!(sheet.totals(ToWindows), (1, 6));
        sheet.toggle(None, None);
        assert_eq!(sheet.selected, sheet.available);
        Ok(())
    }

    #[test]
    fn import_applies_one_whole_record_and_preserves_the_existing_queue() -> anyhow::Result<()> {
        let Opening::Ready(session) = crate::session::fixture(false, true)? else {
            anyhow::bail!("Unexpected unlock prompt");
        };
        let mut report = session.report.clone();
        let file = Configuration::capture(&report, false);
        let pair = &mut report.pairs[0];
        let id = pair.windows.id;
        pair.linux.settings.values.insert(Setting::Alias, "Desk".into());
        pair.linux.settings.values.insert(Setting::Wake, "on".into());
        pair.windows.settings.values.insert(Setting::FriendlyName, "Studio".into());
        let mut queue = Selection::default();
        queue.stage_setting(&report.pairs[1].linux, ToLinux, Setting::Alias, Some("Existing"))?;
        let mut sheet = Sheet::new(file, &report, &queue, true)?;
        assert_eq!(sheet.edits().count(), 3);
        sheet.toggle(Some(ToWindows), None);
        assert_eq!(sheet.edits().count(), 2);
        assert!(sheet.edits().all(|edit| edit.target == ToLinux && edit.id == id));
        assert_eq!(queue.settings.len(), 1);
        assert_eq!(queue.settings[0].value.as_deref(), Some("Existing"));
        Ok(())
    }
}
