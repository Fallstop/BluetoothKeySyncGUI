mod advanced;
mod art;
mod bluetooth;
mod breadcrumbs;
mod chrome;
mod config;
mod controls;
mod deck;
mod devices;
mod drives;
mod field;
mod flow;
mod graphics;
mod input;
mod masked;
mod motion;
mod pages;
mod pairing;
mod review;
mod routing;
mod scroll;
mod theme;
mod unlock;

use std::{collections::BTreeSet, env, path::PathBuf, time::Instant};

use crate::{
    Address, DeviceAction, Direction, Link, Receipt, Report, Selection, Session, discovery::Source,
};
use anyhow::{Context as _, Result};
use gpui::{
    App, Bounds, Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton, Render, ScrollHandle,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowOptions, point, prelude::*, px, size,
};

use art::{Artwork, Icon};
use controls::column;
use theme::{Palette, Theme};

const NAME: &str = "Keyway";
const APP_ID: &str = "nz.jmw.bluetooth-key-sync";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Drives,
    Unlock,
    Devices,
    Detail(Row),
    Advanced(Row),
    Configuration(Option<Row>),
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
    Minimize,
    Fold,
    Zoom,
    SetTheme(Theme),
    Back,
    Breadcrumb(Page),
    DiscardDraft,
    Compare,
    SubmitUnlock,
    PasteUnlock,
    ToggleUnlockFormat,
    RecoveryHelp(unlock::Recovery),
    Refresh,
    PauseMotion,
    BluetoothSettings,
    Help,
    Toggle(Link),
    Route(Link, Direction),
    FindDevice,
    CloseFind,
    SelectAll,
    ClearQueue,
    Switch,
    SetTarget(Direction),
    ReverseOne(Link),
    Detail(Row),
    Manual(Row),
    Stage(DeviceAction),
    UnqueueSetting(usize),
    UnqueueCreation(usize),
    OpenSettings(Row, Direction),
    Edit(advanced::Edit),
    Config(config::FileAction),
    Accept(Link),
    Different(Link),
    Search(usize),
    ChoosePeer(Address),
    Pair,
    ManualPin,
    SubmitPin,
    UnqueuePair(usize),
    UnqueueExport,
    SaveApp,
    Review,
    Apply,
    Undo,
    Restore,
    Devices,
    Dismiss,
    CopyBackup,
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

enum Notice {
    Discard(Page),
    Warning(String),
    Saved(String),
}

struct Dashboard {
    focus: FocusHandle,
    scroll: ScrollHandle,
    devices_scroll: ScrollHandle,
    filter: Option<gpui::Entity<input::Input>>,
    behind_help: Option<ScrollHandle>,
    rows: std::cell::RefCell<Vec<FocusHandle>>,
    dragging: Option<f32>,
    page_opened: Instant,
    art: Artwork,
    layout: chrome::Layout,
    folded_from: Option<chrome::FoldOrigin>,
    region: chrome::InputRegion,
    active: bool,
    bluetooth: Option<bluetooth::Panel>,
    palette: Palette,
    reduced: bool,
    motion_paused: bool,
    compact: bool,
    page: Page,
    help: bool,
    info: Option<Notice>,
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
    config: Option<config::Sheet>,
    import_file: Option<config::ImportFile>,
    separate: BTreeSet<Link>,
    search: Option<pairing::Search>,
    pin: Option<pairing::Pin>,
    manual_pin: bool,
    search_id: u64,
    finished: routing::Targets,
    finished_settings: usize,
    receipt: Option<Receipt>,
    finished_actions: Vec<DeviceAction>,
    restored: bool,
}

impl Dashboard {
    fn new(path: Option<PathBuf>, art: Artwork, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            focus,
            scroll: ScrollHandle::new(),
            devices_scroll: ScrollHandle::new(),
            filter: None,
            behind_help: None,
            rows: Default::default(),
            dragging: None,
            page_opened: Instant::now(),
            art,
            layout: Default::default(),
            region: chrome::InputRegion::new(window),
            folded_from: None,
            active: window.is_window_active(),
            bluetooth: bluetooth::Panel::discover(),
            palette: Theme::palette(window, cx),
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
            config: None,
            import_file: None,
            separate: BTreeSet::new(),
            search: None,
            pin: None,
            manual_pin: false,
            search_id: 0,
            finished: Default::default(),
            finished_settings: 0,
            receipt: None,
            finished_actions: Vec::new(),
            restored: false,
        };
        // Transient controls such as Clear queue disappear on activation.
        // Keep keyboard shortcuts available when their focus handle goes away.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            this.active = window.is_window_active();
            if this.active {
                cx.dismiss_system_notification(APP_ID).detach();
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()).detach();
        cx.observe_window_visibility(window, |_, _, _, cx| cx.notify()).detach();
        this.find(path, cx);
        this
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if (self.page == Page::Unlock || self.pin.is_some())
            && !self.help
            && self.secret_key(event, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        if cx.has_active_drag() {
            if event.keystroke.key == "escape" {
                cx.stop_active_drag(window);
                cx.stop_propagation();
            }
            return;
        }
        let stroke = &event.keystroke;
        let control = stroke.modifiers.control;
        let searching = self.filter.as_ref().is_some_and(|input| input.read(cx).focused(window));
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
            "escape" if event.is_held => return,
            "escape" if !self.help && matches!(self.info, Some(Notice::Discard(_))) => Action::Dismiss,
            "escape" if !self.help && self.editor.is_some() => {
                self.parent_page(self.page).map_or(Action::Back, Action::Breadcrumb)
            }
            "escape" if !self.help && self.page == Page::Devices && self.filter.is_some() => {
                Action::CloseFind
            }
            "escape" => Action::Back,
            "f" if control && !self.help && self.page == Page::Devices => Action::FindDevice,
            "e" if control && !self.help && !event.is_held => match self.page {
                Page::Devices => config::EXPORT,
                Page::Detail(row) => Action::Config(config::FileAction::Open(Some(row))),
                _ => return,
            },
            "i" if control
                && !event.is_held
                && !self.help
                && matches!(self.page, Page::Drives | Page::Devices | Page::Configuration(_)) =>
            {
                config::IMPORT
            }
            "q" | "w" if control => {
                if self.pending.is_none() {
                    window.remove_window();
                }
                return;
            }
            "f1" => Action::Help,
            "b" if control && !event.is_held => Action::Fold,
            "d" if !control
                && !stroke.modifiers.alt
                && !self.help
                && self.page == Page::Devices
                && !searching
                && !event.is_held =>
            {
                Action::Switch
            }
            "r" if control && !self.help && matches!(self.page, Page::Drives | Page::Devices) => {
                Action::Refresh
            }
            "a" if control
                && !self.help
                && !event.is_held
                && matches!(self.page, Page::Configuration(_)) =>
            {
                Action::Config(config::FileAction::All)
            }
            "a" if control
                && !self.help
                && !event.is_held
                && self.page == Page::Devices
                && self.filter.is_none() =>
            {
                Action::SelectAll
            }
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

    fn managing(&self) -> bool {
        !self.queue.actions.is_empty()
            || !self.queue.settings.is_empty()
            || !self.queue.creations.is_empty()
            || self.extras.len() > 0
    }

    fn queued(&self) -> usize {
        self.queue.len() + self.extras.len()
    }

    fn notice(&mut self, text: impl ToString) {
        self.info = Some(Notice::Warning(text.to_string()));
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = chrome::Layout::measure(window);
        if self.layout != layout {
            if self.layout.folded != layout.folded {
                self.page_opened = Instant::now();
                self.hover_direction = false;
            }
            self.region.sync(layout, window);
            self.layout = layout;
        }
        if window.scale_factor() != self.art.scale
            && let Ok(art) = Artwork::load(cx, window.scale_factor())
        {
            self.art = art;
        }
        self.compact = layout.compact();
        self.palette = Theme::palette(window, cx);
        let p = self.palette;
        self.reduced = self.motion_paused || cx.reduce_motion();
        self.update_motion(window, cx.power_mode());
        let root = column()
            .id("main")
            .track_focus(&self.focus)
            .size_full()
            .font_family("DM Sans")
            .text_size(px(15.))
            .line_height(px(21.))
            .when(!layout.floating, |el| el.bg(gpui::rgb(0x101329)))
            .text_color(p.ink)
            .on_key_down(cx.listener(Self::keys))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_scroll))
            .on_mouse_move(cx.listener(Self::drag_scroll))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = None))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                if !this.help
                    && this.pending.is_none()
                    && let [path] = files.paths()
                {
                    match this.page {
                        Page::Drives if !config::ImportFile::matches(path) => {
                            this.find(Some(path.to_owned()), cx);
                        }
                        Page::Drives | Page::Devices | Page::Configuration(_) => {
                            this.load_configuration(Some(path.to_owned()), cx);
                        }
                        _ => {}
                    }
                }
            }));
        let mut frame = column()
            .size_full()
            .max_w(px(960.))
            .px(px(layout.pad()))
            .when(!layout.folded, |el| el.child(self.header(window, cx)))
            .when(layout.folded, |el| el.pt(px(12.)));
        if !self.help
            && let Some(info) = &self.info
        {
            frame = frame.child(self.notification(info, cx));
        }
        let page = if self.pin.is_some() {
            self.pin_page(window, cx)
        } else if let Some(busy) = self.pending {
            self.loading(busy)
        } else if self.help {
            self.guide(cx)
        } else {
            match self.page {
                Page::Drives => self.drives(cx),
                Page::Unlock => self.unlock_page(window, cx),
                Page::Devices => self.devices(cx),
                Page::Configuration(_) => self.configuration_page(cx),
                Page::Advanced(_) => self.settings_page(cx),
                Page::Detail(row) | Page::Manual(row) => self.details(row, cx),
                Page::Nearby(index) => self.nearby(index, cx),
                Page::Review => self.review(cx),
                Page::Undo => self.undo(cx),
                Page::Complete => self.complete(cx),
            }
        };
        let page = self.present_page(page, window);
        root.child(self.deck(window, cx))
            .child(layout.face(p).child(frame.child(page)))
            .children(layout.hinges(self.fold_width(window, cx).is_some(), cx))
            .when(self.pending.is_none(), |el| el.child(self.scrollbar()))
            .child(layout.resize(window))
    }
}

pub fn run(path: Option<PathBuf>) -> Result<()> {
    anyhow::ensure!(
        env::var_os("WAYLAND_DISPLAY").is_some() || env::var_os("DISPLAY").is_some(),
        "Run Keyway in your Linux desktop session."
    );
    gpui_platform::application().run(move |cx: &mut App| {
        if let Err(e) = launch(path, cx) {
            eprintln!("Could not open Keyway. {e:#}");
            std::process::exit(1);
        }
    });
    Ok(())
}

fn launch(path: Option<PathBuf>, cx: &mut App) -> Result<()> {
    cx.set_app_identity(APP_ID, NAME);
    theme::watch_accessibility(cx);
    let art = Artwork::load(cx, 1.).context("Could not load the keycaps.")?;
    cx.text_system()
        .add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/SpaceGrotesk-Bold.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-600.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/DM-Sans-700.ttf")),
        ])
        .context("Could not load the typeface.")?;
    let minimum = size(px(540.), px(485.));
    let mut initial = size(px(chrome::INITIAL_WIDTH), px(736.));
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
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Transparent,
            icon: Artwork::window_icon(cx),
            titlebar: Some(TitlebarOptions { title: Some(NAME.into()), ..Default::default() }),
            app_id: Some(APP_ID.into()),
            ..Default::default()
        },
        move |window, cx| {
            graphics::check(window);
            window.set_window_title(NAME);
            let view = cx.new(|cx| Dashboard::new(path, art, window, cx));
            let handle = window.window_handle();
            cx.on_system_notification_response(move |response, cx| {
                if response.tag.as_ref() == APP_ID {
                    cx.activate(true);
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                }
            });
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
