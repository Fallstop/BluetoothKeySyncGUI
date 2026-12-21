use std::{path::PathBuf, time::Instant};

use crate::{DeviceAction, Direction, Opening, Operation, discovery::Source};
use gpui::{Context, PathPromptOptions, ScrollHandle, Window, prelude::*};

use super::{Action, Busy, Dashboard, Notice, Page, config::ImportFile};

#[cfg(not(test))]
mod desktop {
    pub(super) use crate::discovery::{list, paired_count};

    pub(super) fn connect(
        source: &crate::discovery::Source,
        write: bool,
    ) -> anyhow::Result<crate::Opening> {
        crate::Session::connect(source, write)
    }
}

#[cfg(test)]
#[path = "test_desktop.rs"]
pub(super) mod desktop;

impl Dashboard {
    pub(super) fn navigate(&mut self, page: Page) {
        if self.search.take().is_some() {
            self.search_id += 1;
        }
        self.unlock = None;
        self.manual_pin = false;
        self.editor = None;
        self.config = None;
        if page == Page::Drives {
            self.filter = None;
        }
        self.page = page;
        self.hover_direction = false;
        self.page_opened = Instant::now();
        self.dragging = None;
        self.help = false;
        self.info = None;
        self.behind_help = None;
        self.scroll =
            if page == Page::Devices { self.devices_scroll.clone() } else { ScrollHandle::new() };
    }

    // The same route backs the footer, Escape and the header, including
    // release of the mounted drive and cancellation of nearby discovery.
    fn return_to(&mut self, target: Page, protect_draft: bool, cx: &mut Context<Self>) {
        if target == Page::Drives && self.queued() > 0 {
            self.notice("Apply or clear your queued changes before switching drives.");
        } else if protect_draft && self.has_unqueued_edits(cx) {
            self.info = Some(Notice::Discard(target));
        } else if target == Page::Drives && self.page != Page::Unlock {
            self.close(cx);
        } else {
            if target == Page::Devices {
                self.receipt = None;
            }
            self.navigate(target);
        }
    }

    pub(super) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(test)]
        if *desktop::SAMPLE && desktop::external(action) {
            if self.help {
                self.act(Action::Back, window, cx);
            }
            self.notice("External actions are unavailable with sample devices.");
            cx.notify();
            return;
        }
        match action {
            Action::Minimize => return window.minimize_window(),
            Action::Fold => return self.toggle_fold(window, cx),
            Action::Zoom => return window.zoom_window(),
            Action::Back | Action::SubmitPin if self.pin.is_some() => {
                self.answer_pin(action == Action::SubmitPin, window, cx);
                return;
            }
            Action::CloseWindow if !matches!(self.pending, Some(Busy::Saving | Busy::Restoring)) => {
                return window.remove_window();
            }
            _ if self.pending.is_some() => return,
            _ => {}
        }
        let initial = (self.page, self.help);
        let previous_notice =
            if !self.help && action != Action::Help { self.info.take() } else { None };
        match action {
            Action::SetTheme(theme) => {
                cx.set_global(theme);
                cx.refresh_windows();
            }
            Action::Help => self.help = !self.help,
            Action::BluetoothSettings => {
                if let Some(panel) = &self.bluetooth
                    && panel.open().is_err()
                {
                    self.help = false;
                    self.notice("Open Bluetooth settings from your desktop to reconnect.");
                }
            }
            Action::PauseMotion => self.motion_paused = !self.motion_paused,
            Action::CopyBackup => {
                if let Some(receipt) = &self.receipt {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(receipt.backup.clone()));
                    self.info = Some(super::Notice::Saved("Backup path copied".into()));
                }
            }
            Action::Back if self.help => self.help = false,
            Action::Back => {
                if let Some(target) = self.parent_page(self.page) {
                    self.return_to(target, false, cx);
                } else {
                    self.import_file = None;
                }
            }
            Action::Breadcrumb(target) if !self.help && self.ancestors().any(|p| p == target) => {
                self.return_to(target, true, cx);
            }
            Action::DiscardDraft => {
                if let Some(Notice::Discard(target)) = previous_notice
                    && self.ancestors().any(|p| p == target)
                {
                    self.return_to(target, false, cx);
                }
            }
            Action::Choose(index) => self.chosen = Some(index),
            Action::AllowWrites => self.allow_writes = !self.allow_writes,
            Action::Browse(folder) => self.browse(folder, cx),
            Action::SubmitUnlock => self.submit_unlock(cx),
            Action::PasteUnlock => self.paste_secret(window, cx),
            Action::ToggleUnlockFormat => self.toggle_unlock_format(window, cx),
            Action::RecoveryHelp(destination) => cx.open_url(destination.url()),
            Action::Compare => {
                if let Some(source) = self.chosen.and_then(|n| self.drives.get(n)).cloned() {
                    self.open(source, cx);
                } else {
                    self.browse(true, cx);
                }
            }
            Action::Refresh if self.page == Page::Drives => self.find(None, cx),
            Action::Refresh if self.queued() > 0 => {
                self.notice("Apply or clear the queue before refreshing.")
            }
            Action::Refresh => self.perform(Busy::Refreshing, cx),
            Action::FindDevice => self.find_device(window, cx),
            Action::CloseFind => {
                self.filter = None;
                self.scroll.set_offset(Default::default());
                window.focus(&self.focus, cx);
            }
            Action::Route(link, target) => {
                if let Err(error) = self.queue_route(link, target) {
                    self.notice(error);
                }
            }
            Action::Toggle(link) | Action::Accept(link) => {
                if self.queue.links.contains(&link) {
                    self.queue.unselect(link);
                } else {
                    let mut next = self.queue.clone();
                    if matches!(action, Action::Accept(_)) && link.moves_address() {
                        next.links.retain(|l| l.windows != link.windows && l.linux != link.linux);
                        next.reversed.retain(|l| next.links.contains(l));
                    }
                    match next.select(link, self.target_of(link)) {
                        Ok(()) => self.queue = next,
                        Err(e) => {
                            self.notice(e);
                            cx.notify();
                            return;
                        }
                    }
                }
                self.normalize_directions();
                if matches!(action, Action::Accept(_)) {
                    self.navigate(Page::Devices);
                }
                self.leave_empty_review();
            }
            Action::Different(link) => {
                self.separate.insert(link);
                self.queue.unselect(link);
                self.normalize_directions();
                self.navigate(Page::Devices);
            }
            Action::Search(n) => self.search_nearby(n, cx),
            Action::Stage(action) => self.stage(action),
            Action::OpenSettings(item, side) => self.open_settings(item, side, cx),
            Action::Edit(action) => self.edit_preference(action, cx),
            Action::Config(action) => self.config_action(action, cx),
            Action::UnqueueSetting(index) => {
                let n = self.queue.drop_setting(&self.report, index);
                self.leave_empty_review();
                if n > 1 {
                    self.notice(format!("Removed {n} linked settings from the queue."));
                }
            }
            Action::UnqueueCreation(index) => {
                if index < self.queue.creations.len() {
                    self.queue.creations.remove(index);
                }
                self.leave_empty_review();
            }
            Action::Manual(row) => self.navigate(Page::Manual(row)),
            Action::ChoosePeer(address) => self.choose_peer(address),
            Action::Pair => self.pair_nearby(),
            Action::ManualPin => self.manual_pin = !self.manual_pin,
            Action::UnqueuePair(n) => {
                if n < self.extras.pairings.len() {
                    self.extras.pairings.remove(n);
                }
                self.leave_empty_review();
            }
            Action::UnqueueExport => {
                self.extras.export = None;
                self.leave_empty_review();
            }

            Action::SaveApp => self.export_app(cx),
            Action::SelectAll => {
                if self.all_selected() {
                    self.queue.links.retain(|l| l.moves_address());
                    self.normalize_directions();
                } else {
                    self.queue.select_all(&self.report);
                }
            }
            Action::ClearQueue => {
                self.queue.clear();
                self.extras = Default::default();
            }
            Action::ReverseOne(link) if !link.moves_address() && self.report.read_only.is_none() => {
                let target = self.target_of(link).reverse();
                match self.queue_route(link, target) {
                    Ok(()) => {
                        if matches!(self.page, Page::Detail(_)) {
                            self.navigate(Page::Devices);
                        }
                    }
                    Err(e) => self.notice(e),
                }
            }
            Action::Switch | Action::SetTarget(_) => {
                let target = if let Action::SetTarget(target) = action {
                    target
                } else {
                    self.queue.direction.reverse()
                };
                if target == Direction::ToWindows
                    && let Some(reason) = &self.report.read_only
                {
                    self.notice(reason.clone());
                } else {
                    self.queue.set_direction(target);
                    if matches!(action, Action::SetTarget(_)) {
                        self.motion.tap(target);
                    }
                }
            }
            Action::Detail(row) => self.navigate(Page::Detail(row)),
            Action::Review if self.queued() > 0 => self.navigate(Page::Review),
            Action::Apply if self.page == Page::Review => self.perform(Busy::Saving, cx),
            Action::Restore if self.page == Page::Undo => self.perform(Busy::Restoring, cx),
            Action::Undo if self.queued() > 0 => {
                self.notice("Apply or clear your queue before undoing the last batch.")
            }
            Action::Undo if self.report.undo.is_some() => self.navigate(Page::Undo),
            Action::Devices => {
                let target = if self.session.is_some() { Page::Devices } else { Page::Drives };
                self.return_to(target, false, cx);
            }
            _ => {}
        }
        if (self.page, self.help) != initial || self.pending.is_some() {
            if self.help && !initial.1 {
                self.behind_help = Some(std::mem::replace(&mut self.scroll, ScrollHandle::new()));
            } else if let Some(previous) = self.behind_help.take() {
                self.scroll = previous;
            }
            self.page_opened = Instant::now();
            if !self.help
                && let Some(form) = &self.unlock
            {
                window.focus(&form.input.focus, cx);
            } else {
                window.focus(&self.focus, cx);
            }
        }
        cx.notify();
    }

    fn leave_empty_review(&mut self) {
        if self.page == Page::Review && self.queued() == 0 {
            self.navigate(Page::Devices);
        }
    }

    fn stage(&mut self, action: DeviceAction) {
        let mut dropped = 0;
        if let Some(i) = self.queue.actions.iter().position(|&item| item == action) {
            dropped = self.queue.drop_action(i);
        } else {
            // A removal supersedes just this device's pending sync. Validate
            // the replacement on a copy so failed edits never lose work.
            if self.extras.pairings.iter().any(|p| p.source == action.id) {
                return self.notice("Remove the queued manual pairing first.");
            }
            let mut next = self.queue.clone();
            next.links.retain(|l| l.windows != action.id && l.linux != action.id);
            next.reversed.retain(|l| next.links.contains(l));
            if let Err(error) = next.stage_action(&self.report, action) {
                return self.notice(error);
            }
            self.queue = next;
        }
        if action.operation == Operation::Add && matches!(self.page, Page::Detail(_)) {
            self.navigate(Page::Devices);
        }
        self.leave_empty_review();
        if dropped > 0 {
            self.notice(format!(
                "Removed the addition and {} from the queue.",
                super::pages::count(dropped, "edit")
            ));
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.report = Default::default();
        self.separate.clear();
        self.queue.clear();
        self.extras = Default::default();
        self.receipt = None;
        self.queue.direction = Direction::default();
        self.navigate(Page::Drives);
        self.find(None, cx);
    }

    fn browse(&self, folders: bool, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: false,
            prompt: Some(if folders { "Choose Windows folder" } else { "Choose SYSTEM file" }.into()),
        });
        cx.spawn(async move |this, cx| {
            let result = dialog.await;
            let _ = this.update(cx, |this, cx| {
                if this.page != Page::Drives || this.pending.is_some() {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => this.find(paths.into_iter().next(), cx),
                    Ok(Ok(None)) => {}
                    _ => {
                        this.notice("Drop the Windows folder here, or install a desktop file chooser.")
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn begin(&mut self, busy: Busy) {
        self.pending = Some(busy);
        self.info = None;
    }

    pub(super) fn find(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        #[cfg(test)]
        if *desktop::SAMPLE && path.as_deref().is_some_and(|p| !ImportFile::matches(p)) {
            self.notice("Use the sample drive to try Keyway.");
            cx.notify();
            return;
        }
        self.begin(Busy::Finding);
        let previous = self.session.take();
        let load = cx.background_spawn(async move {
            // Wait for our previous mount to be released before listing drives.
            drop(previous);
            let (drives, import) = match path {
                Some(path) if ImportFile::matches(&path) && !path.is_dir() => {
                    (desktop::list(), Some(ImportFile::load(&path)))
                }
                Some(path) => (Source::from_path(&path).map(|source| vec![source]), None),
                None => (desktop::list(), None),
            };
            (drives, desktop::paired_count(), import)
        });
        cx.spawn(async move |this, cx| {
            let (drives, paired, import) = load.await;
            let _ = this.update(cx, |this, cx| {
                this.pending = None;
                this.paired = paired;
                if let Some(result) = import {
                    match result {
                        Ok(file) => this.import_file = Some(file),
                        Err(e) => this.notice(e),
                    }
                }
                match drives {
                    Ok(items) => {
                        this.drives = items;
                        this.chosen = (this.drives.len() == 1).then_some(0);
                    }
                    Err(e) => {
                        this.chosen = None;
                        this.notice(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open(&mut self, source: Source, cx: &mut Context<Self>) {
        self.begin(Busy::Opening);
        let allow_writes = self.allow_writes;
        let load = cx.background_spawn(async move { desktop::connect(&source, allow_writes) });
        self.finish_open(load, cx);
    }

    pub(super) fn finish_open(
        &mut self,
        load: gpui::Task<anyhow::Result<Opening>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = load.await;
            let _ = this.update(cx, |this, cx| {
                this.pending = None;
                match result {
                    Ok(Opening::Unlock(challenge)) => {
                        this.navigate(Page::Unlock);
                        this.unlock = Some(super::unlock::Unlock::new(challenge, cx));
                    }
                    Ok(Opening::Ready(session)) => {
                        this.report = session.report.clone();
                        this.session = Some(session);
                        this.devices_scroll = ScrollHandle::new();
                        this.queue.direction = Direction::ToLinux;
                        this.navigate(Page::Devices);
                        if let Some(file) = this.import_file.take() {
                            this.open_sheet(file.settings, None, true);
                        }
                    }
                    Err(e) => {
                        if this.page == Page::Unlock {
                            this.navigate(Page::Drives);
                        }
                        this.notice(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn perform(&mut self, task: Busy, cx: &mut Context<Self>) {
        let Some(mut session) = self.session.take() else { return };
        self.begin(task);
        let selection = self.queue.clone();
        let extras = self.extras.clone();
        let (prompts, pin_requests) = async_channel::bounded::<crate::radio::Prompt>(1);
        cx.spawn(async move |this, cx| {
            while let Ok(prompt) = pin_requests.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if this.pending == Some(Busy::Saving)
                            && prompt.active()
                            && this.pin.as_ref().is_none_or(|form| !form.active())
                        {
                            this.pin = Some(super::pairing::Pin::new(prompt, cx));
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // Undo runs with an empty selection. Capture its actual destinations
        // before the worker discards the restored history.
        let finished =
            if task == Busy::Restoring { self.restore_targets() } else { self.saved_targets() };
        let load = cx.background_spawn(async move {
            let result = match task {
                Busy::Saving => extras
                    .apply(&mut session, selection, |prompt| {
                        let _ = prompts.send_blocking(prompt);
                    })
                    .map(Some),
                Busy::Restoring => session.undo().map(|receipt| {
                    Some(crate::tasks::Outcome { receipt: Some(receipt), ..Default::default() })
                }),
                _ => session.refresh().map(|()| None),
            };
            (session, result)
        });
        cx.spawn(async move |this, cx| {
            let (session, result) = load.await;
            let _ = this.update(cx, |this, cx| {
                this.pin = None;
                this.pending = None;
                this.report = session.report.clone();
                this.session = (!session.is_closed()).then_some(session);
                if !this.active && matches!(task, Busy::Saving | Busy::Restoring) {
                    let body = match &result {
                        Ok(Some(outcome))
                            if outcome.errors.is_empty()
                                && outcome.receipt.as_ref().is_none_or(|r| r.warning.is_none()) =>
                        {
                            if task == Busy::Restoring {
                                "Pairings restored."
                            } else {
                                "Changes applied."
                            }
                        }
                        _ => "Some changes need attention.",
                    };
                    // Never put names, paths, addresses or error text on the lock screen.
                    cx.show_system_notification(gpui::SystemNotification {
                        tag: super::APP_ID.into(),
                        title: super::NAME.into(),
                        body: body.into(),
                        actions: vec![],
                    });
                }
                match result {
                    Ok(Some(mut outcome)) => {
                        this.receipt = outcome.receipt.take();
                        this.outcome = outcome;
                        this.extras = Default::default();
                        this.separate.clear();
                        this.finished = finished;
                        this.finished_settings = this.queue.settings.len() + this.queue.creations.len();
                        this.finished_actions = std::mem::take(&mut this.queue.actions);
                        this.restored = task == Busy::Restoring;
                        this.queue.clear();
                        this.navigate(Page::Complete);
                    }
                    Ok(None) => {
                        this.receipt = None;
                        this.navigate(Page::Devices);
                        this.separate.clear();
                    }
                    Err(e) => {
                        if this.session.is_some() {
                            this.navigate(Page::Devices);
                        } else {
                            this.close(cx);
                        }
                        this.notice(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn selectable(&self) -> impl Iterator<Item = &crate::Pair> {
        self.report.pairs.iter().filter(|p| self.queue.selectable(p, self.queue.direction))
    }

    pub(super) fn all_selected(&self) -> bool {
        self.queue.links.iter().any(|l| !l.moves_address())
            && self.selectable().all(|p| self.queue.links.contains(&p.link()))
    }

    fn queue_route(&mut self, link: crate::Link, target: Direction) -> anyhow::Result<()> {
        if target == Direction::ToWindows
            && let Some(reason) = &self.report.read_only
        {
            anyhow::bail!("{reason}");
        }
        anyhow::ensure!(
            self.report.pairs.iter().any(|pair| pair.link() == link && pair.can_sync(target)),
            "Choose an available destination for this device."
        );
        self.queue.select(link, target)?;
        self.normalize_directions();
        Ok(())
    }

    fn normalize_directions(&mut self) {
        self.queue.reversed.retain(|link| self.queue.links.contains(link));
        if !self.queue.links.is_empty() && self.queue.reversed.len() == self.queue.links.len() {
            self.queue.direction = self.queue.direction.reverse();
            self.queue.reversed.clear();
        }
    }
}
