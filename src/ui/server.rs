//! Server page: process controls, live status details, telemetry and the exact launch command.

use rune::{Color, El, FileDialogOptions, Tx, col, el, row, text};

use super::theme::{self, Palette, type_style};
use super::widgets::{
    ButtonKind, badge, button, card, card_title, dot, icon_button, icon_tile, kv, overline,
};
use super::{page_inner, page_scroll, phase_colors};
use crate::gguf::{format_duration, format_params};
use crate::params;
use crate::state::{AppState, NoticeKind, Page, ServerPhase};

pub fn view(s: &AppState, p: &Palette, window_width: f32) -> El {
    // On narrower windows the telemetry strip moves below the control/status row so its
    // four tiles keep readable widths instead of collapsing into ellipses.
    let wide = window_width >= 1260.0;
    let mut content = page_inner();
    if wide {
        content = content.child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(control_card(s, p).w(380.0).shrink())
                .child(
                    col()
                        .gap(16.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(status_card(s, p))
                        .child(telemetry_card(s, p)),
                ),
        );
    } else {
        content = content
            .child(
                row()
                    .w_full()
                    .gap(16.0)
                    .items_start()
                    .child(control_card(s, p).w(380.0).shrink())
                    .child(status_card(s, p).grow(1.0).shrink().min_w(0.0)),
            )
            .child(telemetry_card(s, p));
    }
    content = content.child(command_card(s, p));
    page_scroll().child(content)
}

fn control_card(s: &AppState, p: &Palette) -> El {
    let model_block = if let Some(m) = s.selected_model() {
        let (qfg, qbg) = theme::quant_colors(&m.quant, p);
        col()
            .w_full()
            .gap(8.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(m.name.clone())
                            .font(type_style::CARD_TITLE)
                            .color(p.text)
                            .grow(1.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(badge(m.quant.clone(), qfg, qbg)),
            )
            .child(
                row()
                    .gap(6.0)
                    .flex_wrap()
                    .child(badge(
                        format!("{} пар.", format_params(m.params)),
                        p.muted,
                        p.surface2,
                    ))
                    .child(badge(
                        format!(
                            "{} ГБ",
                            format!("{:.1}", m.size_bytes as f64 / 1_073_741_824.0)
                        ),
                        p.muted,
                        p.surface2,
                    ))
                    .child(badge(m.arch.to_uppercase(), p.muted, p.surface2)),
            )
            .child(
                text(m.path.clone())
                    .font(type_style::MONO_TINY)
                    .color(p.faint)
                    .wrap_anywhere(),
            )
    } else if s.config.selected_model.trim().is_empty() {
        col()
            .w_full()
            .gap(6.0)
            .child(
                text("Модель не выбрана")
                    .font(type_style::BODY_STRONG)
                    .color(p.amber),
            )
            .child(
                text("Выберите установленный GGUF или укажите файл вручную.")
                    .font(type_style::SMALL)
                    .color(p.muted)
                    .wrap(),
            )
    } else {
        col()
            .w_full()
            .gap(6.0)
            .child(
                text(s.selected_model_name())
                    .font(type_style::BODY_STRONG)
                    .color(p.text)
                    .wrap(),
            )
            .child(
                text(s.config.selected_model.clone())
                    .font(type_style::MONO_TINY)
                    .color(p.faint)
                    .wrap_anywhere(),
            )
    };

    let engine_line = if s.engine_available() {
        match s.engine_checked.version.as_deref() {
            Some(v) => v.to_string(),
            None if s.engine_checking => "проверяю версию…".to_string(),
            None => "файл найден".to_string(),
        }
    } else if s.config.engine_path.trim().is_empty() {
        "путь не указан".to_string()
    } else {
        "файл не найден".to_string()
    };

    let model_buttons = row()
        .w_full()
        .gap(8.0)
        .child(
            button(
                "server-choose-model",
                "Сменить",
                Some("cube"),
                ButtonKind::Secondary,
                p,
                true,
            )
            .grow(1.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Models),
        )
        .child(
            button(
                "server-pick-file",
                "Указать .gguf…",
                Some("folder"),
                ButtonKind::Ghost,
                p,
                true,
            )
            .grow(1.0)
            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                let options = FileDialogOptions {
                    title: "Выберите GGUF-модель".into(),
                    filters: vec![("GGUF модели".into(), vec!["gguf".into()])],
                    ..Default::default()
                };
                tx.open_file(options, |s: &mut AppState, result, tx| match result {
                    Ok(Some(path)) => s.accept_model_file(path, tx),
                    Ok(None) => {}
                    Err(err) => s.set_notice(
                        NoticeKind::Error,
                        format!("Не удалось открыть диалог: {err}"),
                    ),
                });
            }),
        );

    let main_action = match s.server.phase {
        ServerPhase::Stopped | ServerPhase::Failed => button(
            "server-start",
            "Запустить сервер",
            Some("play"),
            ButtonKind::Primary,
            p,
            true,
        )
        .w_full()
        .h(42.0)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.start_server(tx)),
        ServerPhase::Starting | ServerPhase::Running => button(
            "server-stop",
            "Остановить сервер",
            Some("stop"),
            ButtonKind::Danger,
            p,
            true,
        )
        .w_full()
        .h(42.0)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.stop_server(tx)),
        ServerPhase::Stopping => button(
            "server-stopping",
            "Остановка…",
            None,
            ButtonKind::Secondary,
            p,
            false,
        )
        .w_full()
        .h(42.0),
    };

    let mut c = card(p)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(icon_tile("server", p.accent, p.accent_soft, 38.0))
                .child(card_title(
                    "Управление",
                    Some("Модель, движок и процесс"),
                    p,
                )),
        )
        .child(overline("МОДЕЛЬ", p))
        .child(model_block)
        .child(model_buttons)
        .child(widgets_hline(p))
        .child(overline("ДВИЖОК LLAMA-SERVER", p))
        .child(
            row()
                .w_full()
                .gap(9.0)
                .items_center()
                .child(dot(
                    if s.engine_available() {
                        p.green
                    } else {
                        p.amber
                    },
                    8.0,
                ))
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(engine_line)
                                .font(type_style::SMALL_STRONG)
                                .color(p.text)
                                .truncate(),
                        )
                        .child(
                            text(if s.config.engine_path.trim().is_empty() {
                                "не указан".to_string()
                            } else {
                                s.config.engine_path.clone()
                            })
                            .font(type_style::MONO_TINY)
                            .color(p.faint)
                            .truncate_middle(),
                        ),
                )
                .child(
                    icon_button(
                        "server-engine-settings",
                        "gear",
                        "Настройки движка",
                        p,
                        true,
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Settings),
                ),
        )
        .child(widgets_hline(p))
        .child(main_action);
    if s.server.is_running() {
        c = c.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    button(
                        "server-webui",
                        "Открыть WebUI",
                        Some("external"),
                        ButtonKind::Secondary,
                        p,
                        true,
                    )
                    .grow(1.0)
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        let _ = tx.open_url(&s.server.base_url);
                    }),
                )
                .child(
                    icon_button(
                        "server-copy-url",
                        "copy",
                        "Копировать адрес сервера",
                        p,
                        true,
                    )
                    .on_press(|s: &mut AppState, tx: &mut Tx| tx.copy(s.server.base_url.clone())),
                ),
        );
    }
    c.child(
        text("Изменения модели и параметров применяются после перезапуска сервера.")
            .font(type_style::SMALL)
            .color(p.faint)
            .wrap(),
    )
}

fn widgets_hline(p: &Palette) -> El {
    el().w_full().h(1.0).fill(p.border)
}

fn status_card(s: &AppState, p: &Palette) -> El {
    let (fg, bg) = phase_colors(s.server.phase, p);
    let big_status = match s.server.phase {
        ServerPhase::Running => "Сервер работает",
        ServerPhase::Starting => "Сервер запускается",
        ServerPhase::Stopping => "Сервер останавливается",
        ServerPhase::Stopped => "Сервер остановлен",
        ServerPhase::Failed => "Ошибка запуска",
    };
    let subtitle = match s.server.phase {
        ServerPhase::Running => format!("Принимает HTTP-запросы по адресу {}", s.server.base_url),
        ServerPhase::Starting => {
            "Модель загружается в память. Это может занять от нескольких секунд до пары минут."
                .into()
        }
        ServerPhase::Stopping => "Процессу отправлен запрос на завершение.".into(),
        ServerPhase::Stopped => {
            "Запустите сервер, чтобы общаться с моделью через OpenAI-совместимый API.".into()
        }
        ServerPhase::Failed => s
            .server
            .error
            .clone()
            .unwrap_or_else(|| "Подробности — в журнале.".into()),
    };

    let header = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(icon_tile(
            if s.server.phase == ServerPhase::Failed {
                "alert"
            } else {
                "activity"
            },
            fg,
            bg,
            42.0,
        ))
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text(big_status).font(type_style::SECTION).color(p.text))
                .child(
                    text(subtitle)
                        .font(type_style::SMALL)
                        .color(if s.server.phase == ServerPhase::Failed {
                            p.red
                        } else {
                            p.muted
                        })
                        .wrap(),
                ),
        )
        .child(
            button(
                "server-refresh",
                "Проверить",
                Some("refresh"),
                ButtonKind::Ghost,
                p,
                s.server.is_running(),
            )
            .h(30.0)
            .px(9.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.refresh_probe()),
        );

    let pid = s
        .server
        .pid
        .map(|v| v.to_string())
        .unwrap_or_else(|| "—".into());
    let uptime = s
        .server
        .uptime()
        .map(format_duration)
        .unwrap_or_else(|| "—".into());
    let health = if s.server.health_text.is_empty() {
        "—".to_string()
    } else {
        s.server.health_text.clone()
    };
    let latency = s
        .server
        .latency_ms
        .map(|v| format!("{v} мс"))
        .unwrap_or_else(|| "—".into());
    let alias = s
        .server
        .props
        .as_ref()
        .and_then(|x| x.model_alias.clone())
        .unwrap_or_else(|| "—".into());
    let ctx = s
        .server
        .props
        .as_ref()
        .and_then(|x| x.ctx_size)
        .map(|n| format!("{} токенов", crate::gguf::format_ctx(n)))
        .unwrap_or_else(|| {
            let v = params::find("ctx-size")
                .map(|d| s.param_value(d))
                .unwrap_or_default();
            if v == "0" {
                "из модели".into()
            } else {
                format!(
                    "{} токенов",
                    crate::gguf::format_ctx(v.parse().unwrap_or(0))
                )
            }
        });
    let slots = s
        .server
        .props
        .as_ref()
        .and_then(|x| x.total_slots)
        .map(|n| n.to_string())
        .unwrap_or_else(|| "—".into());
    let model_path = s
        .server
        .props
        .as_ref()
        .and_then(|x| x.model_path.clone())
        .unwrap_or_else(|| s.config.selected_model.clone());

    card(p)
        .child(header)
        .child(widgets_hline(p))
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(kv("АДРЕС API", s.server.base_url.clone(), true, p))
                .child(kv("PID ПРОЦЕССА", pid, true, p))
                .child(kv("ВРЕМЯ РАБОТЫ", uptime, false, p)),
        )
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(kv("HEALTH", health, true, p))
                .child(kv("ОТВЕТ /HEALTH", latency, false, p))
                .child(kv("МОДЕЛЬ В API", alias, true, p)),
        )
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(kv("КОНТЕКСТ", ctx, false, p))
                .child(kv("СЛОТЫ", slots, false, p))
                .child(kv(
                    "АРХИТЕКТУРА",
                    s.selected_model()
                        .map(|m| m.arch.to_uppercase())
                        .unwrap_or_else(|| "—".into()),
                    true,
                    p,
                )),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("ПУТЬ К МОДЕЛИ".to_string())
                        .font(type_style::CAPTION)
                        .color(p.faint),
                )
                .child(
                    text(if model_path.trim().is_empty() {
                        "—".to_string()
                    } else {
                        model_path
                    })
                    .font(type_style::MONO_SMALL)
                    .color(p.muted)
                    .wrap_anywhere(),
                ),
        )
}

fn command_card(s: &AppState, p: &Palette) -> El {
    let preview = params::command_preview(
        &s.config.engine_path,
        &s.config.selected_model,
        &s.config.overrides,
    );
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(card_title(
            "Команда запуска",
            Some("Именно эти аргументы получает llama-server. Пути с пробелами автоматически заключаются в кавычки."),
            p,
        ))
        .child(
            button("command-edit", "Параметры", Some("sliders"), ButtonKind::Ghost, p, true)
                .h(32.0)
                .px(10.0)
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Params),
        )
        .child(
            button("command-copy", "Копировать", Some("copy"), ButtonKind::Secondary, p, true)
                .h(32.0)
                .px(11.0)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    let cmd = params::command_preview(&s.config.engine_path, &s.config.selected_model, &s.config.overrides);
                    tx.copy(cmd);
                }),
        );
    card(p).gap(12.0).child(header).child(
        col()
            .w_full()
            .padding(14.0)
            .radius(12.0)
            .fill(p.input_bg)
            .border(1.0, p.border)
            .child(
                text(preview)
                    .key("server-command")
                    .font(type_style::MONO)
                    .color(p.text)
                    .wrap_anywhere(),
            ),
    )
}

fn telemetry_card(s: &AppState, p: &Palette) -> El {
    let m = s.server.metrics.as_ref();
    let running = s.server.is_running();
    let tiles = row()
        .w_full()
        .gap(12.0)
        .child(stat_tile(
            "Генерация",
            &m.map(|m| format!("{:.1}", m.predicted_tokens_per_sec))
                .unwrap_or_else(|| "—".into()),
            "tok/s",
            "средняя скорость",
            p.green,
            p,
        ))
        .child(stat_tile(
            "Промпт",
            &m.map(|m| format!("{:.0}", m.prompt_tokens_per_sec))
                .unwrap_or_else(|| "—".into()),
            "tok/s",
            "скорость prefill",
            p.cyan,
            p,
        ))
        .child(stat_tile(
            "KV-кэш",
            &m.map(|m| format!("{:.0}%", m.kv_cache_usage * 100.0))
                .unwrap_or_else(|| "—".into()),
            "",
            "заполнение контекста",
            p.purple,
            p,
        ))
        .child(stat_tile(
            "Запросы",
            &m.map(|m| {
                format!(
                    "{} / {}",
                    m.requests_processing,
                    m.requests_processing + m.requests_deferred
                )
            })
            .unwrap_or_else(|| "—".into()),
            "",
            "обработка / очередь",
            p.accent,
            p,
        ));
    let mut c = card(p)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(card_title(
                    "Телеметрия",
                    Some("Источник: Prometheus-эндпоинт /metrics"),
                    p,
                ))
                .child(badge(
                    if m.is_some() {
                        "онлайн"
                    } else if running {
                        "нет данных"
                    } else {
                        "не активно"
                    },
                    if m.is_some() { p.green } else { p.muted },
                    if m.is_some() {
                        p.green_soft
                    } else {
                        p.surface2
                    },
                )),
        )
        .child(tiles);
    if running && m.is_none() {
        c = c.child(
            text("Эндпоинт /metrics отключён. Включите параметр --metrics в разделе «Параметры → Сервер» и перезапустите сервер, чтобы видеть скорость и заполнение KV-кэша.")
                .font(type_style::SMALL)
                .color(p.muted)
                .wrap(),
        );
    } else if !running {
        c = c.child(
            text("Телеметрия появится после запуска сервера.")
                .font(type_style::SMALL)
                .color(p.faint),
        );
    }
    c
}

fn stat_tile(label: &str, value: &str, unit: &str, note: &str, color: Color, p: &Palette) -> El {
    let mut values = row().gap(5.0).items_end().child(
        text(value.to_string())
            .font(type_style::MEDIUM_NUMBER)
            .color(p.text),
    );
    if !unit.is_empty() {
        values = values.child(
            text(unit.to_string())
                .font(type_style::SMALL_STRONG)
                .color(p.muted)
                .pb(2.0),
        );
    }
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(14.0)
        .py(14.0)
        .gap(6.0)
        .radius(12.0)
        .fill(p.surface2)
        .border(1.0, p.border)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(el().size(8.0, 8.0).radius(4.0).fill(color))
                .child(
                    text(label.to_string())
                        .font(type_style::SMALL_STRONG)
                        .color(p.text)
                        .grow(1.0)
                        .truncate(),
                ),
        )
        .child(values)
        .child(
            text(note.to_string())
                .font(type_style::SMALL)
                .color(p.faint)
                .truncate(),
        )
}
