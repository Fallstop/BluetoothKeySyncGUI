//! Only the work surface changes with the desktop. The two key colours always
//! mean the same thing, including when a batch goes in both directions.
use ashpd::desktop::settings::{APPEARANCE_NAMESPACE, CONTRAST_KEY, REDUCED_MOTION_KEY, Settings};
use futures_lite::StreamExt;
use gpui::{
    App, Background, Global, Hsla, Window, WindowAppearance, linear_color_stop, linear_gradient, rgb,
};
use zbus::zvariant::OwnedValue;

struct HighContrast(bool);
impl Global for HighContrast {}

fn preference(key: &str, value: &OwnedValue, cx: &mut App) {
    let Ok(value) = u32::try_from(value) else { return };
    match key {
        REDUCED_MOTION_KEY => cx.set_reduce_motion(value == 1),
        CONTRAST_KEY => {
            cx.set_global(HighContrast(value == 1));
            cx.refresh_windows();
        }
        _ => {}
    }
}

// GPUI follows the desktop colour scheme on Linux. The other appearance
// preferences are optional, including on desktops with a settings portal.
pub(super) fn watch_accessibility(cx: &mut App) {
    cx.spawn(async move |cx| {
        let Ok(settings) = Settings::new().await else { return };
        let changes = settings.receive_setting_changed().await;
        if let Ok(all) = settings.read_all(&[APPEARANCE_NAMESPACE]).await
            && let Some(values) = all.get(APPEARANCE_NAMESPACE)
        {
            cx.update(|cx| {
                for (key, value) in values {
                    preference(key, value, cx);
                }
            });
        }
        if let Ok(mut changes) = changes {
            while let Some(change) = changes.next().await {
                if change.namespace() == APPEARANCE_NAMESPACE {
                    cx.update(|cx| preference(change.key(), change.value(), cx));
                }
            }
        }
    })
    .detach();
}

pub(super) const DISPLAY: &str = "Space Grotesk";
pub(super) const BLUE: u32 = 0x4652e9;
pub(super) const GOLD: u32 = 0xffd35c;
pub(super) const NAVY: u32 = 0x171937;
pub(super) const MINT: u32 = 0x6af5c9;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Global for Theme {}

impl Theme {
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    pub fn palette(window: &Window, cx: &App) -> Palette {
        let dark = match Self::current(cx) {
            Self::System => {
                matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
            }
            Self::Dark => true,
            Self::Light => false,
        };
        let mut palette = Palette::new(dark);
        if cx.try_global::<HighContrast>().is_some_and(|v| v.0) {
            palette.paper = if dark { gpui::black() } else { gpui::white() };
            palette.ink = if dark { gpui::white() } else { gpui::black() };
            palette.muted = palette.ink;
            palette.line = palette.ink.opacity(0.68);
        }
        palette
    }
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub paper: Hsla,
    pub tile: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub tint: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub danger: Hsla,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let pair = |light, night| rgb(if dark { night } else { light }).into();
        Self {
            dark,
            paper: pair(0xf7f8ff, 0x1b1d32),
            tile: pair(0xffffff, 0x262940),
            ink: pair(NAVY, 0xf5f6ff),
            muted: pair(0x5e637e, 0xb1b6d1),
            line: pair(0xd7dbea, 0x414561),
            hover: pair(0xe9ecf8, 0x323653),
            accent: pair(0x3944ce, 0xa9b5ff),
            tint: pair(0xe5e9ff, 0x303769),
            ok: pair(0x0a745d, MINT),
            warn: pair(0x924610, 0xffcd79),
            danger: pair(0xac293f, 0xff95a0),
        }
    }
}

pub(super) fn gradient(start: u32, end: u32) -> Background {
    linear_gradient(180., linear_color_stop(rgb(start), 0.), linear_color_stop(rgb(end), 1.))
}
