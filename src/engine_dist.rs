//! Downloading and updating prebuilt ik_llama.cpp engine builds from the Thireus fork's
//! GitHub releases. The latest release is fetched through the public GitHub API, filtered to
//! curated builds for the current platform/CPU/GPU, downloaded resumably and unpacked into
//! \`<app dir или папка пользователя>/ik-llama.cpp/<tag>/<variant>/\`.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::hf::{self, DownloadMsg};

pub const RELEASES_URL: &str = "https://github.com/Thireus/ik_llama.cpp/releases";
const LATEST_API: &str = "https://api.github.com/repos/Thireus/ik_llama.cpp/releases/latest";
const USER_AGENT: &str = "ik-llama-ui/0.1 (Rune; Rust)";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HardwareInfo {
    pub os: String,
    pub arch: String,
    pub avx512: bool,
    pub avx2: bool,
    pub gpu: Option<String>,
    pub cuda_driver: Option<String>,
}

impl HardwareInfo {
    pub fn summary(&self) -> String {
        let cpu = if self.avx512 {
            "AVX-512"
        } else if self.avx2 {
            "AVX2"
        } else if self.arch == "aarch64" {
            "ARM64"
        } else {
            "базовый x64"
        };
        match (&self.gpu, &self.cuda_driver) {
            (Some(gpu), Some(cuda)) => {
                format!("{} · CUDA-драйвер {} · CPU: {}", gpu, cuda, cpu)
            }
            (Some(gpu), None) => format!("{} · CPU: {}", gpu, cpu),
            (None, _) => format!("NVIDIA GPU не обнаружен · CPU: {}", cpu),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Matching CUDA runtime DLL package for CUDA builds (\`ik_llama-cudart-...\`).
    pub runtime_name: Option<String>,
    pub runtime_url: Option<String>,
    pub runtime_size: u64,
    pub label: String,
    pub backend: String,
    pub instr: String,
    pub recommended: bool,
}

impl EngineAsset {
    pub fn total_download(&self) -> u64 {
        self.size.saturating_add(self.runtime_size)
    }

    pub fn has_runtime(&self) -> bool {
        self.runtime_url.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineRelease {
    pub tag: String,
    pub published_at: Option<String>,
    pub html_url: String,
    pub assets: Vec<EngineAsset>,
    pub hardware: HardwareInfo,
}

impl EngineRelease {
    pub fn recommended(&self) -> Option<&EngineAsset> {
        self.assets
            .iter()
            .find(|a| a.recommended)
            .or_else(|| self.assets.first())
    }
}

#[derive(Clone, Debug)]
pub enum InstallMsg {
    Progress {
        phase: String,
        downloaded: u64,
        total: u64,
        speed_bps: f64,
    },
    Done {
        tag: String,
        asset: String,
        path: PathBuf,
    },
    Cancelled,
    Failed(String),
}

// ── Hardware detection ──────────────────────────────────────────────────────

fn detect_cpu_features() -> (bool, bool) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let avx2 = std::is_x86_feature_detected!("avx2");
        let avx512 = std::is_x86_feature_detected!("avx512f");
        (avx512, avx2)
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        (false, false)
    }
}

#[cfg(windows)]
fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut Command) {}

pub(crate) fn run_quick(exe: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&output.stderr).into_owned();
    }
    Some(text)
}

fn detect_nvidia() -> (Option<String>, Option<String>) {
    if std::env::consts::OS == "macos" {
        return (None, None);
    }
    let gpu =
        run_quick("nvidia-smi", &["--query-gpu=name", "--format=csv,noheader"]).and_then(|text| {
            text.lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(str::to_string)
        });
    let cuda = run_quick("nvidia-smi", &[]).and_then(|text| parse_cuda_driver(&text));
    (gpu, cuda)
}

/// Parse "CUDA Version: 13.2" from nvidia-smi's banner.
pub fn parse_cuda_driver(text: &str) -> Option<String> {
    let pos = text.find("CUDA Version:")?;
    let rest = &text[pos + "CUDA Version:".len()..];
    let token = rest
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
    if token.is_empty() {
        return None;
    }
    let mut parts = token.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    Some(format!("{major}.{minor}"))
}

pub fn detect_hardware() -> HardwareInfo {
    let (avx512, avx2) = detect_cpu_features();
    let (gpu, cuda_driver) = detect_nvidia();
    HardwareInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        avx512,
        avx2,
        gpu,
        cuda_driver,
    }
}

// ── Release lookup ──────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct GhRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Clone, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor))
}

fn github_status_message(code: u16) -> String {
    match code {
        401 | 403 => "GitHub отклонил запрос (возможен лимит API — попробуйте позже)".to_string(),
        404 => "Релиз не найден на GitHub".to_string(),
        429 => "GitHub временно ограничил частоту запросов (429). Попробуйте позже".to_string(),
        500..=599 => format!("Ошибка на стороне GitHub ({code}). Попробуйте ещё раз"),
        _ => format!("GitHub вернул HTTP {code}"),
    }
}

pub fn fetch_latest_release() -> Result<EngineRelease, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(25))
        .timeout_write(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build();
    let text = match agent
        .get(LATEST_API)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(resp) => resp
            .into_string()
            .map_err(|e| format!("Не удалось прочитать ответ GitHub: {e}"))?,
        Err(ureq::Error::Status(code, _)) => return Err(github_status_message(code)),
        Err(ureq::Error::Transport(t)) => return Err(format!("Нет связи с GitHub: {t}")),
    };
    let raw: GhRelease =
        serde_json::from_str(&text).map_err(|e| format!("Неожиданный ответ GitHub: {e}"))?;
    if raw.tag_name.trim().is_empty() {
        return Err("GitHub не вернул информацию о релизе".into());
    }
    let hardware = detect_hardware();
    let assets = curate_assets(&raw.assets, &hardware);
    if assets.is_empty() {
        return Err(format!(
            "В релизе {} нет подходящих сборок для этой системы ({} / {})",
            raw.tag_name, hardware.os, hardware.arch
        ));
    }
    Ok(EngineRelease {
        tag: raw.tag_name,
        published_at: raw.published_at,
        html_url: raw
            .html_url
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| format!("{RELEASES_URL}/latest")),
        assets,
        hardware,
    })
}

struct ParsedAsset {
    backend: String,
    cuda: Option<String>,
    instr: String,
}

fn parse_platform_asset(name: &str, hw: &HardwareInfo) -> Option<ParsedAsset> {
    let (rest, is_macos) = if hw.os == "windows" {
        (name.split_once("-bin-win-")?.1, false)
    } else if hw.os == "linux" {
        (name.split_once("-bin-ubuntu-")?.1, false)
    } else if hw.os == "macos" {
        (name.split_once("-bin-macos-")?.1, true)
    } else {
        return None;
    };
    let stem = rest.strip_suffix(".zip")?;
    if is_macos {
        if stem == "arm64" || stem == "arm64-metal" {
            if hw.arch != "aarch64" {
                return None;
            }
            return Some(ParsedAsset {
                backend: "metal".into(),
                cuda: None,
                instr: "arm64".into(),
            });
        }
        if hw.arch != "x86_64" {
            return None;
        }
        let instr = if stem.ends_with("x64-avx512") {
            "avx512"
        } else if stem.ends_with("x64-avx2") {
            "avx2"
        } else {
            return None;
        };
        return Some(ParsedAsset {
            backend: "cpu".into(),
            cuda: None,
            instr: instr.into(),
        });
    }
    if hw.arch != "x86_64" {
        return None;
    }
    let (instr, head) = if stem == "x64-avx512" {
        ("avx512", "")
    } else if stem == "x64-avx2" {
        ("avx2", "")
    } else if let Some(head) = stem.strip_suffix("-x64-avx512") {
        ("avx512", head)
    } else if let Some(head) = stem.strip_suffix("-x64-avx2") {
        ("avx2", head)
    } else {
        return None;
    };
    if head == "cpu" {
        return Some(ParsedAsset {
            backend: "cpu".into(),
            cuda: None,
            instr: instr.into(),
        });
    }
    if head == "vulkan" {
        return Some(ParsedAsset {
            backend: "vulkan".into(),
            cuda: None,
            instr: instr.into(),
        });
    }
    if let Some(version) = head.strip_prefix("cuda-") {
        return Some(ParsedAsset {
            backend: "cuda".into(),
            cuda: Some(version.to_string()),
            instr: instr.into(),
        });
    }
    None
}

/// Keep only curated, platform-relevant builds (generic x64 AVX2/AVX-512 and macOS arm64),
/// attach CUDA runtime packages, filter out CUDA newer than the installed driver, and mark the
/// recommended build for this machine.
fn curate_assets(raw: &[GhAsset], hw: &HardwareInfo) -> Vec<EngineAsset> {
    let mut by_name: HashMap<&str, &GhAsset> = HashMap::new();
    for a in raw {
        by_name.insert(a.name.as_str(), a);
    }
    let driver = hw.cuda_driver.as_deref().and_then(parse_version);
    let mut out = Vec::new();
    for a in raw {
        let name = a.name.as_str();
        if !name.starts_with("ik_llama-") || !name.ends_with(".zip") || name.contains("cudart") {
            continue;
        }
        let Some(parsed) = parse_platform_asset(name, hw) else {
            continue;
        };
        if parsed.backend == "cuda" {
            let Some(cuda) = parsed.cuda.as_deref() else {
                continue;
            };
            let Some(cv) = parse_version(cuda) else {
                continue;
            };
            let Some(driver_v) = driver else { continue };
            if cv > driver_v {
                continue;
            }
            if hw.gpu.is_none() {
                continue;
            }
        }
        let runtime = if parsed.backend == "cuda" {
            let rt_name = name.replacen("ik_llama-", "ik_llama-cudart-", 1);
            by_name
                .get(rt_name.as_str())
                .map(|rt| (rt_name, (*rt).clone()))
        } else {
            None
        };
        let instr_label = match parsed.instr.as_str() {
            "avx512" => "AVX-512",
            "avx2" => "AVX2",
            "arm64" => "",
            other => other,
        };
        let backend_label = match parsed.backend.as_str() {
            "cpu" if hw.os == "macos" => "Intel".to_string(),
            "cpu" => "CPU".to_string(),
            "cuda" => format!("CUDA {}", parsed.cuda.as_deref().unwrap_or("")),
            "vulkan" => "Vulkan".to_string(),
            "metal" => "Apple Silicon".to_string(),
            other => other.to_string(),
        };
        let label = if instr_label.is_empty() {
            backend_label
        } else {
            format!("{backend_label} · {instr_label}")
        };
        let (runtime_name, runtime_url, runtime_size) = match runtime {
            Some((rn, rt)) if !rt.browser_download_url.is_empty() => {
                (Some(rn), Some(rt.browser_download_url.clone()), rt.size)
            }
            _ => (None, None, 0),
        };
        out.push(EngineAsset {
            name: name.to_string(),
            url: a.browser_download_url.clone(),
            size: a.size,
            runtime_name,
            runtime_url,
            runtime_size,
            label,
            backend: parsed.backend,
            instr: parsed.instr,
            recommended: false,
        });
    }

    // Choose the recommended variant for this machine.
    let prefer_instr = if hw.os == "macos" && hw.arch == "aarch64" {
        "arm64"
    } else if hw.avx512 {
        "avx512"
    } else {
        "avx2"
    };
    let cuda_version_of = |a: &EngineAsset| -> Option<(u32, u32)> {
        let rest = a.name.split_once("-cuda-")?.1;
        let version = rest.split_once("-x64-").map(|(v, _)| v)?;
        parse_version(version)
    };
    let best_cuda_version = out
        .iter()
        .filter(|a| a.backend == "cuda")
        .filter_map(&cuda_version_of)
        .max();
    let preferred_backend = if best_cuda_version.is_some() {
        Some("cuda")
    } else if out.iter().any(|a| a.backend == "cpu") {
        Some("cpu")
    } else if out.iter().any(|a| a.backend == "metal") {
        Some("metal")
    } else {
        None
    };
    if let Some(backend) = preferred_backend {
        let idx = if backend == "cuda" {
            let best = best_cuda_version;
            out.iter()
                .position(|a| {
                    a.backend == "cuda" && a.instr == prefer_instr && cuda_version_of(a) == best
                })
                .or_else(|| {
                    out.iter().position(|a| {
                        a.backend == "cuda" && a.instr == "avx2" && cuda_version_of(a) == best
                    })
                })
                .or_else(|| {
                    out.iter()
                        .position(|a| a.backend == "cuda" && cuda_version_of(a) == best)
                })
        } else {
            out.iter()
                .position(|a| a.backend == backend && a.instr == prefer_instr)
                .or_else(|| {
                    out.iter()
                        .position(|a| a.backend == backend && a.instr == "avx2")
                })
                .or_else(|| out.iter().position(|a| a.backend == backend))
        };
        if let Some(i) = idx {
            out[i].recommended = true;
        }
    }

    let backend_rank = |a: &EngineAsset| match a.backend.as_str() {
        "cuda" => 0,
        "metal" => 0,
        "cpu" => 1,
        "vulkan" => 2,
        _ => 3,
    };
    let instr_rank = |a: &EngineAsset| match a.instr.as_str() {
        "avx512" => 0,
        "arm64" => 0,
        "avx2" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| backend_rank(a).cmp(&backend_rank(b)))
            .then_with(|| instr_rank(a).cmp(&instr_rank(b)))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

// ── Local paths and extraction ──────────────────────────────────────────────

/// Root folder for downloaded engine builds.
///
/// Normally this is `<папка запуска/приложения>/ik-llama.cpp`. When
/// `IK_LLAMA_UI_DATA_DIR` is set (portable/test runs), the engine stays inside
/// that data directory as before.
pub fn engine_root() -> PathBuf {
    if let Some(dir) = crate::config::data_dir_override() {
        return dir.join("engine");
    }
    crate::config::runtime_base_dir().join("ik-llama.cpp")
}

/// Legacy location used by older versions: `<data_dir>/engine`.
pub fn legacy_engine_root() -> PathBuf {
    crate::config::data_dir().join("engine")
}

/// Move an engine installed under the old `<data_dir>/engine` tree into `engine_root()`
/// and update the configured path. Returns `true` when the config was changed.
pub fn migrate_legacy_engine(cfg: &mut crate::config::AppConfig) -> bool {
    let old_root = legacy_engine_root();
    let new_root = engine_root();
    if old_root == new_root {
        return false;
    }
    let mut changed = false;
    if old_root.is_dir() && find_server_binary(&new_root).is_none() {
        let _ = crate::config::move_dir(&old_root, &new_root);
    }
    let configured = Path::new(cfg.engine_path.trim());
    if let Ok(rel) = configured.strip_prefix(&old_root) {
        let mapped = new_root.join(rel);
        if mapped.is_file() {
            let mapped = mapped.to_string_lossy().into_owned();
            if mapped != cfg.engine_path {
                cfg.engine_path = mapped;
                changed = true;
            }
        }
    }
    changed
}

pub fn downloads_dir() -> PathBuf {
    engine_root().join("downloads")
}

fn sanitize_component(part: &str) -> String {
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
    if clean.is_empty() {
        "engine".into()
    } else {
        clean.to_string()
    }
}

pub fn target_dir(tag: &str, asset_name: &str) -> PathBuf {
    let variant = asset_name.trim_end_matches(".zip");
    engine_root()
        .join(sanitize_component(tag))
        .join(sanitize_component(variant))
}

/// Find \`llama-server(.exe)\` anywhere inside an extracted engine directory.
pub fn find_server_binary(dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: u8) -> Option<PathBuf> {
        if depth == 0 || !dir.is_dir() {
            return None;
        }
        let mut subdirs = Vec::new();
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if name == "llama-server" || name == "llama-server.exe" {
                    return Some(path);
                }
            } else if path.is_dir() {
                subdirs.push(path);
            }
        }
        subdirs.sort();
        for sub in subdirs {
            if let Some(found) = walk(&sub, depth - 1) {
                return Some(found);
            }
        }
        None
    }
    walk(dir, 5)
}

/// Extract a zip archive into \`dest_dir\`, rejecting path traversal and reporting progress.
fn extract_zip(
    zip_path: &Path,
    dest_dir: &Path,
    phase: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(InstallMsg),
) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Не удалось открыть архив {}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Не удалось прочитать архив {}: {e}", zip_path.display()))?;
    let total: u64 = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.size()))
        .sum();
    let mut done = 0u64;
    emit(InstallMsg::Progress {
        phase: phase.to_string(),
        downloaded: 0,
        total,
        speed_bps: 0.0,
    });
    let mut last_emit = Instant::now();
    for i in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err("__cancelled__".into());
        }
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(e) => return Err(format!("Ошибка в архиве {}: {e}", zip_path.display())),
        };
        let Some(rel) = entry.enclosed_name() else {
            // Skip unsafe paths such as ../...
            continue;
        };
        let out_path = dest_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Не удалось создать папку {}: {e}", out_path.display()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
        }
        let mut out = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&out_path)
            .map_err(|e| format!("Не удалось создать файл {}: {e}", out_path.display()))?;
        let mut buf = vec![0u8; 128 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("__cancelled__".into());
            }
            let n = entry
                .read(&mut buf)
                .map_err(|e| format!("Ошибка чтения {}: {e}", zip_path.display()))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Ошибка записи {}: {e}", out_path.display()))?;
            done += n as u64;
            if last_emit.elapsed() >= Duration::from_millis(120) {
                emit(InstallMsg::Progress {
                    phase: phase.to_string(),
                    downloaded: done,
                    total: total.max(done),
                    speed_bps: 0.0,
                });
                last_emit = Instant::now();
            }
        }
        let _ = out.flush();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = entry.unix_mode() {
                if mode & 0o111 != 0 {
                    let _ =
                        std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o755));
                }
            }
        }
    }
    emit(InstallMsg::Progress {
        phase: phase.to_string(),
        downloaded: done,
        total: total.max(done),
        speed_bps: 0.0,
    });
    Ok(())
}

// ── Download + install worker ───────────────────────────────────────────────

fn download_to_zip(
    url: &str,
    filename: &str,
    expected_size: u64,
    cancel: &AtomicBool,
    phase: &str,
    base_done: u64,
    combined_total: u64,
    emit: &mut dyn FnMut(InstallMsg),
) -> Result<PathBuf, String> {
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать папку {}: {e}", dir.display()))?;
    let final_path = dir.join(sanitize_component(filename));
    let done = base_done;
    emit(InstallMsg::Progress {
        phase: phase.to_string(),
        downloaded: done,
        total: combined_total,
        speed_bps: 0.0,
    });
    let mut result_path: Option<PathBuf> = None;
    let mut error: Option<String> = None;
    let mut cancelled = false;
    // Reuse an already downloaded archive of the expected size (for example after a failed
    // extraction) without touching the network.
    let already_ok = expected_size > 0
        && std::fs::metadata(&final_path)
            .map(|m| m.len() == expected_size)
            .unwrap_or(false);
    if already_ok {
        emit(InstallMsg::Progress {
            phase: phase.to_string(),
            downloaded: base_done.saturating_add(expected_size).min(combined_total),
            total: combined_total,
            speed_bps: 0.0,
        });
        return Ok(final_path);
    }
    let mut emit_dl = |msg: DownloadMsg| match msg {
        DownloadMsg::Progress {
            downloaded,
            total,
            speed_bps,
        } => {
            let shown_total = if combined_total > 0 {
                combined_total
            } else {
                total
            };
            emit(InstallMsg::Progress {
                phase: phase.to_string(),
                downloaded: base_done.saturating_add(downloaded).min(shown_total),
                total: shown_total,
                speed_bps,
            });
        }
        DownloadMsg::Done { path } => result_path = Some(path),
        DownloadMsg::Cancelled { .. } => cancelled = true,
        DownloadMsg::Failed { error: e } => error = Some(e),
    };
    hf::download_generic(
        url,
        &sanitize_component(filename),
        &dir,
        expected_size,
        cancel,
        &mut emit_dl,
    );
    if cancelled || cancel.load(Ordering::Relaxed) {
        return Err("__cancelled__".into());
    }
    if let Some(e) = error {
        return Err(e);
    }
    result_path.ok_or_else(|| "Загрузка завершилась без сохранения файла".to_string())
}

/// Download and unpack the selected engine build into the local engine directory. Messages are
/// emitted from the calling thread; this is meant to run on a worker thread.
pub fn install_engine(
    tag: &str,
    asset: &EngineAsset,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(InstallMsg),
) {
    let combined_total = asset.total_download();
    let main_phase = "Скачивание движка";
    let main_url = if asset.url.is_empty() {
        // Fallback constructed from the known asset naming scheme.
        format!("{RELEASES_URL}/download/{tag}/{}", asset.name)
    } else {
        asset.url.clone()
    };
    let main_zip = match download_to_zip(
        &main_url,
        &asset.name,
        asset.size,
        cancel,
        main_phase,
        0,
        combined_total,
        emit,
    ) {
        Ok(p) => p,
        Err(e) if e == "__cancelled__" => {
            emit(InstallMsg::Cancelled);
            return;
        }
        Err(e) => {
            emit(InstallMsg::Failed(e));
            return;
        }
    };
    let mut runtime_zip: Option<PathBuf> = None;
    let mut base = asset.size;
    if let (Some(rt_url), Some(rt_name)) = (&asset.runtime_url, &asset.runtime_name) {
        match download_to_zip(
            rt_url,
            rt_name,
            asset.runtime_size,
            cancel,
            "Скачивание CUDA-библиотек",
            base,
            combined_total,
            emit,
        ) {
            Ok(p) => {
                runtime_zip = Some(p);
                base = base.saturating_add(asset.runtime_size);
            }
            Err(e) if e == "__cancelled__" => {
                emit(InstallMsg::Cancelled);
                return;
            }
            Err(e) => {
                emit(InstallMsg::Failed(e));
                return;
            }
        }
    }
    let _ = base;

    let dest = target_dir(tag, &asset.name);
    if dest.exists() {
        if let Err(e) = std::fs::remove_dir_all(&dest) {
            emit(InstallMsg::Failed(format!(
                "Не удалось очистить папку {}: {e}",
                dest.display()
            )));
            return;
        }
    }
    if let Err(e) = std::fs::create_dir_all(&dest) {
        emit(InstallMsg::Failed(format!(
            "Не удалось создать папку {}: {e}",
            dest.display()
        )));
        return;
    }
    if let Err(e) = extract_zip(&main_zip, &dest, "Распаковка движка", cancel, emit)
    {
        emit(if e == "__cancelled__" {
            InstallMsg::Cancelled
        } else {
            InstallMsg::Failed(e)
        });
        return;
    }
    if let Some(rt) = &runtime_zip {
        if let Err(e) = extract_zip(rt, &dest, "Распаковка CUDA-библиотек", cancel, emit)
        {
            emit(if e == "__cancelled__" {
                InstallMsg::Cancelled
            } else {
                InstallMsg::Failed(e)
            });
            return;
        }
    }
    match find_server_binary(&dest) {
        Some(path) => emit(InstallMsg::Done {
            tag: tag.to_string(),
            asset: asset.name.clone(),
            path,
        }),
        None => emit(InstallMsg::Failed(format!(
            "В распакованной сборке не найден llama-server ({})",
            dest.display()
        ))),
    }
}

/// Build number from a release tag such as \`main-b5849-7718388\` (\`b5849\` -> 5849).
pub fn build_from_tag(tag: &str) -> Option<u32> {
    for part in tag.split('-') {
        if let Some(num) = part.strip_prefix('b') {
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                return num.parse().ok();
            }
        }
    }
    None
}

/// Build number parsed from \`llama-server --version\` output ("version: 5136 (abc)" or
/// "build: 5136").
pub fn build_from_version(version: &str) -> Option<u32> {
    let lower = version.to_lowercase();
    for key in ["version:", "build:", "version ", "build "] {
        if let Some(pos) = lower.find(key) {
            let rest = lower[pos + key.len()..].trim_start();
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                // Skip separators and try again right after the keyword.
                let rest = rest.trim_start_matches(|c: char| !c.is_ascii_digit());
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = digits.parse() {
                    return Some(n);
                }
            } else if let Ok(n) = digits.parse() {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, size: u64) -> GhAsset {
        GhAsset {
            name: name.to_string(),
            size,
            browser_download_url: format!("https://example.invalid/{name}"),
        }
    }

    fn sample_assets() -> Vec<GhAsset> {
        let names = [
            "ik_llama-main-b5849-7718388-bin-macos-arm64.zip",
            "ik_llama-main-b5849-7718388-bin-macos-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-macos-x64-avx512.zip",
            "ik_llama-main-b5849-7718388-bin-ubuntu-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-ubuntu-x64-avx512.zip",
            "ik_llama-main-b5849-7718388-bin-ubuntu-vulkan-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-ubuntu-cuda-12.8-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-ubuntu-cuda-13.3-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-win-cpu-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-win-cpu-x64-avx512.zip",
            "ik_llama-main-b5849-7718388-bin-win-cpu-x64-avx512_vnni.zip",
            "ik_llama-main-b5849-7718388-bin-win-cpu-znver4-avx512_vnni_vbmi_bf16.zip",
            "ik_llama-main-b5849-7718388-bin-win-cuda-12.8-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-win-cuda-12.8-x64-avx512.zip",
            "ik_llama-main-b5849-7718388-bin-win-cuda-13.3-x64-avx2.zip",
            "ik_llama-main-b5849-7718388-bin-win-cuda-13.3-x64-avx512.zip",
            "ik_llama-cudart-main-b5849-7718388-bin-win-cuda-12.8-x64-avx2.zip",
            "ik_llama-cudart-main-b5849-7718388-bin-win-cuda-12.8-x64-avx512.zip",
            "ik_llama-cudart-main-b5849-7718388-bin-win-cuda-13.3-x64-avx2.zip",
            "ik_llama-cudart-main-b5849-7718388-bin-win-cuda-13.3-x64-avx512.zip",
        ];
        names
            .iter()
            .enumerate()
            .map(|(i, n)| raw(n, (i as u64 + 1) * 1000))
            .collect()
    }

    #[test]
    fn parses_cuda_driver_from_nvidia_smi() {
        let text = "| NVIDIA-SMI 596.36 Driver Version: 596.36 CUDA Version: 13.2 |";
        assert_eq!(parse_cuda_driver(text).as_deref(), Some("13.2"));
        assert_eq!(parse_cuda_driver("no banner"), None);
    }

    #[test]
    fn curates_windows_cuda_variants_for_driver_13_2_avx2() {
        let hw = HardwareInfo {
            os: "windows".into(),
            arch: "x86_64".into(),
            avx512: false,
            avx2: true,
            gpu: Some("NVIDIA GeForce RTX 3050".into()),
            cuda_driver: Some("13.2".into()),
        };
        let assets = curate_assets(&sample_assets(), &hw);
        let labels: Vec<_> = assets.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "CUDA 12.8 · AVX2",
                "CUDA 12.8 · AVX-512",
                "CPU · AVX-512",
                "CPU · AVX2",
            ]
        );
        let rec = &assets[0];
        assert!(rec.recommended);
        assert_eq!(
            rec.name,
            "ik_llama-main-b5849-7718388-bin-win-cuda-12.8-x64-avx2.zip"
        );
        assert_eq!(
            rec.runtime_url.as_deref(),
            Some(
                "https://example.invalid/ik_llama-cudart-main-b5849-7718388-bin-win-cuda-12.8-x64-avx2.zip"
            )
        );
        assert!(rec.runtime_size > 0);
        // CUDA 13.3 is newer than the driver and must be hidden.
        assert!(assets.iter().all(|a| !a.name.contains("cuda-13.3")));
        // Specialized micro-architecture builds are filtered out.
        assert!(
            assets
                .iter()
                .all(|a| !a.name.contains("znver") && !a.name.contains("vnni"))
        );
    }

    #[test]
    fn curates_cpu_only_without_nvidia() {
        let hw = HardwareInfo {
            os: "windows".into(),
            arch: "x86_64".into(),
            avx512: true,
            avx2: true,
            gpu: None,
            cuda_driver: None,
        };
        let assets = curate_assets(&sample_assets(), &hw);
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].label, "CPU · AVX-512");
        assert!(assets[0].recommended);
        assert!(assets[0].runtime_url.is_none());
        assert_eq!(assets[1].label, "CPU · AVX2");
    }

    #[test]
    fn curates_macos_arm64() {
        let hw = HardwareInfo {
            os: "macos".into(),
            arch: "aarch64".into(),
            avx512: false,
            avx2: false,
            gpu: None,
            cuda_driver: None,
        };
        let assets = curate_assets(&sample_assets(), &hw);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].label, "Apple Silicon");
        assert!(assets[0].recommended);
    }

    #[test]
    fn parses_build_numbers() {
        assert_eq!(build_from_tag("main-b5849-7718388"), Some(5849));
        assert_eq!(build_from_version("version: 5136 (abc123)"), Some(5136));
        assert_eq!(
            build_from_version("build: 4423, built with clang"),
            Some(4423)
        );
        assert_eq!(build_from_version("no info"), None);
    }

    #[test]
    #[ignore = "requires network access to api.github.com"]
    fn live_fetch_latest_release_has_curated_assets() {
        let release = fetch_latest_release().expect("latest release");
        assert!(release.tag.starts_with("main-b"), "tag: {}", release.tag);
        assert!(!release.assets.is_empty());
        assert!(release.recommended().is_some());
        for a in &release.assets {
            assert!(a.name.starts_with("ik_llama-"));
            assert!(!a.name.contains("cudart"));
            if a.backend == "cuda" {
                assert!(
                    a.runtime_url.is_some(),
                    "cuda build without runtime: {}",
                    a.name
                );
            }
        }
    }

    #[test]
    #[ignore = "requires network access; downloads a ~53 MB CPU build into IK_LLAMA_UI_DATA_DIR"]
    fn live_install_cpu_build_end_to_end() {
        let release = fetch_latest_release().expect("latest release");
        let asset = release
            .assets
            .iter()
            .find(|a| a.backend == "cpu" && a.instr == "avx2")
            .or_else(|| release.assets.iter().find(|a| a.backend == "cpu"))
            .expect("cpu asset");
        let cancel = AtomicBool::new(false);
        let mut done_path: Option<PathBuf> = None;
        let mut error: Option<String> = None;
        let mut saw_progress = false;
        install_engine(&release.tag, asset, &cancel, &mut |msg| match msg {
            InstallMsg::Progress { .. } => saw_progress = true,
            InstallMsg::Done { path, .. } => done_path = Some(path),
            InstallMsg::Failed(e) => error = Some(e),
            InstallMsg::Cancelled => error = Some("cancelled".into()),
        });
        assert!(error.is_none(), "install failed: {error:?}");
        assert!(saw_progress);
        let path = done_path.expect("installed path");
        assert!(path.is_file(), "missing {}", path.display());
        let check = crate::engine::check_engine(&path.to_string_lossy());
        assert!(check.exists);
        assert!(
            check.version.is_some(),
            "engine --version produced no version: {:?}",
            check.detail
        );
        let root = engine_root();
        if root.starts_with(std::env::temp_dir()) {
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn extracts_zip_and_finds_server() {
        // Build a tiny zip in memory using the zip crate writer.
        let dir =
            std::env::temp_dir().join(format!("ik_llama_ui_engine_extract_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("sample.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("bin/llama-server.exe", opts).unwrap();
            writer.write_all(b"fake server").unwrap();
            writer.start_file("bin/llama.dll", opts).unwrap();
            writer.write_all(b"fake dll").unwrap();
            writer.finish().unwrap();
        }
        let dest = dir.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        let cancel = AtomicBool::new(false);
        let mut msgs = Vec::new();
        extract_zip(&zip_path, &dest, "test", &cancel, &mut |m| msgs.push(m)).expect("extract ok");
        let server = find_server_binary(&dest).expect("server binary");
        assert!(
            server.ends_with("bin/llama-server.exe") || server.ends_with("bin\\llama-server.exe")
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, InstallMsg::Progress { .. }))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
