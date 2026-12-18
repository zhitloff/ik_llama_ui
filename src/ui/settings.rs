//! Settings page: engine binary, models directory, appearance, Hugging Face token and about.

use rune::{El, FileDialogOptions, Tx, col, el, row, text};

use super::theme::{Palette, type_style};
use super::widgets::{
    ButtonKind, badge, button, card, card_title, chip, dot, hline, icon, icon_button, icon_tile,
    overline, progress_bar, text_input,
};
use super::{apply_theme, page_inner, page_scroll};
use crate::config::{self, ThemeMode};
use crate::gguf::{format_bytes, format_speed};
use crate::state::{AppState, EngineInstallStatus, EngineUpdateState, NoticeKind};
use crate::version;

pub fn view(s: &AppState, p: &Palette) -> El {
    let content = page_inner()
        .child(engine_card(s, p))
        .child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(models_dir_card(s, p).grow(1.0).shrink().min_w(0.0))
                .child(appearance_card(s, p).w(370.0).shrink()),
        )
        .child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(hf_card(s, p).grow(1.0).shrink().min_w(0.0))
                .child(about_card(s, p).w(370.0).shrink()),
        );
    page_scroll().child(content)
}

fn card_header(icon_name: &str, title: &str, subtitle: &str, p: &Palette) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(icon_tile(icon_name, p.accent, p.accent_soft, 38.0))
        .child(card_title(title, Some(subtitle), p))
}

fn engine_card(s: &AppState, p: &Palette) -> El {
    let ok = s.engine_available();
    let (status_fg, status_bg, status_text) = if s.engine_checking {
        (p.amber, p.amber_soft, "проверка…".to_string())
    } else if ok {
        (p.green, p.green_soft, "llama-server найден".to_string())
    } else if s.config.engine_path.trim().is_empty() {
        (p.amber, p.amber_soft, "движок не установлен".to_string())
    } else {
        (p.red, p.red_soft, "файл не найден".to_string())
    };

    let header = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(icon_tile("server", p.accent, p.accent_soft, 40.0))
        .child(card_title(
            "Движок ik_llama.cpp",
            Some("Бинарник llama-server, который запускает и останавливает панель"),
            p,
        ))
        .child(
            row()
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .radius(14.0)
                .fill(status_bg)
                .child(dot(status_fg, 7.0))
                .child(
                    text(status_text)
                        .font(type_style::LABEL_STRONG)
                        .color(status_fg),
                ),
        );

    let engine_dir = crate::engine_dist::engine_root();
    let folder_row = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .h(40.0)
        .px(12.0)
        .radius(10.0)
        .fill(p.surface2)
        .border(1.0, p.border)
        .child(icon("folder", p.muted, 16.0))
        .child(
            text(engine_dir.to_string_lossy().into_owned())
                .font(type_style::MONO_SMALL)
                .color(p.text)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );

    let mut status_col = col().w_full().gap(6.0);
    if s.engine_checking {
        status_col = status_col.child(
            text("Запускаю llama-server --version…")
                .font(type_style::SMALL)
                .color(p.muted),
        );
    } else if s.engine_checked.exists {
        if let Some(version) = &s.engine_checked.version {
            status_col = status_col.child(
                row()
                    .gap(7.0)
                    .items_center()
                    .child(icon("check", p.green, 15.0))
                    .child(
                        text(version.clone())
                            .font(type_style::MONO_SMALL)
                            .color(p.text)
                            .truncate(),
                    ),
            );
        } else if let Some(detail) = &s.engine_checked.detail {
            status_col =
                status_col.child(text(detail.clone()).font(type_style::SMALL).color(p.amber));
        }
    } else if !s.engine_checked.path.is_empty() {
        status_col = status_col.child(
            row()
                .gap(7.0)
                .items_center()
                .child(icon("alert", p.red, 15.0))
                .child(
                    text(format!("Файл не найден: {}", s.engine_checked.path))
                        .font(type_style::MONO_SMALL)
                        .color(p.red)
                        .truncate_middle(),
                ),
        );
    }

    let hint = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text("Движок устанавливается автоматически в папку ik-llama.cpp рядом с приложением. Скачайте готовую сборку кнопкой ниже или соберите ik_llama.cpp вручную.")
                .font(type_style::SMALL)
                .color(p.muted)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            button("engine-github", "ik_llama.cpp на GitHub", Some("external"), ButtonKind::Ghost, p, true)
                .h(32.0)
                .px(10.0)
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_url("https://github.com/ikawrakow/ik_llama.cpp");
                }),
        );

    card(p)
        .child(header)
        .child(folder_row)
        .child(status_col)
        .child(engine_update_section(s, p))
        .child(hline(p))
        .child(hint)
}

fn engine_update_section(s: &AppState, p: &Palette) -> El {
    let running = s.engine_download.as_ref().is_some_and(|d| d.is_running());
    let busy = s.server.is_busy();
    let update_state = s.engine_update_state();

    let mut header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(icon_tile("download", p.accent, p.accent_soft, 34.0))
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text("Загрузка и обновление движка")
                        .font(type_style::BODY_STRONG)
                        .color(p.text),
                )
                .child(
                    text("Готовые сборки ik_llama.cpp с GitHub (репозиторий Thireus)")
                        .font(type_style::SMALL)
                        .color(p.muted)
                        .truncate(),
                ),
        );
    let badge_info = if let Some(release) = &s.engine_release {
        match &update_state {
            EngineUpdateState::Latest(_) => {
                Some(("последняя версия".to_string(), p.green, p.green_soft))
            }
            EngineUpdateState::UpdateAvailable { .. } => {
                Some(("доступно обновление".to_string(), p.amber, p.amber_soft))
            }
            EngineUpdateState::Unknown => {
                if s.engine_available() {
                    Some((format!("релиз {}", release.tag), p.muted, p.surface3))
                } else {
                    Some(("не установлен".to_string(), p.accent, p.accent_soft))
                }
            }
        }
    } else if !s.engine_available() {
        Some(("не установлен".to_string(), p.amber, p.amber_soft))
    } else {
        None
    };
    if let Some((label, fg, bg)) = badge_info {
        header = header.child(badge(label, fg, bg));
    }

    let mut body = col().w_full().gap(10.0).child(header);

    let mut check_row = row().w_full().gap(8.0).items_center().child(
        button(
            "engine-check-update",
            if s.engine_release_checking {
                "Проверяю…"
            } else {
                "Проверить обновления"
            },
            Some("refresh"),
            ButtonKind::Secondary,
            p,
            !s.engine_release_checking,
        )
        .h(34.0)
        .px(12.0)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if !s.engine_release_checking {
                s.check_engine_update();
            }
        }),
    );
    if let Some(release) = &s.engine_release {
        let mut info = format!("Релиз {}", release.tag);
        if let Some(date) = release
            .published_at
            .as_deref()
            .map(|d| d.chars().take(10).collect::<String>())
            .filter(|d| !d.is_empty())
        {
            info.push_str(&format!(" · {date}"));
        }
        check_row = check_row.child(
            text(info)
                .font(type_style::MONO_TINY)
                .color(p.muted)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
        let url = release.html_url.clone();
        check_row = check_row.child(
            button(
                "engine-release-github",
                "На GitHub",
                Some("external"),
                ButtonKind::Ghost,
                p,
                true,
            )
            .h(30.0)
            .px(8.0)
            .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url(&url);
            }),
        );
    }
    body = body.child(check_row);

    if s.engine_release_checking {
        body = body.child(
            text("Запрашиваю последний релиз на GitHub…")
                .font(type_style::SMALL)
                .color(p.muted),
        );
    }
    if let Some(err) = &s.engine_release_error {
        body = body.child(
            row()
                .gap(7.0)
                .items_center()
                .child(icon("alert", p.red, 15.0))
                .child(
                    text(err.clone())
                        .font(type_style::SMALL)
                        .color(p.red)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        );
    }

    if let Some(release) = &s.engine_release {
        body = body.child(
            row()
                .gap(7.0)
                .items_center()
                .child(icon("cpu", p.faint, 14.0))
                .child(
                    text(format!("Определено: {}", release.hardware.summary()))
                        .font(type_style::SMALL)
                        .color(p.muted)
                        .truncate(),
                ),
        );
        match &update_state {
            EngineUpdateState::UpdateAvailable { current, latest } => {
                body = body.child(
                    row()
                        .gap(7.0)
                        .items_center()
                        .child(icon("alert", p.amber, 15.0))
                        .child(
                            text(format!("Установлено: {current} · доступно: {latest}"))
                                .font(type_style::SMALL)
                                .color(p.amber)
                                .truncate(),
                        ),
                );
            }
            EngineUpdateState::Latest(tag) => {
                body = body.child(
                    row()
                        .gap(7.0)
                        .items_center()
                        .child(icon("check", p.green, 15.0))
                        .child(
                            text(format!("Установлена последняя версия движка ({tag})"))
                                .font(type_style::SMALL)
                                .color(p.green)
                                .truncate(),
                        ),
                );
            }
            EngineUpdateState::Unknown => {
                let line = if s.engine_available() {
                    "Версию движка не удалось сопоставить с релизом — можно скачать сборку заново."
                } else {
                    "Движок не установлен — выберите подходящую сборку и скачайте её."
                };
                body = body.child(text(line).font(type_style::SMALL).color(p.muted).wrap());
            }
        }

        let mut chips = row().w_full().flex_wrap().gap(6.0);
        for (idx, asset) in release.assets.iter().enumerate() {
            let label = if asset.recommended {
                format!("{} · рекомендуется", asset.label)
            } else {
                asset.label.clone()
            };
            let selected = s.engine_selected_asset.as_deref() == Some(asset.name.as_str());
            let name = asset.name.clone();
            chips = chips.child(
                chip(
                    &format!("engine-variant-{idx}"),
                    &label,
                    selected,
                    p,
                    !running,
                )
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.select_engine_asset(&name);
                }),
            );
        }
        body = body.child(chips);

        if let Some(asset) = s.selected_engine_asset() {
            let mut details = format!(
                "{} · {} · {}",
                asset.label,
                format_bytes(asset.total_download()),
                asset.name
            );
            if asset.has_runtime() {
                details.push_str(&format!(
                    " + CUDA-библиотеки ({})",
                    format_bytes(asset.runtime_size)
                ));
            }
            body = body.child(
                text(details)
                    .font(type_style::MONO_TINY)
                    .color(p.faint)
                    .wrap_anywhere(),
            );
        }
    }

    if let Some(d) = &s.engine_download {
        match &d.status {
            EngineInstallStatus::Running => {
                let info = if d.speed_bps > 0.0 {
                    format!(
                        "{} · {} из {} · {}% · {}",
                        d.phase,
                        format_bytes(d.downloaded),
                        format_bytes(d.total),
                        d.percent(),
                        format_speed(d.speed_bps)
                    )
                } else {
                    format!(
                        "{} · {} из {} · {}%",
                        d.phase,
                        format_bytes(d.downloaded),
                        format_bytes(d.total),
                        d.percent()
                    )
                };
                body = body.child(progress_bar(d.fraction(), p.accent, p.surface3));
                body = body.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(info)
                                .font(type_style::SMALL)
                                .color(p.muted)
                                .truncate()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(
                            button(
                                "engine-install-cancel",
                                if d.phase.contains("аспаков") {
                                    "Остановить"
                                } else {
                                    "Отмена"
                                },
                                None,
                                ButtonKind::Danger,
                                p,
                                true,
                            )
                            .h(30.0)
                            .px(10.0)
                            .on_press(|s: &mut AppState, _tx: &mut Tx| s.cancel_engine_install()),
                        ),
                );
                body = body.child(
                    text(format!("Релиз {} · {} · {}", d.tag, d.label, d.asset))
                        .font(type_style::MONO_TINY)
                        .color(p.faint)
                        .truncate_middle(),
                );
            }
            EngineInstallStatus::Done(path) => {
                body = body.child(
                    row()
                        .w_full()
                        .gap(7.0)
                        .items_center()
                        .child(icon("check", p.green, 15.0))
                        .child(
                            text(format!(
                                "Установлено: {} · {}",
                                d.tag,
                                path.to_string_lossy()
                            ))
                            .font(type_style::MONO_TINY)
                            .color(p.green)
                            .truncate_middle()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                        ),
                );
            }
            EngineInstallStatus::Failed(err) => {
                body = body.child(
                    row()
                        .w_full()
                        .gap(7.0)
                        .items_center()
                        .child(icon("alert", p.red, 15.0))
                        .child(
                            text(format!("Не удалось установить: {err}"))
                                .font(type_style::SMALL)
                                .color(p.red)
                                .wrap()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        ),
                );
            }
            EngineInstallStatus::Cancelled => {
                body = body.child(
                    text("Загрузка отменена — сохранённую часть можно продолжить с того же места.")
                        .font(type_style::SMALL)
                        .color(p.amber)
                        .wrap(),
                );
            }
        }
    }

    if !running && s.engine_release.is_some() {
        let status = s.engine_download.as_ref().map(|d| &d.status);
        let primary_label = match status {
            Some(EngineInstallStatus::Failed(_)) => "Повторить",
            Some(EngineInstallStatus::Cancelled) => "Продолжить",
            Some(EngineInstallStatus::Done(_)) => "Установить заново",
            _ => match &update_state {
                EngineUpdateState::UpdateAvailable { .. } => "Скачать обновление",
                EngineUpdateState::Latest(_) if s.engine_available() => "Переустановить движок",
                _ => "Скачать и установить",
            },
        };
        let mut actions = row().w_full().gap(8.0).items_center().child(
            button(
                "engine-install",
                primary_label,
                Some("download"),
                ButtonKind::Primary,
                p,
                !busy,
            )
            .h(38.0)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                s.start_engine_install(tx);
            }),
        );
        if busy {
            actions = actions.child(
                text("Остановите сервер, чтобы скачать или обновить движок.")
                    .font(type_style::SMALL)
                    .color(p.amber),
            );
        } else if let Some(asset) = s.selected_engine_asset() {
            let hint = if asset.has_runtime() {
                "Для CUDA-сборки автоматически скачиваются библиотеки CUDA, архив распакуется в папку данных приложения."
            } else {
                "Архив скачается с возобновлением и распакуется в папку данных приложения; путь к llama-server подставится автоматически."
            };
            actions = actions.child(
                text(hint)
                    .font(type_style::SMALL)
                    .color(p.muted)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        }
        body = body.child(actions);
    }

    col()
        .w_full()
        .gap(10.0)
        .px(14.0)
        .py(14.0)
        .radius(12.0)
        .fill(p.surface2)
        .border(1.0, p.border)
        .child(body)
}

fn models_dir_card(s: &AppState, p: &Palette) -> El {
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(card_header(
            "folder",
            "Папка моделей",
            "Локальные GGUF и место для скачанных моделей",
            p,
        ))
        .child(badge(
            format!("{} моделей", s.models.len()),
            p.muted,
            p.surface2,
        ));
    let input_row = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text_input(
                &s.inputs.models_dir,
                "models-dir",
                "Путь к папке с моделями",
                p,
                None,
            )
            .on_edit(|s: &mut AppState| &mut s.inputs.models_dir)
            .on_submit(|s: &mut AppState, tx: &mut Tx| s.apply_models_dir(tx)),
        )
        .child(
            button(
                "models-dir-browse",
                "Обзор…",
                Some("folder"),
                ButtonKind::Secondary,
                p,
                true,
            )
            .h(38.0)
            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                let options = FileDialogOptions {
                    title: "Выберите папку для моделей".into(),
                    ..Default::default()
                };
                tx.open_folder(options, |s: &mut AppState, result, tx| match result {
                    Ok(Some(path)) => s.pick_models_dir(path, tx),
                    Ok(None) => {}
                    Err(err) => s.set_notice(
                        NoticeKind::Error,
                        format!("Не удалось открыть диалог: {err}"),
                    ),
                });
            }),
        );
    let actions = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            button(
                "models-dir-apply",
                "Сохранить и просканировать",
                Some("refresh"),
                ButtonKind::Soft,
                p,
                true,
            )
            .h(34.0)
            .on_press(|s: &mut AppState, tx: &mut Tx| s.apply_models_dir(tx)),
        )
        .child(
            button(
                "models-dir-open",
                "Открыть папку",
                Some("external"),
                ButtonKind::Ghost,
                p,
                true,
            )
            .h(34.0)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let path = s.config.models_path();
                let _ = std::fs::create_dir_all(&path);
                let _ = tx.open_path(path);
            }),
        );
    card(p)
        .child(header)
        .child(input_row)
        .child(actions)
        .child(text("Скачанные с Hugging Face файлы раскладываются как <папка моделей>/<автор>/<репозиторий>/<файл>. Сканирование рекурсивное и читает только заголовки GGUF.").font(type_style::SMALL).color(p.muted).wrap())
}

fn appearance_card(s: &AppState, p: &Palette) -> El {
    let mut chips = row().w_full().flex_wrap().gap(6.0);
    for mode in ThemeMode::ALL {
        chips = chips.child(
            chip(
                &format!("theme-{}", mode.label()),
                mode.label(),
                s.config.theme == mode,
                p,
                true,
            )
            .on_press(move |s: &mut AppState, tx: &mut Tx| apply_theme(s, mode, tx)),
        );
    }
    let preview = row()
        .w_full()
        .gap(8.0)
        .child(
            el().grow(1.0)
                .h(38.0)
                .radius(10.0)
                .fill(p.surface2)
                .border(1.0, p.border)
                .child(
                    row()
                        .px(8.0)
                        .py(8.0)
                        .gap(6.0)
                        .items_center()
                        .child(dot(p.accent, 8.0))
                        .child(el().h(6.0).grow(1.0).radius(3.0).fill(p.border_strong)),
                ),
        )
        .child(
            el().w(38.0)
                .h(38.0)
                .radius(10.0)
                .fill(p.accent_soft)
                .center()
                .child(dot(p.green, 9.0)),
        )
        .child(
            el().w(38.0)
                .h(38.0)
                .radius(10.0)
                .fill(p.purple_soft)
                .center()
                .child(dot(p.purple, 9.0)),
        );
    card(p)
        .child(card_header("sun", "Оформление", "Тема интерфейса и системных элементов", p))
        .child(chips)
        .child(preview)
        .child(text("«Системная» следует настройке ОС и переключается вместе с ней. «VS Code» повторяет палитру стандартной тёмной темы редактора. Тема применяется сразу и запоминается между запусками.").font(type_style::SMALL).color(p.muted).wrap())
}

fn hf_card(s: &AppState, p: &Palette) -> El {
    let header = card_header(
        "globe",
        "Hugging Face",
        "Необязательный токен для закрытых (gated) репозиториев",
        p,
    );
    let source = if !s.config.hf_token.trim().is_empty() {
        ("используется токен из настроек", p.accent, p.accent_soft)
    } else if std::env::var("HF_TOKEN").is_ok_and(|v| !v.trim().is_empty()) {
        (
            "используется переменная окружения HF_TOKEN",
            p.green,
            p.green_soft,
        )
    } else {
        (
            "токен не задан — доступны только публичные модели",
            p.muted,
            p.surface2,
        )
    };
    let field = text_input(
        &s.inputs.hf_token,
        "hf-token",
        "hf_… (необязательно)",
        p,
        None,
    )
    .on_edit(|s: &mut AppState| &mut s.inputs.hf_token)
    .on_input_change(|s: &mut AppState, tx: &mut Tx| {
        s.config.hf_token = s.inputs.hf_token.text.trim().to_string();
        s.mark_dirty(tx);
    });
    card(p)
        .child(
            row().w_full().gap(10.0).items_center()
                .child(header.grow(1.0).shrink().min_w(0.0))
                .child(badge(source.0, source.1, source.2)),
        )
        .child(field)
        .child(text("Токен нужен для моделей с ограниченным доступом (gated). Он хранится локально в config.json в открытом виде; если поле пустое, панель берёт HF_TOKEN из окружения.").font(type_style::SMALL).color(p.muted).wrap())
        .child(
            row().gap(8.0).items_center()
                .child(icon("info", p.faint, 14.0))
                .child(text("Поиск и скачивание идут напрямую через официальное API huggingface.co.").font(type_style::SMALL).color(p.faint)),
        )
}

fn about_card(_s: &AppState, p: &Palette) -> El {
    let dir = config::data_dir();
    let dir_str = dir.to_string_lossy().into_owned();
    let dir_open = dir.clone();
    let cfg_open = config::config_path();
    card(p)
        .child(card_header("info", "О приложении", "ik Llama UI — простая оболочка для ik_llama.cpp", p))
        .child(
            row().w_full().gap(10.0)
                .child(badge("Rust", p.accent, p.accent_soft))
                .child(badge("Rune UI", p.purple, p.purple_soft))
                .child(badge(version::version_tag(), p.muted, p.surface2)),
        )
        .child(text(version::about_details()).font(type_style::SMALL).color(p.muted).wrap())
        .child(text("Нативный GPU-интерфейс без браузера и JavaScript: запуск llama-server, модели, параметры и журнал в одном окне.").font(type_style::SMALL).color(p.muted).wrap())
        .child(hline(p))
        .child(
            col().w_full().gap(4.0)
                .child(overline("ПАПКА ДАННЫХ", p))
                .child(text(dir_str).font(type_style::MONO_TINY).color(p.muted).wrap_anywhere()),
        )
        .child(
            row().w_full().gap(8.0).flex_wrap()
                .child(
                    button("open-data-dir", "Открыть папку", Some("folder"), ButtonKind::Secondary, p, true)
                        .h(32.0)
                        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_path(&dir_open);
                        }),
                )
                .child(
                    button("open-config", "config.json", Some("file"), ButtonKind::Ghost, p, true)
                        .h(32.0)
                        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_path(&cfg_open);
                        }),
                )
                .child(
                    icon_button("about-github", "external", "Открыть страницу ik_llama.cpp", p, true)
                        .on_press(|_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_url("https://github.com/ikawrakow/ik_llama.cpp");
                        }),
                ),
        )
}
