//! Models page: locally installed GGUF files and the Hugging Face browser/downloader.

use rune::{Align, Color, Cursor, El, FileDialogOptions, ScrollSpec, Tx, col, el, row, text};

use super::theme::{Palette, quant_colors, type_style};
use super::widgets::{
    ButtonKind, badge, button, chip, empty_state, hline, icon, icon_button, icon_tile, overline,
    progress_bar, switch, text_input,
};
use crate::gguf::{self, ModelInfo, format_bytes, format_count, format_ctx, format_params};
use crate::hf::{HfFile, HfModel};
use crate::state::{AppState, DownloadStatus, ModelsTab, NoticeKind};

pub fn view(s: &AppState, p: &Palette) -> El {
    let tabs = row()
        .w_full()
        .px(26.0)
        .pt(20.0)
        .pb(14.0)
        .gap(8.0)
        .items_center()
        .child(
            chip(
                &format!(
                    "tab-installed-{}",
                    if s.models_tab == ModelsTab::Installed {
                        "on"
                    } else {
                        "off"
                    }
                ),
                &format!("Установленные · {}", s.models.len()),
                s.models_tab == ModelsTab::Installed,
                p,
                true,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.set_models_tab(ModelsTab::Installed)),
        )
        .child(
            chip(
                &format!(
                    "tab-search-{}",
                    if s.models_tab == ModelsTab::Search {
                        "on"
                    } else {
                        "off"
                    }
                ),
                "Поиск Hugging Face",
                s.models_tab == ModelsTab::Search,
                p,
                true,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.set_models_tab(ModelsTab::Search)),
        )
        .child(el().grow(1.0))
        .child(moe_toggle(s, p))
        .child(fit_toggle(s, p));
    let body = match s.models_tab {
        ModelsTab::Installed => installed(s, p),
        ModelsTab::Search => search(s, p),
    };
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .child(tabs)
        .child(body)
}


fn moe_toggle(s: &AppState, p: &Palette) -> El {
    let sw = switch("models-moe-only", "Только MoE", s.moe_only, p)
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.toggle_moe_only());
    row()
        .gap(8.0)
        .items_center()
        .shrink()
        .child(
            text("Только MoE")
                .font(type_style::LABEL)
                .color(if s.moe_only { p.text } else { p.muted }),
        )
        .child(sw)
}

fn fit_toggle(s: &AppState, p: &Palette) -> El {
    let label = "Подходящие для текущего ПК";
    let known = s.pc_specs.known();
    let sw = switch(
        "models-fit-only",
        label,
        s.fit_only && known,
        p,
    );
    let sw = if known {
        sw.on_press(|s: &mut AppState, _tx: &mut Tx| s.toggle_fit_only())
    } else {
        sw.opacity(0.45).focusable(false).cursor(Cursor::Default)
    };
    let meta = if let Some(budget) = s.pc_specs.model_budget() {
        format!(
            "ПК: {} · вес + KV-кэш до {}",
            s.pc_specs.summary(),
            crate::pc::format_memory(budget)
        )
    } else if s.pc_specs_detecting {
        "Определяю характеристики ПК…".to_string()
    } else {
        "Не удалось определить память ПК".to_string()
    };
    row()
        .gap(9.0)
        .items_center()
        .shrink()
        .child(
            col()
                .items_end()
                .gap(1.0)
                .min_w(0.0)
                .child(
                    text(label)
                        .font(type_style::LABEL)
                        .color(if known { p.text } else { p.muted }),
                )
                .child(
                    text(meta)
                        .font(type_style::MONO_TINY)
                        .color(p.faint)
                        .truncate(),
                ),
        )
        .child(sw)
}

// ── Installed tab ────────────────────────────────────────────────────────────

fn installed(s: &AppState, p: &Palette) -> El {
    let scan_label = if s.models_scanning {
        "Сканирую…"
    } else {
        "Сканировать"
    };
    let toolbar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text_input(
                &s.inputs.model_filter,
                "model-filter",
                "Фильтр: название, квант, архитектура…",
                p,
                None,
            )
            .on_edit(|s: &mut AppState| &mut s.inputs.model_filter),
        )
        .child(
            button(
                "models-goto-search",
                "Hugging Face",
                Some("search"),
                ButtonKind::Soft,
                p,
                true,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.set_models_tab(ModelsTab::Search)),
        )
        .child(
            button(
                "models-rescan",
                scan_label,
                Some("refresh"),
                ButtonKind::Secondary,
                p,
                !s.models_scanning,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.rescan_models()),
        )
        .child(
            button(
                "models-pick-file",
                "Выбрать файл…",
                Some("folder"),
                ButtonKind::Secondary,
                p,
                true,
            )
            .on_press(|_s: &mut AppState, tx: &mut Tx| open_model_dialog(tx)),
        );

    let query = s.inputs.model_filter.text.trim().to_lowercase();
    let fit_only = s.fit_only && s.pc_specs.known();
    let visible: Vec<&ModelInfo> = s
        .models
        .iter()
        .filter(|m| {
            if s.moe_only && !m.is_moe {
                return false;
            }
            if fit_only && !s.model_fits(m) {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            m.name.to_lowercase().contains(&query)
                || m.arch.to_lowercase().contains(&query)
                || m.quant.to_lowercase().contains(&query)
                || m.path.to_lowercase().contains(&query)
                || format_params(m.params).to_lowercase().contains(&query)
                || format_ctx(m.ctx_len).to_lowercase().contains(&query)
        })
        .collect();

    let list_header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(overline(
            &format!("УСТАНОВЛЕННЫЕ МОДЕЛИ · {}", visible.len()),
            p,
        ))
        .child(
            text(format!("Папка: {}", s.config.models_dir))
                .font(type_style::MONO_TINY)
                .color(p.faint)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .align(rune::Align::End),
        );

    let body: El = if s.models.is_empty() && s.models_scanning {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(icon_tile("refresh", p.accent, p.accent_soft, 46.0))
            .child(
                text("Сканирую папку с моделями…")
                    .font(type_style::BODY_STRONG)
                    .color(p.text),
            )
            .child(
                text(s.config.models_dir.clone())
                    .font(type_style::MONO_TINY)
                    .color(p.faint),
            )
    } else if s.models.is_empty() {
        let has_filter = !query.is_empty();
        col().w_full().grow(1.0).min_h(0.0).center()
            .child(
                empty_state(
                    if has_filter { "Ничего не найдено" } else { "Моделей пока нет" },
                    if has_filter {
                        "Попробуйте изменить фильтр."
                    } else {
                        "Скопируйте .gguf в папку моделей или найдите и скачайте модель на Hugging Face."
                    },
                    if has_filter { "search" } else { "cube" },
                    p,
                ),
            )
    } else if visible.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(if query.is_empty() && s.moe_only && fit_only {
                empty_state(
                    "Нет подходящих MoE-моделей",
                    "Среди установленных моделей нет MoE-моделей, помещающихся в память ПК для текущего контекста. Отключите фильтр MoE или уменьшите ctx-size.",
                    "cube",
                    p,
                )
            } else if query.is_empty() && s.moe_only {
                empty_state(
                    "Нет установленных MoE-моделей",
                    "В папке моделей нет MoE-моделей. Отключите фильтр MoE или скачайте подходящую MoE-модель на вкладке поиска Hugging Face.",
                    "cube",
                    p,
                )
            } else if fit_only && query.is_empty() {
                empty_state(
                    "Нет моделей, подходящих для этого ПК",
                    "Модели не помещаются в память или KV-кэш не влезает в VRAM для текущего контекста. Уменьшите ctx-size, включите cache-type q8_0 или gpu-layers 0, либо отключите переключатель, чтобы показать все модели.",
                    "cube",
                    p,
                )
            } else {
                empty_state(
                    "Ничего не найдено",
                    "Ни одна модель не подходит под фильтр. Попробуйте изменить запрос.",
                    "search",
                    p,
                )
            })
    } else {
        let mut list = col().w_full().gap(8.0);
        for m in &visible {
            let selected = crate::state::same_path(&m.path, &s.config.selected_model);
            list = list.child(model_row(m, selected, s, p));
        }
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
    };

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(26.0)
        .pb(22.0)
        .gap(12.0)
        .child(toolbar)
        .child(list_header)
        .child(body)
}

fn model_row(m: &ModelInfo, selected: bool, s: &AppState, p: &Palette) -> El {
    let (qfg, qbg) = quant_colors(&m.quant, p);
    let quant_tile = el()
        .w(62.0)
        .h(50.0)
        .center()
        .radius(12.0)
        .fill(qbg)
        .child(text(m.quant.clone()).font(type_style::BADGE).color(qfg))
        .shrink();

    let mut meta = row().gap(6.0).flex_wrap();
    meta = meta
        .child(badge(m.arch.to_uppercase(), p.muted, p.surface2))
        .child(badge(
            format!("{} параметров", format_params(m.params)),
            p.muted,
            p.surface2,
        ))
        .child(badge(
            format!("контекст {}", format_ctx(m.ctx_len)),
            p.muted,
            p.surface2,
        ))
        .child(badge(format_bytes(m.size_bytes), p.muted, p.surface2));

    let vision = m.has_vision || crate::config::find_mmproj(&m.path).is_some();
    if vision {
        meta = meta.child(badge("vision", p.purple, p.purple_soft));
    }
    if m.sharded {
        meta = meta.child(badge("sharded", p.cyan, p.cyan_soft));
    }
    let mut right = row().gap(7.0).items_center().shrink();
    if selected {
        right = right.child(
            row()
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .radius(14.0)
                .fill(p.green_soft)
                .child(icon("check", p.green, 14.0))
                .child(
                    text("Выбрана")
                        .font(type_style::LABEL_STRONG)
                        .color(p.green),
                ),
        );
        if matches!(
            s.server.phase,
            crate::state::ServerPhase::Stopped | crate::state::ServerPhase::Failed
        ) {
            right = right.child(
                button(
                    "model-row-run",
                    "Запустить",
                    Some("play"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .h(32.0)
                .px(11.0)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.start_server(tx)),
            );
        }
    } else {
        let path = m.path.clone();
        right = right.child(
            button(
                "model-row-use",
                "Использовать",
                Some("check"),
                ButtonKind::Secondary,
                p,
                true,
            )
            .h(34.0)
            .px(12.0)
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.select_model_path(path.clone(), tx)),
        );
    }
    right = right.child(delete_control(m, s, p, 32.0));

    let name_row = row().w_full().gap(8.0).items_center().child(
        text(m.name.clone())
            .font(type_style::CARD_TITLE)
            .color(p.text)
            .truncate()
            .grow(1.0)
            .shrink(),
    );

    row()
        .key(format!("model-{}", m.path))
        .w_full()
        .px(13.0)
        .py(13.0)
        .gap(14.0)
        .items_center()
        .radius(14.0)
        .fill(if selected {
            p.surface.mix(p.accent, if p.dark { 0.045 } else { 0.05 })
        } else {
            p.surface
        })
        .border(
            1.0,
            if selected {
                p.accent.alpha(0.55)
            } else {
                p.border
            },
        )
        .shadow(2.0, 8.0, p.shadow)
        .child(quant_tile)
        .child(
            col()
                .gap(6.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(name_row)
                .child(meta)
                .child(
                    text(m.path.clone())
                        .font(type_style::MONO_TINY)
                        .color(if selected { p.muted } else { p.faint })
                        .truncate_middle(),
                ),
        )
        .child(right)
}

fn trash_button(key: &str, p: &Palette, size: f32) -> El {
    el().key(key)
        .role("button")
        .label("Удалить модель")
        .help("Удалить модель с диска")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .size(size, size)
        .center()
        .radius(9.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(p.red_soft)
        .press_fill(p.red_soft.mix(p.red, 0.24))
        .child(icon("trash", p.red, 16.0))
        .shrink()
}

fn delete_control(m: &ModelInfo, s: &AppState, p: &Palette, height: f32) -> El {
    if s.pending_delete_matches(&m.path) {
        let path = m.path.clone();
        return row()
            .gap(6.0)
            .items_center()
            .shrink()
            .child(
                button(
                    &format!("model-delete-confirm-{}", m.path),
                    "Удалить",
                    Some("trash"),
                    ButtonKind::Danger,
                    p,
                    true,
                )
                .h(height)
                .px(9.0)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.delete_model(&path)),
            )
            .child(
                button(
                    &format!("model-delete-cancel-{}", m.path),
                    "Отмена",
                    None,
                    ButtonKind::Secondary,
                    p,
                    true,
                )
                .h(height)
                .px(9.0)
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.cancel_model_delete()),
            );
    }
    let path = m.path.clone();
    trash_button(&format!("model-delete-{}", m.path), p, height)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| s.request_model_delete(&path))
}

// ── Downloaded models table (on the search tab) ─────────────────────────────

fn downloaded_table(s: &AppState, p: &Palette) -> Option<El> {
    if s.models.is_empty() {
        return None;
    }
    let header = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(overline(
            &format!("СКАЧАННЫЕ МОДЕЛИ · {}", s.models.len()),
            p,
        ))
        .child(
            text(format!("Папка: {}", s.config.models_dir))
                .font(type_style::MONO_TINY)
                .color(p.faint)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .align(Align::End),
        );
    let mut rows = col().w_full().gap(4.0);
    for m in &s.models {
        rows = rows.child(downloaded_row(m, s, p));
    }
    const ROW_H: f32 = 42.0;
    const VISIBLE_ROWS: usize = 3;
    let visible = s.models.len().min(VISIBLE_ROWS);
    let viewport_h =
        visible as f32 * ROW_H + visible.saturating_sub(1) as f32 * 4.0;
    let hidden = s.models.len().saturating_sub(visible);
    let mut card = col()
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(6.0)
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .child(header)
        .child(downloaded_table_header(p))
        .child(
            col()
                .w_full()
                .h(viewport_h)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        );
    if hidden > 0 {
        card = card.child(
            text(format!(
                "Ещё {hidden} — прокрутите список, чтобы увидеть остальные"
            ))
            .font(type_style::MONO_TINY)
            .color(p.faint),
        );
    }
    Some(card)
}

fn downloaded_table_header(p: &Palette) -> El {
    let head = |label: &str| -> El {
        text(label.to_string())
            .font(type_style::CAPTION)
            .color(p.faint)
    };
    row()
        .w_full()
        .px(8.0)
        .gap(10.0)
        .items_center()
        .child(head("МОДЕЛЬ").grow(1.0).shrink().min_w(0.0))
        .child(head("КВАНТ").w(74.0).shrink())
        .child(head("РАЗМЕР").w(78.0).align(Align::End).shrink())
        .child(head("ДЕЙСТВИЯ").w(188.0).align(Align::End).shrink())
}

fn downloaded_row(m: &ModelInfo, s: &AppState, p: &Palette) -> El {
    let selected = crate::state::same_path(&m.path, &s.config.selected_model);
    let (qfg, qbg) = quant_colors(&m.quant, p);
    let pending_delete = s.pending_delete_matches(&m.path);
    let mut actions = row()
        .w(188.0)
        .gap(6.0)
        .items_center()
        .justify_end()
        .shrink();
    if pending_delete {
        actions = actions.child(delete_control(m, s, p, 30.0));
    } else {
        if selected {
            if matches!(
                s.server.phase,
                crate::state::ServerPhase::Stopped | crate::state::ServerPhase::Failed
            ) {
                actions = actions.child(
                    button(
                        &format!("downloaded-run-{}", m.path),
                        "Запустить",
                        Some("play"),
                        ButtonKind::Primary,
                        p,
                        true,
                    )
                    .h(30.0)
                    .px(10.0)
                    .on_press(|s: &mut AppState, tx: &mut Tx| s.start_server(tx)),
                );
            } else {
                let label = if s.server.is_running() {
                    "Запущена"
                } else {
                    "Выбрана"
                };
                actions = actions.child(
                    row()
                        .h(28.0)
                        .px(9.0)
                        .gap(5.0)
                        .items_center()
                        .radius(14.0)
                        .fill(p.green_soft)
                        .child(icon("check", p.green, 13.0))
                        .child(
                            text(label)
                                .font(type_style::LABEL_STRONG)
                                .color(p.green),
                        ),
                );
            }
        } else {
            let path = m.path.clone();
            actions = actions.child(
                button(
                    &format!("downloaded-use-{}", m.path),
                    "Выбрать",
                    Some("check"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .h(30.0)
                .px(10.0)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.select_model_path(path.clone(), tx)
                }),
            );
        }
        actions = actions.child(delete_control(m, s, p, 30.0));
    }
    row()
        .key(format!("downloaded-model-{}", m.path))
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(10.0)
        .items_center()
        .radius(9.0)
        .fill(if selected { p.accent_soft } else { p.surface2 })
        .border(
            1.0,
            if selected {
                p.accent.alpha(0.35)
            } else {
                Color::TRANSPARENT
            },
        )
        .child(
            col()
                .gap(1.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(m.name.clone())
                        .font(type_style::BODY_STRONG)
                        .color(p.text)
                        .truncate(),
                )
                .child(
                    text(format!("{} · {}", m.arch.to_uppercase(), m.file_name()))
                        .font(type_style::MONO_TINY)
                        .color(p.faint)
                        .truncate_middle(),
                ),
        )
        .child(
            row()
                .w(74.0)
                .shrink()
                .child(badge(m.quant.clone(), qfg, qbg)),
        )
        .child(
            text(format_bytes(m.size_bytes))
                .font(type_style::SMALL)
                .color(p.muted)
                .w(78.0)
                .align(Align::End)
                .shrink(),
        )
        .child(actions)
}

pub fn open_model_dialog(tx: &mut Tx) {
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
}

// ── Search tab ───────────────────────────────────────────────────────────────

fn search(s: &AppState, p: &Palette) -> El {
    let searching = s.searching;
    let search_bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text_input(
                &s.inputs.hf_query,
                "hf-query",
                "Например: Qwen3 8B GGUF или ссылка huggingface.co/org/repo…",
                p,
                None,
            )
            .on_edit(|s: &mut AppState| &mut s.inputs.hf_query)
            .on_submit(|s: &mut AppState, _tx: &mut Tx| s.start_search()),
        )
        .child(
            button(
                "hf-search-btn",
                if searching { "Ищу…" } else { "Найти" },
                Some("search"),
                ButtonKind::Primary,
                p,
                !searching,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.start_search()),
        );

    let mut root = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(26.0)
        .pb(22.0)
        .gap(12.0);
    if let Some(table) = downloaded_table(s, p) {
        root = root.child(table);
    }
    root = root.child(search_bar);
    let downloads = downloads_strip(s, p);
    if downloads.is_some() {
        root = root.child(downloads.unwrap());
    }
    root.child(
        row()
            .w_full()
            .gap(16.0)
            .grow(1.0)
            .min_h(0.0)
            .child(results_panel(s, p))
            .child(files_panel(s, p)),
    )
}

fn downloads_strip(s: &AppState, p: &Palette) -> Option<El> {
    let active: Vec<_> = s
        .downloads
        .iter()
        .filter(|d| !matches!(d.status, DownloadStatus::Done(_)))
        .collect();
    if active.is_empty() {
        return None;
    }
    let hidden = active.len().saturating_sub(3);
    let mut list = col().w_full().gap(8.0);
    for d in active.iter().take(3) {
        let (status_color, status_bg, status_icon) = match &d.status {
            DownloadStatus::Running => (p.accent, p.accent_soft, "download"),
            DownloadStatus::Failed(_) => (p.red, p.red_soft, "alert"),
            DownloadStatus::Cancelled => (p.amber, p.amber_soft, "x"),
            DownloadStatus::Done(_) => (p.green, p.green_soft, "check"),
        };
        let (qfg, qbg) = quant_colors(&d.quant, p);
        let bar_color = match &d.status {
            DownloadStatus::Running => p.accent,
            DownloadStatus::Failed(_) => p.red,
            DownloadStatus::Cancelled => p.amber,
            DownloadStatus::Done(_) => p.green,
        };
        let info_line = match &d.status {
            DownloadStatus::Running => format!(
                "{} из {} · {}% · {}",
                format_bytes(d.downloaded),
                format_bytes(d.total),
                d.percent(),
                gguf::format_speed(d.speed_bps)
            ),
            DownloadStatus::Failed(err) => err.clone(),
            DownloadStatus::Cancelled => format!(
                "Отменено на {}% — можно продолжить с этого места",
                d.percent()
            ),
            DownloadStatus::Done(_) => String::new(),
        };
        let info_color = if matches!(d.status, DownloadStatus::Failed(_)) {
            p.red
        } else {
            p.muted
        };
        let id_cancel = d.id.clone();
        let id_retry = d.id.clone();
        let id_dismiss = d.id.clone();
        let mut actions = row().gap(6.0).items_center().shrink();
        if d.is_running() {
            actions = actions.child(
                button("dl-cancel", "Отмена", None, ButtonKind::Danger, p, true)
                    .h(30.0)
                    .px(10.0)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.cancel_download(&id_cancel)),
            );
        } else {
            actions = actions
                .child(
                    button(
                        "dl-retry",
                        "Повторить",
                        Some("refresh"),
                        ButtonKind::Secondary,
                        p,
                        true,
                    )
                    .h(30.0)
                    .px(10.0)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.retry_download(&id_retry)),
                )
                .child(
                    icon_button("dl-dismiss", "x", "Убрать из списка", p, true)
                        .size(30.0, 30.0)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.dismiss_download(&id_dismiss)
                        }),
                );
        }
        list = list.child(
            row()
                .w_full()
                .gap(11.0)
                .items_center()
                .child(icon_tile(status_icon, status_color, status_bg, 34.0))
                .child(
                    col()
                        .gap(4.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            row()
                                .w_full()
                                .gap(7.0)
                                .items_center()
                                .child(
                                    text(d.filename.clone())
                                        .font(type_style::SMALL_STRONG)
                                        .color(p.text)
                                        .truncate()
                                        .grow(1.0)
                                        .shrink(),
                                )
                                .child(badge(d.quant.clone(), qfg, qbg)),
                        )
                        .child(
                            row()
                                .w_full()
                                .gap(7.0)
                                .items_center()
                                .child(
                                    text(d.repo.clone())
                                        .font(type_style::MONO_TINY)
                                        .color(p.faint)
                                        .truncate()
                                        .grow(1.0)
                                        .shrink(),
                                )
                                .child(
                                    text(format!("{}%", d.percent()))
                                        .font(type_style::SMALL_STRONG)
                                        .color(status_color),
                                ),
                        )
                        .child(progress_bar(d.fraction(), bar_color, p.surface3))
                        .child(
                            text(info_line)
                                .font(type_style::SMALL)
                                .color(info_color)
                                .truncate(),
                        ),
                )
                .child(actions),
        );
    }
    Some(
        col()
            .w_full()
            .px(12.0)
            .py(12.0)
            .gap(10.0)
            .radius(14.0)
            .fill(p.surface)
            .border(1.0, p.border)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(overline("ЗАГРУЗКИ", p))
                    .child(
                        text(format!("активных: {}", s.active_downloads()))
                            .font(type_style::SMALL)
                            .color(p.muted),
                    )
                    .child(el().grow(1.0))
                    .child(
                        text(format!("Папка: {}", s.config.models_dir))
                            .font(type_style::MONO_TINY)
                            .color(p.faint)
                            .truncate_middle(),
                    ),
            )
            .child(list)
            .child(if hidden > 0 {
                text(format!("…и ещё {hidden} в списке загрузок"))
                    .font(type_style::SMALL)
                    .color(p.muted)
            } else {
                el()
            }),
    )
}

fn results_panel(s: &AppState, p: &Palette) -> El {
    let count = s.search_results.len();
    let fit_only = s.fit_only && s.pc_specs.known();
    let pending = fit_only && s.search_sizes_pending();
    let visible: Vec<&HfModel> = s
        .search_results
        .iter()
        .filter(|m| s.repo_matches(m))
        .collect();
    let count_label = if s.searching {
        "поиск…".to_string()
    } else if fit_only {
        if pending && visible.is_empty() {
            "проверяю размеры…".to_string()
        } else if pending {
            format!("{} из {} · проверяю…", visible.len(), count)
        } else if s.moe_only {
            format!("{} MoE из {}", visible.len(), count)
        } else {
            format!("{} из {} репозиториев", visible.len(), count)
        }
    } else {
        format!("{count} репозиториев")
    };
    let header = row()
        .w_full()
        .px(14.0)
        .pt(14.0)
        .pb(11.0)
        .gap(8.0)
        .items_center()
        .child(overline("РЕЗУЛЬТАТЫ ПОИСКА", p).grow(1.0))
        .child(
            text(count_label)
                .font(type_style::SMALL)
                .color(p.muted),
        );

    let body: El = if s.searching && s.search_results.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(icon_tile("search", p.accent, p.accent_soft, 44.0))
            .child(
                text("Ищу модели на Hugging Face…")
                    .font(type_style::BODY_STRONG)
                    .color(p.text),
            )
            .child(
                text("Обычно это занимает пару секунд")
                    .font(type_style::SMALL)
                    .color(p.muted),
            )
    } else if let Some(err) = &s.search_error {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .padding(18.0)
            .gap(12.0)
            .child(empty_state("Поиск не удался", err, "alert", p))
            .child(
                button(
                    "hf-search-retry",
                    "Повторить",
                    Some("refresh"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.start_search()),
            )
    } else if s.search_results.is_empty() {
        empty_state(
            "Ничего не найдено",
            "Попробуйте другой запрос: например, «Qwen3 8B GGUF» или «Llama 3.3 GGUF».",
            "search",
            p,
        )
    } else if fit_only && visible.is_empty() && pending {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(icon_tile("refresh", p.accent, p.accent_soft, 44.0))
            .child(
                text("Проверяю размеры моделей…")
                    .font(type_style::BODY_STRONG)
                    .color(p.text),
            )
            .child(
                text("Ищу репозитории, которые поместятся в память этого ПК")
                    .font(type_style::SMALL)
                    .color(p.muted),
            )
    } else if visible.is_empty()
        && s.moe_only
        && fit_only
        && s.search_results.iter().any(|m| m.is_moe())
    {
        empty_state(
            "Нет подходящих MoE-моделей",
            "Ни один найденный MoE-репозиторий не помещается в память этого ПК для текущего контекста. Отключите фильтр MoE или измените параметры (ctx-size, cache-type, gpu-layers).",
            "search",
            p,
        )
    } else if visible.is_empty() && s.moe_only && s.search_results.len() == 1 {
        let repo = &s.search_results[0].id;
        empty_state(
            "Репозиторий не является MoE-моделью",
            &format!(
                "{repo} — плотная модель (без экспертов). Отключите фильтр «Только MoE», чтобы увидеть её файлы."
            ),
            "search",
            p,
        )
    } else if visible.is_empty() && s.moe_only {
        empty_state(
            "Нет MoE-моделей",
            "Среди результатов поиска нет MoE-моделей. Попробуйте другой запрос или отключите фильтр MoE.",
            "search",
            p,
        )
    } else if visible.is_empty() && fit_only {
        empty_state(
            "Нет подходящих моделей",
            "Ни один из найденных репозиториев не помещается в память этого ПК. Отключите переключатель, чтобы увидеть все результаты.",
            "search",
            p,
        )
    } else {
        let mut list = col().w_full().gap(4.0);
        for (i, m) in visible.iter().enumerate() {
            let selected = s.selected_repo.as_deref() == Some(m.id.as_str());
            list = list.child(result_row(m, i, selected, p));
        }
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(col().w_full().padding(8.0).gap(4.0).child(list))
    };

    col()
        .w(378.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .radius(14.0)
        .child(header)
        .child(hline(p))
        .child(body)
}

fn result_row(m: &HfModel, index: usize, selected: bool, p: &Palette) -> El {
    let repo = m.id.clone();
    let mut tags = row().gap(5.0).flex_wrap();
    tags = tags
        .child(badge(
            format!("↓ {}", format_count(m.downloads)),
            p.muted,
            p.surface2,
        ))
        .child(badge(
            format!("♥ {}", format_count(m.likes)),
            p.muted,
            p.surface2,
        ));
    for b in m.badges() {
        let (fg, bg) = match b.as_str() {
            "vision" => (p.purple, p.purple_soft),
            "MoE" => (p.cyan, p.cyan_soft),
            "reasoning" => (p.amber, p.amber_soft),
            "gated" => (p.red, p.red_soft),
            _ => (p.accent, p.accent_soft),
        };
        tags = tags.child(badge(b, fg, bg));
    }
    row()
        .key(format!("repo-{}-{index}", m.id))
        .role("button")
        .label(m.id.clone())
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .px(10.0)
        .py(10.0)
        .gap(10.0)
        .items_center()
        .radius(10.0)
        .fill(if selected {
            p.accent_soft
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if selected { p.accent_soft } else { p.surface2 })
        .press_fill(p.surface3)
        .border(
            1.0,
            if selected {
                p.accent.alpha(0.45)
            } else {
                Color::TRANSPARENT
            },
        )
        .child(icon_tile(
            "cube",
            if selected { p.accent } else { p.muted },
            if selected {
                p.accent_soft.mix(p.accent, 0.10)
            } else {
                p.surface2
            },
            34.0,
        ))
        .child(
            col()
                .gap(5.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(m.repo_name().to_string())
                        .font(type_style::BODY_STRONG)
                        .color(p.text)
                        .truncate(),
                )
                .child(
                    text(m.author().to_string())
                        .font(type_style::SMALL)
                        .color(p.muted)
                        .truncate(),
                )
                .child(tags),
        )
        .child(icon(
            "chevron-right",
            if selected { p.accent } else { p.faint },
            16.0,
        ))
        .on_press(move |s: &mut AppState, _tx: &mut Tx| s.load_files(&repo))
}

fn files_panel(s: &AppState, p: &Palette) -> El {
    let Some(repo) = s.selected_repo.clone() else {
        return col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .fill(p.surface)
            .border(1.0, p.border)
            .radius(14.0)
            .center()
            .child(empty_state(
                "Выберите репозиторий",
                "Нажмите на модель слева, чтобы увидеть доступные GGUF-файлы и их размер.",
                "cube",
                p,
            ));
    };

    if !s.search_results.is_empty()
        && !s
            .search_results
            .iter()
            .find(|m| m.id == repo)
            .is_some_and(|m| s.repo_matches(m))
    {
        return col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .fill(p.surface)
            .border(1.0, p.border)
            .radius(14.0)
            .center()
            .child(empty_state(
                "Модель не подходит под фильтр",
                "Выберите другой репозиторий слева или отключите фильтр MoE / «Подходящие для текущего ПК».",
                "search",
                p,
            ));
    }

    let filter = s.inputs.files_filter.text.trim().to_lowercase();
    let fit_only = s.fit_only && s.pc_specs.known();
    let visible: Vec<&HfFile> = s
        .files
        .iter()
        .filter(|f| {
            if fit_only && !s.size_fits(f.size) {
                return false;
            }
            filter.is_empty()
                || f.filename.to_lowercase().contains(&filter)
                || f.quant.to_lowercase().contains(&filter)
        })
        .collect();

    let repo_for_open = repo.clone();
    let dest_dir = crate::config::repo_dir(&s.config.models_path(), &repo);
    let header = col()
        .w_full()
        .px(16.0)
        .pt(14.0)
        .pb(12.0)
        .gap(9.0)
        .child(
            row()
                .w_full()
                .gap(9.0)
                .items_center()
                .child(icon_tile("folder", p.accent, p.accent_soft, 32.0))
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(repo.clone())
                                .font(type_style::BODY_STRONG)
                                .color(p.text)
                                .truncate(),
                        )
                        .child(
                            text(format!("Файлы сохраняются в {}", dest_dir.display()))
                                .font(type_style::SMALL)
                                .color(p.muted)
                                .truncate_middle(),
                        ),
                )
                .child(
                    icon_button(
                        "files-open-hf",
                        "external",
                        "Открыть репозиторий на Hugging Face",
                        p,
                        true,
                    )
                    .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                        let _ = tx.open_url(&format!("https://huggingface.co/{repo_for_open}"));
                    }),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text_input(
                        &s.inputs.files_filter,
                        "files-filter",
                        "Фильтр по имени или кванту (например, Q4_K_M)…",
                        p,
                        None,
                    )
                    .on_edit(|s: &mut AppState| &mut s.inputs.files_filter),
                )
                .child(
                    text(if fit_only {
                        format!("{} из {} файлов", visible.len(), s.files.len())
                    } else {
                        format!("{} файлов", s.files.len())
                    })
                    .font(type_style::SMALL)
                    .color(p.muted),
                ),
        );

    let body: El = if s.files_loading && s.files.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(icon_tile("download", p.accent, p.accent_soft, 44.0))
            .child(
                text("Загружаю список файлов…")
                    .font(type_style::BODY_STRONG)
                    .color(p.text),
            )
    } else if let Some(err) = &s.files_error {
        let repo_retry = repo.clone();
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .padding(18.0)
            .gap(12.0)
            .child(empty_state("Не удалось получить файлы", err, "alert", p))
            .child(
                button(
                    "files-retry",
                    "Повторить",
                    Some("refresh"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.load_files(&repo_retry)),
            )
    } else if s.files.is_empty() {
        empty_state(
            "В репозитории нет GGUF-файлов",
            "Возможно, модель разбита на части в другом формате или репозиторий не содержит квантов GGUF.",
            "cube",
            p,
        )
    } else if visible.is_empty() {
        empty_state(
            "Нет подходящих файлов",
            if fit_only && filter.is_empty() {
                "Ни один квант не помещается в память этого ПК. Отключите переключатель, чтобы увидеть все файлы."
            } else {
                "Ни один файл не подходит под фильтр. Очистите поле фильтра, чтобы увидеть все кванты."
            },
            "search",
            p,
        )
    } else {
        let mut list = col().w_full().gap(6.0);
        for f in &visible {
            list = list.child(file_row(&repo, f, s, p));
        }
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(col().w_full().padding(10.0).gap(6.0).child(list))
    };

    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .radius(14.0)
        .child(header)
        .child(hline(p))
        .child(body)
}

fn file_row(repo: &str, f: &HfFile, s: &AppState, p: &Palette) -> El {
    let (qfg, qbg) = quant_colors(&f.quant, p);
    let target = s.download_target(repo, &f.filename);
    let downloaded = target.is_file();
    let view = s.download_for(repo, &f.filename);

    let mut sub = row().gap(6.0).items_center().flex_wrap();
    sub = sub.child(
        text(f.display_size())
            .font(type_style::SMALL)
            .color(p.muted),
    );
    if f.is_mmproj {
        sub = sub.child(badge("проектор", p.purple, p.purple_soft));
    }
    if downloaded {
        sub = sub.child(
            row()
                .gap(4.0)
                .items_center()
                .child(icon("check", p.green, 13.0))
                .child(text("уже в папке").font(type_style::SMALL).color(p.green)),
        );
    }

    let action: El = if view.is_some_and(|d| d.is_running()) {
        let d = view.unwrap();
        col()
            .w(138.0)
            .gap(5.0)
            .shrink()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text(format!("{}%", d.percent()))
                            .font(type_style::SMALL_STRONG)
                            .color(p.accent),
                    )
                    .child(
                        text(gguf::format_speed(d.speed_bps))
                            .font(type_style::MONO_TINY)
                            .color(p.muted),
                    ),
            )
            .child(progress_bar(d.fraction(), p.accent, p.surface3))
            .child(
                text("загружается…")
                    .font(type_style::MONO_TINY)
                    .color(p.faint),
            )
    } else if downloaded {
        if f.is_mmproj {
            let path = target.clone();
            button(
                "file-use-mmproj",
                "Указать",
                Some("eye"),
                ButtonKind::Soft,
                p,
                true,
            )
            .h(32.0)
            .px(11.0)
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.accept_model_file(path.clone(), tx))
        } else if let Some(model) = s.model_for_file(repo, &f.filename) {
            let selected = crate::state::same_path(&model.path, &s.config.selected_model);
            if selected {
                row()
                    .h(32.0)
                    .px(10.0)
                    .gap(6.0)
                    .items_center()
                    .radius(9.0)
                    .fill(p.green_soft)
                    .child(icon("check", p.green, 14.0))
                    .child(
                        text("Выбрана")
                            .font(type_style::LABEL_STRONG)
                            .color(p.green),
                    )
                    .shrink()
            } else {
                let path = model.path.clone();
                button(
                    "file-use-model",
                    "Выбрать",
                    Some("check"),
                    ButtonKind::Soft,
                    p,
                    true,
                )
                .h(32.0)
                .px(11.0)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.select_model_path(path.clone(), tx)
                })
            }
        } else {
            row()
                .h(32.0)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .radius(9.0)
                .fill(p.green_soft)
                .child(icon("check", p.green, 14.0))
                .child(
                    text("Скачано")
                        .font(type_style::LABEL_STRONG)
                        .color(p.green),
                )
                .shrink()
        }
    } else if view.is_some_and(|d| !matches!(d.status, DownloadStatus::Done(_))) {
        let id = view.unwrap().id.clone();
        button(
            "file-retry",
            "Повторить",
            Some("refresh"),
            ButtonKind::Secondary,
            p,
            true,
        )
        .h(32.0)
        .px(11.0)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| s.retry_download(&id))
    } else {
        let repo_owned = repo.to_string();
        let filename = f.filename.clone();
        let size = f.size;
        let quant = f.quant.clone();
        button(
            "file-download",
            "Скачать",
            Some("download"),
            ButtonKind::Primary,
            p,
            true,
        )
        .h(32.0)
        .px(12.0)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.start_download(&repo_owned, &filename, size, &quant)
        })
    };

    row()
        .key(format!("file-{repo}-{}", f.filename))
        .w_full()
        .px(10.0)
        .py(10.0)
        .gap(11.0)
        .items_center()
        .radius(11.0)
        .fill(p.surface2)
        .border(1.0, p.border)
        .child(
            el().w(66.0)
                .h(30.0)
                .center()
                .radius(8.0)
                .fill(qbg)
                .child(text(f.quant.clone()).font(type_style::BADGE).color(qfg))
                .shrink(),
        )
        .child(
            col()
                .gap(4.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(f.filename.clone())
                        .font(type_style::BODY_STRONG)
                        .color(p.text)
                        .truncate_middle(),
                )
                .child(sub),
        )
        .child(action)
}
