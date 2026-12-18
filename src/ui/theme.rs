//! Colour palette and typography for the app. Resolved palettes (dark, light and a VS Code
//! inspired one) keep the views simple: pages receive a \`Palette\` and pick named colours from it.

use rune::Color;

use crate::config::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub sidebar: Color,
    pub surface: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub input_bg: Color,
    pub border: Color,
    pub border_strong: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_press: Color,
    pub accent_soft: Color,
    pub on_accent: Color,
    pub green: Color,
    pub green_soft: Color,
    pub amber: Color,
    pub amber_soft: Color,
    pub red: Color,
    pub red_soft: Color,
    pub purple: Color,
    pub purple_soft: Color,
    pub cyan: Color,
    pub cyan_soft: Color,
    pub shadow: Color,
}

/// Resolve a palette for a concrete theme. `ThemeMode::System` should be resolved by the
/// caller (see `ui::resolve_palette`); here it falls back to the dark palette.
pub fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => light_palette(),
        ThemeMode::VsCode => vscode_palette(),
        ThemeMode::Dark | ThemeMode::System => dark_palette(),
    }
}

fn dark_palette() -> Palette {
    Palette {
        dark: true,
        bg: Color::srgb(0x0B0F16),
        sidebar: Color::srgb(0x080B11),
        surface: Color::srgb(0x111722),
        surface2: Color::srgb(0x161E2C),
        surface3: Color::srgb(0x1E293A),
        input_bg: Color::srgb(0x0D131D),
        border: Color::srgb(0x212C3E),
        border_strong: Color::srgb(0x2D3B52),
        text: Color::srgb(0xEEF3FA),
        muted: Color::srgb(0x98A6BC),
        faint: Color::srgb(0x687892),
        accent: Color::srgb(0x5B9BFF),
        accent_hover: Color::srgb(0x79AEFF),
        accent_press: Color::srgb(0x4A88EB),
        accent_soft: Color::srgb(0x5B9BFF).alpha(0.15),
        on_accent: Color::srgb(0x07101E),
        green: Color::srgb(0x3ED598),
        green_soft: Color::srgb(0x3ED598).alpha(0.14),
        amber: Color::srgb(0xF5B84B),
        amber_soft: Color::srgb(0xF5B84B).alpha(0.14),
        red: Color::srgb(0xFF737A),
        red_soft: Color::srgb(0xFF737A).alpha(0.14),
        purple: Color::srgb(0xB39BFF),
        purple_soft: Color::srgb(0xB39BFF).alpha(0.14),
        cyan: Color::srgb(0x58D5E8),
        cyan_soft: Color::srgb(0x58D5E8).alpha(0.14),
        shadow: Color::srgba_u8(0, 0, 0, 70),
    }
}

fn light_palette() -> Palette {
    Palette {
        dark: false,
        bg: Color::srgb(0xF2F4F8),
        sidebar: Color::srgb(0xFFFFFF),
        surface: Color::srgb(0xFFFFFF),
        surface2: Color::srgb(0xF5F7FB),
        surface3: Color::srgb(0xEBEFF6),
        input_bg: Color::srgb(0xFBFCFE),
        border: Color::srgb(0xE0E5EE),
        border_strong: Color::srgb(0xC9D2E0),
        text: Color::srgb(0x111827),
        muted: Color::srgb(0x58667B),
        faint: Color::srgb(0x8794A8),
        accent: Color::srgb(0x2F6FED),
        accent_hover: Color::srgb(0x4A83F4),
        accent_press: Color::srgb(0x245FD6),
        accent_soft: Color::srgb(0x2F6FED).alpha(0.10),
        on_accent: Color::srgb(0xFFFFFF),
        green: Color::srgb(0x139A63),
        green_soft: Color::srgb(0x139A63).alpha(0.11),
        amber: Color::srgb(0xB87A12),
        amber_soft: Color::srgb(0xB87A12).alpha(0.12),
        red: Color::srgb(0xD2454E),
        red_soft: Color::srgb(0xD2454E).alpha(0.10),
        purple: Color::srgb(0x6E52D0),
        purple_soft: Color::srgb(0x6E52D0).alpha(0.10),
        cyan: Color::srgb(0x0C879B),
        cyan_soft: Color::srgb(0x0C879B).alpha(0.11),
        shadow: Color::srgba_u8(0x0B, 0x12, 0x20, 22),
    }
}

/// VS Code "Dark+" inspired palette: editor background, sidebar chrome, status-bar blue and
/// the familiar syntax-highlight hues for statuses and tags.
fn vscode_palette() -> Palette {
    Palette {
        dark: true,
        bg: Color::srgb(0x1E1E1E),
        sidebar: Color::srgb(0x252526),
        surface: Color::srgb(0x252526),
        surface2: Color::srgb(0x2D2D2D),
        surface3: Color::srgb(0x37373D),
        input_bg: Color::srgb(0x3C3C3C),
        border: Color::srgb(0x3C3C3C),
        border_strong: Color::srgb(0x555555),
        text: Color::srgb(0xCCCCCC),
        muted: Color::srgb(0x9D9D9D),
        faint: Color::srgb(0x858585),
        accent: Color::srgb(0x007ACC),
        accent_hover: Color::srgb(0x1C8AD8),
        accent_press: Color::srgb(0x005A9E),
        accent_soft: Color::srgb(0x007ACC).alpha(0.24),
        on_accent: Color::srgb(0xFFFFFF),
        green: Color::srgb(0x89D185),
        green_soft: Color::srgb(0x89D185).alpha(0.16),
        amber: Color::srgb(0xCCA700),
        amber_soft: Color::srgb(0xCCA700).alpha(0.18),
        red: Color::srgb(0xF48771),
        red_soft: Color::srgb(0xF48771).alpha(0.16),
        purple: Color::srgb(0xC586C0),
        purple_soft: Color::srgb(0xC586C0).alpha(0.16),
        cyan: Color::srgb(0x4EC9B0),
        cyan_soft: Color::srgb(0x4EC9B0).alpha(0.16),
        shadow: Color::srgba_u8(0, 0, 0, 95),
    }
}

pub mod type_style {
    use rune::TextStyle;

    pub const PAGE_TITLE: TextStyle = TextStyle::new(24.0, 600.0);
    pub const PAGE_SUBTITLE: TextStyle = TextStyle::new(13.0, 400.0);
    pub const CARD_TITLE: TextStyle = TextStyle::new(14.5, 600.0);
    pub const SECTION: TextStyle = TextStyle::new(15.5, 600.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
    pub const BODY_STRONG: TextStyle = TextStyle::new(13.0, 500.0);
    pub const SMALL: TextStyle = TextStyle::new(12.0, 400.0);
    pub const SMALL_STRONG: TextStyle = TextStyle::new(12.0, 500.0);
    pub const LABEL: TextStyle = TextStyle::new(12.0, 500.0);
    pub const LABEL_STRONG: TextStyle = TextStyle::new(12.5, 600.0);
    pub const BADGE: TextStyle = TextStyle::new(11.0, 600.0);
    pub const CAPTION: TextStyle = TextStyle::new(10.5, 600.0).tracking(0.55);
    pub const INPUT: TextStyle = TextStyle::new(13.0, 400.0);
    pub const BIG_NUMBER: TextStyle = TextStyle::new(25.0, 600.0);
    pub const MEDIUM_NUMBER: TextStyle = TextStyle::new(19.0, 600.0);
    pub const MONO: TextStyle = TextStyle::new(12.0, 400.0).mono();
    pub const MONO_SMALL: TextStyle = TextStyle::new(11.5, 400.0).mono();
    pub const MONO_TINY: TextStyle = TextStyle::new(10.5, 400.0).mono();
    pub const LOG: TextStyle = TextStyle::new(12.0, 400.0).mono().lh(19.0);
    pub const MONO_LABEL: TextStyle = TextStyle::new(11.0, 500.0).mono();
}

/// Colour for a quantisation tag: stronger compression gets warmer tones.
pub fn quant_colors(quant: &str, p: &Palette) -> (Color, Color) {
    let q = quant.to_uppercase();
    if q.contains("MMPROJ") {
        (p.purple, p.purple_soft)
    } else if q.starts_with("IQ")
        || q.starts_with("Q1")
        || q.starts_with("Q2")
        || q.starts_with("TQ")
        || q.starts_with("PQ")
    {
        (p.red, p.red_soft)
    } else if q.starts_with("Q3") {
        (p.amber, p.amber_soft)
    } else if q.starts_with("Q4") {
        (p.green, p.green_soft)
    } else if q.starts_with("Q5") || q.starts_with("Q6") {
        (p.cyan, p.cyan_soft)
    } else if q.starts_with("Q8") || q.starts_with("BF16") || q.starts_with("F16") || q == "F32" {
        (p.accent, p.accent_soft)
    } else {
        (p.purple, p.purple_soft)
    }
}
