//! The window's colors and icons.

use std::borrow::Cow;

use gpui::{
    App, AssetSource, Font, Hsla, Pixels, SharedString, TextRun, Window, WindowAppearance, black,
    hsla, rgba, white,
};
use gpui_base::{ColorTokens, Theme};

/// Shades of ink on a see-through sheet. Amber marks the caret, the selection and
/// text that isn't saved. Green marks what worked.
#[derive(Clone, Copy)]
pub struct Palette {
    pub sheet: Hsla,
    /// Laid over the sheet behind the open prompt.
    pub page: Hsla,
    pub edge: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub faint: Hsla,
    pub highlight: Hsla,
    pub amber: Hsla,
    pub red: Hsla,
    pub green: Hsla,
}

impl Palette {
    pub fn new(appearance: WindowAppearance) -> Self {
        // Only macOS blurs what is behind the window everywhere. Without the blur,
        // whatever is back there would run through the text.
        let sheet = if cfg!(target_os = "macos") { 0.84 } else { 1. };
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                sheet: hsla(240. / 360., 0.05, 0.115, sheet),
                page: white().opacity(0.028),
                edge: white().opacity(0.14),
                line: white().opacity(0.09),
                hover: white().opacity(0.05),
                selected: white().opacity(0.11),
                text: white().opacity(0.92),
                secondary: white().opacity(0.58),
                faint: white().opacity(0.4),
                highlight: rgba(0xffc53d40).into(),
                amber: rgba(0xffc53dff).into(),
                red: rgba(0xff7b72ff).into(),
                green: rgba(0x32d74bff).into(),
            },
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self {
                sheet: hsla(240. / 360., 0.05, 0.965, sheet),
                page: white().opacity(0.6),
                edge: black().opacity(0.12),
                line: black().opacity(0.09),
                hover: black().opacity(0.04),
                selected: black().opacity(0.08),
                text: black().opacity(0.86),
                secondary: black().opacity(0.58),
                faint: black().opacity(0.45),
                highlight: rgba(0xf5b8004d).into(),
                amber: rgba(0x9a6700ff).into(),
                red: rgba(0xc62828ff).into(),
                green: rgba(0x28b84aff).into(),
            },
        }
    }
}

/// Matches the text fields' scrollbar to the window.
pub fn apply(appearance: WindowAppearance, cx: &mut App) {
    Theme::global_mut(cx).tokens.colors = match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => ColorTokens::dark(),
        WindowAppearance::Light | WindowAppearance::VibrantLight => ColorTokens::light(),
    };
}

/// The system's own font on macOS. Linux has no such name for it, and gpui's
/// stand-in there ignores weights, so take the first common desktop font.
pub fn font(cx: &App) -> SharedString {
    const LINUX: [&str; 5] = ["Adwaita Sans", "Inter", "Cantarell", "Noto Sans", "Ubuntu"];
    let installed = cx.text_system().all_font_names();
    LINUX
        .into_iter()
        .filter(|_| cfg!(target_os = "linux"))
        .find(|font| installed.iter().any(|name| name == font))
        .unwrap_or(".SystemUIFont")
        .into()
}

/// How wide these words are on one line.
pub fn text_width(words: &str, font: Font, size: Pixels, window: &Window) -> Pixels {
    let run = TextRun {
        len: words.len(),
        font,
        color: Default::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = window.text_system();
    let line = text.shape_line(words.to_owned().into(), size, &[run], None);
    line.width.ceil()
}

pub struct Icons;

pub const SEARCH: &str = "search.svg";
pub const PLUS: &str = "plus.svg";
pub const TRASH: &str = "trash.svg";
pub const PENCIL: &str = "pencil.svg";
pub const TAG: &str = "tag.svg";
pub const CHEVRON: &str = "chevron.svg";
pub const PIN: &str = "pin.svg";
pub const INSERT: &str = "insert.svg";
pub const CROSS: &str = "cross.svg";

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let icon: Option<&[u8]> = match path {
            SEARCH => Some(include_bytes!("../icons/search.svg")),
            PLUS => Some(include_bytes!("../icons/plus.svg")),
            TRASH => Some(include_bytes!("../icons/trash.svg")),
            PENCIL => Some(include_bytes!("../icons/pencil.svg")),
            TAG => Some(include_bytes!("../icons/tag.svg")),
            CHEVRON => Some(include_bytes!("../icons/chevron.svg")),
            PIN => Some(include_bytes!("../icons/pin.svg")),
            INSERT => Some(include_bytes!("../icons/insert.svg")),
            CROSS => Some(include_bytes!("../icons/cross.svg")),
            _ => None,
        };
        Ok(icon.map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![
            SEARCH.into(),
            PLUS.into(),
            TRASH.into(),
            PENCIL.into(),
            TAG.into(),
            CHEVRON.into(),
            PIN.into(),
            INSERT.into(),
            CROSS.into(),
        ])
    }
}
