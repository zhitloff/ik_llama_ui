//! Small visual building blocks shared across pages: icons, buttons, badges, switches,
//! text fields and progress bars. All of them are plain Rune elements.

use rune::tok::motion;
use rune::{
    Align, Color, Cursor, El, GridTrack, LineCap, Shape, TextEdit, canvas, col, el, row, text,
};

use super::theme::{Palette, type_style};

pub fn icon(name: &str, color: Color, size: f32) -> El {
    let shape = match name {
        // Filled glyphs.
        "play" => Shape::new()
            .view_box(24.0, 24.0)
            .fill_svg("M8 5.2v13.6L19 12 8 5.2z", color),
        "stop" => Shape::new()
            .view_box(24.0, 24.0)
            .fill_svg("M6.5 6.5h11v11h-11z", color),
        "dot" => Shape::new()
            .view_box(24.0, 24.0)
            .fill_svg("M12 7a5 5 0 1 0 0 10a5 5 0 0 0 0-10z", color),
        // Line icons (24x24 grid, 1.8 stroke).
        "dashboard" => stroke("M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", color),
        "server" => stroke(
            "M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01M12 7h5M12 17h5",
            color,
        ),
        "cube" => stroke(
            "M12 2.5 3.5 7v10l8.5 4.5L20.5 17V7L12 2.5zM3.5 7 12 11.5 20.5 7M12 11.5V21.5",
            color,
        ),
        "sliders" => stroke("M4 7h9M17 7h3M4 17h3M11 17h9M15 4v6M9 14v6", color),
        "list" => stroke("M4 6h.01M4 12h.01M4 18h.01M9 6h11M9 12h11M9 18h11", color),
        "gear" => stroke(
            "M12 8.5a3.5 3.5 0 1 0 0 7a3.5 3.5 0 0 0 0-7zM12 2.5v2.2M12 19.3v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.5 12h2.2M19.3 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6",
            color,
        ),
        "layers" => stroke(
            "M12 3 3 7.5 12 12l9-4.5L12 3zM3 12l9 4.5 9-4.5M3 16.5 12 21l9-4.5",
            color,
        ),
        "chip" => stroke(
            "M7 7h10v10H7zM9.5 2.5v3M14.5 2.5v3M9.5 18.5v3M14.5 18.5v3M2.5 9.5h3M2.5 14.5h3M18.5 9.5h3M18.5 14.5h3",
            color,
        ),
        "database" => stroke(
            "M12 3c4.4 0 8 1.3 8 3s-3.6 3-8 3-8-1.3-8-3 3.6-3 8-3zM4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6",
            color,
        ),
        "sparkles" => stroke(
            "M11 3l1.8 4.7L17.5 9.5l-4.7 1.8L11 16l-1.8-4.7L4.5 9.5l4.7-1.8L11 3zM18.5 14l.9 2.3 2.3.9-2.3.9-.9 2.3-.9-2.3-2.3-.9 2.3-.9.9-2.3z",
            color,
        ),
        "zap" => stroke("M13 2.5 4.5 14H11l-1 7.5L18.5 10H12l1-7.5z", color),
        "cpu" => stroke(
            "M6 6h12v12H6zM9 9h6v6H9zM9 2.5v3.5M15 2.5v3.5M9 18v3.5M15 18v3.5M2.5 9H6M2.5 15H6M18 9h3.5M18 15h3.5",
            color,
        ),
        "terminal" => stroke("M4 5h16v14H4zM8 9.5l3 2.5-3 2.5M13 15h3.5", color),
        "download" => stroke("M12 3.5v11.5M7.5 11l4.5 4.5 4.5-4.5M4.5 19.5h15", color),
        "upload" => stroke("M12 15V3.5M7.5 8 12 3.5 16.5 8M4.5 19.5h15", color),
        "search" => stroke("M11 4a7 7 0 1 0 0 14a7 7 0 0 0 0-14zM20 20l-4.2-4.2", color),
        "refresh" => stroke("M20 12a8 8 0 1 1-2.35-5.65M20 4v5h-5", color),
        "folder" => stroke(
            "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z",
            color,
        ),
        "file" => stroke("M6 2.5h8l4 4v15H6zM14 2.5v4h4", color),
        "check" => stroke("M4.5 12.5l5 5L19.5 6.5", color),
        "x" => stroke("M6 6l12 12M18 6 6 18", color),
        "trash" => stroke(
            "M4 7h16M9.5 7V4h5v3M6.5 7l1 13h9l1-13M10 11v5.5M14 11v5.5",
            color,
        ),
        "external" => stroke(
            "M14 4h6v6M20 4l-9 9M10 5H5.5A1.5 1.5 0 0 0 4 6.5v12A1.5 1.5 0 0 0 5.5 20h12a1.5 1.5 0 0 0 1.5-1.5V14",
            color,
        ),
        "copy" => stroke(
            "M9 9h11v11H9zM5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5",
            color,
        ),
        "sun" => stroke(
            "M12 8a4 4 0 1 0 0 8a4 4 0 0 0 0-8zM12 2.5v2M12 19.5v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2.5 12h2M19.5 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
            color,
        ),
        "moon" => stroke(
            "M20.5 14.5A8.5 8.5 0 1 1 9.5 3.5a6.5 6.5 0 0 0 11 11z",
            color,
        ),
        "info" => stroke(
            "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18zM12 11v6M12 7.5h.01",
            color,
        ),
        "alert" => stroke("M12 3 2.5 20h19L12 3zM12 9.5v5M12 17.5h.01", color),
        "eye" => stroke(
            "M2.5 12S6.5 5 12 5s9.5 7 9.5 7-4 7-9.5 7S2.5 12 2.5 12zM12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6z",
            color,
        ),
        "edit" => stroke("M4 20h4L19 9l-4-4L4 16v4zM13.5 6.5l4 4", color),
        "save" => stroke("M5 3.5h11l3 3v14H5zM8 3.5v6h8v-6M8 20.5v-7h8v7", color),
        "bookmark" => stroke("M6 3.5h12v17l-6-4.2-6 4.2v-17z", color),
        "clock" => stroke("M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18zM12 7v5.3l3.5 2", color),
        "activity" => stroke("M3 12h4l2.5-7 5 14L17 12h4", color),
        "harddrive" => stroke("M3.5 6h17v12h-17zM7 15h.01M10 15h.01M17 15h.01", color),
        "wifi" | "globe" => stroke(
            "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18zM3 12h18M12 3c2.8 3 2.8 15 0 18M12 3c-2.8 3-2.8 15 0 18",
            color,
        ),
        "arrow-right" => stroke("M4.5 12h15M13.5 6l6 6-6 6", color),
        "arrow-up-right" => stroke("M7 17 17 7M8.5 7H17v8.5", color),
        "chevron-down" => stroke("M6 9l6 6 6-6", color),
        "chevron-right" => stroke("M9 6l6 6-6 6", color),
        "gauge" => stroke(
            "M4.5 16.5a8.5 8.5 0 1 1 15 0M12 12l3.8-3.8M12 12h.01",
            color,
        ),
        "box" => stroke(
            "M4 7.5 12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9",
            color,
        ),
        _ => stroke("M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18z", color),
    };
    canvas(shape).size(size, size).shrink()
}

fn stroke(path: &'static str, color: Color) -> Shape {
    Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(path, 1.8, LineCap::Round, color)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Soft,
    Danger,
}

fn button_base(
    key: &str,
    label: &str,
    icon_name: Option<&str>,
    kind: ButtonKind,
    p: &Palette,
) -> El {
    let (fill, hover, press, fg, border) = match kind {
        ButtonKind::Primary => (
            p.accent,
            p.accent_hover,
            p.accent_press,
            p.on_accent,
            Color::TRANSPARENT,
        ),
        ButtonKind::Secondary => (p.surface2, p.surface3, p.border_strong, p.text, p.border),
        ButtonKind::Ghost => (
            Color::TRANSPARENT,
            p.surface2,
            p.surface3,
            p.muted,
            Color::TRANSPARENT,
        ),
        ButtonKind::Soft => (
            p.accent_soft,
            p.accent_soft.mix(p.accent, 0.14),
            p.accent_soft.mix(p.accent, 0.24),
            p.accent,
            Color::TRANSPARENT,
        ),
        ButtonKind::Danger => (
            p.red_soft,
            p.red_soft.mix(p.red, 0.16),
            p.red_soft.mix(p.red, 0.26),
            p.red,
            Color::TRANSPARENT,
        ),
    };
    let mut b = row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(36.0)
        .px(14.0)
        .gap(7.0)
        .items_center()
        .justify_center()
        .radius(10.0)
        .fill(fill)
        .hover_fill(hover)
        .press_fill(press);
    if border.a > 0.0 {
        b = b.border(1.0, border);
    }
    if let Some(name) = icon_name {
        b = b.child(icon(name, fg, 16.0));
    }
    b.child(text(label).font(type_style::LABEL_STRONG).color(fg))
        .shrink()
}

pub fn button(
    key: &str,
    label: &str,
    icon_name: Option<&str>,
    kind: ButtonKind,
    p: &Palette,
    enabled: bool,
) -> El {
    let b = button_base(key, label, icon_name, kind, p);
    if enabled {
        b
    } else {
        b.opacity(0.4).focusable(false).cursor(Cursor::Default)
    }
}

/// Compact square ghost button for icon-only actions; always give it an accessible label.
pub fn icon_button(key: &str, icon_name: &str, label: &str, p: &Palette, enabled: bool) -> El {
    let b = el()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .size(34.0, 34.0)
        .center()
        .radius(9.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(p.surface2)
        .press_fill(p.surface3)
        .child(icon(icon_name, p.muted, 17.0));
    if enabled {
        b
    } else {
        b.opacity(0.35).focusable(false).cursor(Cursor::Default)
    }
}

/// Segmented-style choice chip used for enum parameters, tabs and filters.
pub fn chip(key: &str, label: &str, selected: bool, p: &Palette, enabled: bool) -> El {
    let fill = if selected { p.accent_soft } else { p.surface2 };
    let hover = if selected {
        p.accent_soft.mix(p.accent, 0.12)
    } else {
        p.surface3
    };
    let fg = if selected { p.accent } else { p.muted };
    let b = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(11.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(fill)
        .hover_fill(hover)
        .border(
            1.0,
            if selected {
                p.accent.alpha(0.55)
            } else {
                p.border
            },
        )
        .child(text(label).font(type_style::LABEL_STRONG).color(fg));
    if enabled {
        b
    } else {
        b.opacity(0.45).focusable(false).cursor(Cursor::Default)
    }
}

pub fn badge(label: impl Into<String>, fg: Color, bg: Color) -> El {
    el().h(22.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(bg)
        .child(text(label.into()).font(type_style::BADGE).color(fg))
        .shrink()
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .radius(size * 0.5)
        .fill(color)
        .shrink()
}

/// Pill that reads like a status badge with a coloured dot.
pub fn status_pill(label: &str, fg: Color, bg: Color, dot_color: Color) -> El {
    row()
        .h(28.0)
        .px(11.0)
        .gap(7.0)
        .items_center()
        .radius(14.0)
        .fill(bg)
        .child(dot(dot_color, 7.0))
        .child(
            text(label.to_string())
                .font(type_style::LABEL_STRONG)
                .color(fg),
        )
        .shrink()
}

pub fn switch(key: &str, aria: &str, on: bool, p: &Palette) -> El {
    let knob = el()
        .key(format!("{key}-knob"))
        .absolute(if on { 21.0 } else { 3.0 }, 3.0)
        .size(18.0, 18.0)
        .radius(9.0)
        .fill(Color::WHITE)
        .shadow(1.0, 2.0, Color::srgba_u8(0, 0, 0, 70));
    el().key(key)
        .role("switch")
        .label(aria)
        .checked(on)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(42.0, 24.0)
        .radius(12.0)
        .fill(if on { p.accent } else { p.surface3 })
        .border(1.0, if on { p.accent } else { p.border_strong })
        .hover_fill(if on { p.accent_hover } else { p.border_strong })
        .motion(motion::SNAPPY)
        .child(knob)
        .shrink()
}

pub fn text_input<'a>(
    edit: &'a TextEdit,
    key: &str,
    placeholder: &str,
    p: &Palette,
    width: Option<f32>,
) -> El {
    let mut e = rune::text_input(edit, type_style::INPUT)
        .key(key)
        .label(key)
        .placeholder(placeholder, p.faint)
        .color(p.text)
        .h(38.0)
        .px(12.0)
        .radius(10.0)
        .fill(p.input_bg)
        .border(1.0, p.border)
        .focus_border(p.accent)
        .focus_fill(p.input_bg)
        .align_y(Align::Center)
        .single_line();
    if let Some(w) = width {
        e = e.w(w).shrink();
    } else {
        e = e.grow(1.0).shrink();
    }
    e
}

pub fn progress_bar(fraction: f32, fill: Color, track: Color) -> El {
    let f = fraction.clamp(0.0, 1.0);
    let lead_share = (f * 2.0).max(0.0);
    let trail_share = ((1.0 - f) * 2.0).max(0.0);
    let mut bar = el()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(track)
        .clip_rounded(3.0)
        .grid_columns(&[
            GridTrack::new(0.0, lead_share),
            GridTrack::new(0.0, trail_share),
        ]);
    if f > 0.0 {
        bar = bar.child(el().grid_place(0, 1, 0, 1).h(6.0).fill(fill));
    }
    bar
}

/// A flexibly-sized two-column row used by dashboard cards and metric tiles.
pub fn kv(label: &str, value: impl Into<String>, mono: bool, p: &Palette) -> El {
    let v = text(value.into())
        .font(if mono {
            type_style::MONO_SMALL
        } else {
            type_style::LABEL_STRONG
        })
        .color(p.text)
        .truncate_middle();
    col()
        .gap(3.0)
        .min_w(0.0)
        .grow(1.0)
        .shrink()
        .child(
            text(label.to_string())
                .font(type_style::CAPTION)
                .color(p.faint),
        )
        .child(v)
}

pub fn hline(p: &Palette) -> El {
    el().w_full().h(1.0).fill(p.border).shrink()
}

pub fn empty_state(title: &str, body: &str, icon_name: &str, p: &Palette) -> El {
    col()
        .w_full()
        .items_center()
        .justify_center()
        .gap(10.0)
        .padding(28.0)
        .child(
            el().size(46.0, 46.0)
                .center()
                .radius(14.0)
                .fill(p.surface2)
                .border(1.0, p.border)
                .child(icon(icon_name, p.muted, 22.0)),
        )
        .child(
            text(title.to_string())
                .font(type_style::CARD_TITLE)
                .color(p.text)
                .wrap(),
        )
        .child(
            text(body.to_string())
                .font(type_style::SMALL)
                .color(p.muted)
                .wrap()
                .align(Align::Center),
        )
}

pub fn card(p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(20.0)
        .gap(14.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .radius(16.0)
        .shadow(3.0, 10.0, p.shadow)
}

pub fn card_title(title: &str, subtitle: Option<&str>, p: &Palette) -> El {
    let mut c = col().gap(3.0).min_w(0.0).grow(1.0).shrink();
    c = c.child(
        text(title.to_string())
            .font(type_style::CARD_TITLE)
            .color(p.text),
    );
    if let Some(sub) = subtitle {
        c = c.child(
            text(sub.to_string())
                .font(type_style::SMALL)
                .color(p.muted)
                .wrap(),
        );
    }
    c
}

pub fn overline(label: &str, p: &Palette) -> El {
    text(label.to_string())
        .font(type_style::CAPTION)
        .color(p.faint)
}

pub fn icon_tile(icon_name: &str, fg: Color, bg: Color, size: f32) -> El {
    el().size(size, size)
        .center()
        .radius(size * 0.28)
        .fill(bg)
        .child(icon(icon_name, fg, size * 0.5))
        .shrink()
}
