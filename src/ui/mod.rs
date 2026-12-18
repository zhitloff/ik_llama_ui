//! Root view: sidebar, top bar, notice banner and page routing.

pub mod dashboard;
pub mod logs;
pub mod models;
pub mod params_page;
pub mod server;
pub mod settings;
pub mod theme;
pub mod widgets;

use rune::{Color, ColorScheme, Cx, El, ScrollSpec, Tx, col, el, row, text};

use crate::config::ThemeMode;
use crate::gguf::format_duration;
use crate::state::{AppState, NoticeKind, Page, ServerPhase};
use crate::version;
use theme::{Palette, palette, type_style};
use widgets::{ButtonKind, badge, button, dot, hline, icon, icon_button, status_pill};

pub fn resolve_palette(s: &AppState, cx: &Cx<AppState>) -> Palette {
    let mode = match s.config.theme {
        ThemeMode::System if cx.system_dark() => ThemeMode::Dark,
        ThemeMode::System => ThemeMode::Light,
        mode => mode,
    };
    palette(mode)
}

pub fn apply_theme(s: &mut AppState, mode: ThemeMode, tx: &mut Tx) {
    s.config.theme = mode;
    tx.set_color_scheme(match mode {
        ThemeMode::System => ColorScheme::System,
        ThemeMode::Dark | ThemeMode::VsCode => ColorScheme::Dark,
        ThemeMode::Light => ColorScheme::Light,
    });
    s.mark_dirty(tx);
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let p = resolve_palette(s, cx);
    let body = match s.page {
        Page::Overview => dashboard::view(s, &p),
        Page::Server => server::view(s, &p, cx.window_size().0),
        Page::Models => models::view(s, &p),
        Page::Params => params_page::view(s, &p),
        Page::Logs => logs::view(s, &p),
        Page::Settings => settings::view(s, &p),
    };
    row()
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(sidebar(s, &p))
        .child(el().w(1.0).h_full().fill(p.border).shrink())
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .fill(p.bg)
                .child(topbar(s, &p))
                .child(hline(&p))
                .child(notice_view(s, &p))
                .child(body),
        )
}

fn sidebar(s: &AppState, p: &Palette) -> El {
    let logo = el()
        .size(38.0, 38.0)
        .center()
        .radius(12.0)
        .linear_gradient(2.2, &[(0.0, p.accent), (1.0, p.purple)])
        .shadow(3.0, 8.0, p.accent.alpha(0.25))
        .child(
            text("ik")
                .font(type_style::CARD_TITLE)
                .color(Color::srgb(0xFFFFFF)),
        );
    let brand = row()
        .w_full()
        .px(20.0)
        .pt(22.0)
        .pb(20.0)
        .gap(11.0)
        .items_center()
        .child(logo)
        .child(
            col()
                .gap(1.0)
                .min_w(0.0)
                .child(text("Llama UI").font(type_style::CARD_TITLE).color(p.text))
                .child(
                    text("для ik_llama.cpp")
                        .font(type_style::SMALL)
                        .color(p.muted),
                ),
        );

    let mut nav = col().w_full().px(12.0).gap(3.0);
    for page in Page::ALL {
        nav = nav.child(nav_item(s, page, p));
    }

    let engine_ok = s.engine_available();
    let (server_color, server_soft) = phase_colors(s.server.phase, p);
    let status_card = col()
        .w_full()
        .px(12.0)
        .py(12.0)
        .gap(9.0)
        .radius(12.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(dot(if engine_ok { p.green } else { p.amber }, 7.0))
                .child(
                    text("Движок")
                        .font(type_style::SMALL_STRONG)
                        .color(p.text)
                        .grow(1.0),
                )
                .child(
                    text(if engine_ok {
                        "найден"
                    } else {
                        "не найден"
                    })
                    .font(type_style::SMALL)
                    .color(if engine_ok { p.muted } else { p.amber }),
                ),
        )
        .child(hline(p))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(dot(server_color, 7.0))
                .child(
                    text("Сервер")
                        .font(type_style::SMALL_STRONG)
                        .color(p.text)
                        .grow(1.0),
                )
                .child(
                    el().px(7.0).py(2.0).radius(6.0).fill(server_soft).child(
                        text(s.server.status_label())
                            .font(type_style::BADGE)
                            .color(server_color),
                    ),
                ),
        );

    let theme_icon = if p.dark { "moon" } else { "sun" };
    let theme_label = format!("Тема: {}", s.config.theme.label());
    let theme_btn = row()
        .key("cycle-theme")
        .role("button")
        .label("Переключить тему")
        .focusable(true)
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(9.0)
        .items_center()
        .radius(10.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(p.surface2)
        .press_fill(p.surface3)
        .child(icon(theme_icon, p.muted, 16.0))
        .child(
            text(theme_label)
                .font(type_style::LABEL)
                .color(p.muted)
                .grow(1.0),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let next = s.config.theme.next();
            apply_theme(s, next, tx);
        });

    col()
        .w(232.0)
        .h_full()
        .fill(p.sidebar)
        .child(brand)
        .child(nav)
        .child(el().grow(1.0).min_h(12.0))
        .child(
            col()
                .w_full()
                .px(14.0)
                .pb(16.0)
                .gap(8.0)
                .child(status_card)
                .child(theme_btn)
                .child(
                    col()
                        .w_full()
                        .px(8.0)
                        .gap(2.0)
                        .items_center()
                        .child(
                            text(format!("{} · Rust + Rune", version::version_tag()))
                                .font(type_style::MONO_TINY)
                                .color(p.faint),
                        )
                        .child(
                            text(version::sidebar_build_line())
                                .font(type_style::MONO_TINY)
                                .color(p.faint),
                        ),
                ),
        )
}

fn nav_item(s: &AppState, page: Page, p: &Palette) -> El {
    let active = s.page == page;
    let icon_color = if active { p.accent } else { p.muted };
    let label_color = if active { p.text } else { p.muted };
    let fill = if active {
        p.accent_soft
    } else {
        Color::TRANSPARENT
    };
    let mut item = row()
        .key(format!("nav-{}", page.key()))
        .role("button")
        .label(page.title())
        .focusable(true)
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .h(40.0)
        .px(11.0)
        .gap(11.0)
        .items_center()
        .radius(10.0)
        .fill(fill)
        .hover_fill(if active { p.accent_soft } else { p.surface2 })
        .press_fill(p.surface3)
        .child(icon(page.icon(), icon_color, 18.0))
        .child(
            text(page.title())
                .font(if active {
                    type_style::LABEL_STRONG
                } else {
                    type_style::BODY_STRONG
                })
                .color(label_color)
                .grow(1.0),
        );
    if page == Page::Models && s.active_downloads() > 0 {
        item = item.child(badge(
            s.active_downloads().to_string(),
            p.accent,
            p.accent_soft,
        ));
    }
    item.on_press(move |s: &mut AppState, _tx: &mut Tx| {
        s.page = page;
    })
}

pub fn phase_colors(phase: ServerPhase, p: &Palette) -> (rune::Color, rune::Color) {
    match phase {
        ServerPhase::Stopped => (p.muted, p.surface2),
        ServerPhase::Starting | ServerPhase::Stopping => (p.amber, p.amber_soft),
        ServerPhase::Running => (p.green, p.green_soft),
        ServerPhase::Failed => (p.red, p.red_soft),
    }
}

fn status_pill_for(s: &AppState, p: &Palette) -> El {
    let (fg, bg) = phase_colors(s.server.phase, p);
    let label = if s.server.phase == ServerPhase::Running {
        match s.server.uptime() {
            Some(secs) => format!("Работает · {}", format_duration(secs)),
            None => "Работает".to_string(),
        }
    } else {
        s.server.status_label().to_string()
    };
    status_pill(&label, fg, bg, fg)
}

fn topbar(s: &AppState, p: &Palette) -> El {
    let quick_btn = match s.server.phase {
        ServerPhase::Running | ServerPhase::Starting => button(
            "top-stop",
            "Остановить",
            Some("stop"),
            ButtonKind::Danger,
            p,
            true,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| s.stop_server(tx)),
        ServerPhase::Stopping => button(
            "top-stopping",
            "Остановка…",
            Some("stop"),
            ButtonKind::Secondary,
            p,
            false,
        ),
        ServerPhase::Stopped | ServerPhase::Failed => button(
            "top-start",
            "Запустить",
            Some("play"),
            ButtonKind::Primary,
            p,
            true,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| s.start_server(tx)),
    };
    row()
        .w_full()
        .h(74.0)
        .px(28.0)
        .gap(16.0)
        .items_center()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(s.page.title())
                        .font(type_style::PAGE_TITLE)
                        .color(p.text)
                        .truncate(),
                )
                .child(
                    text(s.page.subtitle())
                        .font(type_style::PAGE_SUBTITLE)
                        .color(p.muted)
                        .truncate(),
                ),
        )
        .child(status_pill_for(s, p))
        .child(quick_btn)
}

fn notice_view(s: &AppState, p: &Palette) -> El {
    let Some(n) = &s.notice else {
        return el();
    };
    let (fg, bg, icon_name) = match n.kind {
        NoticeKind::Info => (p.accent, p.accent_soft, "info"),
        NoticeKind::Success => (p.green, p.green_soft, "check"),
        NoticeKind::Warning => (p.amber, p.amber_soft, "alert"),
        NoticeKind::Error => (p.red, p.red_soft, "alert"),
    };
    col().w_full().px(28.0).pt(16.0).child(
        row()
            .w_full()
            .px(13.0)
            .py(10.0)
            .gap(10.0)
            .items_center()
            .radius(12.0)
            .fill(bg)
            .border(1.0, fg.alpha(0.28))
            .child(icon(icon_name, fg, 17.0))
            .child(
                text(n.text.clone())
                    .font(type_style::BODY)
                    .color(p.text)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                icon_button("dismiss-notice", "x", "Скрыть уведомление", p, true)
                    .size(26.0, 26.0)
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.notice = None),
            ),
    )
}

/// Shared outer container for scrollable pages: full size, scrolls vertically.
pub fn page_scroll() -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
}

/// Standard inner padding for page content.
pub fn page_inner() -> El {
    col().w_full().min_w(0.0).px(26.0).py(26.0).gap(16.0)
}
