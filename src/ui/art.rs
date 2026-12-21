use gpui::{Hsla, Svg, prelude::*, px, svg};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Adjust,
    Copy,
    Down,
    Chip,
    Clock,
    Tag,
    Maximize,
    Restore,
    File,
    Export,
    Import,
    Eject,
    Sun,
    Moon,
    System,
    Pause,
    Play,
    Search,
    Plus,
    Minus,
    Trash,
    Bluetooth,
    Windows,
    Linux,
    Left,
    Right,
    External,
    Swap,
    Back,
    More,
    Close,
    Help,
    Refresh,
    Folder,
    Drive,
    Check,
    Undo,
    Shield,
    Warning,
    Lock,
    Eye,
    EyeOff,
    CircleCheck,
    Cable,
    Headphones,
    Mouse,
    Keyboard,
    Speaker,
    Gamepad,
    Phone,
    Laptop,
    Earbuds,
    Trackpad,
    Watch,
}

impl Icon {
    pub(super) const PRESETS: [(&'static str, Self); 10] = [
        ("input-keyboard", Self::Keyboard),
        ("input-mouse", Self::Mouse),
        ("input-touchpad", Self::Trackpad),
        ("audio-headphones", Self::Headphones),
        ("audio-headset", Self::Earbuds),
        ("audio-speakers", Self::Speaker),
        ("input-gaming", Self::Gamepad),
        ("phone", Self::Phone),
        ("computer", Self::Laptop),
        ("watch", Self::Watch),
    ];
    pub fn for_device(icon: Option<&str>, name: &str) -> Self {
        // An explicit choice in the editor wins over a heuristic from the name.
        if let Some((_, glyph)) = Self::PRESETS.iter().find(|(key, _)| Some(*key) == icon) {
            return *glyph;
        }
        let label = format!("{} {name}", icon.unwrap_or_default()).to_lowercase();
        for (tokens, icon) in [
            (&["trackpad", "touchpad"][..], Self::Trackpad),
            (&["watch", "fitbit", "garmin", "mi band"], Self::Watch),
            (&["mouse", "mx master", "trackball"], Self::Mouse),
            (&["keyboard", "mx keys", "keychron"], Self::Keyboard),
            (&["earbuds", "buds", "airpods", "wf-", "wireless ebs"], Self::Earbuds),
            (&["headphone", "audio-head", "headset", "wh-", "quietcomfort", "beats"], Self::Headphones),
            (&["gaming", "controller", "dualsense", "dualshock", "gamepad", "xbox"], Self::Gamepad),
            (&["speaker", "soundlink", "audio-card", "jbl"], Self::Speaker),
            (&["phone", "pixel", "galaxy"], Self::Phone),
            (&["computer", "laptop", "macbook"], Self::Laptop),
        ] {
            if tokens.iter().any(|word| label.contains(word)) {
                return icon;
            }
        }
        Self::Bluetooth
    }

    pub fn draw(self, width: f32, ink: Hsla) -> Svg {
        let path = match self {
            Self::Copy => {
                "M8 10Q8 8 10 8H19Q21 8 21 10V19Q21 21 19 21H10Q8 21 8 19ZM15 5Q15 3 13 3H5Q3 3 3 5V13Q3 15 5 15"
            }
            Self::Down => "M5.5 9.5L12 16L18.5 9.5",
            Self::Chip => {
                "M7 5H17Q19 5 19 7V17Q19 19 17 19H7Q5 19 5 17V7Q5 5 7 5M9 9H15V15H9ZM9 2V5M15 2V5M9 19V22M15 19V22M2 9H5M2 15H5M19 9H22M19 15H22"
            }
            Self::Clock => "M12 2.5A9.5 9.5 0 1 1 12 21.5A9.5 9.5 0 1 1 12 2.5M12 6.5V12L16 14.5",
            Self::Tag => {
                "M4 3H12L21 12Q22 13 21 14L14 21Q13 22 12 21L3 12V4Q3 3 4 3ZM7 7A1 1 0 1 1 9 7A1 1 0 1 1 7 7"
            }
            Self::Adjust => {
                "M3 6H8M12 6H21M3 18H13M17 18H21M8 6A2 2 0 1 0 12 6A2 2 0 1 0 8 6M13 18A2 2 0 1 0 17 18A2 2 0 1 0 13 18"
            }
            Self::Minus => "M4 12H20",
            Self::Plus => "M12 4V20M4 12H20",
            Self::Trash => {
                "M3 6H21M9 6V3H15V6M5 6L6.2 19Q6.4 21 8.4 21H15.6Q17.6 21 17.8 19L19 6M10 10V17M14 10V17"
            }
            Self::Maximize => "M5 5H19V19H5Z",
            Self::Restore => "M4 8H16V20H4ZM8 8V4H20V16H16",
            Self::File => "M6 2H14L20 8V22H6Q4 22 4 20V4Q4 2 6 2ZM14 2V8H20M9 13H15M9 17H15",
            Self::Export => "M12 15V3M7 8L12 3L17 8M4 14V19Q4 21 6 21H18Q20 21 20 19V14",
            Self::Import => "M12 3V15M7 10L12 15L17 10M4 14V19Q4 21 6 21H18Q20 21 20 19V14",
            Self::Eject => "M3 15H21L12 4ZM3 20H21",
            Self::Sun => {
                "M12 2V4M12 20V22M2 12H4M20 12H22M5 5L6.5 6.5M17.5 17.5L19 19M5 19L6.5 17.5M17.5 6.5L19 5M7 12A5 5 0 1 0 17 12A5 5 0 1 0 7 12"
            }
            Self::Moon => "M20.5 14A9 9 0 1 1 10 3.5Q7 17 20.5 14Z",
            Self::System => "M4 4H20Q22 4 22 6V16H2V6Q2 4 4 4ZM12 16V20M7 20H17",
            Self::Pause => "M8 5V19M16 5V19",
            Self::Play => "M6 4L20 12L6 20Z",
            Self::Search => "M3 10A7 7 0 1 0 17 10A7 7 0 1 0 3 10M15 15L21 21",
            Self::Bluetooth => "M6 6L18 17L12 22V2L18 7L6 18",
            Self::Windows => return graphic(WINDOWS, width, ink),
            Self::Linux => return graphic(LINUX, width, ink),
            Self::Left => "M21 12H3M11 4L3 12L11 20",
            Self::Right => "M3 12H21M13 4L21 12L13 20",
            Self::External => "M5 19L18.5 5.5M6 5.5H18.5V18",
            Self::Back => "M14.5 5.5L8 12L14.5 18.5",
            Self::More => "M9.5 5.5L16 12L9.5 18.5",
            Self::Swap => {
                "M3.5 6.75H20.5M16.25 2.5L20.5 6.75L16.25 11M20.5 17.25H3.5M7.75 13L3.5 17.25L7.75 21.5"
            }
            Self::Close => "M5.5 5.5L18.5 18.5M18.5 5.5L5.5 18.5",
            Self::Help => {
                "M21.5 12A9.5 9.5 0 1 1 2.5 12A9.5 9.5 0 1 1 21.5 12ZM9.3 9C10 5.8 15.1 6 15.1 9C15.1 11.3 12 11.3 12 13.3M12 16.7V16.9"
            }
            Self::Refresh => "M20.3 5V10H15.3M20.1 9A8.5 8.5 0 1 0 19.8 16",
            Self::Folder => {
                "M2.5 6Q2.5 4 4.5 4H9L11.5 7H19.5Q21.5 7 21.5 9V18Q21.5 20 19.5 20H4.5Q2.5 20 2.5 18ZM3 10H21"
            }
            Self::Drive => {
                "M2.5 14L5.5 5.5Q6 4 7.5 4H16.5Q18 4 18.5 5.5L21.5 14M2.5 15Q2.5 13 4.5 13H19.5Q21.5 13 21.5 15V18Q21.5 20 19.5 20H4.5Q2.5 20 2.5 18ZM6 16.5H6.1M9.5 16.5H9.6"
            }
            Self::Check => "M4 12L9.5 17.5L20 6.5",
            Self::CircleCheck => "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM7.5 12L10.5 15L16.5 9",
            Self::Undo => "M8 4L3 9L8 14M3 9H15A5.5 5.5 0 0 1 15 20H10",
            Self::Shield => "M12 2L20 5V11Q20 17.5 12 22Q4 17.5 4 11V5ZM8.7 11.5L11.1 14L15.7 9.5",
            Self::Warning => {
                "M10.5 4Q12 1 13.5 4L22 18Q23 20.5 20 20.5H4Q1 20.5 2 18ZM12 9V13M12 16.5V16.7"
            }
            Self::Lock => {
                "M6 10H18Q20 10 20 12V19Q20 21 18 21H6Q4 21 4 19V12Q4 10 6 10ZM7.5 10V7A4.5 4.5 0 0 1 16.5 7V10M12 14.5V16.5"
            }
            Self::Eye => {
                "M2 12Q7 5 12 5Q17 5 22 12Q17 19 12 19Q7 19 2 12ZM9 12A3 3 0 1 0 15 12A3 3 0 1 0 9 12"
            }
            Self::EyeOff => {
                "M2 12Q7 5 12 5Q17 5 22 12Q17 19 12 19Q7 19 2 12ZM9 12A3 3 0 1 0 15 12A3 3 0 1 0 9 12M4 3L20 21"
            }
            Self::Cable => {
                "M13 7L15 5A4.5 4.5 0 0 1 21 11L17 15Q14.5 17.5 11.5 15M11 17L9 19A4.5 4.5 0 0 1 3 13L7 9Q9.5 6.5 12.5 9M9 15L15 9"
            }
            Self::Headphones => {
                "M3 15V12A9 9 0 0 1 21 12V15M3 14Q3 12 5 12H6Q8 12 8 14V19Q8 21 6 21H5Q3 21 3 19ZM21 14Q21 12 19 12H18Q16 12 16 14V19Q16 21 18 21H19Q21 21 21 19Z"
            }
            Self::Mouse => "M5 9A7 7 0 0 1 19 9V15A7 7 0 0 1 5 15ZM12 6V10",
            Self::Keyboard => {
                "M1.5 7Q1.5 5 3.5 5H20.5Q22.5 5 22.5 7V17Q22.5 19 20.5 19H3.5Q1.5 19 1.5 17ZM5.5 9H5.6M9.8 9H9.9M14.1 9H14.2M18.4 9H18.5M5.5 12H5.6M9.8 12H9.9M14.1 12H14.2M18.4 12H18.5M8 15.3H16"
            }
            Self::Speaker => {
                "M5 4Q5 2 7 2H17Q19 2 19 4V20Q19 22 17 22H7Q5 22 5 20ZM15.8 14.7A3.8 3.8 0 1 1 8.2 14.7A3.8 3.8 0 0 1 15.8 14.7ZM12 6V6.4"
            }
            Self::Gamepad => {
                "M7 6H17Q20.5 6 21.3 10.8L22.5 17Q22.5 21 19 19L15.6 15.5H8.4L5 19Q1.5 21 1.5 17L2.7 10.8Q3.5 6 7 6ZM5.5 10.8H9.5M7.5 8.8V12.8M15.4 11.9H15.6M17.7 9.5H17.9"
            }
            Self::Phone => {
                "M6 4.5Q6 2 8.5 2H15.5Q18 2 18 4.5V19.5Q18 22 15.5 22H8.5Q6 22 6 19.5ZM11 18.5H13"
            }
            Self::Watch => {
                "M9 2H15L16 5M8 5L9 2M9 22H15L16 19M8 19L9 22M8 5H16Q19 5 19 8V16Q19 19 16 19H8Q5 19 5 16V8Q5 5 8 5M12 8V12L15 14"
            }
            Self::Trackpad => "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4M2 15H22M12 15V20",
            Self::Laptop => "M4 16V6Q4 4 6 4H18Q20 4 20 6V16M2 17H22L20 20H4Z",
            Self::Earbuds => {
                "M9.5 6A4 4 0 1 0 5.5 10H6.5V18A1.5 1.5 0 0 0 9.5 18ZM14.5 6A4 4 0 1 1 18.5 10H17.5V18A1.5 1.5 0 0 1 14.5 18Z"
            }
        };
        let weight =
            if matches!(self, Self::Check | Self::Left | Self::Right | Self::Swap | Self::Bluetooth) {
                2.25
            } else {
                1.8
            };
        graphic(
            &format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="{weight}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            ),
            width,
            ink,
        )
    }
}

fn graphic(data: &str, width: f32, ink: Hsla) -> Svg {
    svg().data(data.as_bytes()).size(px(width)).flex_none().text_color(ink)
}

const WINDOWS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path d="M2 2h20.6v20.6H2zm23.4 0H46v20.6H25.4zM2 25.4h20.6V46H2zm23.4 0H46V46H25.4z"/></svg>"#;
const LINUX: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path fill-rule="evenodd" d="M32 2C20 2 19 11 19 20C19 28 7 33 9 45L7 49C5 50 3 50 3 53L2 56C2 59 12 58 16 61C22 64 24 60 26 59Q32 60 38 59C41 64 46 62 49 60L61 55Q64 53 58 50L56 45Q59 38 50 27C43 18 49 2 32 2ZM30.7 18Q29.4 13 26.3 13Q22.4 13 23.1 19.2L24.6 21.5L26.3 20.4C24.3 16.2 28.3 14.6 28.6 19L30.7 18ZM33 18C33 11 42 11 41.3 18.8Q41.3 21 39.5 22L37.3 20.6C40 16.7 35.5 14.1 35 19.2ZM22.7 23Q25 29 31.3 30Q39.3 28 40.7 23Q37.5 20 31.4 19.6Q26 20 22.7 23ZM22 26Q26.5 31.6 31 31.8Q36 31.4 41.6 26.7C43.4 35 50.3 39 47 46L42.5 46C39 46 41 53 37.5 55Q32 58 26.4 55Q25 50 20 47L16 43Q15 38 22 26ZM7 54L12 52L14 46Q16 46 23.3 56.2Q24 60 19 58.6Q11 55.7 7 56ZM43 57L44 49Q48 51.5 52 47L54 52L58 53L45 59Q42 59.5 43 57Z"/>
<path d="M26 23Q31 26.7 37 23Q32 29 26 23Z"/></svg>"#;

use gpui::{App, DevicePixels, RenderImage, SvgSize, img, size};
use std::sync::Arc;

/// Render at the monitor’s density, close to the size each part will occupy.
/// A large texture sampled down to a small key loses its thin outlines.
pub(super) struct Artwork {
    pub scale: f32,
    logo: Arc<RenderImage>,
    pub windows: Arc<RenderImage>,
    pub linux: Arc<RenderImage>,
    hardware: Vec<(Icon, Arc<RenderImage>)>,
}

impl Artwork {
    pub fn load(cx: &App, scale: f32) -> anyhow::Result<Self> {
        let renderer = cx.svg_renderer();
        let render = |bytes: &[u8], width: f32| {
            let pixels = DevicePixels((scale * width).ceil() as i32);
            renderer.render_parsed(&renderer.parse_svg(bytes)?, SvgSize::Size(size(pixels, pixels)))
        };
        Ok(Self {
            scale,
            logo: render(include_bytes!("../../dist/logo.svg"), 44.)?,
            windows: render(include_bytes!("../../assets/keyway/windows.svg"), 220.)?,
            linux: render(include_bytes!("../../assets/keyway/linux.svg"), 220.)?,
            hardware: vec![
                (Icon::Drive, render(include_bytes!("../../assets/keyway/drive.svg"), 52.)?),
                (Icon::Lock, render(include_bytes!("../../assets/keyway/locked.svg"), 60.)?),
                (Icon::Folder, render(include_bytes!("../../assets/keyway/folder.svg"), 108.)?),
                (Icon::Mouse, render(include_bytes!("../../assets/keyway/mouse.svg"), 48.)?),
                (Icon::Keyboard, render(include_bytes!("../../assets/keyway/keyboard.svg"), 48.)?),
                (Icon::Headphones, render(include_bytes!("../../assets/keyway/headphones.svg"), 48.)?),
                (Icon::Earbuds, render(include_bytes!("../../assets/keyway/earbuds.svg"), 48.)?),
                (Icon::Laptop, render(include_bytes!("../../assets/keyway/laptop.svg"), 48.)?),
                (Icon::Phone, render(include_bytes!("../../assets/keyway/phone.svg"), 48.)?),
                (Icon::Gamepad, render(include_bytes!("../../assets/keyway/gamepad.svg"), 48.)?),
                (Icon::Trackpad, render(include_bytes!("../../assets/keyway/trackpad.svg"), 48.)?),
                (Icon::Watch, render(include_bytes!("../../assets/keyway/watch.svg"), 48.)?),
                (Icon::Bluetooth, render(include_bytes!("../../assets/keyway/bluetooth.svg"), 48.)?),
                (Icon::Speaker, render(include_bytes!("../../assets/keyway/speaker.svg"), 48.)?),
            ],
        })
    }

    pub fn hardware(&self, icon: Icon, width: f32, ink: Hsla) -> gpui::AnyElement {
        match self.hardware.iter().find(|(kind, _)| *kind == icon) {
            Some((_, art)) => img(art.clone()).size(px(width)).flex_none().into_any_element(),
            None => gpui::div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(width))
                .flex_none()
                .child(icon.draw(width * 0.7, ink))
                .into_any_element(),
        }
    }

    pub fn brand(&self, width: f32) -> impl IntoElement + use<> {
        img(self.logo.clone()).size(px(width)).flex_none()
    }

    pub fn window_icon(cx: &App) -> Option<Arc<image::RgbaImage>> {
        let logo =
            cx.svg_renderer().render_single_frame(include_bytes!("../../dist/logo.svg"), 0.5).ok()?;
        let mut pixels = logo.as_bytes(0)?.to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let size = logo.size(0);
        image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels).map(Arc::new)
    }
}
