//! Log page: virtualized, auto-following view of llama-server stdout/stderr.

use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};

use super::theme::{Palette, type_style};
use super::widgets::{ButtonKind, button, dot, empty_state, hline, icon_tile, overline, switch};
use crate::state::{AppState, ServerPhase};

pub fn view(s: &AppState, p: &Palette) -> El {
    let pal = *p;
    let count = s.logs.len();
    let has_logs = count > 0;
    let stale = !matches!(s.server.phase, ServerPhase::Starting | ServerPhase::Running);

    let toolbar = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            row()
                .gap(8.0)
                .items_center()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(overline(&format!("ВЫВОД LLAMA-SERVER · {count} СТРОК"), p))
                .child(
                    row()
                        .h(24.0)
                        .px(8.0)
                        .gap(6.0)
                        .items_center()
                        .radius(12.0)
                        .fill(if stale { p.surface2 } else { p.green_soft })
                        .child(dot(if stale { p.faint } else { p.green }, 6.0))
                        .child(
                            text(if stale {
                                "сервер не запущен"
                            } else {
                                "поток активен"
                            })
                            .font(type_style::SMALL)
                            .color(if stale {
                                p.muted
                            } else {
                                p.green
                            }),
                        ),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(
                    text("Следовать за хвостом")
                        .font(type_style::LABEL)
                        .color(p.muted),
                )
                .child(
                    switch("log-follow", "Следовать за хвостом", s.log_follow, p)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| s.log_follow = !s.log_follow),
                ),
        )
        .child(
            button(
                "log-copy",
                "Копировать",
                Some("copy"),
                ButtonKind::Secondary,
                p,
                has_logs,
            )
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let all = s
                    .logs
                    .iter()
                    .map(|e| e.line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                tx.copy(all);
            }),
        )
        .child(
            button(
                "log-clear",
                "Очистить",
                Some("trash"),
                ButtonKind::Ghost,
                p,
                has_logs,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.logs.clear()),
        );

    let body: El = if has_logs {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: s.log_follow,
            })
            .child(
                col()
                    .key("log-rows")
                    .w_full()
                    .pt(8.0)
                    .pb(12.0)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        19.0,
                        |s: &AppState, i| {
                            let e = s.logs.get(i);
                            format!(
                                "log-{}-{}-{}",
                                e.map(|e| e.run_id).unwrap_or(0),
                                i,
                                e.map(|e| e.line.len()).unwrap_or(0)
                            )
                            .into()
                        },
                        move |s: &AppState, i| {
                            let Some(entry) = s.logs.get(i) else {
                                return el().h(19.0);
                            };
                            let color = log_color(&entry.line, &pal);
                            row().w_full().h(19.0).px(14.0).items_center().child(
                                text(entry.line.clone())
                                    .font(type_style::LOG)
                                    .color(color)
                                    .truncate()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0),
                            )
                        },
                    ),
            )
    } else if s.server.is_busy() {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(icon_tile("refresh", p.accent, p.accent_soft, 46.0))
            .child(
                text("Ожидаю первые строки вывода…")
                    .font(type_style::BODY_STRONG)
                    .color(p.text),
            )
            .child(
                text("llama-server печатает сюда информацию о загрузке модели и запросах.")
                    .font(type_style::SMALL)
                    .color(p.muted),
            )
    } else {
        col().w_full().grow(1.0).min_h(0.0).center()
            .child(empty_state("Журнал пуст", "Запустите сервер — здесь появится его вывод: загрузка модели, выделение памяти, запросы и ошибки.", "list", p))
    };

    let card = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .radius(14.0)
        .clip_rounded(14.0)
        .child(
            row().w_full().h(34.0).px(14.0).items_center().child(
                text(if s.log_follow {
                    "Автопрокрутка включена · новые строки появляются внизу"
                } else {
                    "Автопрокрутка выключена · прокрутите вручную"
                })
                .font(type_style::MONO_TINY)
                .color(p.faint),
            ),
        )
        .child(hline(p))
        .child(body);

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .px(26.0)
        .pt(18.0)
        .pb(22.0)
        .gap(12.0)
        .child(toolbar)
        .child(card)
}

fn log_color(line: &str, p: &Palette) -> Color {
    let lower = line.to_lowercase();
    if lower.contains("error")
        || lower.contains("fatal")
        || lower.contains("failed")
        || lower.contains("traceback")
        || lower.contains("assert")
    {
        p.red
    } else if lower.contains("warn") || lower.contains(" w ") {
        p.amber
    } else if lower.contains("listening on")
        || lower.contains("server is listening")
        || lower.contains("model loaded")
        || lower.contains("warmed up")
        || lower.contains("model warmed up")
    {
        p.green
    } else if lower.contains("post /v1")
        || lower.contains("get /v1")
        || lower.contains("log_server_r")
        || lower.contains("request:")
    {
        p.cyan
    } else if lower.contains("cuda")
        || lower.contains("offload")
        || lower.contains("device")
        || lower.contains("kv cache")
    {
        p.accent
    } else {
        p.text.mix(p.muted, 0.35)
    }
}
