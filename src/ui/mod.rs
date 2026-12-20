mod advanced;
mod art;
mod bridge;
mod chrome;
mod controls;
mod devices;
mod field;
mod flow;
mod graphics;
mod input;
mod motion;
mod pages;
mod pairing;
mod review;
mod scroll;
mod unlock;

use std::{collections::BTreeSet, env, path::PathBuf, time::Instant};

use crate::{
    Address, DeviceAction, Direction, Link, Receipt, Report, Selection, Session, discovery::Source,
};
use anyhow::{Context as _, Result};
use gpui::{
    App, Bounds, Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton, Render, ScrollHandle,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, point, prelude::*, px,
    size,
};

use art::Icon;
use controls::{Palette, column};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Drives,
    Unlock,
    Devices,
    Detail(Row),
    Advanced(Row),
    Manual(Row),
    Nearby(usize),
    Review,
    Undo,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Pair(usize),
    Suggested(usize),
    Windows(usize),
    Linux(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Choose(usize),
    AllowWrites,
    Browse(bool),
    CloseWindow,
    Back,
    Compare,
    SubmitUnlock,
    PasteUnlock,
    ToggleUnlockFormat,
    RecoveryHelp(unlock::Recovery),
    Refresh,
    PauseMotion,
    Help,
    Toggle(Link),
    SelectAll,
    ClearQueue,
    Switch,
    ReverseOne(Link),
    Detail(Row),
    Manual(Row),
    Stage(DeviceAction),
    UnqueueSetting(usize),
    OpenSettings(Row, Direction),
    Edit(advanced::Edit),
    Accept(Link),
    Different(Link),
    Search(usize),
    ChoosePeer(Address),
    Pair,
    UnqueuePair(usize),
    UnqueueExport,
    SaveApp,
    Review,
    Apply,
    Undo,
    Restore,
    Devices,
    Dismiss,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Busy {
    Finding,
    Opening,
    Unlocking,
    Refreshing,
    Saving,
    Restoring,
}

struct Dashboard {
    focus: FocusHandle,
    scroll: ScrollHandle,
    devices_scroll: ScrollHandle,
    behind_help: Option<ScrollHandle>,
    rows: Vec<[FocusHandle; 3]>,
    dragging: Option<f32>,
    page_opened: Instant,
    palette: Palette,
    reduced: bool,
    motion_paused: bool,
    compact: bool,
    page: Page,
    help: bool,
    info: Option<String>,
    pending: Option<Busy>,
    motion: motion::Motion,
    hover_direction: bool,
    drives: Vec<Source>,
    chosen: Option<usize>,
    allow_writes: bool,
    unlock: Option<unlock::Unlock>,
    paired: Option<usize>,
    session: Option<Session>,
    report: Report,
    queue: Selection,
    extras: crate::tasks::Extras,
    outcome: crate::tasks::Outcome,
    editor: Option<advanced::Editor>,
    separate: BTreeSet<Link>,
    search: Option<pairing::Search>,
    search_id: u64,
    finished_mixed: bool,
    finished_settings: usize,
    finished_target: Direction,
    receipt: Option<Receipt>,
    finished_count: usize,
    finished_actions: Vec<DeviceAction>,
    restored: bool,
}

impl Dashboard {
    fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            focus,
            scroll: ScrollHandle::new(),
            devices_scroll: ScrollHandle::new(),
            behind_help: None,
            rows: Vec::new(),
            dragging: None,
            page_opened: Instant::now(),
            palette: Palette::dark(),
            reduced: false,
            motion_paused: env::var_os("BKS_REDUCED_MOTION").is_some(),
            compact: false,
            page: Page::Drives,
            help: false,
            info: None,
            pending: None,
            motion: motion::Motion::default(),
            hover_direction: false,
            drives: Vec::new(),
            chosen: None,
            allow_writes: true,
            unlock: None,
            paired: None,
            session: None,
            report: Report::default(),
            queue: Selection::default(),
            extras: Default::default(),
            outcome: Default::default(),
            editor: None,
            separate: BTreeSet::new(),
            search: None,
            search_id: 0,
            finished_mixed: false,
            finished_settings: 0,
            finished_target: Direction::ToLinux,
            receipt: None,
            finished_count: 0,
            finished_actions: Vec::new(),
            restored: false,
        };
        cx.observe_window_activation(window, |_, _, cx| cx.notify()).detach();
        cx.observe_window_visibility(window, |_, _, _, cx| cx.notify()).detach();
        this.find(path, cx);
        this
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Unlock && !self.help && self.unlock_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        let stroke = &event.keystroke;
        let control = stroke.modifiers.control;
        let action = match stroke.key.as_str() {
            "tab" => {
                if stroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                self.reveal_focus(window, cx);
                return;
            }
            "escape" => Action::Back,
            "q" | "w" if control => {
                if self.pending.is_none() {
                    window.remove_window();
                }
                return;
            }
            "f1" => Action::Help,
            "r" if control && !self.help && matches!(self.page, Page::Drives | Page::Devices) => {
                Action::Refresh
            }
            "a" if control && !self.help && self.page == Page::Devices => Action::SelectAll,
            "o" if control && !self.help && self.page == Page::Drives => Action::Browse(true),
            "pageup" | "pagedown" | "up" | "down" => {
                let amount = match stroke.key.as_str() {
                    "pageup" => 225.,
                    "pagedown" => -225.,
                    "up" => 62.,
                    _ => -62.,
                };
                self.scroll.set_offset(self.scroll.offset() + point(px(0.), px(amount)));
                cx.notify();
                return;
            }
            _ => return,
        };
        self.act(action, window, cx);
    }

    fn target_of(&self, link: Link) -> Direction {
        if link.moves_address() { Direction::ToLinux } else { self.queue.target(link) }
    }

    fn mixed(&self) -> bool {
        (self.queue.writes(Direction::ToLinux) || !self.extras.pairings.is_empty())
            && (self.queue.writes(Direction::ToWindows) || self.extras.export.is_some())
    }

    fn managing(&self) -> bool {
        !self.queue.actions.is_empty() || !self.queue.settings.is_empty() || self.extras.len() > 0
    }

    fn queued(&self) -> usize {
        self.queue.len() + self.extras.len()
    }

    fn notice(&mut self, text: impl ToString) {
        self.info = Some(text.to_string());
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        self.compact = viewport.height < px(635.) || viewport.width < px(610.);
        let p = self.palette;
        let pad = if self.compact { 20. } else { 36. };
        self.prepare_rows(cx);
        self.reduced = self.motion_paused || cx.reduce_motion();
        self.update_motion(window);
        let root = column()
            .id("main")
            .track_focus(&self.focus)
            .size_full()
            .items_center()
            .font_family("DM Sans")
            .text_size(px(15.))
            .line_height(px(21.))
            .bg(p.paper)
            .text_color(p.ink)
            .on_key_down(cx.listener(Self::keys))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_scroll))
            .on_mouse_move(cx.listener(Self::drag_scroll))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = None))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                if this.page == Page::Drives
                    && !this.help
                    && this.pending.is_none()
                    && let Some(path) = files.paths().first()
                {
                    this.find(Some(path.to_owned()), cx);
                }
            }));
        let mut frame = column().size_full().max_w(px(900.)).px(px(pad));
        frame = frame.child(self.header(window, cx));
        if let Some(busy) = self.pending {
            return root.child(frame.child(self.loading(busy)));
        }
        if let Some(info) = &self.info {
            frame = frame.child(self.notification(info, cx));
        }
        let page = if self.help {
            self.guide(cx)
        } else {
            match self.page {
                Page::Drives => self.drives(viewport.height, cx),
                Page::Unlock => self.unlock_page(window, cx),
                Page::Devices => self.devices(cx),
                Page::Advanced(_) => self.settings_page(cx),
                Page::Detail(row) | Page::Manual(row) => self.details(row, cx),
                Page::Nearby(index) => self.nearby(index, cx),
                Page::Review => self.review(cx),
                Page::Undo => self.undo(cx),
                Page::Complete => self.complete(cx),
            }
        };
        let page = self.present_page(page, window);
        root.child(frame.child(page)).child(self.scrollbar()).children(chrome::resize(window))
    }
}

pub fn run(path: Option<PathBuf>) -> Result<()> {
    anyhow::ensure!(
        env::var_os("WAYLAND_DISPLAY").is_some() || env::var_os("DISPLAY").is_some(),
        "Run Bluetooth Key Sync in your Linux desktop session."
    );
    gpui_platform::application().run(move |cx: &mut App| {
        if let Err(e) = launch(path, cx) {
            eprintln!("Could not open Bluetooth Key Sync. {e:#}");
            std::process::exit(1);
        }
    });
    Ok(())
}

fn launch(path: Option<PathBuf>, cx: &mut App) -> Result<()> {
    cx.text_system()
        .add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-600.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-700.ttf")),
        ])
        .context("Could not load the typeface.")?;
    let minimum = size(px(540.), px(485.));
    let mut initial = size(px(760.), px(732.));
    if let Some(display) = cx.primary_display() {
        let area = display.visible_bounds().size;
        initial.width = (area.width - px(32.)).clamp(minimum.width, initial.width);
        initial.height = (area.height - px(76.)).clamp(minimum.height, initial.height);
    }
    let bounds = Bounds::centered(None, initial, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(minimum),
            window_decorations: Some(WindowDecorations::Server),
            titlebar: Some(TitlebarOptions {
                title: Some("Bluetooth Key Sync".into()),
                ..Default::default()
            }),
            app_id: Some("nz.jmw.bluetooth-key-sync".into()),
            ..Default::default()
        },
        move |window, cx| {
            graphics::check(window);
            window.set_window_title("Bluetooth Key Sync");
            let view = cx.new(|cx| Dashboard::new(path, window, cx));
            let weak = view.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                weak.upgrade().is_none_or(|view| {
                    !matches!(view.read(cx).pending, Some(Busy::Saving | Busy::Restoring))
                })
            });
            view
        },
    );
    cx.spawn(async move |_| {
        if let Err(e) = opening.await {
            eprintln!("Could not open the GPUI window. {e:#}");
            std::process::exit(1);
        }
    })
    .detach();
    cx.activate(true);
    Ok(())
}
