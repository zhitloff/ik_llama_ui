//! UI state, event handling and all user actions. Rune's view functions read this struct;
//! handlers mutate it; background workers report back through \`EventSender\`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx, WakeKey};

use crate::config::{self, AppConfig};
use crate::engine::{
    self, EngineCheck, Health, ProbeResult, ServerController, ServerMetrics, ServerProps,
};
use crate::engine_dist::{self, EngineRelease};
use crate::events::{Event, EventSender};
use crate::gguf::{self, ModelInfo};
use crate::hf::{self, DownloadMsg, HfFile, HfModel, RepoFit};
use crate::params::{self, Category};
use crate::pc::{self, PcSpecs};

const CONFIG_SAVE_WAKE: WakeKey = WakeKey::new(1);
const MAX_LOG_LINES: usize = 2500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Server,
    Models,
    Params,
    Logs,
    Settings,
}

impl Page {
    pub const ALL: [Page; 6] = [
        Page::Overview,
        Page::Server,
        Page::Models,
        Page::Params,
        Page::Logs,
        Page::Settings,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Page::Overview => "Обзор",
            Page::Server => "Сервер",
            Page::Models => "Модели",
            Page::Params => "Параметры",
            Page::Logs => "Журнал",
            Page::Settings => "Настройки",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "Состояние llama-server и быстрый запуск",
            Page::Server => "Управление процессом, модель и командная строка",
            Page::Models => "Локальные GGUF-модели и поиск на Hugging Face",
            Page::Params => "Флаги ik_llama.cpp с понятными описаниями",
            Page::Logs => "Вывод llama-server в реальном времени",
            Page::Settings => "Движок, папки, тема и доступ к Hugging Face",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::Server => "server",
            Page::Models => "models",
            Page::Params => "params",
            Page::Logs => "logs",
            Page::Settings => "settings",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Page::Overview => "dashboard",
            Page::Server => "server",
            Page::Params => "sliders",
            Page::Models => "cube",
            Page::Logs => "list",
            Page::Settings => "gear",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerPhase {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

#[derive(Clone, Debug)]
pub struct ServerView {
    pub phase: ServerPhase,
    pub run_id: u64,
    pub pid: Option<u32>,
    pub started_at: Option<Instant>,
    pub base_url: String,
    pub error: Option<String>,
    pub note: Option<String>,
    pub health_text: String,
    pub props: Option<ServerProps>,
    pub metrics: Option<ServerMetrics>,
    pub metrics_seen: bool,
    pub latency_ms: Option<u64>,
}

impl Default for ServerView {
    fn default() -> Self {
        Self {
            phase: ServerPhase::Stopped,
            run_id: 0,
            pid: None,
            started_at: None,
            base_url: "http://127.0.0.1:8080".into(),
            error: None,
            note: None,
            health_text: String::new(),
            props: None,
            metrics: None,
            metrics_seen: false,
            latency_ms: None,
        }
    }
}

impl ServerView {
    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            ServerPhase::Starting | ServerPhase::Running | ServerPhase::Stopping
        )
    }

    pub fn is_running(&self) -> bool {
        self.phase == ServerPhase::Running
    }

    pub fn status_label(&self) -> &'static str {
        match self.phase {
            ServerPhase::Stopped => "Остановлен",
            ServerPhase::Starting => "Запускается…",
            ServerPhase::Running => "Работает",
            ServerPhase::Stopping => "Остановка…",
            ServerPhase::Failed => "Ошибка запуска",
        }
    }

    pub fn uptime(&self) -> Option<f64> {
        self.started_at.map(|t| t.elapsed().as_secs_f64())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub run_id: u64,
    pub line: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelsTab {
    Installed,
    Search,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadStatus {
    Running,
    Failed(String),
    Cancelled,
    Done(PathBuf),
}

#[derive(Clone, Debug)]
pub struct DownloadView {
    pub id: String,
    pub repo: String,
    pub filename: String,
    pub quant: String,
    pub total: u64,
    pub downloaded: u64,
    pub speed_bps: f64,
    pub status: DownloadStatus,
    pub cancel: Arc<AtomicBool>,
}

impl DownloadView {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.downloaded as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn percent(&self) -> u32 {
        (self.fraction() * 100.0).round() as u32
    }

    pub fn is_running(&self) -> bool {
        self.status == DownloadStatus::Running
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineInstallStatus {
    Running,
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct EngineInstallView {
    pub tag: String,
    pub asset: String,
    pub label: String,
    pub phase: String,
    pub total: u64,
    pub downloaded: u64,
    pub speed_bps: f64,
    pub status: EngineInstallStatus,
    pub cancel: Arc<AtomicBool>,
}

impl EngineInstallView {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.downloaded as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn percent(&self) -> u32 {
        (self.fraction() * 100.0).round() as u32
    }

    pub fn is_running(&self) -> bool {
        self.status == EngineInstallStatus::Running
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineUpdateState {
    Latest(String),
    UpdateAvailable { current: String, latest: String },
    Unknown,
}

pub struct Inputs {
    pub engine_path: TextEdit,
    pub models_dir: TextEdit,
    pub hf_token: TextEdit,
    pub hf_query: TextEdit,
    pub model_filter: TextEdit,
    pub files_filter: TextEdit,
    pub param_filter: TextEdit,
    pub preset_name: TextEdit,
}

impl Inputs {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            engine_path: TextEdit::new(&cfg.engine_path),
            models_dir: TextEdit::new(&cfg.models_dir),
            hf_token: TextEdit::new(&cfg.hf_token),
            hf_query: TextEdit::default(),
            model_filter: TextEdit::default(),
            files_filter: TextEdit::default(),
            param_filter: TextEdit::default(),
            preset_name: TextEdit::default(),
        }
    }
}

pub struct AppState {
    pub page: Page,
    pub config: AppConfig,
    pub rx: Receiver<Event>,
    pub sender: EventSender,
    pub controller: Arc<ServerController>,
    pub server: ServerView,
    pub engine_checked: EngineCheck,
    pub engine_checking: bool,
    pub engine_release: Option<EngineRelease>,
    pub engine_release_checking: bool,
    pub engine_release_error: Option<String>,
    pub engine_release_seq: u64,
    pub engine_selected_asset: Option<String>,
    pub engine_install_seq: u64,
    pub engine_download: Option<EngineInstallView>,
    pub demo_mode: bool,
    pub inputs: Inputs,
    pub param_inputs: BTreeMap<&'static str, TextEdit>,
    pub param_category: Category,
    pub param_errors: BTreeMap<String, String>,
    pub presets_open: bool,
    pub notice: Option<Notice>,
    pub logs: VecDeque<LogEntry>,
    pub log_follow: bool,
    pub models: Vec<ModelInfo>,
    pub extra_models: Vec<ModelInfo>,
    pub models_scanning: bool,
    pub scan_seq: u64,
    pub pick_seq: u64,
    pub pending_model_delete: Option<String>,
    pub models_tab: ModelsTab,
    pub search_query: String,
    pub searching: bool,
    pub search_error: Option<String>,
    pub search_results: Vec<HfModel>,
    pub search_seq: u64,
    pub selected_repo: Option<String>,
    pub files: Vec<HfFile>,
    pub files_repo: String,
    pub files_loading: bool,
    pub files_error: Option<String>,
    pub files_seq: u64,
    pub pc_specs: PcSpecs,
    pub pc_specs_detecting: bool,
    pub fit_only: bool,
    pub moe_only: bool,
    pub search_sizes: HashMap<String, Option<RepoFit>>,
    pub search_sizes_inflight: HashSet<String>,
    pub search_sizes_seq: u64,
    pub downloads: Vec<DownloadView>,
    pub config_dirty_at: Option<Instant>,
}

fn build_param_inputs(cfg: &AppConfig) -> BTreeMap<&'static str, TextEdit> {
    let mut map = BTreeMap::new();
    for def in params::PARAMS {
        if def.kind.is_bool() || def.kind.is_choice() {
            continue;
        }
        let value = params::effective(&cfg.overrides, def);
        map.insert(def.key, TextEdit::new(value));
    }
    map
}

impl AppState {
    pub fn new(
        config: AppConfig,
        warning: Option<String>,
        rx: Receiver<Event>,
        sender: EventSender,
        controller: Arc<ServerController>,
    ) -> Self {
        let inputs = Inputs::from_config(&config);
        let param_inputs = build_param_inputs(&config);
        let param_errors = params::validate_overrides(&config.overrides);
        let notice = warning.map(|text| Notice {
            kind: NoticeKind::Warning,
            text,
        });
        Self {
            page: Page::Overview,
            config,
            rx,
            sender,
            controller,
            server: ServerView::default(),
            engine_checked: EngineCheck::default(),
            engine_checking: false,
            engine_release: None,
            engine_release_checking: false,
            engine_release_error: None,
            engine_release_seq: 0,
            engine_selected_asset: None,
            engine_install_seq: 0,
            engine_download: None,
            demo_mode: false,
            inputs,
            param_inputs,
            param_category: Category::Context,
            param_errors,
            presets_open: false,
            notice,
            logs: VecDeque::new(),
            log_follow: true,
            models: Vec::new(),
            extra_models: Vec::new(),
            models_scanning: false,
            scan_seq: 0,
            pick_seq: 0,
            pending_model_delete: None,
            models_tab: ModelsTab::Installed,
            search_query: String::new(),
            searching: false,
            search_error: None,
            search_results: Vec::new(),
            search_seq: 0,
            selected_repo: None,
            files: Vec::new(),
            files_repo: String::new(),
            files_loading: false,
            files_error: None,
            files_seq: 0,
            pc_specs: PcSpecs::default(),
            pc_specs_detecting: false,
            fit_only: false,
            moe_only: false,
            search_sizes: HashMap::new(),
            search_sizes_inflight: HashSet::new(),
            search_sizes_seq: 0,
            downloads: Vec::new(),
            config_dirty_at: None,
        }
    }

    // ── Background startup and persistence ──────────────────────────────────

    pub fn on_ready(&mut self) {
        self.detect_pc_specs();
        self.check_engine_now();
        self.check_engine_update();
        self.rescan_models();
        if self.search_results.is_empty() && !self.searching {
            self.start_search();
        }
    }

    pub fn mark_dirty(&mut self, tx: &mut Tx) {
        self.config_dirty_at = Some(Instant::now());
        tx.wake_after_key(CONFIG_SAVE_WAKE, Duration::from_millis(750));
    }

    pub fn save_config_now(&mut self) {
        if let Err(err) = self.config.save() {
            crate::app_log::error(format!("Не удалось сохранить config.json: {err}"));
            self.notice = Some(Notice {
                kind: NoticeKind::Error,
                text: err,
            });
        }
        self.config_dirty_at = None;
    }

    pub fn on_close(&mut self) {
        if let Some(d) = &self.engine_download {
            d.cancel.store(true, Ordering::Relaxed);
        }
        self.controller.kill_now();
        let _ = self.config.save();
        crate::app_log::info("Приложение закрывается");
    }

    pub fn set_notice(&mut self, kind: NoticeKind, text: impl Into<String>) {
        let text = text.into();
        let level = match kind {
            NoticeKind::Error => "ERROR",
            NoticeKind::Warning => "WARN",
            NoticeKind::Info | NoticeKind::Success => "INFO",
        };
        crate::app_log::write(level, &format!("[уведомление] {text}"));
        self.notice = Some(Notice { kind, text });
    }

    // ── Engine ──────────────────────────────────────────────────────────────

    pub fn engine_available(&self) -> bool {
        if self.demo_mode {
            return !self.config.engine_path.trim().is_empty();
        }
        config::engine_exists(&self.config.engine_path)
    }

    pub fn check_engine_for(&mut self, path: &str) {
        self.engine_checking = true;
        let path = path.trim().to_string();
        let sender = self.sender.clone();
        if path.is_empty() {
            self.engine_checking = false;
            self.engine_checked = EngineCheck::default();
            return;
        }
        thread::spawn(move || {
            let check = engine::check_engine(&path);
            sender.send(Event::EngineChecked(check));
        });
    }

    pub fn check_engine_now(&mut self) {
        let path = self.config.engine_path.clone();
        self.check_engine_for(&path);
    }

    /// Fetch the latest prebuilt engine release from GitHub in the background.
    pub fn check_engine_update(&mut self) {
        if self.engine_release_checking {
            return;
        }
        self.engine_release_checking = true;
        self.engine_release_error = None;
        self.engine_release_seq = self.engine_release_seq.wrapping_add(1);
        let seq = self.engine_release_seq;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = engine_dist::fetch_latest_release();
            sender.send(Event::EngineRelease { seq, result });
        });
    }

    pub fn select_engine_asset(&mut self, name: &str) {
        let Some(release) = &self.engine_release else {
            return;
        };
        if release.assets.iter().any(|a| a.name == name) {
            self.engine_selected_asset = Some(name.to_string());
            if self
                .engine_download
                .as_ref()
                .is_some_and(|d| !d.is_running())
            {
                self.engine_download = None;
            }
        }
    }

    pub fn selected_engine_asset(&self) -> Option<&engine_dist::EngineAsset> {
        let release = self.engine_release.as_ref()?;
        let name = self.engine_selected_asset.as_deref()?;
        release.assets.iter().find(|a| a.name == name)
    }

    /// Tag of the engine installed by the app (or inferred from the configured path).
    pub fn engine_installed_tag(&self) -> Option<String> {
        let recorded = self.config.engine_release_tag.trim();
        if !recorded.is_empty() {
            return Some(recorded.to_string());
        }
        let path = std::path::Path::new(self.config.engine_path.trim());
        let rel = path.strip_prefix(engine_dist::engine_root()).ok()?;
        let mut parts = rel.components();
        let first = parts.next()?.as_os_str().to_string_lossy().to_string();
        if first.is_empty() || first == "downloads" {
            return None;
        }
        Some(first)
    }

    pub fn engine_update_state(&self) -> EngineUpdateState {
        let Some(release) = &self.engine_release else {
            return EngineUpdateState::Unknown;
        };
        let latest = release.tag.clone();
        if let Some(installed) = self.engine_installed_tag() {
            if same_engine_tag(&installed, &latest) {
                EngineUpdateState::Latest(latest)
            } else {
                EngineUpdateState::UpdateAvailable {
                    current: installed,
                    latest,
                }
            }
        } else if let Some(current_build) =
            engine_dist::build_from_version(self.engine_checked.version.as_deref().unwrap_or(""))
        {
            match engine_dist::build_from_tag(&latest) {
                Some(latest_build) if latest_build == current_build => {
                    EngineUpdateState::Latest(latest)
                }
                Some(_) => EngineUpdateState::UpdateAvailable {
                    current: format!("build {current_build}"),
                    latest,
                },
                None => EngineUpdateState::Unknown,
            }
        } else {
            EngineUpdateState::Unknown
        }
    }

    /// Download and install the selected engine build on a worker thread.
    pub fn start_engine_install(&mut self, _tx: &mut Tx) {
        if self.server.is_busy() {
            self.set_notice(
                NoticeKind::Warning,
                "Остановите сервер, чтобы обновить движок.",
            );
            return;
        }
        if self
            .engine_download
            .as_ref()
            .is_some_and(|d| d.is_running())
        {
            return;
        }
        let Some(release) = self.engine_release.clone() else {
            self.set_notice(NoticeKind::Warning, "Сначала проверьте обновления движка.");
            return;
        };
        let Some(asset) = self.selected_engine_asset().cloned() else {
            self.set_notice(NoticeKind::Warning, "Выберите вариант сборки движка.");
            return;
        };
        self.engine_install_seq = self.engine_install_seq.wrapping_add(1);
        let seq = self.engine_install_seq;
        let cancel = Arc::new(AtomicBool::new(false));
        self.engine_download = Some(EngineInstallView {
            tag: release.tag.clone(),
            asset: asset.name.clone(),
            label: asset.label.clone(),
            phase: "Подготовка…".into(),
            total: asset.total_download(),
            downloaded: 0,
            speed_bps: 0.0,
            status: EngineInstallStatus::Running,
            cancel: cancel.clone(),
        });
        let sender = self.sender.clone();
        let tag = release.tag.clone();
        thread::spawn(move || {
            let mut emit = |msg: engine_dist::InstallMsg| match msg {
                engine_dist::InstallMsg::Progress {
                    phase,
                    downloaded,
                    total,
                    speed_bps,
                } => {
                    sender.send(Event::EngineInstallProgress {
                        seq,
                        phase,
                        downloaded,
                        total,
                        speed_bps,
                    });
                }
                engine_dist::InstallMsg::Done { tag, asset, path } => {
                    sender.send(Event::EngineInstallDone {
                        seq,
                        tag,
                        asset,
                        path,
                    });
                }
                engine_dist::InstallMsg::Cancelled => {
                    sender.send(Event::EngineInstallCancelled { seq });
                }
                engine_dist::InstallMsg::Failed(error) => {
                    sender.send(Event::EngineInstallFailed { seq, error });
                }
            };
            engine_dist::install_engine(&tag, &asset, &cancel, &mut emit);
        });
    }

    pub fn cancel_engine_install(&mut self) {
        if let Some(d) = &self.engine_download {
            d.cancel.store(true, Ordering::Relaxed);
        }
    }

    // ── Models on disk ──────────────────────────────────────────────────────

    pub fn apply_models_dir(&mut self, tx: &mut Tx) {
        let dir = self.inputs.models_dir.text.trim().to_string();
        if dir.is_empty() {
            self.set_notice(
                NoticeKind::Warning,
                "Папка моделей не указана. Введите путь или выберите папку через «Обзор…».",
            );
            return;
        }
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.set_notice(
                NoticeKind::Error,
                format!("Не удалось создать папку {dir}: {err}"),
            );
            return;
        }
        let dir = config::normalize_path_str(&dir);
        self.config.models_dir = dir.clone();
        self.inputs.models_dir.replace_text(&dir);
        self.rescan_models();
        self.set_notice(
            NoticeKind::Info,
            format!("Папка моделей сохранена: {dir}. Запускаю сканирование…"),
        );
        self.mark_dirty(tx);
    }

    pub fn pick_models_dir(&mut self, path: PathBuf, tx: &mut Tx) {
        let text = path.to_string_lossy().into_owned();
        self.inputs.models_dir.replace_text(&text);
        self.apply_models_dir(tx);
    }

    pub fn rescan_models(&mut self) {
        self.scan_seq = self.scan_seq.wrapping_add(1);
        let seq = self.scan_seq;
        self.models_scanning = true;
        let sender = self.sender.clone();
        let dir = self.config.models_path();
        thread::spawn(move || {
            let models = gguf::scan_models(&[dir]);
            sender.send(Event::ModelsScanned { seq, models });
        });
    }

    fn merge_models(&mut self, mut scanned: Vec<ModelInfo>) {
        for extra in &self.extra_models {
            if !scanned.iter().any(|m| same_path(&m.path, &extra.path)) {
                scanned.push(extra.clone());
            }
        }
        scanned.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.quant.cmp(&b.quant))
        });
        self.models = scanned;
    }

    pub fn selected_model(&self) -> Option<&ModelInfo> {
        let selected = &self.config.selected_model;
        if selected.trim().is_empty() {
            return None;
        }
        self.models.iter().find(|m| same_path(&m.path, selected))
    }

    pub fn selected_model_name(&self) -> String {
        if let Some(m) = self.selected_model() {
            return m.name.clone();
        }
        let p = &self.config.selected_model;
        if p.trim().is_empty() {
            String::new()
        } else {
            std::path::Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.clone())
        }
    }

    /// Normalise a model path chosen by the user: if it points at a non-first shard of a
    /// split GGUF, switch to the first shard (llama.cpp requires loading the first split).
    fn resolved_model_path(path: String) -> String {
        let normalized = config::normalize_path_str(&path);
        let resolved = gguf::first_shard_path(std::path::Path::new(&normalized));
        if resolved == std::path::Path::new(&normalized) {
            normalized
        } else {
            config::normalize_path_str(&resolved.to_string_lossy())
        }
    }

    pub fn select_model_path(&mut self, path: String, tx: &mut Tx) {
        let path = Self::resolved_model_path(path);
        self.config.selected_model = path.clone();
        let name = self.selected_model_name();
        if let Some(mm) = config::find_mmproj(&path) {
            if self
                .config
                .overrides
                .get("mmproj")
                .is_none_or(|v| v.trim().is_empty())
            {
                let mm_str = mm.to_string_lossy().into_owned();
                if let Some(def) = params::find("mmproj") {
                    params::set_value(&mut self.config.overrides, def, &mm_str);
                    if let Some(input) = self.param_inputs.get_mut("mmproj") {
                        input.replace_text(&mm_str);
                    }
                }
            }
        }
        if !name.is_empty() {
            self.set_notice(NoticeKind::Success, format!("Выбрана модель: {name}. Изменение вступит в силу при следующем запуске сервера."));
        }
        self.mark_dirty(tx);
    }

    pub fn request_model_delete(&mut self, path: &str) {
        self.pending_model_delete = Some(path.to_string());
    }

    pub fn cancel_model_delete(&mut self) {
        self.pending_model_delete = None;
    }

    pub fn pending_delete_matches(&self, path: &str) -> bool {
        self.pending_model_delete
            .as_deref()
            .is_some_and(|pending| same_path(pending, path))
    }

    /// Delete a model file (and all of its shards) from disk. The selected model is cleared if it
    /// was deleted; deleting the model used by a busy server is refused.
    pub fn delete_model(&mut self, path: &str) {
        self.pending_model_delete = None;
        let path = config::normalize_path_str(path);
        if self.server.is_busy() && same_path(&self.config.selected_model, &path) {
            self.set_notice(
                NoticeKind::Warning,
                "Остановите сервер, чтобы удалить выбранную модель.",
            );
            return;
        }
        let name = self
            .models
            .iter()
            .find(|m| same_path(&m.path, &path))
            .map(|m| m.name.clone())
            .or_else(|| {
                std::path::Path::new(&path)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| path.clone());
        match gguf::delete_model_files(std::path::Path::new(&path)) {
            Ok((0, _)) => {
                self.models.retain(|m| !same_path(&m.path, &path));
                self.extra_models.retain(|m| !same_path(&m.path, &path));
                self.set_notice(
                    NoticeKind::Warning,
                    format!("Файл модели «{name}» уже отсутствует на диске."),
                );
                self.rescan_models();
            }
            Ok((removed, bytes)) => {
                self.models.retain(|m| !same_path(&m.path, &path));
                self.extra_models.retain(|m| !same_path(&m.path, &path));
                let mut message = if removed > 1 {
                    format!(
                        "Модель «{name}» удалена: {removed} файлов, {}.",
                        gguf::format_bytes(bytes)
                    )
                } else {
                    format!("Модель «{name}» удалена ({}).", gguf::format_bytes(bytes))
                };
                if same_path(&self.config.selected_model, &path) {
                    self.config.selected_model.clear();
                    message.push_str(" Выбор модели сброшен.");
                    let _ = self.config.save();
                    self.config_dirty_at = None;
                }
                self.set_notice(NoticeKind::Success, message);
                self.rescan_models();
            }
            Err(err) => {
                self.set_notice(
                    NoticeKind::Error,
                    format!("Не удалось удалить модель «{name}»: {err}"),
                );
                self.rescan_models();
            }
        }
    }

    /// Handle a file chosen in the native "open file" dialog: mmproj files are attached to the
    /// mmproj parameter, GGUF models are inspected on a worker thread and then selected.
    pub fn accept_model_file(&mut self, path: PathBuf, tx: &mut Tx) {
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if file_name.contains("mmproj") || file_name.contains("projector") {
            let p = path.to_string_lossy().into_owned();
            if let Some(def) = params::find("mmproj") {
                params::set_value(&mut self.config.overrides, def, &p);
                if let Some(input) = self.param_inputs.get_mut("mmproj") {
                    input.replace_text(&p);
                }
                self.param_errors.remove("mmproj");
                self.set_notice(
                    NoticeKind::Success,
                    "Файл mmproj указан в параметре «Мультимодальный проектор».".to_string(),
                );
                self.mark_dirty(tx);
            }
            return;
        }
        self.pick_seq = self.pick_seq.wrapping_add(1);
        let seq = self.pick_seq;
        let sender = self.sender.clone();
        self.set_notice(NoticeKind::Info, "Проверяю выбранный файл…");
        thread::spawn(move || {
            let path = gguf::first_shard_path(&path);
            let result = gguf::inspect_model(&path).ok_or_else(|| {
                "Файл не является корректной GGUF-моделью (не удалось прочитать заголовок)"
                    .to_string()
            });
            sender.send(Event::PickedModel { seq, result });
        });
    }

    // ── PC memory / suitable models filter ──────────────────────────────────

    pub fn detect_pc_specs(&mut self) {
        if self.demo_mode || self.pc_specs_detecting {
            return;
        }
        self.pc_specs_detecting = true;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let specs = pc::detect_pc_specs();
            sender.send(Event::PcSpecsDetected(specs));
        });
    }

    pub fn set_models_tab(&mut self, tab: ModelsTab) {
        self.models_tab = tab;
        if tab == ModelsTab::Search && self.moe_only && self.pc_specs.known() {
            self.fit_only = true;
        }
        if tab == ModelsTab::Search && (self.fit_only || self.moe_only) {
            if self.fit_only {
                self.ensure_search_sizes();
            }
            if let Some(repo) = self.first_suitable_repo()
                && self.selected_repo.as_deref() != Some(repo.as_str())
            {
                self.load_files(&repo);
            }
        }
    }

    pub fn toggle_fit_only(&mut self) {
        if !self.pc_specs.known() {
            return;
        }
        self.fit_only = !self.fit_only;
        if self.fit_only && self.models_tab == ModelsTab::Search {
            self.ensure_search_sizes();
            if let Some(repo) = self.first_suitable_repo()
                && self.selected_repo.as_deref() != Some(repo.as_str())
            {
                self.load_files(&repo);
            }
        }
    }

    /// Filter to Mixture-of-Experts models only. When enabled in the search tab on a known PC
    /// the "fits this PC" filter is switched on too, so only suitable MoE models are shown.
    pub fn toggle_moe_only(&mut self) {
        self.moe_only = !self.moe_only;
        if self.moe_only && self.models_tab == ModelsTab::Search {
            if self.pc_specs.known() {
                self.fit_only = true;
            }
            if self.fit_only {
                self.ensure_search_sizes();
            }
            if let Some(repo) = self.first_suitable_repo()
                && self.selected_repo.as_deref() != Some(repo.as_str())
            {
                self.load_files(&repo);
            }
        }
    }

    /// Estimated model memory need: file weights plus the KV cache for the effective context.
    /// The cache type overrides (`cache-type-k`/`cache-type-v`) are taken into account.
    #[cfg(test)]
    pub fn model_required_bytes(&self, model: &ModelInfo) -> u64 {
        self.required_bytes_for(
            model.size_bytes,
            model.kv_k_per_token,
            model.kv_v_per_token,
            model.ctx_len,
        )
    }

    fn required_bytes_for(&self, weights: u64, k_per_token: u64, v_per_token: u64, ctx_len: u64) -> u64 {
        let ctx = self
            .config
            .overrides
            .get("ctx-size")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(ctx_len);
        let cache_elem_bytes = |key: &str| {
            match self
                .config
                .overrides
                .get(key)
                .map(|v| v.trim().to_lowercase())
                .as_deref()
            {
                Some("f32") => 4.0,
                Some("q8_0") => 1.0,
                Some("q5_1") | Some("q5_0") => 0.6875,
                Some("q4_1") => 0.625,
                Some("q4_0") | Some("iq4_nl") => 0.5625,
                _ => 2.0,
            }
        };
        let k_bytes = k_per_token as f64 * cache_elem_bytes("cache-type-k");
        let v_bytes = v_per_token as f64 * cache_elem_bytes("cache-type-v");
        let kv_bytes = ((k_bytes + v_bytes) * ctx as f64).min(u64::MAX as f64) as u64;
        weights.saturating_add(kv_bytes)
    }

    fn cpu_only(&self) -> bool {
        if self
            .config
            .overrides
            .get("gpu-layers")
            .and_then(|v| v.trim().parse::<i64>().ok())
            .is_some_and(|n| n == 0)
        {
            return true;
        }
        self.config
            .overrides
            .get("device")
            .map(|v| v.trim().to_lowercase())
            .is_some_and(|v| !v.is_empty() && v.split(',').all(|d| d.trim() == "none"))
    }

    pub fn model_fits(&self, model: &ModelInfo) -> bool {
        self.fits_parts(
            model.size_bytes,
            model.kv_k_per_token,
            model.kv_v_per_token,
            model.layer_count,
            model.ctx_len,
        )
    }

    fn fits_parts(
        &self,
        weights: u64,
        k_per_token: u64,
        v_per_token: u64,
        layers: u64,
        ctx_len: u64,
    ) -> bool {
        let required = self.required_bytes_for(weights, k_per_token, v_per_token, ctx_len);
        let cpu_only = self.cpu_only();
        let budget = if cpu_only {
            // CPU-only mode cannot use VRAM for weights: rely on RAM alone.
            self.pc_specs
                .ram_bytes
                .map(|ram| (ram as f64 * 0.8) as u64)
        } else {
            self.pc_specs.model_budget()
        };
        if !budget.is_some_and(|budget| required > 0 && required <= budget) {
            return false;
        }
        if cpu_only {
            return true;
        }
        let kv_bytes = required.saturating_sub(weights);
        // With GPU offload (the engine default) the KV cache must fit in VRAM. Only the
        // share of layers offloaded via `gpu-layers` keeps its KV cache on the GPU.
        if let Some(vram) = self.pc_specs.vram_bytes {
            let layers = layers.max(1);
            let gpu_fraction = match self
                .config
                .overrides
                .get("gpu-layers")
                .and_then(|v| v.trim().parse::<i64>().ok())
            {
                Some(n) if n <= 0 => 0.0,
                Some(n) => (n as f64 / layers as f64).min(1.0),
                None => 1.0,
            };
            let kv_gpu = kv_bytes as f64 * gpu_fraction;
            let vram_budget = vram as f64 * 0.8;
            if kv_gpu > vram_budget {
                return false;
            }
        }
        true
    }

    /// Size-only check for Hugging Face files whose GGUF metadata is not known yet.
    pub fn size_fits(&self, bytes: u64) -> bool {
        self.pc_specs.fits(bytes)
    }

    pub fn repo_fits(&self, repo: &str) -> bool {
        let Some(fit) = self.search_sizes.get(repo).and_then(|f| f.as_ref()) else {
            return false;
        };
        let (k, v, layers, ctx) = match fit.kv {
            Some(kv) => (
                kv.kv_k_per_token,
                kv.kv_v_per_token,
                kv.layer_count,
                kv.ctx_len,
            ),
            None => (0, 0, 0, 0),
        };
        self.fits_parts(fit.size_bytes, k, v, layers, ctx)
    }

    /// Whether a Hugging Face result passes the active MoE / PC-fit filters.
    pub fn repo_matches(&self, m: &HfModel) -> bool {
        if self.moe_only && !m.is_moe() {
            return false;
        }
        if self.fit_only && self.pc_specs.known() && !self.repo_fits(&m.id) {
            return false;
        }
        true
    }

    fn repo_matches_id(&self, id: &str) -> bool {
        self.search_results
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| self.repo_matches(m))
    }

    pub fn first_suitable_repo(&self) -> Option<String> {
        self.search_results
            .iter()
            .find(|m| self.repo_matches(m))
            .map(|m| m.id.clone())
    }

    pub fn search_sizes_pending(&self) -> bool {
        self.search_results.iter().any(|m| {
            (!self.moe_only || m.is_moe()) && !self.search_sizes.contains_key(&m.id)
        })
    }

    pub fn ensure_search_sizes(&mut self) {
        if self.demo_mode || self.search_results.is_empty() {
            return;
        }
        let pending: Vec<String> = self
            .search_results
            .iter()
            .filter(|m| {
                (!self.moe_only || m.is_moe())
                    && !self.search_sizes.contains_key(&m.id)
                    && !self.search_sizes_inflight.contains(&m.id)
            })
            .map(|m| m.id.clone())
            .collect();
        if pending.is_empty() {
            return;
        }
        for id in &pending {
            self.search_sizes_inflight.insert(id.clone());
        }
        let queue = Arc::new(std::sync::Mutex::new(VecDeque::from(pending)));
        let workers = queue.lock().map(|q| q.len()).unwrap_or(0).min(6);
        let token = self.hf_token();
        let seq = self.search_sizes_seq;
        let sender = self.sender.clone();
        for _ in 0..workers {
            let queue = queue.clone();
            let token = token.clone();
            let sender = sender.clone();
            thread::spawn(move || {
                loop {
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some(repo) = next else {
                        break;
                    };
                    let result = hf::fetch_repo_fit(&repo, &token).map(Some);
                    sender.send(Event::RepoSizesLoaded { seq, repo, result });
                }
            });
        }
    }

    // ── Hugging Face search and files ───────────────────────────────────────

    pub fn hf_token(&self) -> String {
        let configured = self.config.hf_token.trim();
        if !configured.is_empty() {
            configured.to_string()
        } else {
            std::env::var("HF_TOKEN").unwrap_or_default()
        }
    }

    pub fn start_search(&mut self) {
        let query = self.inputs.hf_query.text.trim().to_string();
        self.search_query = query.clone();
        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.search_seq;
        self.searching = true;
        self.search_error = None;
        // Invalidate any in-flight file lookup and let the new results pick their first repo.
        self.files_seq = self.files_seq.wrapping_add(1);
        self.selected_repo = None;
        self.files.clear();
        self.files_repo.clear();
        self.files_error = None;
        self.files_loading = false;
        self.search_sizes_seq = self.search_sizes_seq.wrapping_add(1);
        self.search_sizes.clear();
        self.search_sizes_inflight.clear();
        let token = self.hf_token();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = hf::search_models(&query, 30, &token);
            sender.send(Event::SearchDone { seq, result });
        });
    }

    pub fn load_files(&mut self, repo: &str) {
        let repo = repo.to_string();
        self.selected_repo = Some(repo.clone());
        self.files_repo = repo.clone();
        self.files.clear();
        self.files_error = None;
        self.files_loading = true;
        self.files_seq = self.files_seq.wrapping_add(1);
        let seq = self.files_seq;
        let token = self.hf_token();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = hf::fetch_files(&repo, &token);
            sender.send(Event::FilesLoaded { seq, repo, result });
        });
    }

    // ── Downloads ───────────────────────────────────────────────────────────

    pub fn download_id(repo: &str, filename: &str) -> String {
        format!("{repo}::{filename}")
    }

    pub fn download_for(&self, repo: &str, filename: &str) -> Option<&DownloadView> {
        let id = Self::download_id(repo, filename);
        self.downloads.iter().find(|d| d.id == id)
    }

    pub fn download_target(&self, repo: &str, filename: &str) -> PathBuf {
        hf::target_path(
            &config::repo_dir(&self.config.models_path(), repo),
            filename,
        )
    }

    pub fn model_for_file(&self, repo: &str, filename: &str) -> Option<&ModelInfo> {
        let target = self.download_target(repo, filename);
        let target = target.to_string_lossy().into_owned();
        self.models.iter().find(|m| same_path(&m.path, &target))
    }

    pub fn active_downloads(&self) -> usize {
        self.downloads.iter().filter(|d| d.is_running()).count()
    }

    pub fn start_download(&mut self, repo: &str, filename: &str, size: u64, quant: &str) {
        let id = Self::download_id(repo, filename);
        if self.downloads.iter().any(|d| d.id == id && d.is_running()) {
            return;
        }
        let dest_dir = config::repo_dir(&self.config.models_path(), repo);
        let target = hf::target_path(&dest_dir, filename);
        let part = hf::part_path(&target);
        let existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let cancel = Arc::new(AtomicBool::new(false));
        let view = DownloadView {
            id: id.clone(),
            repo: repo.to_string(),
            filename: filename.to_string(),
            quant: quant.to_string(),
            total: size,
            downloaded: existing,
            speed_bps: 0.0,
            status: DownloadStatus::Running,
            cancel: cancel.clone(),
        };
        self.downloads.retain(|d| d.id != id);
        self.downloads.insert(0, view);
        if self.downloads.len() > 40 {
            self.downloads.truncate(40);
        }
        let sender = self.sender.clone();
        let repo = repo.to_string();
        let filename = filename.to_string();
        let token = self.hf_token();
        thread::spawn(move || {
            let mut emit = |msg: DownloadMsg| match msg {
                DownloadMsg::Progress {
                    downloaded,
                    total,
                    speed_bps,
                } => {
                    sender.send(Event::DownloadProgress {
                        id: id.clone(),
                        downloaded,
                        total,
                        speed_bps,
                    });
                }
                DownloadMsg::Done { path } => {
                    sender.send(Event::DownloadDone {
                        id: id.clone(),
                        path,
                    });
                }
                DownloadMsg::Cancelled { downloaded } => {
                    sender.send(Event::DownloadCancelled {
                        id: id.clone(),
                        downloaded,
                    });
                }
                DownloadMsg::Failed { error } => {
                    sender.send(Event::DownloadFailed {
                        id: id.clone(),
                        error,
                    });
                }
            };
            hf::download_file(
                &repo, &filename, &dest_dir, size, &token, &cancel, &mut emit,
            );
        });
    }

    pub fn cancel_download(&mut self, id: &str) {
        if let Some(d) = self.downloads.iter().find(|d| d.id == id) {
            d.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn retry_download(&mut self, id: &str) {
        let Some(d) = self.downloads.iter().find(|d| d.id == id) else {
            return;
        };
        if d.is_running() {
            return;
        }
        let (repo, filename, size, quant) =
            (d.repo.clone(), d.filename.clone(), d.total, d.quant.clone());
        let size = if size > 0 {
            size
        } else {
            // Keep the original hint when available; 0 lets the server report Content-Length.
            0
        };
        self.start_download(&repo, &filename, size, &quant);
    }

    pub fn dismiss_download(&mut self, id: &str) {
        self.downloads.retain(|d| d.id != id || d.is_running());
    }

    // ── Parameters ──────────────────────────────────────────────────────────

    pub fn param_value(&self, def: &'static params::ParamDef) -> String {
        params::effective(&self.config.overrides, def).to_string()
    }

    pub fn param_changed(&self, key: &str) -> bool {
        self.config.overrides.contains_key(key)
    }

    pub fn refresh_param_errors(&mut self) {
        self.param_errors = params::validate_overrides(&self.config.overrides);
    }

    pub fn sync_param_inputs(&mut self) {
        for def in params::PARAMS {
            if let Some(input) = self.param_inputs.get_mut(def.key) {
                let value = params::effective(&self.config.overrides, def);
                if input.text != value {
                    input.replace_text(value);
                }
            }
        }
    }

    pub fn toggle_param(&mut self, key: &'static str, tx: &mut Tx) {
        let Some(def) = params::find(key) else { return };
        let current = params::effective(&self.config.overrides, def) == "true";
        let new_value = if current { "false" } else { "true" };
        params::set_value(&mut self.config.overrides, def, new_value);
        self.param_errors.remove(key);
        self.mark_dirty(tx);
    }

    pub fn choose_param(&mut self, key: &'static str, value: &'static str, tx: &mut Tx) {
        let Some(def) = params::find(key) else { return };
        params::set_value(&mut self.config.overrides, def, value);
        self.param_errors.remove(key);
        self.mark_dirty(tx);
    }

    pub fn sync_param_from_input(&mut self, key: &'static str, tx: &mut Tx) {
        let Some(def) = params::find(key) else { return };
        let Some(input) = self.param_inputs.get(key) else {
            return;
        };
        let raw = input.text.clone();
        params::set_value(&mut self.config.overrides, def, &raw);
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == def.default {
            self.param_errors.remove(key);
        } else if let Err(err) = params::validate_value(def, trimmed) {
            self.param_errors.insert(key.to_string(), err);
        } else {
            self.param_errors.remove(key);
        }
        self.mark_dirty(tx);
    }

    pub fn reset_param(&mut self, key: &'static str, tx: &mut Tx) {
        let Some(def) = params::find(key) else { return };
        self.config.overrides.remove(key);
        self.param_errors.remove(key);
        if let Some(input) = self.param_inputs.get_mut(key) {
            input.replace_text(def.default);
        }
        self.mark_dirty(tx);
    }

    pub fn reset_all_params(&mut self, tx: &mut Tx) {
        self.config.overrides.clear();
        self.param_errors.clear();
        self.sync_param_inputs();
        self.set_notice(
            NoticeKind::Info,
            "Все параметры сброшены к значениям движка по умолчанию.",
        );
        self.mark_dirty(tx);
    }

    pub fn save_preset(&mut self, tx: &mut Tx) {
        let name = self.inputs.preset_name.text.trim().to_string();
        if name.is_empty() {
            self.set_notice(
                NoticeKind::Warning,
                "Введите название пресета, например «Длинный контекст».",
            );
            return;
        }
        self.config.save_preset(&name);
        self.inputs.preset_name.replace_text("");
        self.set_notice(
            NoticeKind::Success,
            format!(
                "Пресет «{name}» сохранён ({} параметров).",
                self.config.overrides.len()
            ),
        );
        self.mark_dirty(tx);
    }

    pub fn apply_preset(&mut self, name: &str, tx: &mut Tx) {
        let Some(preset) = self.config.presets.iter().find(|p| p.name == name).cloned() else {
            return;
        };
        self.config.overrides = params::sanitize_overrides(&preset.overrides);
        self.sync_param_inputs();
        self.refresh_param_errors();
        let errs = self.param_errors.len();
        if errs == 0 {
            self.set_notice(NoticeKind::Success, format!("Применён пресет «{name}»."));
        } else {
            self.set_notice(
                NoticeKind::Warning,
                format!("Пресет «{name}» применён, но {errs} параметр(ов) требует внимания."),
            );
        }
        self.mark_dirty(tx);
    }

    pub fn delete_preset(&mut self, name: &str, tx: &mut Tx) {
        self.config.delete_preset(name);
        self.set_notice(NoticeKind::Info, format!("Пресет «{name}» удалён."));
        self.mark_dirty(tx);
    }

    // ── Server lifecycle ────────────────────────────────────────────────────

    pub fn start_server(&mut self, tx: &mut Tx) {
        if self.server.is_busy() {
            return;
        }
        if !self.engine_available() {
            self.set_notice(
                NoticeKind::Error,
                "llama-server не найден. Укажите путь к бинарнику в разделе «Настройки».",
            );
            return;
        }
        let model = self.config.selected_model.trim().to_string();
        if model.is_empty() {
            self.set_notice(
                NoticeKind::Error,
                "Модель не выбрана. Откройте раздел «Модели» и выберите GGUF-файл.",
            );
            self.page = Page::Models;
            return;
        }
        if !std::path::Path::new(&model).is_file() {
            self.set_notice(NoticeKind::Error, format!("Файл модели не найден: {model}"));
            return;
        }
        self.refresh_param_errors();
        if !self.param_errors.is_empty() {
            let first = self
                .param_errors
                .iter()
                .next()
                .map(|(k, v)| format!("{k}: {v}"))
                .unwrap_or_default();
            if let Some((key, _)) = self.param_errors.iter().next()
                && let Some(def) = params::find(key)
            {
                // Jump straight to the category (and clear any filter) holding the first error.
                self.param_category = def.category;
                self.inputs.param_filter.replace_text("");
            }
            self.set_notice(
                NoticeKind::Error,
                format!("Исправьте параметры перед запуском — {first}"),
            );
            self.page = Page::Params;
            return;
        }
        let args = match params::build_args(&model, &self.config.overrides) {
            Ok(a) => a,
            Err(err) => {
                self.set_notice(
                    NoticeKind::Error,
                    format!("Ошибка в аргументах запуска: {err}"),
                );
                return;
            }
        };
        let run_id = match self.controller.begin_start() {
            Ok(id) => id,
            Err(err) => {
                self.set_notice(NoticeKind::Warning, err);
                return;
            }
        };
        let (host, port) = params::server_bind(&self.config.overrides);
        let base = engine::base_url(&host, port);
        let api_key = self
            .config
            .overrides
            .get("api-key")
            .cloned()
            .unwrap_or_default();
        self.server = ServerView {
            phase: ServerPhase::Starting,
            run_id,
            pid: None,
            started_at: Some(Instant::now()),
            base_url: base.clone(),
            error: None,
            note: None,
            health_text: "ожидание ответа /health".into(),
            props: None,
            metrics: None,
            metrics_seen: false,
            latency_ms: None,
        };
        let exe = self.config.engine_path.trim().to_string();
        let controller = self.controller.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            engine::run_server(controller, sender, run_id, exe, args, base, api_key);
        });
        let _ = tx;
    }

    /// Trigger an immediate health/props/metrics probe instead of waiting for the 1 s loop.
    pub fn refresh_probe(&self) {
        if !matches!(
            self.server.phase,
            ServerPhase::Starting | ServerPhase::Running
        ) {
            return;
        }
        let base = self.server.base_url.clone();
        let run_id = self.server.run_id;
        let api_key = self
            .config
            .overrides
            .get("api-key")
            .cloned()
            .unwrap_or_default();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = engine::probe_once(&base, &api_key);
            sender.send(Event::Probe { run_id, result });
        });
    }

    pub fn stop_server(&mut self, _tx: &mut Tx) {
        if matches!(
            self.server.phase,
            ServerPhase::Starting | ServerPhase::Running
        ) {
            self.server.phase = ServerPhase::Stopping;
            self.server.note = Some("Останавливаю процесс…".into());
            self.controller.stop(self.server.run_id);
        }
    }

    // ── Event handling ──────────────────────────────────────────────────────

    pub fn apply_event(&mut self, event: Event) -> bool {
        match event {
            Event::LogLine { run_id, line } => {
                if run_id != self.server.run_id && run_id != 0 {
                    return false;
                }
                self.logs.push_back(LogEntry { run_id, line });
                while self.logs.len() > MAX_LOG_LINES {
                    self.logs.pop_front();
                }
                true
            }
            Event::ServerStarted { run_id, pid } => {
                if run_id != self.server.run_id {
                    return false;
                }
                self.server.pid = Some(pid);
                true
            }
            Event::ServerExited {
                run_id,
                code,
                error,
                stopping,
            } => {
                if run_id != self.server.run_id {
                    return false;
                }
                self.server.pid = None;
                self.server.metrics = None;
                self.server.metrics_seen = false;
                self.server.latency_ms = None;
                self.server.started_at = None;
                self.server.health_text.clear();
                if stopping || self.server.phase == ServerPhase::Stopping {
                    self.server.phase = ServerPhase::Stopped;
                    self.server.error = None;
                    self.server.note = Some("Сервер остановлен".into());
                } else if let Some(err) = error {
                    self.server.phase = ServerPhase::Failed;
                    self.server.error = Some(err.clone());
                    self.server.note = None;
                    self.set_notice(NoticeKind::Error, err);
                } else {
                    self.server.phase = ServerPhase::Stopped;
                    self.server.error = None;
                    self.server.note = Some(match code {
                        Some(0) | None => "Сервер завершил работу".into(),
                        Some(c) => format!("Сервер завершился с кодом {c}"),
                    });
                }
                true
            }
            Event::Probe { run_id, result } => {
                if run_id != self.server.run_id
                    || !matches!(
                        self.server.phase,
                        ServerPhase::Starting | ServerPhase::Running
                    )
                {
                    return false;
                }
                self.apply_probe(result);
                true
            }
            Event::EngineChecked(check) => {
                self.engine_checking = false;
                if check.path == self.config.engine_path.trim()
                    || self.engine_checked.path.is_empty()
                {
                    self.engine_checked = check;
                }
                true
            }
            Event::EngineRelease { seq, result } => {
                if seq != self.engine_release_seq {
                    return false;
                }
                self.engine_release_checking = false;
                match result {
                    Ok(release) => {
                        self.engine_release_error = None;
                        let current = self.engine_selected_asset.clone();
                        let keep = current
                            .as_deref()
                            .and_then(|name| release.assets.iter().find(|a| a.name == name))
                            .map(|a| a.name.clone());
                        let installed = if self.config.engine_asset.trim().is_empty() {
                            None
                        } else {
                            release
                                .assets
                                .iter()
                                .find(|a| a.name == self.config.engine_asset.trim())
                                .map(|a| a.name.clone())
                        };
                        self.engine_selected_asset = keep
                            .or(installed)
                            .or_else(|| release.recommended().map(|a| a.name.clone()));
                        self.engine_release = Some(release);
                    }
                    Err(err) => {
                        self.engine_release_error = Some(err);
                    }
                }
                true
            }
            Event::EngineInstallProgress {
                seq,
                phase,
                downloaded,
                total,
                speed_bps,
            } => {
                if seq != self.engine_install_seq {
                    return false;
                }
                let Some(d) = self.engine_download.as_mut() else {
                    return false;
                };
                if !d.is_running() {
                    return false;
                }
                d.phase = phase;
                d.downloaded = downloaded;
                if total > 0 {
                    d.total = total;
                }
                d.speed_bps = speed_bps;
                true
            }
            Event::EngineInstallDone {
                seq,
                tag,
                asset,
                path,
            } => {
                if seq != self.engine_install_seq {
                    return false;
                }
                let Some(d) = self.engine_download.as_mut() else {
                    return false;
                };
                d.status = EngineInstallStatus::Done(path.clone());
                d.speed_bps = 0.0;
                if d.total > 0 {
                    d.downloaded = d.total;
                }
                let path_str =
                    config::normalize_path_str(&path.to_string_lossy());
                self.config.engine_path = path_str.clone();
                self.inputs.engine_path.replace_text(&path_str);
                self.config.engine_release_tag = tag.clone();
                self.config.engine_asset = asset;
                self.engine_checked = EngineCheck {
                    path: path_str.clone(),
                    ..Default::default()
                };
                self.check_engine_for(&path_str);
                let _ = self.config.save();
                self.config_dirty_at = None;
                self.set_notice(
                    NoticeKind::Success,
                    format!("Движок установлен: {tag}. Путь сохранён, проверяю версию…"),
                );
                true
            }
            Event::EngineInstallCancelled { seq } => {
                if seq != self.engine_install_seq {
                    return false;
                }
                let Some(d) = self.engine_download.as_mut() else {
                    return false;
                };
                d.status = EngineInstallStatus::Cancelled;
                d.speed_bps = 0.0;
                d.phase = "Загрузка отменена".into();
                true
            }
            Event::EngineInstallFailed { seq, error } => {
                if seq != self.engine_install_seq {
                    return false;
                }
                let Some(d) = self.engine_download.as_mut() else {
                    return false;
                };
                d.status = EngineInstallStatus::Failed(error.clone());
                d.speed_bps = 0.0;
                d.phase = "Ошибка установки".into();
                self.set_notice(
                    NoticeKind::Error,
                    format!("Не удалось установить движок: {error}"),
                );
                true
            }
            Event::ModelsScanned { seq, models } => {
                if seq != self.scan_seq {
                    return false;
                }
                self.models_scanning = false;
                self.merge_models(models);
                true
            }
            Event::PickedModel { seq, result } => {
                if seq != self.pick_seq {
                    return false;
                }
                match result {
                    Ok(mut model) => {
                        let path = config::normalize_path_str(&model.path);
                        model.path = path.clone();
                        if !self.extra_models.iter().any(|m| same_path(&m.path, &path)) {
                            self.extra_models.push(model.clone());
                        }
                        if !self.models.iter().any(|m| same_path(&m.path, &path)) {
                            self.models.push(model);
                            self.models
                                .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                        }
                        self.config.selected_model = path.clone();
                        self.set_notice(
                            NoticeKind::Success,
                            format!("Модель «{}» выбрана.", self.selected_model_name()),
                        );
                        // Persist directly: this callback has no Tx, and selecting a model is a
                        // discrete action worth saving immediately.
                        let _ = self.config.save();
                        self.config_dirty_at = None;
                        if let Some(mm) = config::find_mmproj(&path)
                            && self
                                .config
                                .overrides
                                .get("mmproj")
                                .is_none_or(|v| v.trim().is_empty())
                            && let Some(def) = params::find("mmproj")
                        {
                            let mm_str = mm.to_string_lossy().into_owned();
                            params::set_value(&mut self.config.overrides, def, &mm_str);
                            if let Some(input) = self.param_inputs.get_mut("mmproj") {
                                input.replace_text(&mm_str);
                            }
                        }
                    }
                    Err(err) => self.set_notice(NoticeKind::Error, err),
                }
                true
            }
            Event::SearchDone { seq, result } => {
                if seq != self.search_seq {
                    return false;
                }
                self.searching = false;
                match result {
                    Ok(models) => {
                        self.search_error = None;
                        self.search_results = models;
                        self.search_sizes.clear();
                        self.search_sizes_inflight.clear();
                        if self.fit_only {
                            self.ensure_search_sizes();
                        } else if self
                            .selected_repo
                            .as_deref()
                            .is_none_or(|id| !self.repo_matches_id(id))
                            && let Some(first) = self.search_results.iter().find(|m| self.repo_matches(m))
                        {
                            let repo = first.id.clone();
                            self.load_files(&repo);
                        }
                    }
                    Err(err) => {
                        self.search_error = Some(err);
                    }
                }
                true
            }
            Event::FilesLoaded { seq, repo, result } => {
                if seq != self.files_seq || self.selected_repo.as_deref() != Some(repo.as_str()) {
                    return false;
                }
                self.files_loading = false;
                match result {
                    Ok(files) => {
                        self.files_error = None;
                        self.files = files;
                    }
                    Err(err) => {
                        self.files_error = Some(err);
                        self.files.clear();
                    }
                }
                true
            }
            Event::PcSpecsDetected(specs) => {
                self.pc_specs_detecting = false;
                self.pc_specs = specs;
                if self.fit_only && !self.pc_specs.known() {
                    self.fit_only = false;
                }
                if self.moe_only
                    && self.models_tab == ModelsTab::Search
                    && self.pc_specs.known()
                    && !self.fit_only
                {
                    self.fit_only = true;
                    self.ensure_search_sizes();
                }
                true
            }
            Event::RepoSizesLoaded { seq, repo, result } => {
                if seq != self.search_sizes_seq {
                    return false;
                }
                self.search_sizes_inflight.remove(&repo);
                if self.search_results.iter().any(|m| m.id == repo) {
                    self.search_sizes.insert(repo, result.ok().flatten());
                }
                if (self.fit_only || self.moe_only)
                    && self.models_tab == ModelsTab::Search
                    && self
                        .selected_repo
                        .as_deref()
                        .is_none_or(|id| !self.repo_matches_id(id))
                    && let Some(id) = self.first_suitable_repo()
                {
                    self.load_files(&id);
                }
                true
            }
            Event::DownloadProgress {
                id,
                downloaded,
                total,
                speed_bps,
            } => {
                let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) else {
                    return false;
                };
                if !d.is_running() {
                    return false;
                }
                d.downloaded = downloaded;
                if total > 0 {
                    d.total = total;
                }
                d.speed_bps = speed_bps;
                true
            }
            Event::DownloadDone { id, path } => {
                let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) else {
                    return false;
                };
                d.status = DownloadStatus::Done(path.clone());
                d.speed_bps = 0.0;
                if d.total > 0 {
                    d.downloaded = d.total;
                }
                let name = d.filename.clone();
                self.set_notice(NoticeKind::Success, format!("Загрузка завершена: {name}"));
                // Attach an mmproj to the selected model only when it lives in the same folder
                // (i.e. was downloaded from the same repository).
                let same_repo = match (
                    std::path::Path::new(&path).parent(),
                    std::path::Path::new(self.config.selected_model.trim()).parent(),
                ) {
                    (Some(a), Some(b)) => same_path(&a.to_string_lossy(), &b.to_string_lossy()),
                    _ => false,
                };
                if name.to_lowercase().contains("mmproj")
                    && !self.config.selected_model.trim().is_empty()
                    && same_repo
                    && let Some(def) = params::find("mmproj")
                    && std::path::Path::new(&path).is_file()
                {
                    let path_str = path.to_string_lossy().into_owned();
                    params::set_value(&mut self.config.overrides, def, &path_str);
                    if let Some(input) = self.param_inputs.get_mut("mmproj") {
                        input.replace_text(&path_str);
                    }
                    self.param_errors.remove("mmproj");
                    let _ = self.config.save();
                }
                self.rescan_models();
                true
            }
            Event::DownloadCancelled { id, downloaded } => {
                let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) else {
                    return false;
                };
                d.status = DownloadStatus::Cancelled;
                d.downloaded = downloaded;
                d.speed_bps = 0.0;
                true
            }
            Event::DownloadFailed { id, error } => {
                let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) else {
                    return false;
                };
                d.speed_bps = 0.0;
                d.status = DownloadStatus::Failed(error.clone());
                self.set_notice(NoticeKind::Error, format!("Загрузка не удалась: {error}"));
                true
            }
        }
    }

    fn apply_probe(&mut self, result: ProbeResult) {
        match result.health {
            Health::Ready => {
                self.server.health_text = "ok".into();
                if self.server.phase == ServerPhase::Starting {
                    self.server.phase = ServerPhase::Running;
                }
            }
            Health::Loading(msg) => {
                self.server.health_text = format!("загрузка: {msg}");
            }
            Health::Unreachable(_) => {
                self.server.health_text = "нет ответа".into();
            }
        }
        if result.props.is_some() {
            self.server.props = result.props;
        }
        if let Some(metrics) = result.metrics {
            self.server.metrics_seen = true;
            self.server.metrics = Some(metrics);
        }
        if result.latency_ms.is_some() {
            self.server.latency_ms = result.latency_ms;
        }
    }
}

/// Release tag comparison that ignores surrounding whitespace and letter case.
pub fn same_engine_tag(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Path comparison that tolerates slash direction and Windows case-insensitivity.
pub fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().replace('\\', "/");
        let s = s.trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    norm(a) == norm(b)
}

/// Rune's poll hook: drain background events and flush debounced config saves.
/// Returns true only when visible state changed so an idle window stays idle.
pub fn poll(s: &mut AppState, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(event) = s.rx.try_recv() {
        if s.apply_event(event) {
            changed = true;
        }
    }
    if let Some(at) = s.config_dirty_at {
        if at.elapsed() >= Duration::from_millis(700) {
            let before = s.notice.as_ref().map(|n| n.text.clone());
            s.save_config_now();
            if s.notice.as_ref().map(|n| n.text.clone()) != before {
                changed = true;
            }
        } else {
            tx.wake_after_key(CONFIG_SAVE_WAKE, Duration::from_millis(750));
        }
    }
    if changed {
        tx.instant();
    }
    changed
}

/// Rune's AppSpec::on_key hook for a few global shortcuts that do not conflict with text fields.
pub fn on_key(s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx) -> bool {
    use rune::Key;
    if !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && ev.key == Key::Function(5) {
        // F5: rescan models on the Models page, re-check the engine elsewhere.
        if s.page == Page::Models {
            s.rescan_models();
        } else {
            s.check_engine_now();
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Health;
    use rune::{App, AppSpec, el};
    use std::sync::mpsc;

    fn test_state() -> AppState {
        let spec = AppSpec::<AppState> {
            ..AppSpec::without_init(
                "test",
                (320.0, 200.0),
                |_: &AppState, _: &mut rune::Cx<AppState>| el(),
            )
        };
        let app = App::new(spec);
        let handle = app.handle();
        let (tx, rx) = mpsc::channel();
        let sender = EventSender::new(tx, handle);
        let mut cfg = AppConfig::default();
        let dir = std::env::temp_dir().join(format!("ik_llama_ui_state_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        cfg.models_dir = dir.join("models").to_string_lossy().into_owned();
        cfg.storage_dir = Some(dir);
        AppState::new(cfg, None, rx, sender, ServerController::new())
    }

    #[test]
    fn probe_turns_starting_into_running_and_fills_telemetry() {
        let mut s = test_state();
        s.server.phase = ServerPhase::Starting;
        s.server.run_id = 7;
        let result = ProbeResult {
            health: Health::Ready,
            props: Some(ServerProps {
                model_alias: Some("qwen3-8b".into()),
                model_path: Some("/models/q.gguf".into()),
                total_slots: Some(2),
                ctx_size: Some(32768),
            }),
            metrics: Some(ServerMetrics {
                predicted_tokens_per_sec: 41.5,
                kv_cache_usage: 0.25,
                ..ServerMetrics::default()
            }),
            latency_ms: Some(4),
        };
        assert!(s.apply_event(Event::Probe { run_id: 7, result }));
        assert_eq!(s.server.phase, ServerPhase::Running);
        assert_eq!(s.server.health_text, "ok");
        assert_eq!(
            s.server.props.as_ref().and_then(|p| p.ctx_size),
            Some(32768)
        );
        assert!((s.server.metrics.as_ref().unwrap().predicted_tokens_per_sec - 41.5).abs() < 1e-9);
        assert!(s.server.metrics_seen);
        assert!(!s.apply_event(Event::Probe {
            run_id: 6,
            result: ProbeResult {
                health: Health::Ready,
                props: None,
                metrics: None,
                latency_ms: None
            }
        }));
    }

    #[test]
    fn server_exit_maps_to_stopped_or_failed() {
        let mut s = test_state();
        s.server.phase = ServerPhase::Running;
        s.server.run_id = 3;
        s.server.pid = Some(1234);
        assert!(s.apply_event(Event::ServerExited {
            run_id: 3,
            code: Some(2),
            error: Some("boom".into()),
            stopping: false
        }));
        assert_eq!(s.server.phase, ServerPhase::Failed);
        assert_eq!(s.server.error.as_deref(), Some("boom"));
        assert_eq!(s.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));

        let mut s = test_state();
        s.server.phase = ServerPhase::Stopping;
        s.server.run_id = 4;
        assert!(s.apply_event(Event::ServerExited {
            run_id: 4,
            code: None,
            error: None,
            stopping: true
        }));
        assert_eq!(s.server.phase, ServerPhase::Stopped);
        assert_eq!(s.server.note.as_deref(), Some("Сервер остановлен"));
        assert!(!s.apply_event(Event::ServerExited {
            run_id: 99,
            code: Some(1),
            error: None,
            stopping: false
        }));
        assert_eq!(s.server.phase, ServerPhase::Stopped);
    }

    #[test]
    fn logs_are_capped_and_filtered_by_run() {
        let mut s = test_state();
        s.server.run_id = 5;
        for i in 0..(MAX_LOG_LINES + 25) {
            s.apply_event(Event::LogLine {
                run_id: 5,
                line: format!("line {i}"),
            });
        }
        assert_eq!(s.logs.len(), MAX_LOG_LINES);
        assert_eq!(
            s.logs.back().unwrap().line,
            format!("line {}", MAX_LOG_LINES + 24)
        );
        assert!(!s.apply_event(Event::LogLine {
            run_id: 4,
            line: "old".into()
        }));
    }

    #[test]
    fn picked_model_becomes_selected_and_visible() {
        let mut s = test_state();
        let model = ModelInfo {
            path: "C:/models/demo/Tiny-Q4_K_M.gguf".into(),
            name: "Tiny".into(),
            arch: "llama".into(),
            quant: "Q4_K_M".into(),
            size_bytes: 1024,
            params: 1_000_000,
            ctx_len: 4096,
            has_vision: false,
            sharded: false,
            kv_k_per_token: 0,
            kv_v_per_token: 0,
            layer_count: 0,
            is_moe: false,
        };
        assert!(s.apply_event(Event::PickedModel {
            seq: s.pick_seq,
            result: Ok(model)
        }));
        assert_eq!(s.config.selected_model, "C:/models/demo/Tiny-Q4_K_M.gguf");
        assert!(s.models.iter().any(|m| m.name == "Tiny"));
        assert!(s.extra_models.iter().any(|m| m.name == "Tiny"));
        assert_eq!(s.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Success));
    }

    #[test]
    fn fit_check_accounts_for_kv_cache_and_overrides() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut s = test_state();
        s.pc_specs = pc::PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        let model = ModelInfo {
            path: "C:/models/Hybrid-Q4_0.gguf".into(),
            name: "Hybrid".into(),
            arch: "qwen35".into(),
            quant: "Q4_0".into(),
            size_bytes: 15 * GIB,
            params: 27_000_000_000,
            ctx_len: 262144,
            has_vision: false,
            sharded: false,
            // Same shape as Qwen3.8-27B: 16 attention layers * 4 KV heads * 256.
            kv_k_per_token: 16 * 4 * 256,
            kv_v_per_token: 16 * 4 * 256,
            layer_count: 65,
            is_moe: false,
        };
        // 15 GiB weights + 16 GiB KV at the full 256K context > 28.8 GiB budget.
        assert_eq!(s.model_required_bytes(&model), 15 * GIB + 16 * GIB);
        assert!(!s.model_fits(&model));

        // A practical context size makes the same model fit.
        s.config
            .overrides
            .insert("ctx-size".into(), "8192".into());
        assert!(s.model_fits(&model));
        assert_eq!(s.model_required_bytes(&model), 15 * GIB + 512 * 1024 * 1024);

        // A quantised KV cache halves the total size, but at the full 256K context the
        // 8 GiB KV cache still exceeds the 4 GiB GPU's usable VRAM (3.2 GiB).
        s.config.overrides.remove("ctx-size");
        s.config
            .overrides
            .insert("cache-type-k".into(), "q8_0".into());
        s.config
            .overrides
            .insert("cache-type-v".into(), "q8_0".into());
        assert_eq!(s.model_required_bytes(&model), 23 * GIB);
        assert!(!s.model_fits(&model));

        // CPU-only mode puts the KV cache in RAM, where it fits.
        s.config
            .overrides
            .insert("gpu-layers".into(), "0".into());
        assert!(s.model_fits(&model));

        // A small context keeps the KV cache on the GPU comfortably.
        s.config.overrides.remove("gpu-layers");
        s.config
            .overrides
            .insert("ctx-size".into(), "32768".into());
        assert!(s.model_fits(&model));
    }

    #[test]
    fn moe_filter_keeps_only_fitting_moe_repos() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut s = test_state();
        s.pc_specs = pc::PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        s.models_tab = ModelsTab::Search;
        let hf = |id: &str, tags: &[&str]| HfModel {
            id: id.to_string(),
            downloads: 0,
            likes: 0,
            pipeline_tag: None,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            gated: serde_json::Value::Bool(false),
        };
        s.search_results = vec![
            hf("unsloth/Qwen3-8B-GGUF", &[]),
            hf("unsloth/Qwen3-30B-A3B-GGUF", &[]),
            hf("unsloth/Qwen3-235B-A22B-GGUF", &[]),
        ];
        let small = RepoFit {
            size_bytes: 5 * GIB,
            kv: None,
        };
        let huge = RepoFit {
            size_bytes: 150 * GIB,
            kv: None,
        };
        s.search_sizes.insert("unsloth/Qwen3-8B-GGUF".into(), Some(small.clone()));
        s.search_sizes
            .insert("unsloth/Qwen3-30B-A3B-GGUF".into(), Some(small));
        s.search_sizes
            .insert("unsloth/Qwen3-235B-A22B-GGUF".into(), Some(huge));

        s.toggle_moe_only();
        assert!(s.moe_only);
        // Enabling the MoE filter in search also turns on the PC-fit filter.
        assert!(s.fit_only);
        assert!(!s.repo_matches(&s.search_results[0])); // dense model
        assert!(s.repo_matches(&s.search_results[1])); // fitting MoE
        assert!(!s.repo_matches(&s.search_results[2])); // MoE too large
        assert_eq!(
            s.first_suitable_repo().as_deref(),
            Some("unsloth/Qwen3-30B-A3B-GGUF")
        );
    }

    #[test]
    fn repo_fit_uses_remote_kv_metadata_when_available() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut s = test_state();
        s.pc_specs = pc::PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        s.search_sizes.insert(
            "unsloth/Qwen3.8-27B-GGUF".into(),
            Some(RepoFit {
                size_bytes: 16_056_478_688,
                kv: Some(gguf::KvCacheInfo {
                    ctx_len: 262144,
                    kv_k_per_token: 16 * 4 * 256,
                    kv_v_per_token: 16 * 4 * 256,
                    layer_count: 65,
                }),
            }),
        );
        assert!(!s.repo_fits("unsloth/Qwen3.8-27B-GGUF"));
        s.config
            .overrides
            .insert("ctx-size".into(), "8192".into());
        assert!(s.repo_fits("unsloth/Qwen3.8-27B-GGUF"));
        // Unknown metadata falls back to the file-size-only check.
        s.search_sizes.insert(
            "org/tiny".into(),
            Some(RepoFit {
                size_bytes: 2 * GIB,
                kv: None,
            }),
        );
        assert!(s.repo_fits("org/tiny"));
    }

    #[test]
    fn fit_check_rejects_kv_larger_than_vram_even_if_weights_fit() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut s = test_state();
        s.pc_specs = pc::PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        let model = ModelInfo {
            path: "C:/models/Llama-8B.gguf".into(),
            name: "Llama 8B".into(),
            arch: "llama".into(),
            quant: "Q4_K_M".into(),
            size_bytes: 5 * GIB,
            params: 8_000_000_000,
            ctx_len: 131072,
            has_vision: false,
            sharded: false,
            // 32 layers * 8 KV heads * 128 dims -> 16 GiB KV at 128K context.
            kv_k_per_token: 32 * 8 * 128,
            kv_v_per_token: 32 * 8 * 128,
            layer_count: 32,
            is_moe: false,
        };
        // Weights + KV (21 GiB) fit the 28.8 GiB total budget, but the 16 GiB KV cache
        // does not fit in the 4 GiB GPU.
        assert!(!s.model_fits(&model));
        s.config
            .overrides
            .insert("ctx-size".into(), "16384".into());
        assert!(s.model_fits(&model));
    }

    #[test]
    fn deleting_model_removes_file_and_clears_selection() {
        let mut s = test_state();
        let dir = std::path::PathBuf::from(&s.config.models_dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Tiny-Q4_K_M.gguf");
        std::fs::write(&path, b"data").unwrap();
        let model = ModelInfo {
            path: path.to_string_lossy().into_owned(),
            name: "Tiny".into(),
            arch: "llama".into(),
            quant: "Q4_K_M".into(),
            size_bytes: 4,
            params: 1_000_000,
            ctx_len: 4096,
            has_vision: false,
            sharded: false,
            kv_k_per_token: 0,
            kv_v_per_token: 0,
            layer_count: 0,
            is_moe: false,
        };
        s.config.selected_model = model.path.clone();
        s.models.push(model.clone());
        s.request_model_delete(&model.path);
        assert!(s.pending_delete_matches(&model.path));
        s.delete_model(&model.path);
        assert!(!path.exists());
        assert!(s.models.is_empty());
        assert!(s.config.selected_model.is_empty());
        assert!(!s.pending_delete_matches(&model.path));
        assert_eq!(s.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Success));
    }

    #[test]
    fn download_events_update_the_download_view() {
        let mut s = test_state();
        let id = AppState::download_id("org/repo", "model.gguf");
        s.downloads.push(DownloadView {
            id: id.clone(),
            repo: "org/repo".into(),
            filename: "model.gguf".into(),
            quant: "Q4_K_M".into(),
            total: 0,
            downloaded: 0,
            speed_bps: 0.0,
            status: DownloadStatus::Running,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        assert!(s.apply_event(Event::DownloadProgress {
            id: id.clone(),
            downloaded: 50,
            total: 100,
            speed_bps: 10.0
        }));
        let d = &s.downloads[0];
        assert_eq!(d.percent(), 50);
        assert_eq!(d.total, 100);
        assert!(s.apply_event(Event::DownloadCancelled {
            id: id.clone(),
            downloaded: 50
        }));
        assert_eq!(s.downloads[0].status, DownloadStatus::Cancelled);
        assert!(!s.downloads[0].cancel.load(Ordering::Relaxed));
        assert!(!s.apply_event(Event::DownloadProgress {
            id: id.clone(),
            downloaded: 60,
            total: 100,
            speed_bps: 10.0
        }));
        assert_eq!(s.downloads[0].downloaded, 50);
        assert!(!s.apply_event(Event::DownloadFailed {
            id: "missing".into(),
            error: "x".into()
        }));
        assert!(s.apply_event(Event::DownloadFailed {
            id,
            error: "network".into()
        }));
        assert_eq!(s.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
    }

    #[test]
    fn engine_release_event_selects_recommended_and_tracks_updates() {
        use crate::engine_dist::{EngineAsset, EngineRelease, HardwareInfo};
        let mut s = test_state();
        let asset = |name: &str, label: &str, recommended: bool| EngineAsset {
            name: name.into(),
            url: "https://example.invalid/a.zip".into(),
            size: 100,
            runtime_name: None,
            runtime_url: None,
            runtime_size: 0,
            label: label.into(),
            backend: "cpu".into(),
            instr: "avx2".into(),
            recommended,
        };
        let release = EngineRelease {
            tag: "main-b5849-7718388".into(),
            published_at: None,
            html_url: "https://example.invalid/release".into(),
            assets: vec![
                asset("ik_llama-win-cpu-avx2.zip", "CPU · AVX2", true),
                asset("ik_llama-win-cpu-avx512.zip", "CPU · AVX-512", false),
            ],
            hardware: HardwareInfo::default(),
        };
        s.engine_release_seq = 1;
        assert!(s.apply_event(Event::EngineRelease {
            seq: 1,
            result: Ok(release),
        }));
        assert_eq!(
            s.engine_selected_asset.as_deref(),
            Some("ik_llama-win-cpu-avx2.zip")
        );
        assert!(!s.engine_release_checking);
        assert_eq!(s.engine_update_state(), EngineUpdateState::Unknown);
        s.engine_checked.version = Some("version: 5136 (ik_llama.cpp)".into());
        assert_eq!(
            s.engine_update_state(),
            EngineUpdateState::UpdateAvailable {
                current: "build 5136".into(),
                latest: "main-b5849-7718388".into(),
            }
        );
        // Stale sequence numbers are ignored.
        assert!(!s.apply_event(Event::EngineRelease {
            seq: 0,
            result: Err("stale".into()),
        }));

        let path = std::env::temp_dir().join("ik_llama_ui_engine_done.exe");
        s.engine_install_seq = 3;
        s.engine_download = Some(EngineInstallView {
            tag: "main-b5849-7718388".into(),
            asset: "ik_llama-win-cpu-avx2.zip".into(),
            label: "CPU · AVX2".into(),
            phase: "Скачивание".into(),
            total: 100,
            downloaded: 10,
            speed_bps: 5.0,
            status: EngineInstallStatus::Running,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        assert!(s.apply_event(Event::EngineInstallProgress {
            seq: 3,
            phase: "Скачивание движка".into(),
            downloaded: 50,
            total: 100,
            speed_bps: 7.0,
        }));
        assert_eq!(s.engine_download.as_ref().unwrap().percent(), 50);
        assert!(s.apply_event(Event::EngineInstallDone {
            seq: 3,
            tag: "main-b5849-7718388".into(),
            asset: "ik_llama-win-cpu-avx2.zip".into(),
            path: path.clone(),
        }));
        assert_eq!(s.config.engine_path, path.to_string_lossy().to_string());
        assert_eq!(s.config.engine_release_tag, "main-b5849-7718388");
        assert_eq!(s.config.engine_asset, "ik_llama-win-cpu-avx2.zip");
        assert!(matches!(
            s.engine_download.as_ref().map(|d| &d.status),
            Some(EngineInstallStatus::Done(_))
        ));
        assert_eq!(
            s.engine_update_state(),
            EngineUpdateState::Latest("main-b5849-7718388".into())
        );
    }

    #[test]
    fn same_path_ignores_slashes_and_windows_case() {
        assert!(same_path("C:\\Models\\A.gguf", "c:/models/a.gguf"));
        assert!(!same_path("C:/models/a.gguf", "C:/models/b.gguf"));
    }
}
