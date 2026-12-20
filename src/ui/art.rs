use gpui::{Hsla, Svg, prelude::*, px, svg};

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Adjust,
    Sync,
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
}

impl Icon {
    pub(super) const PRESETS: [(&'static str, Self); 8] = [
        ("input-keyboard", Self::Keyboard),
        ("input-mouse", Self::Mouse),
        ("audio-headphones", Self::Headphones),
        ("audio-headset", Self::Earbuds),
        ("audio-speakers", Self::Speaker),
        ("input-gaming", Self::Gamepad),
        ("phone", Self::Phone),
        ("computer", Self::Laptop),
    ];
    pub fn for_device(icon: Option<&str>, name: &str) -> Self {
        // An explicit choice in the editor wins over a heuristic from the name.
        if let Some((_, glyph)) = Self::PRESETS.iter().find(|(key, _)| Some(*key) == icon) {
            return *glyph;
        }
        let label = format!("{} {name}", icon.unwrap_or_default()).to_lowercase();
        for (tokens, icon) in [
            (&["mouse", "mx master", "trackpad", "trackball"][..], Self::Mouse),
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
            Self::Adjust => {
                "M3 6H8M12 6H21M3 18H13M17 18H21M8 6A2 2 0 1 0 12 6A2 2 0 1 0 8 6M13 18A2 2 0 1 0 17 18A2 2 0 1 0 13 18"
            }
            Self::Minus => "M4 12H20",
            Self::Plus => "M12 4V20M4 12H20",
            Self::Trash => {
                "M3 6H21M9 6V3H15V6M5 6L6.2 19Q6.4 21 8.4 21H15.6Q17.6 21 17.8 19L19 6M10 10V17M14 10V17"
            }
            Self::Sync => {
                // Draw the launcher mark on the header tile.
                const LOGO: &str = include_str!("../../dist/logo.svg");
                static MARK: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
                    LOGO.lines().filter(|line| !line.contains("id=\"tile\"")).collect()
                });
                return graphic(&MARK, width, ink);
            }
            Self::Bluetooth => "M6 6L18 17L12 22V2L18 7L6 18",
            Self::Windows => return graphic(WINDOWS, width, ink),
            Self::Linux => return graphic(LINUX, width, ink),
            Self::Left => "M21 12H3M11 4L3 12L11 20",
            Self::Right => "M3 12H21M13 4L21 12L13 20",
            Self::External => "M5 19L18.5 5.5M6 5.5H18.5V18",
            Self::Back => "M14.5 5.5L8 12L14.5 18.5",
            Self::More => "M9.5 5.5L16 12L9.5 18.5",
            Self::Swap => "M3 8H20L15.5 3.5M21 16H4L8.5 20.5",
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
            Self::Laptop => "M4 16V6Q4 4 6 4H18Q20 4 20 6V16M2 17H22L20 20H4Z",
            Self::Earbuds => {
                "M9.5 6A4 4 0 1 0 5.5 10H6.5V18A1.5 1.5 0 0 0 9.5 18ZM14.5 6A4 4 0 1 1 18.5 10H17.5V18A1.5 1.5 0 0 1 14.5 18Z"
            }
        };
        let weight = if matches!(self, Self::Check | Self::Left | Self::Right | Self::Bluetooth) {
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
