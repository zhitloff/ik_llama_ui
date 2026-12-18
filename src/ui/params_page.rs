//! Parameters page: searchable catalogue of llama-server flags with descriptions, presets,
//! change tracking and a live command preview.

use rune::{El, ScrollSpec, Tx, col, el, row, text};

use super::theme::{Palette, type_style};
use super::widgets::{
    ButtonKind, badge, button, chip, empty_state, icon, icon_button, overline, switch, text_input,
};
use crate::params::{self, Category, ParamDef, ParamKind};
use crate::state::AppState;

pub fn view(s: &AppState, p: &Palette) -> El {
    let mut top = col()
        .w_full()
        .px(26.0)
        .pt(18.0)
        .pb(12.0)
        .gap(11.0)
        .child(toolbar(s, p))
        .child(category_chips(s, p));
    if s.presets_open {
        top = top.child(presets_panel(s, p));
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .child(top)
        .child(params_list(s, p))
        .child(command_bar(s, p))
}

fn toolbar(s: &AppState, p: &Palette) -> El {
    let changed = params::changed_count(&s.config.overrides);
    let presets_label = format!("Пресеты ({})", s.config.presets.len());
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text_input(
                &s.inputs.param_filter,
                "param-filter",
                "Поиск по параметрам: название, флаг, описание…",
                p,
                None,
            )
            .on_edit(|s: &mut AppState| &mut s.inputs.param_filter),
        )
        .child(badge(
            format!("изменено: {changed}"),
            if changed > 0 { p.accent } else { p.muted },
            if changed > 0 {
                p.accent_soft
            } else {
                p.surface2
            },
        ))
        .child(
            button(
                "presets-toggle",
                &presets_label,
                Some("bookmark"),
                if s.presets_open {
                    ButtonKind::Soft
                } else {
                    ButtonKind::Secondary
                },
                p,
                true,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.presets_open = !s.presets_open),
        )
        .child(
            button(
                "params-reset-all",
                "Сбросить всё",
                Some("refresh"),
                ButtonKind::Ghost,
                p,
                changed > 0,
            )
            .on_press(|s: &mut AppState, tx: &mut Tx| s.reset_all_params(tx)),
        )
}

fn category_chips(s: &AppState, p: &Palette) -> El {
    let mut row_chips = row().w_full().flex_wrap().gap(6.0);
    for cat in Category::ALL {
        let count = s
            .config
            .overrides
            .keys()
            .filter(|k| params::find(k).is_some_and(|d| d.category == cat))
            .count();
        let label = if count > 0 {
            format!("{} · {count}", cat.title())
        } else {
            cat.title().to_string()
        };
        let selected = s.param_category == cat && s.inputs.param_filter.text.trim().is_empty();
        row_chips = row_chips.child(
            chip(
                &format!("param-cat-{}", cat.id()),
                &label,
                selected,
                p,
                true,
            )
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                s.param_category = cat;
                s.inputs.param_filter.replace_text("");
            }),
        );
    }
    row_chips
}

fn presets_panel(s: &AppState, p: &Palette) -> El {
    let mut presets_row = row().w_full().flex_wrap().gap(6.0);
    if s.config.presets.is_empty() {
        presets_row = presets_row.child(
            text("Пресетов пока нет. Настройте параметры и сохраните набор под удобным именем.")
                .font(type_style::SMALL)
                .color(p.muted)
                .wrap(),
        );
    } else {
        for preset in &s.config.presets {
            let apply_name = preset.name.clone();
            let delete_name = preset.name.clone();
            let label = format!("{} · {}", preset.name, preset.overrides.len());
            presets_row = presets_row.child(
                row()
                    .gap(2.0)
                    .items_center()
                    .child(
                        chip(
                            &format!("preset-apply-{}", preset.name),
                            &label,
                            false,
                            p,
                            true,
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_preset(&apply_name, tx)
                        }),
                    )
                    .child(
                        icon_button(
                            &format!("preset-delete-{}", preset.name),
                            "x",
                            "Удалить пресет",
                            p,
                            true,
                        )
                        .size(28.0, 28.0)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.delete_preset(&delete_name, tx)
                        }),
                    ),
            );
        }
    }
    let empty_name = s.inputs.preset_name.text.trim().is_empty();
    col()
        .w_full()
        .px(14.0)
        .py(14.0)
        .gap(10.0)
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(overline("ПРЕСЕТЫ ПАРАМЕТРОВ", p).grow(1.0))
                .child(
                    text("Нажмите на пресет, чтобы применить его")
                        .font(type_style::SMALL)
                        .color(p.muted),
                )
                .child(
                    icon_button("presets-close", "x", "Свернуть пресеты", p, true)
                        .size(28.0, 28.0)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| s.presets_open = false),
                ),
        )
        .child(presets_row)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text_input(
                        &s.inputs.preset_name,
                        "preset-name",
                        "Название нового пресета",
                        p,
                        Some(340.0),
                    )
                    .on_edit(|s: &mut AppState| &mut s.inputs.preset_name)
                    .on_submit(|s: &mut AppState, tx: &mut Tx| s.save_preset(tx)),
                )
                .child(
                    button(
                        "preset-save",
                        "Сохранить пресет",
                        Some("save"),
                        ButtonKind::Soft,
                        p,
                        !empty_name,
                    )
                    .h(38.0)
                    .on_press(|s: &mut AppState, tx: &mut Tx| s.save_preset(tx)),
                )
                .child(
                    text(format!(
                        "Сохраняет текущие изменённые параметры ({}).",
                        s.config.overrides.len()
                    ))
                    .font(type_style::SMALL)
                    .color(p.muted)
                    .truncate()
                    .grow(1.0)
                    .shrink(),
                ),
        )
}

fn matches_filter(def: &ParamDef, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    def.key.to_lowercase().contains(query)
        || def.flag.to_lowercase().contains(query)
        || def.label.to_lowercase().contains(query)
        || def.desc.to_lowercase().contains(query)
        || def.default.to_lowercase().contains(query)
}

fn params_list(s: &AppState, p: &Palette) -> El {
    let query = s.inputs.param_filter.text.trim().to_lowercase();
    let visible: Vec<&'static ParamDef> = params::PARAMS
        .iter()
        .filter(|d| {
            if query.is_empty() {
                d.category == s.param_category
            } else {
                matches_filter(d, &query)
            }
        })
        .collect();

    let body: El = if visible.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0)
            .child(empty_state(
                "Параметры не найдены",
                if query.is_empty() {
                    "В этой категории пока нет параметров."
                } else {
                    "Попробуйте изменить запрос или выбрать другую категорию."
                },
                "search",
                p,
            ))
    } else {
        let mut list = col().w_full().gap(8.0);
        for def in visible {
            list = list.child(param_row(def, s, p));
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

    let header = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            overline(
                &if query.is_empty() {
                    format!(
                        "{} · {} ПАРАМЕТРОВ",
                        s.param_category.title().to_uppercase(),
                        count_for(s.param_category)
                    )
                } else {
                    format!("ПОИСК: НАЙДЕНО {}", count_search(&query))
                },
                p,
            )
            .grow(1.0),
        )
        .child(
            text("Значения, совпадающие с умолчаниями движка, не передаются в командную строку.")
                .font(type_style::SMALL)
                .color(p.faint)
                .truncate()
                .shrink(),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(26.0)
        .gap(8.0)
        .child(header)
        .child(body)
}

fn count_for(cat: Category) -> usize {
    params::PARAMS.iter().filter(|d| d.category == cat).count()
}

fn count_search(query: &str) -> usize {
    params::PARAMS
        .iter()
        .filter(|d| matches_filter(d, query))
        .count()
}

fn param_row(def: &'static ParamDef, s: &AppState, p: &Palette) -> El {
    let key = def.key;
    let effective = s.param_value(def);
    let changed = s.param_changed(key);
    let error = s.param_errors.get(key).cloned();

    let mut title_row = row().gap(7.0).items_center().flex_wrap();
    title_row = title_row
        .child(text(def.label).font(type_style::BODY_STRONG).color(p.text))
        .child(
            el().h(22.0)
                .px(7.0)
                .center()
                .radius(6.0)
                .fill(p.surface3)
                .border(1.0, p.border)
                .child(
                    text(def.flag_label())
                        .font(type_style::MONO_LABEL)
                        .color(p.muted),
                )
                .shrink(),
        );
    if changed {
        title_row = title_row.child(badge("изменено", p.accent, p.accent_soft));
    }

    let mut left = col()
        .gap(5.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(title_row)
        .child(text(def.desc).font(type_style::SMALL).color(p.muted).wrap());
    if let Some(err) = &error {
        left = left.child(
            row()
                .gap(6.0)
                .items_center()
                .child(icon("alert", p.red, 14.0))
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

    let control: El = match def.kind {
        ParamKind::Bool => {
            let on = effective == "true";
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .justify_end()
                .child(
                    text(if on {
                        "включено"
                    } else {
                        "выключено"
                    })
                    .font(type_style::SMALL)
                    .color(if on { p.text } else { p.muted }),
                )
                .child(
                    switch(&format!("switch-{key}"), def.label, on, p)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| s.toggle_param(key, tx)),
                )
        }
        ParamKind::Choice(choices) => {
            let mut chips = row().w_full().flex_wrap().gap(5.0).justify_end();
            for choice in choices {
                let selected = effective == *choice;
                chips = chips.child(
                    chip(&format!("choice-{key}-{choice}"), choice, selected, p, true).on_press(
                        move |s: &mut AppState, tx: &mut Tx| s.choose_param(key, choice, tx),
                    ),
                );
            }
            chips
        }
        ParamKind::Int { .. } | ParamKind::Float { .. } | ParamKind::Text => {
            let mut field = text_input(
                s.param_inputs.get(key).expect("parameter input exists"),
                &format!("input-{key}"),
                def.placeholder,
                p,
                None,
            )
            .on_edit(move |s: &mut AppState| {
                s.param_inputs.get_mut(key).expect("parameter input exists")
            })
            .on_input_change(move |s: &mut AppState, tx: &mut Tx| s.sync_param_from_input(key, tx));
            if error.is_some() {
                field = field.border(1.0, p.red.alpha(0.65)).focus_border(p.red);
            }
            let default_hint = if def.default.is_empty() {
                "не задано — движок решает сам".to_string()
            } else {
                format!("по умолчанию: {}", def.default)
            };
            col().w_full().gap(5.0).child(field).child(
                text(default_hint)
                    .font(type_style::MONO_TINY)
                    .color(p.faint)
                    .truncate(),
            )
        }
    };

    let reset_btn = if changed {
        icon_button(
            &format!("reset-{key}"),
            "refresh",
            &format!("Сбросить «{}»", def.label),
            p,
            true,
        )
        .size(26.0, 26.0)
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.reset_param(key, tx))
    } else {
        el()
    };

    let card_fill = if error.is_some() {
        p.surface.mix(p.red, if p.dark { 0.10 } else { 0.06 })
    } else if changed {
        p.surface.mix(p.accent, if p.dark { 0.032 } else { 0.055 })
    } else {
        p.surface
    };
    let card_border = if error.is_some() {
        p.red.alpha(0.45)
    } else if changed {
        p.accent.alpha(0.42)
    } else {
        p.border
    };

    row()
        .key(format!("param-{key}"))
        .w_full()
        .px(14.0)
        .py(14.0)
        .gap(16.0)
        .items_center()
        .radius(14.0)
        .fill(card_fill)
        .border(1.0, card_border)
        .child(left)
        .child(
            col()
                .w(288.0)
                .shrink()
                .gap(4.0)
                .child(control)
                .child(row().w_full().justify_end().child(reset_btn)),
        )
}

fn command_bar(s: &AppState, p: &Palette) -> El {
    let preview = params::command_preview(
        &s.config.engine_path,
        &s.config.selected_model,
        &s.config.overrides,
    );
    col()
        .w_full()
        .shrink()
        .fill(p.sidebar)
        .child(el().w_full().h(1.0).fill(p.border))
        .child(
            row()
                .w_full()
                .h(62.0)
                .px(26.0)
                .gap(11.0)
                .items_center()
                .child(
                    el().size(34.0, 34.0)
                        .center()
                        .radius(10.0)
                        .fill(p.accent_soft)
                        .child(icon("terminal", p.accent, 17.0)),
                )
                .child(
                    col()
                        .gap(3.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(overline("ИТОГОВАЯ КОМАНДА", p))
                        .child(
                            text(preview)
                                .key("params-command")
                                .font(type_style::MONO_SMALL)
                                .color(p.text)
                                .truncate_middle(),
                        ),
                )
                .child(
                    button(
                        "params-copy-command",
                        "Копировать",
                        Some("copy"),
                        ButtonKind::Secondary,
                        p,
                        true,
                    )
                    .h(34.0)
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        let cmd = params::command_preview(
                            &s.config.engine_path,
                            &s.config.selected_model,
                            &s.config.overrides,
                        );
                        tx.copy(cmd);
                    }),
                ),
        )
}
