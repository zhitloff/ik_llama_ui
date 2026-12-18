//! Persistent application configuration, data directories and engine discovery.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::params;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
    #[serde(rename = "vscode")]
    VsCode,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 4] = [
        ThemeMode::System,
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::VsCode,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "Системная",
            ThemeMode::Dark => "Тёмная",
            ThemeMode::Light => "Светлая",
            ThemeMode::VsCode => "VS Code",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::VsCode,
            ThemeMode::VsCode => ThemeMode::System,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub engine_path: String,
    #[serde(default)]
    pub models_dir: String,
    #[serde(default)]
    pub selected_model: String,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub hf_token: String,
    /// Tag of the engine release installed by the built-in downloader.
    #[serde(default)]
    pub engine_release_tag: String,
    /// Asset name of the engine build installed by the built-in downloader.
    #[serde(default)]
    pub engine_asset: String,
    /// Override for config.json storage (used by isolated tests); not serialized.
    #[serde(skip)]
    pub storage_dir: Option<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let models = default_models_dir();
        Self {
            engine_path: String::new(),
            models_dir: models.to_string_lossy().into_owned(),
            selected_model: String::new(),
            overrides: BTreeMap::new(),
            presets: Vec::new(),
            theme: ThemeMode::System,
            hf_token: String::new(),
            engine_release_tag: String::new(),
            engine_asset: String::new(),
            storage_dir: None,
        }
    }
}

impl AppConfig {
    /// Load the config from disk, repairing benign inconsistencies (unknown keys, missing
    /// models directory) and returning an optional warning for the UI/console.
    pub fn load() -> (Self, Option<String>) {
        let mut warning = None;
        let path = config_path();
        let mut cfg = if path.exists() {
            match std::fs::read_to_string(&path) {
                Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                    Ok(cfg) => cfg,
                    Err(err) => {
                        warning = Some(format!(
                            "Не удалось разобрать config.json: {err}. Используются настройки по умолчанию."
                        ));
                        AppConfig::default()
                    }
                },
                Err(err) => {
                    warning = Some(format!(
                        "Не удалось прочитать config.json: {err}. Используются настройки по умолчанию."
                    ));
                    AppConfig::default()
                }
            }
        } else {
            AppConfig::default()
        };
        cfg.overrides = params::sanitize_overrides(&cfg.overrides);
        for preset in &mut cfg.presets {
            preset.overrides = params::sanitize_overrides(&preset.overrides);
        }
        let mut changed = false;
        let default_models = default_models_dir();
        let legacy_models = data_dir().join("models");
        let raw_models = cfg.models_dir.trim().to_string();
        let normalized_models = normalize_path_str(&raw_models);
        if normalized_models != cfg.models_dir {
            cfg.models_dir = normalized_models;
            changed = true;
        }
        let models_path = PathBuf::from(cfg.models_dir.trim());
        if raw_models.is_empty() || is_stale_temp_test_path(&models_path) {
            cfg.models_dir = default_models.to_string_lossy().into_owned();
            changed = true;
        } else if same_dir(&models_path, &legacy_models) && !same_dir(&legacy_models, &default_models) {
            if legacy_models.is_dir() && !default_models.exists() {
                let _ = move_dir(&legacy_models, &default_models);
            }
            if default_models.exists() || !legacy_models.exists() {
                cfg.models_dir = default_models.to_string_lossy().into_owned();
                changed = true;
            }
        }
        // Let the native dialog store forward-slash paths; normalise only when empty.
        cfg.engine_path = cfg.engine_path.trim().to_string();
        if crate::engine_dist::migrate_legacy_engine(&mut cfg) {
            changed = true;
        }
        // Engine is managed automatically; never keep a dead path from old configs/tests.
        if cfg.engine_path.is_empty() || !engine_exists(&cfg.engine_path) {
            let detected = detect_engine()
                .map(|p| normalize_path_str(&p.to_string_lossy()))
                .unwrap_or_default();
            if detected != cfg.engine_path {
                cfg.engine_path = detected;
                changed = true;
            }
        } else {
            let normalized = normalize_path_str(&cfg.engine_path);
            if normalized != cfg.engine_path {
                cfg.engine_path = normalized;
                changed = true;
            }
        }
        if cfg.engine_path.is_empty()
            && (!cfg.engine_release_tag.is_empty() || !cfg.engine_asset.is_empty())
        {
            cfg.engine_release_tag.clear();
            cfg.engine_asset.clear();
            changed = true;
        }
        if cfg.selected_model.trim().starts_with("C:/models/demo/") {
            cfg.selected_model.clear();
            changed = true;
        } else if !cfg.selected_model.trim().is_empty() {
            let normalized = normalize_path_str(&cfg.selected_model);
            // Old configs may point at a non-first shard; llama.cpp cannot load those.
            let resolved = crate::gguf::first_shard_path(Path::new(&normalized));
            let resolved = if resolved == Path::new(&normalized) {
                normalized
            } else {
                normalize_path_str(&resolved.to_string_lossy())
            };
            if resolved != cfg.selected_model {
                cfg.selected_model = resolved;
                changed = true;
            }
        }
        let _ = std::fs::create_dir_all(&cfg.models_dir);
        if changed {
            let _ = cfg.save();
        }
        (cfg, warning)
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = self.storage_dir.clone().unwrap_or_else(data_dir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Не удалось создать папку данных {}: {e}", dir.display()))?;
        let path = dir.join("config.json");
        let tmp = path.with_extension("json.tmp");
        let raw = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Ошибка сериализации настроек: {e}"))?;
        std::fs::write(&tmp, raw)
            .map_err(|e| format!("Не удалось записать {}: {e}", tmp.display()))?;
        if let Err(rename_err) = std::fs::rename(&tmp, &path) {
            // Fall back to a direct write if the atomic rename is blocked (e.g. by an indexer).
            let data = std::fs::read(&tmp)
                .map_err(|e| format!("Не удалось прочитать {}: {e}", tmp.display()))?;
            std::fs::write(&path, data).map_err(|e| {
                format!(
                    "Не удалось сохранить {}: {rename_err} / {e}",
                    path.display()
                )
            })?;
        }
        Ok(())
    }

    pub fn models_path(&self) -> PathBuf {
        PathBuf::from(self.models_dir.trim())
    }

    pub fn save_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(existing) = self.presets.iter_mut().find(|p| p.name == name) {
            existing.overrides = self.overrides.clone();
        } else {
            self.presets.push(Preset {
                name: name.to_string(),
                overrides: self.overrides.clone(),
            });
        }
        self.presets
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }

    pub fn delete_preset(&mut self, name: &str) {
        self.presets.retain(|p| p.name != name);
    }
}

/// Explicit data-directory override from `IK_LLAMA_UI_DATA_DIR`.
pub fn data_dir_override() -> Option<PathBuf> {
    std::env::var_os("IK_LLAMA_UI_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn data_dir() -> PathBuf {
    // IK_LLAMA_UI_DATA_DIR enables portable installs and isolated test runs.
    if let Some(dir) = data_dir_override() {
        return dir;
    }
    dirs::data_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("ik-llama-ui")
}

fn dir_is_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".ik-llama-ui-write-test-{}", std::process::id()));
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Base folder for engine and models in normal (non-portable-data) mode.
///
/// Prefers a writable current directory (`.\` app launch folder), then the
/// executable's directory, then the user's home folder, and finally the app data
/// directory as a last resort.
pub fn runtime_base_dir() -> PathBuf {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut candidates = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let dir = dir.to_path_buf();
                if !candidates.iter().any(|c| c == &dir) {
                    candidates.push(dir);
                }
            }
        }
        if let Some(home) = dirs::home_dir() {
            if !candidates.iter().any(|c| c == &home) {
                candidates.push(home);
            }
        }
        for base in candidates {
            if dir_is_writable(&base) {
                return base;
            }
        }
        data_dir()
    })
    .clone()
}

/// Default models directory: `<папка запуска/приложения>/models` (or
/// `<data_dir>/models` when `IK_LLAMA_UI_DATA_DIR` is set).
pub fn default_models_dir() -> PathBuf {
    if data_dir_override().is_some() {
        return data_dir().join("models");
    }
    runtime_base_dir().join("models")
}

/// Logs directory: `<папка запуска/приложения>/logs` (or `<data_dir>/logs` with
/// `IK_LLAMA_UI_DATA_DIR`).
pub fn default_logs_dir() -> PathBuf {
    if data_dir_override().is_some() {
        return data_dir().join("logs");
    }
    runtime_base_dir().join("logs")
}

fn is_stale_temp_test_path(path: &Path) -> bool {
    path.starts_with(std::env::temp_dir())
        && path.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|s| s.starts_with("ik_llama_ui_"))
        })
}

/// Normalise a path for storage and display: resolve existing paths to their real
/// on-disk form and use the conventional uppercase Windows drive letter.
pub fn normalize_path_str(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let path = Path::new(trimmed);
    let resolved = if path.exists() {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    let mut text = resolved.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            text = rest.to_string();
        }
        let bytes = text.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_lowercase() && bytes[1] == b':' {
            let upper = (bytes[0] as char).to_ascii_uppercase();
            text.replace_range(0..1, &upper.to_string());
        }
    }
    text
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let a = a.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_string();
    let b = b.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_string();
    if cfg!(windows) {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

fn dir_is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(false)
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Move a directory, falling back to copy+delete across volumes. Returns false when
/// the destination already has content or the operation fails.
pub(crate) fn move_dir(src: &Path, dst: &Path) -> bool {
    if !src.is_dir() {
        return false;
    }
    if dst.exists() {
        if !dir_is_empty(dst) {
            return false;
        }
        let _ = std::fs::remove_dir(dst);
    }
    if let Some(parent) = dst.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if std::fs::rename(src, dst).is_ok() {
        return true;
    }
    if copy_dir_all(src, dst).is_err() {
        let _ = std::fs::remove_dir_all(dst);
        return false;
    }
    let _ = std::fs::remove_dir_all(src);
    true
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn engine_file_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

pub fn engine_exists(path: &str) -> bool {
    let p = Path::new(path.trim());
    p.is_file()
}

fn search_in_dir(dir: &Path, depth: u8) -> Option<PathBuf> {
    if depth == 0 || !dir.is_dir() {
        return None;
    }
    let direct = dir.join(engine_file_name());
    if direct.is_file() {
        return Some(direct);
    }
    let maybe_bin = dir.join("build").join("bin").join(engine_file_name());
    if maybe_bin.is_file() {
        return Some(maybe_bin);
    }
    let maybe_build = dir.join("bin").join(engine_file_name());
    if maybe_build.is_file() {
        return Some(maybe_build);
    }
    let read = std::fs::read_dir(dir).ok()?;
    let mut subdirs: Vec<PathBuf> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                !matches!(
                    n,
                    "target" | "node_modules" | ".git" | "models" | "runtimes"
                )
            })
        })
        .collect();
    subdirs.sort();
    for sub in subdirs {
        if let Some(found) = search_in_dir(&sub, depth - 1) {
            return Some(found);
        }
    }
    None
}

/// Find a llama-server binary: explicit env var, PATH, then common local build locations.
pub fn detect_engine() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("IK_LLAMA_SERVER") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let name = engine_file_name();
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        // A portable build may keep llama-server right next to the UI executable.
        for direct in [
            cwd.join(name),
            cwd.join("build").join("bin").join(name),
            cwd.join("bin").join(name),
        ] {
            if direct.is_file() {
                return Some(direct);
            }
        }
        roots.push(cwd.join("ik_llama.cpp"));
        roots.push(cwd.join("ik-llama.cpp"));
        if let Some(parent) = cwd.parent() {
            roots.push(parent.join("ik_llama.cpp"));
            roots.push(parent.join("ik-llama.cpp"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("ik_llama.cpp"));
            roots.push(dir.join("ik-llama.cpp"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("ik_llama.cpp"));
        roots.push(home.join("ik-llama.cpp"));
        roots.push(home.join("Projects").join("ik_llama.cpp"));
        roots.push(home.join("Documents").join("ik_llama.cpp"));
    }
    #[cfg(windows)]
    {
        roots.push(PathBuf::from("C:/ik_llama.cpp"));
        roots.push(PathBuf::from("C:/src/ik_llama.cpp"));
        roots.push(PathBuf::from("C:/tools/ik_llama.cpp"));
    }
    for root in roots {
        if let Some(found) = search_in_dir(&root, 3) {
            return Some(found);
        }
    }
    None
}

/// Sanitize a Hugging Face repo id ("org/name") into a safe relative directory path.
pub fn repo_dir(models_dir: &Path, repo: &str) -> PathBuf {
    let mut path = models_dir.to_path_buf();
    for part in repo.split('/').filter(|s| !s.is_empty()).take(4) {
        let clean: String = part
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let clean = clean.trim_matches('.').trim();
        let clean = if clean.is_empty() { "model" } else { clean };
        path.push(clean);
    }
    path
}

/// Find an mmproj projector next to a model (same directory first, then parent).
pub fn find_mmproj(model_path: &str) -> Option<PathBuf> {
    let model = Path::new(model_path);
    let dir = model.parent()?;
    let mut search_dirs = vec![dir.to_path_buf()];
    if let Some(parent) = dir.parent() {
        search_dirs.push(parent.to_path_buf());
    }
    for d in search_dirs {
        let Ok(read) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut found: Vec<PathBuf> = read
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        let lower = n.to_lowercase();
                        lower.ends_with(".gguf") && lower.contains("mmproj")
                    })
            })
            .collect();
        found.sort();
        if let Some(p) = found.into_iter().next() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_dir_is_safe() {
        let base = Path::new("models");
        assert_eq!(
            repo_dir(base, "unsloth/Qwen3-8B-GGUF"),
            base.join("unsloth").join("Qwen3-8B-GGUF")
        );
        let weird = repo_dir(base, "../evil/..");
        assert!(!weird.to_string_lossy().contains(".."));
        assert!(weird.starts_with(base));
    }

    #[test]
    fn preset_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.overrides.insert("ctx-size".into(), "16384".into());
        cfg.save_preset("Long context");
        cfg.overrides.insert("temp".into(), "0.2".into());
        cfg.save_preset("Long context");
        assert_eq!(cfg.presets.len(), 1);
        assert_eq!(
            cfg.presets[0].overrides.get("ctx-size").map(String::as_str),
            Some("16384")
        );
        assert_eq!(
            cfg.presets[0].overrides.get("temp").map(String::as_str),
            Some("0.2")
        );
        cfg.delete_preset("Long context");
        assert!(cfg.presets.is_empty());
    }

    #[test]
    fn theme_cycles() {
        assert_eq!(ThemeMode::System.next(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.next(), ThemeMode::VsCode);
        assert_eq!(ThemeMode::VsCode.next(), ThemeMode::System);
    }

    #[test]
    fn vscode_theme_serde_roundtrip() {
        let json = serde_json::to_string(&ThemeMode::VsCode).unwrap();
        assert_eq!(json, "\"vscode\"");
        let back: ThemeMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ThemeMode::VsCode);
    }
}
