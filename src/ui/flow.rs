use std::{path::PathBuf, time::Instant};

use crate::{DeviceAction, Direction, Opening, Operation, discovery::Source};
use gpui::{Context, PathPromptOptions, ScrollHandle, Window, prelude::*};

use super::{Action, Busy, Dashboard, Page};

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
mod desktop;

impl Dashboard {
    pub(super) fn navigate(&mut self, page: Page) {
        if self.search.take().is_some() {
            self.search_id += 1;
        }
        self.unlock = None;
        self.editor = None;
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

    pub(super) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let initial = (self.page, self.help);
        self.info = None;
        match action {
            Action::CloseWindow => {
                window.remove_window();
                return;
            }
            Action::Help => self.help = !self.help,
            Action::PauseMotion => self.motion_paused = !self.motion_paused,
            Action::Back if self.help => self.help = false,
            Action::Back => match self.page {
                Page::Devices if self.queued() > 0 => {
                    self.notice("Apply or clear your queued changes before switching drives.")
                }
                Page::Devices => self.close(cx),
                Page::Unlock => self.navigate(Page::Drives),
                Page::Manual(row) | Page::Advanced(row) => self.navigate(Page::Detail(row)),
                Page::Nearby(n) => self.navigate(Page::Detail(super::Row::Windows(n))),
                Page::Undo if self.receipt.is_some() => self.navigate(Page::Complete),
                Page::Complete if self.session.is_none() => self.close(cx),
                Page::Complete => {
                    self.receipt = None;
                    self.navigate(Page::Devices);
                }
                Page::Drives => {}
                _ => self.navigate(Page::Devices),
            },
            Action::Choose(index) => self.chosen = Some(index),
            Action::AllowWrites => self.allow_writes = !self.allow_writes,
            Action::Browse(folder) => self.browse(folder, cx),
            Action::SubmitUnlock => self.submit_unlock(cx),
            Action::PasteUnlock => self.paste_unlock(window, cx),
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
            Action::UnqueueSetting(index) => {
                let n = self.queue.drop_setting(&self.report, index);
                self.leave_empty_review();
                if n > 1 {
                    self.notice(format!("Removed {n} linked settings from the queue."));
                }
            }
            Action::Manual(row) => self.navigate(Page::Manual(row)),
            Action::ChoosePeer(address) => self.choose_peer(address),
            Action::Pair => self.pair_nearby(),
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
                match self.queue.select(link, target) {
                    Ok(()) => {
                        self.normalize_directions();
                        if matches!(self.page, Page::Detail(_)) {
                            self.navigate(Page::Devices);
                        }
                    }
                    Err(e) => self.notice(e),
                }
            }
            Action::Switch => {
                if self.queue.direction == Direction::ToLinux
                    && let Some(reason) = &self.report.read_only
                {
                    self.notice(reason.clone());
                } else {
                    self.queue.set_direction(self.queue.direction.reverse());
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
            Action::Devices if self.session.is_none() => self.close(cx),
            Action::Devices => {
                self.receipt = None;
                self.navigate(Page::Devices);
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
                form.focus_input(window, cx);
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
        self.begin(Busy::Finding);
        let previous = self.session.take();
        let load = cx.background_spawn(async move {
            // Wait for our previous mount to be released before listing drives.
            drop(previous);
            let drives = match path {
                Some(path) => Source::from_path(&path).map(|source| vec![source]),
                None => desktop::list(),
            };
            (drives, desktop::paired_count())
        });
        cx.spawn(async move |this, cx| {
            let (drives, paired) = load.await;
            let _ = this.update(cx, |this, cx| {
                this.pending = None;
                this.paired = paired;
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
        let mixed = if task == Busy::Restoring {
            self.report.undo.as_ref().is_some_and(|history| {
                history.writes(Direction::ToLinux) && history.writes(Direction::ToWindows)
            })
        } else {
            self.mixed()
        };
        let count = if task == Busy::Restoring {
            self.report
                .undo
                .as_ref()
                .map_or(0, |h| h.devices.len() + h.actions.len() + h.settings.len())
        } else {
            selection.len()
        };
        let load = cx.background_spawn(async move {
            let result = match task {
                Busy::Saving => extras.apply(&mut session, selection).map(Some),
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
                this.pending = None;
                this.report = session.report.clone();
                this.session = (!session.is_closed()).then_some(session);
                match result {
                    Ok(Some(mut outcome)) => {
                        this.receipt = outcome.receipt.take();
                        this.outcome = outcome;
                        this.extras = Default::default();
                        this.separate.clear();
                        this.finished_count = count;
                        this.finished_mixed = mixed;
                        this.finished_settings = this.queue.settings.len();
                        this.finished_target =
                            if this.queue.writes(Direction::ToWindows) || this.outcome.exported {
                                Direction::ToWindows
                            } else {
                                Direction::ToLinux
                            };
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
        self.report.pairs.iter().filter(|p| {
            p.can_sync(self.queue.direction)
                && !self.queue.actions.iter().any(|a| a.id == p.windows.id || a.id == p.linux.id)
        })
    }

    pub(super) fn all_selected(&self) -> bool {
        self.queue.links.iter().any(|l| !l.moves_address())
            && self.selectable().all(|p| self.queue.links.contains(&p.link()))
    }

    fn normalize_directions(&mut self) {
        self.queue.reversed.retain(|link| self.queue.links.contains(link));
        if !self.queue.links.is_empty() && self.queue.reversed.len() == self.queue.links.len() {
            self.queue.direction = self.queue.direction.reverse();
            self.queue.reversed.clear();
        }
    }
}
