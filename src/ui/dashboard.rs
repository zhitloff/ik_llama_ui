//! Overview page: server state, live telemetry, selected model, launch summary and recent logs.

use rune::{Color, El, Tx, col, el, row, text};

use super::theme::{Palette, quant_colors, type_style};
use super::widgets::{
    ButtonKind, badge, button, card, card_title, dot, empty_state, hline, icon, icon_button,
    icon_tile, kv, overline,
};
use super::{page_inner, page_scroll, phase_colors};
use crate::gguf::{format_bytes, format_ctx, format_duration, format_params};
use crate::params;
use crate::state::{AppState, Page, ServerPhase};

pub fn view(s: &AppState, p: &Palette) -> El {
    let mut content = page_inner();
    if !s.engine_available() {
        content = content.child(engine_missing_banner(p));
    }
    content = content.child(hero(s, p));
    content = content.child(
        row()
            .w_full()
            .gap(16.0)
            .child(model_card(s, p).grow(1.0).shrink().min_w(0.0))
            .child(launch_card(s, p).grow(1.0).shrink().min_w(0.0)),
    );
    let onboarding_done =
        s.engine_available() && !s.config.selected_model.trim().is_empty() && s.server.is_running();
    if !onboarding_done || s.logs.is_empty() {
        content = content.child(start_steps(s, p));
    } else {
        content = content.child(recent_logs(s, p));
    }
    page_scroll().child(content)
}

fn engine_missing_banner(p: &Palette) -> El {
    row()
        .w_full()
        .px(14.0).py(14.0)
        .gap(12.0)
        .items_center()
        .radius(14.0)
        .fill(p.amber_soft)
        .border(1.0, p.amber.alpha(0.3))
        .child(icon("alert", p.amber, 20.0))
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text("llama-server не найден").font(type_style::BODY_STRONG).color(p.text))
                .child(
                    text("Укажите путь к бинарнику из сборки ik_llama.cpp или скачайте готовую сборку прямо из панели.")
                        .font(type_style::SMALL)
                        .color(p.muted)
                        .wrap(),
                ),
        )
        .child(
            button("download-engine", "Скачать движок", Some("download"), ButtonKind::Primary, p, true)
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.page = Page::Settings;
                    if s.engine_release.is_none() && !s.engine_release_checking {
                        s.check_engine_update();
                    }
                }),
        )
        .child(
            button("goto-settings", "Настройки", Some("gear"), ButtonKind::Secondary, p, true)
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Settings),
        )
}

fn hero(s: &AppState, p: &Palette) -> El {
    let (fg, _bg) = phase_colors(s.server.phase, p);
    let status = s.server.status_label();

    let (summary, summary_color) = match s.server.phase {
        ServerPhase::Running => {
            let host = s.server.base_url.replacen("http://", "", 1);
            let mut line = format!(
                "{host} · PID {}",
                s.server
                    .pid
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "—".into())
            );
            if let Some(up) = s.server.uptime() {
                line.push_str(&format!(" · работает {}", format_duration(up)));
            }
            if let Some(alias) = s
                .server
                .props
                .as_ref()
                .and_then(|pr| pr.model_alias.as_deref())
            {
                line.push_str(&format!(" · {alias}"));
            }
            (line, p.muted)
        }
        ServerPhase::Starting => (
            "Процесс запущен, ждём готовности /health…".to_string(),
            p.muted,
        ),
        ServerPhase::Stopping => ("Останавливаю llama-server…".to_string(), p.muted),
        ServerPhase::Stopped => {
            let has_model = !s.config.selected_model.trim().is_empty();
            match (&s.server.note, has_model) {
                (Some(note), true) => (
                    format!("{note}. Нажмите «Запустить», чтобы запустить сервер снова."),
                    p.muted,
                ),
                (_, true) => (
                    "Сервер не запущен. Нажмите «Запустить», чтобы поднять его.".to_string(),
                    p.muted,
                ),
                (_, false) => (
                    "Сервер не запущен. Выберите модель и нажмите «Запустить».".to_string(),
                    p.muted,
                ),
            }
        }
        ServerPhase::Failed => (
            s.server
                .error
                .clone()
                .unwrap_or_else(|| "Не удалось запустить сервер. Подробности в журнале.".into()),
            p.red,
        ),
    };

    let status_row = row()
        .gap(10.0)
        .items_center()
        .child(el().size(16.0, 16.0).center().child(dot(fg, 10.0)))
        .child(text(status).font(type_style::PAGE_TITLE).color(p.text));

    let mut left = col()
        .gap(9.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(overline("СОСТОЯНИЕ СЕРВЕРА", p))
        .child(status_row)
        .child(
            text(summary)
                .font(type_style::BODY)
                .color(summary_color)
                .wrap(),
        );
    if s.server.phase == ServerPhase::Starting || s.server.phase == ServerPhase::Running {
        left = left.child(
            row()
                .gap(8.0)
                .items_center()
                .child(dot(
                    if s.server.health_text == "ok" {
                        p.green
                    } else {
                        p.amber
                    },
                    6.0,
                ))
                .child(
                    text(format!(
                        "/health: {}",
                        if s.server.health_text.is_empty() {
                            "ожидание"
                        } else {
                            &s.server.health_text
                        }
                    ))
                    .font(type_style::MONO_TINY)
                    .color(p.muted),
                ),
        );
    }

    let action_col = match s.server.phase {
        ServerPhase::Stopped | ServerPhase::Failed => col().gap(8.0).items_center().child(
            button(
                "hero-start",
                "Запустить",
                Some("play"),
                ButtonKind::Primary,
                p,
                true,
            )
            .h(44.0)
            .px(20.0)
            .on_press(|s: &mut AppState, tx: &mut Tx| s.start_server(tx)),
        ),
        ServerPhase::Starting | ServerPhase::Running => col()
            .gap(8.0)
            .items_center()
            .child(
                button(
                    "hero-stop",
                    "Остановить",
                    Some("stop"),
                    ButtonKind::Danger,
                    p,
                    true,
                )
                .h(44.0)
                .px(20.0)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.stop_server(tx)),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(
                        button(
                            "hero-webui",
                            "WebUI",
                            Some("external"),
                            ButtonKind::Secondary,
                            p,
                            s.server.phase == ServerPhase::Running,
                        )
                        .on_press(|s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_url(&s.server.base_url);
                        }),
                    )
                    .child(
                        icon_button("hero-copy-url", "copy", "Копировать адрес сервера", p, true)
                            .on_press(|s: &mut AppState, tx: &mut Tx| {
                                tx.copy(s.server.base_url.clone())
                            }),
                    ),
            ),
        ServerPhase::Stopping => col().items_center().child(
            button(
                "hero-stopping",
                "Остановка…",
                None,
                ButtonKind::Secondary,
                p,
                false,
            )
            .h(44.0)
            .px(20.0),
        ),
    };

    let top = row()
        .w_full()
        .gap(20.0)
        .items_center()
        .child(left)
        .child(action_col);
    let metrics = metrics_row(s, p);
    let mut c = card(p)
        .gradient(
            if p.dark {
                Color::srgb(0x141C2A)
            } else {
                Color::srgb(0xFFFFFF)
            },
            p.surface,
        )
        .gap(18.0)
        .child(top)
        .child(hline(p))
        .child(metrics);
    if s.server.phase == ServerPhase::Running && !s.server.metrics_seen {
        c = c.child(
            row()
                .gap(7.0)
                .items_center()
                .child(icon("info", p.muted, 14.0))
                .child(
                    text("Чтобы видеть скорость генерации и загрузку KV-кэша, включите параметр --metrics в разделе «Параметры → Сервер».")
                        .font(type_style::SMALL)
                        .color(p.muted)
                        .wrap(),
                ),
        );
    }
    c
}

fn metrics_row(s: &AppState, p: &Palette) -> El {
    let running = s.server.is_running();
    let m = s.server.metrics.as_ref();
    let predicted = m
        .map(|m| format!("{:.1}", m.predicted_tokens_per_sec))
        .unwrap_or_else(|| "—".into());
    let prompt = m
        .map(|m| format!("{:.0}", m.prompt_tokens_per_sec))
        .unwrap_or_else(|| "—".into());
    let kv = m
        .map(|m| format!("{:.0}%", m.kv_cache_usage * 100.0))
        .unwrap_or_else(|| "—".into());
    let total_slots = s.server.props.as_ref().and_then(|pr| pr.total_slots);
    let processing = m.map(|m| m.requests_processing as u64);
    let slots_value = match (processing, total_slots) {
        (Some(a), Some(t)) => format!("{a} / {t}"),
        (Some(a), None) => format!("{a}"),
        _ => "—".into(),
    };
    let idle_sub = if running {
        "нет данных"
    } else if matches!(
        s.server.phase,
        ServerPhase::Starting | ServerPhase::Stopping
    ) {
        "ожидание готовности"
    } else {
        "сервер остановлен"
    };
    row()
        .w_full()
        .gap(12.0)
        .child(metric_tile(
            "СКОРОСТЬ ГЕНЕРАЦИИ",
            &predicted,
            "tok/s",
            if running && m.is_some() {
                "средняя за сессию"
            } else {
                idle_sub
            },
            "zap",
            p.green,
            p,
        ))
        .child(metric_tile(
            "ОБРАБОТКА ПРОМПТА",
            &prompt,
            "tok/s",
            if running && m.is_some() {
                "prefill"
            } else {
                idle_sub
            },
            "gauge",
            p.cyan,
            p,
        ))
        .child(metric_tile(
            "ЗАПОЛНЕНИЕ KV-КЭША",
            &kv,
            "",
            if running && m.is_some() {
                "от выделенного контекста"
            } else {
                idle_sub
            },
            "database",
            p.purple,
            p,
        ))
        .child(metric_tile(
            "АКТИВНЫЕ СЛОТЫ",
            &slots_value,
            "",
            if running {
                "обрабатывается / всего"
            } else {
                idle_sub
            },
            "layers",
            p.accent,
            p,
        ))
}

fn metric_tile(
    label: &str,
    value: &str,
    unit: &str,
    sub: &str,
    icon_name: &str,
    color: Color,
    p: &Palette,
) -> El {
    let mut value_row = row().gap(5.0).items_end().child(
        text(value.to_string())
            .font(type_style::BIG_NUMBER)
            .color(p.text),
    );
    if !unit.is_empty() {
        value_row = value_row.child(
            text(unit.to_string())
                .font(type_style::SMALL_STRONG)
                .color(p.muted)
                .pb(4.0),
        );
    }
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(14.0)
        .py(14.0)
        .gap(7.0)
        .radius(12.0)
        .fill(p.surface2)
        .border(1.0, p.border)
        .child(
            row()
                .w_full()
                .gap(7.0)
                .items_center()
                .child(icon(icon_name, color, 15.0))
                .child(
                    text(label.to_string())
                        .font(type_style::CAPTION)
                        .color(p.faint)
                        .truncate(),
                ),
        )
        .child(value_row)
        .child(
            text(sub.to_string())
                .font(type_style::SMALL)
                .color(p.muted)
                .truncate(),
        )
}

fn model_card(s: &AppState, p: &Palette) -> El {
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(card_title("Модель", None, p))
        .child(
            button(
                "goto-models",
                "Сменить",
                Some("arrow-right"),
                ButtonKind::Ghost,
                p,
                true,
            )
            .h(30.0)
            .px(10.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Models),
        );
    let body = if let Some(m) = s.selected_model() {
        let (qfg, qbg) = quant_colors(&m.quant, p);
        let mut meta = row().w_full().flex_wrap().gap(6.0);
        meta = meta
            .child(badge(m.arch.to_uppercase(), p.muted, p.surface2))
            .child(badge(
                format!("{} параметров", format_params(m.params)),
                p.text,
                p.surface2,
            ))
            .child(badge(
                format!("контекст {}", format_ctx(m.ctx_len)),
                p.text,
                p.surface2,
            ))
            .child(badge(format_bytes(m.size_bytes), p.text, p.surface2));
        if m.has_vision || crate::config::find_mmproj(&m.path).is_some() {
            meta = meta.child(badge("vision", p.purple, p.purple_soft));
        }
        if m.sharded {
            meta = meta.child(badge("sharded", p.cyan, p.cyan_soft));
        }
        col()
            .w_full()
            .gap(12.0)
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(icon_tile("cube", p.accent, p.accent_soft, 42.0))
                    .child(
                        col()
                            .gap(3.0)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .child(
                                text(m.name.clone())
                                    .font(type_style::SECTION)
                                    .color(p.text)
                                    .truncate(),
                            )
                            .child(
                                row()
                                    .gap(6.0)
                                    .items_center()
                                    .child(badge(m.quant.clone(), qfg, qbg))
                                    .child(
                                        text(m.file_name())
                                            .font(type_style::SMALL)
                                            .color(p.muted)
                                            .truncate(),
                                    ),
                            ),
                    ),
            )
            .child(meta)
            .child(
                text(m.path.clone())
                    .font(type_style::MONO_TINY)
                    .color(p.faint)
                    .truncate_middle(),
            )
    } else if s.config.selected_model.trim().is_empty() {
        col()
            .w_full()
            .items_center()
            .padding(8.0)
            .gap(10.0)
            .child(empty_state(
                "Модель не выбрана",
                "Выберите установленный GGUF-файл или скачайте модель с Hugging Face.",
                "cube",
                p,
            ))
            .child(
                button(
                    "model-empty-choose",
                    "Выбрать модель",
                    Some("cube"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Models),
            )
    } else {
        let path = s.config.selected_model.clone();
        col().w_full().gap(8.0)
            .child(text(s.selected_model_name()).font(type_style::SECTION).color(p.text).wrap())
            .child(text(path).font(type_style::MONO_TINY).color(p.faint).truncate_middle())
            .child(text("Файл вне отслеживаемых папок или ещё не проиндексирован. Нажмите «Сменить», чтобы выбрать его заново.").font(type_style::SMALL).color(p.muted).wrap())
    };
    card(p).child(header).child(body)
}

fn effective(s: &AppState, key: &str) -> String {
    params::find(key)
        .map(|d| s.param_value(d))
        .unwrap_or_default()
}

fn display_ctx(v: &str) -> String {
    if v == "0" {
        "из модели".into()
    } else if let Ok(n) = v.parse::<u64>() {
        format!("{} токенов", crate::gguf::format_ctx(n))
    } else {
        v.to_string()
    }
}

fn launch_card(s: &AppState, p: &Palette) -> El {
    let changed = params::changed_count(&s.config.overrides);
    let header = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(card_title("Параметры запуска", None, p))
        .child(badge(
            format!("изменено: {changed}"),
            p.accent,
            p.accent_soft,
        ))
        .child(
            button(
                "goto-params",
                "Настроить",
                Some("sliders"),
                ButtonKind::Ghost,
                p,
                true,
            )
            .h(30.0)
            .px(10.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Params),
        );

    let ctx = display_ctx(&effective(s, "ctx-size"));
    let gpu = match effective(s, "gpu-layers").as_str() {
        "-1" | "" => "авто".to_string(),
        "0" => "только CPU".to_string(),
        v => format!("{v} слоёв"),
    };
    let threads = match effective(s, "threads") {
        v if v.is_empty() => "авто".to_string(),
        v => format!("{v} потоков"),
    };
    let parallel = effective(s, "parallel");
    let flash = match effective(s, "flash-attn").as_str() {
        "on" => "включён".to_string(),
        "off" => "выключен".to_string(),
        other => other.to_string(),
    };
    let kv_types = format!(
        "{} / {}",
        effective(s, "cache-type-k"),
        effective(s, "cache-type-v")
    );
    let port = effective(s, "port");
    let host = effective(s, "host");

    let grid = col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(kv("Контекст", ctx, false, p))
                .child(kv("Слоёв на GPU", gpu, false, p)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(kv("Потоки CPU", threads, false, p))
                .child(kv("Параллельные слоты", parallel, false, p)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(kv("Flash Attention", flash, false, p))
                .child(kv("KV-кэш K / V", kv_types, true, p)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(kv("Адрес", format!("{host}:{port}"), true, p))
                .child(kv(
                    "Метрики",
                    if effective(s, "metrics") == "true"
                        || s.config.overrides.contains_key("metrics")
                    {
                        "включены".to_string()
                    } else {
                        "по умолчанию выкл.".to_string()
                    },
                    false,
                    p,
                )),
        );

    card(p).child(header).child(grid)
}

fn start_steps(s: &AppState, p: &Palette) -> El {
    let engine_ok = s.engine_available();
    let model_ok = !s.config.selected_model.trim().is_empty();
    let running = s.server.is_running();
    let mut steps = col().w_full().gap(10.0);
    steps = steps.child(step_row(
        1,
        "Движок llama-server",
        if engine_ok {
            match s.engine_checked.version.as_deref() {
                Some(_v) => format!("Найден: {}", s.config.engine_path.trim()),
                None => format!("Файл найден: {}", s.config.engine_path.trim()),
            }
        } else {
            "Не найден. Укажите путь к llama-server.exe из сборки ik_llama.cpp в настройках.".into()
        },
        engine_ok,
        p,
        (!engine_ok).then(|| ("Настройки", Page::Settings)),
    ));
    steps = steps.child(step_row(
        2,
        "Модель",
        if model_ok {
            format!("Выбрана: {} · {}", s.selected_model_name(), s.config.selected_model.trim())
        } else {
            "Выберите локальный GGUF-файл или найдите и скачайте модель на вкладке «Поиск Hugging Face».".into()
        },
        model_ok,
        p,
        (!model_ok).then_some(("К моделям", Page::Models)),
    ));
    steps = steps.child(step_row(
        3,
        "Запуск сервера",
        if running {
            format!("Сервер работает: {}", s.server.base_url)
        } else {
            format!(
                "Нажмите «Запустить» — llama-server будет доступен по адресу {}.",
                s.server.base_url
            )
        },
        running,
        p,
        None,
    ));
    card(p)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(icon_tile("layers", p.accent, p.accent_soft, 36.0))
                .child(card_title(
                    "С чего начать",
                    Some("Три шага до работающего сервера"),
                    p,
                )),
        )
        .child(steps)
}

fn step_row(
    number: usize,
    title: &str,
    detail: String,
    done: bool,
    p: &Palette,
    action: Option<(&'static str, Page)>,
) -> El {
    let marker = if done {
        el().key(format!("step-{number}"))
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .fill(p.green_soft)
            .child(icon("check", p.green, 15.0))
    } else {
        el().key(format!("step-{number}"))
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .fill(p.surface2)
            .border(1.0, p.border)
            .child(
                text(number.to_string())
                    .font(type_style::LABEL_STRONG)
                    .color(p.muted),
            )
    };
    let mut r = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .padding(12.0)
        .radius(12.0)
        .fill(p.surface2)
        .border(1.0, if done { p.green.alpha(0.25) } else { p.border })
        .child(marker)
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(title.to_string())
                        .font(type_style::BODY_STRONG)
                        .color(p.text),
                )
                .child(text(detail).font(type_style::SMALL).color(p.muted).wrap()),
        );
    if let Some((label, target)) = action {
        r = r.child(
            button(
                &format!("step-action-{number}"),
                label,
                Some("arrow-right"),
                ButtonKind::Secondary,
                p,
                true,
            )
            .h(32.0)
            .px(11.0)
            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.page = target),
        );
    }
    r
}

fn recent_logs(s: &AppState, p: &Palette) -> El {
    let lines: Vec<_> = s.logs.iter().rev().take(7).collect();
    let mut list = col()
        .w_full()
        .padding(12.0)
        .gap(2.0)
        .radius(12.0)
        .fill(p.surface2)
        .border(1.0, p.border);
    for (i, entry) in lines.into_iter().rev().enumerate() {
        let lower = entry.line.to_lowercase();
        let color =
            if lower.contains("error") || lower.contains("failed") || lower.contains("fatal") {
                p.red
            } else if lower.contains("warn") {
                p.amber
            } else if lower.contains("server is listening")
                || lower.contains("model loaded")
                || lower.contains("model warmed up")
            {
                p.green
            } else {
                p.muted
            };
        list = list.child(
            text(entry.line.clone())
                .key(format!("overview-log-{i}"))
                .font(type_style::MONO_SMALL)
                .color(color)
                .w_full()
                .truncate(),
        );
    }
    card(p)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(card_title(
                    "Последние события журнала",
                    Some(&format!("{} строк всего", s.logs.len())),
                    p,
                ))
                .child(
                    button(
                        "goto-logs",
                        "Весь журнал",
                        Some("arrow-right"),
                        ButtonKind::Ghost,
                        p,
                        true,
                    )
                    .h(30.0)
                    .px(10.0)
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.page = Page::Logs),
                ),
        )
        .child(list)
}
