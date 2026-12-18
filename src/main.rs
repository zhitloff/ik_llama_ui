//! ik Llama UI — a native Rune GUI for ik_llama.cpp's llama-server.

#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

mod app_log;
mod config;
mod demo;
mod engine;
mod engine_dist;
mod events;
mod gguf;
mod hf;
mod params;
mod pc;
mod state;
mod ui;
mod version;

use std::sync::mpsc;

use rune::{App, AppSpec};

use config::AppConfig;
use engine::ServerController;
use events::EventSender;
use state::AppState;

fn main() {
    app_log::init();
    let (cfg, warning) = AppConfig::load();
    if let Some(text) = &warning {
        app_log::warn(text);
    }
    app_log::info(format!(
        "Данные: {} | движок: {} | модели: {}",
        config::data_dir().display(),
        if cfg.engine_path.trim().is_empty() {
            "<не найден>"
        } else {
            cfg.engine_path.trim()
        },
        cfg.models_dir
    ));
    let (event_tx, event_rx) = mpsc::channel();

    let spec = AppSpec::<AppState> {
        scenes: demo::SCENES,
        poll: Some(state::poll),
        on_key: Some(state::on_key),
        min_size: Some((1080.0, 700.0)),
        ..AppSpec::without_init(version::WINDOW_TITLE, (1360.0, 900.0), ui::view)
    };
    let app = App::new(spec).centered();
    let handle = app.handle();
    let sender = EventSender::new(event_tx, handle.clone());
    let controller = ServerController::new();
    let state = AppState::new(cfg, warning, event_rx, sender, controller);

    let ready_handle = handle.clone();
    app.init(move || state)
        .on_ready(move |_| {
            ready_handle.update(|s: &mut AppState, _tx: &mut rune::Tx| s.on_ready());
        })
        .on_close(|s: &mut AppState, _tx: &mut rune::Tx| s.on_close())
        .run();
}
