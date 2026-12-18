//! Hugging Face model search, GGUF file listing and a resumable streaming downloader.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::gguf;

const USER_AGENT: &str = "ik-llama-ui/0.1 (Rune; Rust)";

#[derive(Clone, Debug, Deserialize)]
pub struct HfSibling {
    pub rfilename: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub lfs: Option<HfLfs>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct HfLfs {
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct HfModel {
    pub id: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default)]
    pub pipeline_tag: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub gated: serde_json::Value,
}

impl HfModel {
    pub fn is_gated(&self) -> bool {
        match &self.gated {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::String(s) => !s.is_empty() && s != "false",
            _ => false,
        }
    }

    pub fn author(&self) -> &str {
        self.id.split('/').next().unwrap_or(&self.id)
    }

    pub fn repo_name(&self) -> &str {
        self.id.rsplit('/').next().unwrap_or(&self.id)
    }

    /// True when the repository looks like a Mixture-of-Experts model (tag, name, or tag
    /// suggesting an active-parameter suffix like A3B/A22B).
    pub fn is_moe(&self) -> bool {
        let id_lower = self.id.to_lowercase();
        let tags_lower: Vec<String> = self.tags.iter().map(|t| t.to_lowercase()).collect();
        tags_lower
            .iter()
            .any(|t| t == "moe" || t.contains("a3b") || t.contains("a22b") || t.contains("mixture"))
            || id_lower.contains("moe")
            || id_lower.contains("-a3b")
            || id_lower.contains("a22b")
            || id_lower.contains("-a2b")
            || id_lower.contains("-a4b")
            || id_lower.contains("mixtral")
    }

    /// A few short, useful tags for the result card.
    pub fn badges(&self) -> Vec<String> {
        let mut out = Vec::new();
        let tags_lower: Vec<String> = self.tags.iter().map(|t| t.to_lowercase()).collect();
        if self.is_gated() {
            out.push("gated".into());
        }
        if self.pipeline_tag.as_deref() == Some("image-text-to-text")
            || tags_lower
                .iter()
                .any(|t| t == "vision" || t == "multimodal" || t == "image-text-to-text")
        {
            out.push("vision".into());
        }
        let id_lower = self.id.to_lowercase();
        if self.is_moe() {
            out.push("MoE".into());
        }
        if id_lower.contains("thinking")
            || tags_lower.iter().any(|t| t == "reasoning")
            || id_lower.contains("r1")
        {
            out.push("reasoning".into());
        }
        if tags_lower.iter().any(|t| t == "imatrix") {
            out.push("imatrix".into());
        }
        if tags_lower
            .iter()
            .any(|t| t == "uncensored" || t == "abliterated")
        {
            out.push("uncensored".into());
        }
        out.truncate(3);
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HfFile {
    pub filename: String,
    pub size: u64,
    pub quant: String,
    pub is_mmproj: bool,
}

impl HfFile {
    pub fn display_size(&self) -> String {
        if self.size > 0 {
            gguf::format_bytes(self.size)
        } else {
            "размер неизвестен".into()
        }
    }
}

fn status_message(code: u16, repo: Option<&str>) -> String {
    match code {
        401 | 403 if repo.is_some() => {
            "Hugging Face отклонил запрос (нужен токен доступа или доступ к репозиторию закрыт)"
                .to_string()
        }
        401 | 403 => "Сервер отклонил запрос (HTTP 403). Попробуйте позже".to_string(),
        404 => match repo {
            Some(r) => format!("Репозиторий {r} не найден"),
            None => "Ресурс не найден (HTTP 404)".to_string(),
        },
        429 => {
            "Сервер временно ограничил частоту запросов (429). Попробуйте чуть позже".to_string()
        }
        500..=599 if repo.is_some() => {
            format!("Ошибка на стороне Hugging Face ({code}). Попробуйте ещё раз")
        }
        500..=599 => format!("Ошибка на стороне сервера ({code}). Попробуйте ещё раз"),
        _ => format!("Сервер вернул HTTP {code}"),
    }
}

fn get_text(url: &str, token: &str, timeout_secs: u64) -> Result<String, String> {
    get_text_for(url, token, timeout_secs, None)
}

fn get_text_for(
    url: &str,
    token: &str,
    timeout_secs: u64,
    repo: Option<&str>,
) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(timeout_secs))
        .timeout_write(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build();
    let mut req = agent.get(url).set("Accept", "application/json");
    if !token.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", token.trim()));
    }
    match req.call() {
        Ok(resp) => resp
            .into_string()
            .map_err(|e| format!("Не удалось прочитать ответ Hugging Face: {e}")),
        Err(ureq::Error::Status(code, _)) => Err(status_message(code, repo)),
        Err(ureq::Error::Transport(t)) => Err(format!("Нет связи с Hugging Face: {t}")),
    }
}

fn encode_repo_path(repo: &str) -> String {
    repo.split('/')
        .filter(|s| !s.is_empty())
        .map(|part| urlencoding::encode(part).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn valid_repo_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Recognise a Hugging Face repository reference pasted into the search box: a full
/// `https://huggingface.co/org/repo...` link, a short `hf.co/org/repo` link, or a plain
/// `org/repo` id. Returns the canonical `org/repo` id.
pub fn parse_repo_reference(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    let is_repo_url = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("huggingface.co/")
        || lower.starts_with("www.huggingface.co/")
        || lower.starts_with("hf.co/")
        || lower.contains("://huggingface.co/");
    let rest = if let Some(idx) = lower.find("huggingface.co/") {
        &s[idx + "huggingface.co/".len()..]
    } else if let Some(idx) = lower.find("hf.co/") {
        &s[idx + "hf.co/".len()..]
    } else if is_repo_url {
        return None;
    } else {
        s
    };
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let parts: Vec<String> = rest
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| {
            urlencoding::decode(p)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| p.to_string())
        })
        .collect();
    if is_repo_url && parts.len() < 2 {
        return None;
    }
    if parts.len() < 2 || s.contains(char::is_whitespace) {
        return None;
    }
    let org = &parts[0];
    let name = &parts[1];
    if !valid_repo_part(org) || !valid_repo_part(name) {
        return None;
    }
    Some(format!("{org}/{name}"))
}

/// Fetch metadata for one Hugging Face model repository.
pub fn fetch_model(repo: &str, token: &str) -> Result<HfModel, String> {
    let url = format!(
        "https://huggingface.co/api/models/{}",
        encode_repo_path(repo)
    );
    let text = get_text_for(&url, token, 25, Some(repo))?;
    let model: HfModel = serde_json::from_str(&text)
        .map_err(|e| format!("Неожиданный ответ Hugging Face: {e}"))?;
    if model.id.is_empty() {
        return Err(format!("Репозиторий {repo} не найден"));
    }
    Ok(model)
}

/// Search GGUF repositories on Hugging Face, sorted by downloads. An empty query returns the
/// most popular GGUF repositories. A full repository URL or `org/repo` id resolves directly
/// to that repository.
pub fn search_models(query: &str, limit: usize, token: &str) -> Result<Vec<HfModel>, String> {
    let q = query.trim();
    if let Some(repo) = parse_repo_reference(q) {
        return fetch_model(&repo, token).map(|m| vec![m]);
    }
    let mut url = format!(
        "https://huggingface.co/api/models?filter=gguf&sort=downloads&direction=-1&limit={}&full=true",
        limit.clamp(1, 50)
    );
    if !q.is_empty() {
        url.push_str("&search=");
        url.push_str(&urlencoding::encode(q));
    }
    let text = get_text(&url, token, 25)?;
    let mut models: Vec<HfModel> =
        serde_json::from_str(&text).map_err(|e| format!("Неожиданный ответ Hugging Face: {e}"))?;
    models.retain(|m| !m.id.is_empty());
    Ok(models)
}

#[derive(Deserialize)]
struct RepoInfo {
    #[serde(default)]
    siblings: Vec<HfSibling>,
}

/// Fit information for one Hugging Face repository: the smallest GGUF variant's total size and,
/// when its header could be fetched cheaply, the KV-cache shape of that variant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoFit {
    pub size_bytes: u64,
    pub kv: Option<gguf::KvCacheInfo>,
}

/// List GGUF files in a repository, main weights first (smallest first) and mmproj last.
pub fn fetch_files(repo: &str, token: &str) -> Result<Vec<HfFile>, String> {
    let url = format!(
        "https://huggingface.co/api/models/{}?blobs=true",
        encode_repo_path(repo)
    );
    let text = get_text_for(&url, token, 25, Some(repo))?;
    let info: RepoInfo =
        serde_json::from_str(&text).map_err(|e| format!("Неожиданный ответ Hugging Face: {e}"))?;
    Ok(files_from_info(info))
}

fn files_from_info(info: RepoInfo) -> Vec<HfFile> {
    let mut files = Vec::new();
    for sib in info.siblings {
        let lower = sib.rfilename.to_lowercase();
        if !lower.ends_with(".gguf") {
            continue;
        }
        let size = sib
            .lfs
            .as_ref()
            .and_then(|l| l.size)
            .or(sib.size)
            .unwrap_or(0);
        let is_mmproj = lower.contains("mmproj") || lower.contains("projector");
        let quant = if is_mmproj {
            "mmproj".to_string()
        } else {
            gguf::quant_from_filename(&sib.rfilename).unwrap_or_else(|| "GGUF".to_string())
        };
        files.push(HfFile {
            filename: sib.rfilename,
            size,
            quant,
            is_mmproj,
        });
    }
    files.sort_by(|a, b| {
        a.is_mmproj
            .cmp(&b.is_mmproj)
            .then_with(|| a.size.cmp(&b.size))
            .then_with(|| a.filename.cmp(&b.filename))
    });
    files
}


/// Group key for a GGUF variant: shards of the same quant share one key, other files keep
/// their own key. Paths are normalised to lower case for case-insensitive grouping.
fn gguf_group_key(filename: &str) -> String {
    let path = filename.replace('\\', "/").to_lowercase();
    let stem = path.strip_suffix(".gguf").unwrap_or(&path);
    let (dir, name) = match stem.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), stem),
    };
    let parts: Vec<&str> = name.split('-').collect();
    if parts.len() >= 4 {
        let n = parts.len();
        let idx = parts[n - 3].parse::<u32>().ok();
        let total = parts[n - 1].parse::<u32>().ok();
        if parts[n - 2] == "of"
            && let (Some(idx), Some(total)) = (idx, total)
            && total > 1
            && idx >= 1
            && idx <= total
        {
            return format!("{dir}{}", parts[..n - 3].join("-"));
        }
    }
    format!("{dir}{name}")
}

/// GGUF files that are auxiliary artifacts rather than the main model weights: imatrix
/// calibration files, MTP/NextN heads, draft models and similar helpers. They must not be used
/// to decide whether a repository fits the PC.
fn is_auxiliary_gguf(filename: &str) -> bool {
    let lower = filename.replace('\\', "/").to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    lower.contains("imatrix")
        || lower.contains("mmproj")
        || lower.contains("projector")
        || lower.contains("nextn")
        || lower.starts_with("mtp/")
        || lower.contains("/mtp/")
        || name.starts_with("mtp-")
        || name.starts_with("mtp_")
        || lower.starts_with("draft/")
        || name.starts_with("draft-")
        || name.starts_with("draft_")
}

/// Smallest total size of a GGUF variant in a file list. Shards of one variant are summed
/// together; mmproj projectors and auxiliary files are ignored.
#[cfg(test)]
pub fn repo_min_gguf_size(files: &[HfFile]) -> Option<u64> {
    let mut groups: BTreeMap<String, (u64, bool)> = BTreeMap::new();
    for f in files
        .iter()
        .filter(|f| !f.is_mmproj && !is_auxiliary_gguf(&f.filename))
    {
        let key = gguf_group_key(&f.filename);
        let entry = groups.entry(key).or_insert((0, false));
        if f.size == 0 {
            entry.1 = true;
        } else {
            entry.0 = entry.0.saturating_add(f.size);
        }
    }
    groups
        .into_values()
        .filter(|(size, unknown)| !unknown && *size > 0)
        .map(|(size, _)| size)
        .min()
}

/// Smallest complete GGUF variant in a file list: its total shard size and the first file to
/// inspect (the first shard, when the variant is split).
fn smallest_variant(files: &[HfFile]) -> Option<(String, u64)> {
    let mut groups: BTreeMap<String, (u64, bool, Option<String>)> = BTreeMap::new();
    for f in files
        .iter()
        .filter(|f| !f.is_mmproj && !is_auxiliary_gguf(&f.filename))
    {
        let key = gguf_group_key(&f.filename);
        let entry = groups.entry(key).or_insert((0, false, None));
        if f.size == 0 {
            entry.1 = true;
        } else {
            entry.0 = entry.0.saturating_add(f.size);
        }
        let lower = f.filename.to_lowercase();
        let is_first = lower.contains("-00001-of-");
        let current_is_first = entry
            .2
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains("-00001-of-"));
        if entry.2.is_none() || (is_first && !current_is_first) {
            entry.2 = Some(f.filename.clone());
        }
    }
    groups
        .into_values()
        .filter(|(size, unknown, _)| !unknown && *size > 0)
        .min_by_key(|(size, _, _)| *size)
        .and_then(|(size, _, first)| first.map(|name| (name, size)))
}

/// Fetch a bounded prefix of a remote file (the GGUF header is all we need).
fn fetch_prefix(url: &str, end_byte: u64, token: &str) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(15))
        .timeout_write(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build();
    let mut req = agent
        .get(url)
        .set("Range", &format!("bytes=0-{end_byte}"));
    if !token.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", token.trim()));
    }
    let resp = match req.call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, _)) => return Err(status_message(code, None)),
        Err(ureq::Error::Transport(t)) => return Err(format!("Нет связи с Hugging Face: {t}")),
    };
    let mut buf = Vec::new();
    resp.into_reader()
        .take(end_byte.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("Не удалось прочитать заголовок модели: {e}"))?;
    Ok(buf)
}

/// Fetch fit information for a repository: fetch the file list, then probe the smallest
/// variant's GGUF header with small Range requests to estimate its KV cache. If the header
/// cannot be parsed, returns size-only information so the UI can still fall back to it.
pub fn fetch_repo_fit(repo: &str, token: &str) -> Result<RepoFit, String> {
    let files = fetch_files(repo, token)?;
    let Some((filename, size_bytes)) = smallest_variant(&files) else {
        return Err("В репозитории нет GGUF-файлов".into());
    };
    let url = download_url(repo, &filename);
    let mut kv = None;
    // Architecture keys normally live in the first few kilobytes, before the tokenizer
    // arrays; larger prefixes are only fetched when the first probe was too short.
    for limit in [262_143u64, 4 * 1024 * 1024 - 1, 16 * 1024 * 1024 - 1] {
        let Ok(bytes) = fetch_prefix(&url, limit, token) else {
            break;
        };
        if let Some(meta) = gguf::parse_kv_meta_prefix(&bytes) {
            kv = Some(meta);
            break;
        }
        if (bytes.len() as u64) <= limit {
            break;
        }
    }
    Ok(RepoFit { size_bytes, kv })
}

pub fn download_url(repo: &str, filename: &str) -> String {
    format!(
        "https://huggingface.co/{}/resolve/main/{}?download=true",
        encode_repo_path(repo),
        urlencoding::encode(filename)
    )
}

/// Turn a repository-relative file name into a safe path under the destination directory.
pub fn safe_rel_path(filename: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in filename.split(['/', '\\']).filter(|s| !s.is_empty()) {
        let clean: String = part
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric()
                    || matches!(c, '.' | '_' | '-' | '+' | ' ' | '(' | ')' | '[' | ']')
                {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let clean = clean.trim_matches('.').trim();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }
        out.push(clean);
    }
    if out.as_os_str().is_empty() {
        out.push("model.gguf");
    }
    out
}

pub fn target_path(dest_dir: &Path, filename: &str) -> PathBuf {
    dest_dir.join(safe_rel_path(filename))
}

pub fn part_path(final_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", final_path.to_string_lossy()))
}

/// Parse the total size from a Content-Range header like "bytes 100-999/1000".
fn parse_content_range_total(value: &str) -> Option<u64> {
    let (_, total) = value.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

#[derive(Debug)]
pub enum DownloadMsg {
    Progress {
        downloaded: u64,
        total: u64,
        speed_bps: f64,
    },
    Done {
        path: PathBuf,
    },
    Cancelled {
        downloaded: u64,
    },
    Failed {
        error: String,
    },
}

/// Download one file to `dest_dir`, resuming a previous `.part` file when present.
/// Messages are emitted from the calling thread via `emit`; progress is throttled to ~6 Hz.
pub fn download_file(
    repo: &str,
    filename: &str,
    dest_dir: &Path,
    total_hint: u64,
    token: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(DownloadMsg),
) {
    let url = download_url(repo, filename);
    download_from_url(
        &url, repo, filename, dest_dir, total_hint, token, cancel, emit,
    );
}

/// Download any HTTP(S) file with resume support, reusing the same `.part` + Range logic and
/// generic (non-Hugging Face) error messages. Used for engine archives from GitHub.
pub fn download_generic(
    url: &str,
    filename: &str,
    dest_dir: &Path,
    total_hint: u64,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(DownloadMsg),
) {
    download_from_url(url, "", filename, dest_dir, total_hint, "", cancel, emit);
}

/// Core downloader with an injectable URL (the public wrapper builds the Hugging Face URL).
fn download_from_url(
    url: &str,
    repo: &str,
    filename: &str,
    dest_dir: &Path,
    total_hint: u64,
    token: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(DownloadMsg),
) {
    let final_path = target_path(dest_dir, filename);
    if let Some(parent) = final_path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        emit(DownloadMsg::Failed {
            error: format!("Не удалось создать папку {}: {e}", parent.display()),
        });
        return;
    }
    let part = part_path(&final_path);
    let mut existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if existing > 0 && total_hint > 0 && existing >= total_hint {
        // A previously finished .part is waiting for its final rename.
        match finish_file(&part, &final_path) {
            Ok(()) => emit(DownloadMsg::Done { path: final_path }),
            Err(e) => emit(DownloadMsg::Failed { error: e }),
        }
        return;
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(90))
        .timeout_write(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();
    let mut req = agent
        .get(url)
        .set("Accept", "*/*")
        .set("Accept-Encoding", "identity");
    if !token.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", token.trim()));
    }
    if existing > 0 {
        req = req.set("Range", &format!("bytes={existing}-"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(416, _)) if existing > 0 => {
            if total_hint == 0 || existing >= total_hint {
                match finish_file(&part, &final_path) {
                    Ok(()) => emit(DownloadMsg::Done { path: final_path }),
                    Err(e) => emit(DownloadMsg::Failed { error: e }),
                }
            } else {
                let _ = std::fs::remove_file(&part);
                emit(DownloadMsg::Failed { error: "Не удалось продолжить загрузку (сервер отклонил диапазон). Нажмите «Повторить».".into() });
            }
            return;
        }
        Err(ureq::Error::Status(code, _)) => {
            emit(DownloadMsg::Failed {
                error: status_message(code, (!repo.trim().is_empty()).then_some(repo)),
            });
            return;
        }
        Err(ureq::Error::Transport(t)) => {
            emit(DownloadMsg::Failed {
                error: format!("Сеть недоступна: {t}"),
            });
            return;
        }
    };

    let status = resp.status();
    let mut total = total_hint;
    if status == 206 {
        if let Some(cr) = resp
            .header("Content-Range")
            .and_then(parse_content_range_total)
        {
            total = cr;
        }
    } else {
        // Server ignored Range (or there was none): start from scratch.
        existing = 0;
        if let Some(len) = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            total = len;
        }
    }
    if total == 0 {
        if let Some(len) = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            total = existing.saturating_add(len);
        }
    }

    let mut file = match if existing > 0 {
        OpenOptions::new().create(true).append(true).open(&part)
    } else {
        File::create(&part)
    } {
        Ok(f) => f,
        Err(e) => {
            emit(DownloadMsg::Failed {
                error: format!("Не удалось открыть {}: {e}", part.display()),
            });
            return;
        }
    };

    let mut downloaded = existing;
    emit(DownloadMsg::Progress {
        downloaded,
        total,
        speed_bps: 0.0,
    });
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 256 * 1024];
    let mut last_emit = Instant::now();
    let mut last_bytes = downloaded;
    let mut last_err: Option<String> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = file.flush();
            emit(DownloadMsg::Cancelled { downloaded });
            return;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    emit(DownloadMsg::Failed {
                        error: format!("Ошибка записи на диск: {e}"),
                    });
                    return;
                }
                downloaded += n as u64;
                let elapsed = last_emit.elapsed();
                if elapsed >= Duration::from_millis(160) {
                    let secs = elapsed.as_secs_f64().max(0.001);
                    let speed = downloaded.saturating_sub(last_bytes) as f64 / secs;
                    emit(DownloadMsg::Progress {
                        downloaded,
                        total,
                        speed_bps: speed,
                    });
                    last_emit = Instant::now();
                    last_bytes = downloaded;
                }
            }
            Err(e) => {
                last_err = Some(e.to_string());
                break;
            }
        }
    }
    let _ = file.flush();
    drop(file);

    if cancel.load(Ordering::Relaxed) {
        emit(DownloadMsg::Cancelled { downloaded });
        return;
    }
    if let Some(err) = last_err {
        emit(DownloadMsg::Failed {
            error: format!(
                "Соединение прервано ({err}). Часть файла сохранена — нажмите «Повторить», чтобы продолжить."
            ),
        });
        return;
    }
    if total > 0 && downloaded < total {
        emit(DownloadMsg::Failed {
            error: format!(
                "Загрузка прервана на {}%. Нажмите «Повторить», чтобы продолжить.",
                downloaded * 100 / total.max(1)
            ),
        });
        return;
    }
    emit(DownloadMsg::Progress {
        downloaded,
        total: total.max(downloaded),
        speed_bps: 0.0,
    });
    match finish_file(&part, &final_path) {
        Ok(()) => emit(DownloadMsg::Done { path: final_path }),
        Err(e) => emit(DownloadMsg::Failed { error: e }),
    }
}

fn finish_file(part: &Path, final_path: &Path) -> Result<(), String> {
    if final_path.exists() {
        std::fs::remove_file(final_path)
            .map_err(|e| format!("Не удалось заменить {}: {e}", final_path.display()))?;
    }
    std::fs::rename(part, final_path)
        .map_err(|e| format!("Не удалось переименовать {}: {e}", final_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths_stay_inside_destination() {
        let p = safe_rel_path("../../evil/../Q4_K_M.gguf");
        assert!(
            p.components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        );
        assert_eq!(p.to_string_lossy().replace('\\', "/"), "evil/Q4_K_M.gguf");
    }

    #[test]
    fn download_url_encodes_parts() {
        let url = download_url("org/my model", "folder/Model Q4.gguf");
        assert!(url.starts_with("https://huggingface.co/org/my%20model/resolve/main/"));
        assert!(url.contains("Model%20Q4.gguf"));
    }

    #[test]
    fn content_range_total() {
        assert_eq!(parse_content_range_total("bytes 100-999/1000"), Some(1000));
        assert_eq!(parse_content_range_total("bytes 100-999/*"), None);
    }

    #[test]
    fn repo_reference_parsing() {
        assert_eq!(
            parse_repo_reference("https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF").as_deref(),
            Some("empero-ai/Qwen3.8-2B-Distill-GGUF")
        );
        assert_eq!(
            parse_repo_reference(
                "https://www.huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF/tree/main?foo=1"
            )
            .as_deref(),
            Some("empero-ai/Qwen3.8-2B-Distill-GGUF")
        );
        assert_eq!(
            parse_repo_reference("hf.co/unsloth/Qwen3-8B-GGUF").as_deref(),
            Some("unsloth/Qwen3-8B-GGUF")
        );
        assert_eq!(
            parse_repo_reference("unsloth/Qwen3-8B-GGUF").as_deref(),
            Some("unsloth/Qwen3-8B-GGUF")
        );
        assert_eq!(parse_repo_reference("Qwen3 8B GGUF"), None);
        assert_eq!(parse_repo_reference("Llama 3.3"), None);
        assert_eq!(parse_repo_reference("https://huggingface.co/"), None);
    }

    #[test]
    fn moe_detection_from_name_and_tags() {
        let mk = |id: &str, tags: &[&str]| HfModel {
            id: id.to_string(),
            downloads: 0,
            likes: 0,
            pipeline_tag: None,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            gated: serde_json::Value::Bool(false),
        };
        assert!(mk("unsloth/Qwen3-30B-A3B-GGUF", &[]).is_moe());
        assert!(mk("unsloth/Some-Model-GGUF", &["moe"]).is_moe());
        assert!(mk("mistralai/Mixtral-8x7B-GGUF", &[]).is_moe());
        assert!(!mk("unsloth/Qwen3-8B-GGUF", &["gguf"]).is_moe());
    }

    #[test]
    fn gated_flag_parses_both_shapes() {
        let m: HfModel =
            serde_json::from_str(r#"{"id":"a/b","gated":"manual","tags":["gguf","vision"]}"#)
                .unwrap();
        assert!(m.is_gated());
        assert!(m.badges().iter().any(|b| b == "vision"));
        let m: HfModel = serde_json::from_str(r#"{"id":"a/b","gated":false}"#).unwrap();
        assert!(!m.is_gated());
    }

    #[test]
    fn downloader_resumes_partial_file_over_http_range() {
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let data = b"hello world".to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_data = data.clone();
        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                if attempt == 0 {
                    assert!(
                        !req.contains("range:"),
                        "first request must not contain Range: {req}"
                    );
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        server_data.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    // Simulate a dropped connection after five bytes.
                    stream.write_all(&server_data[..5]).unwrap();
                    stream.flush().unwrap();
                } else {
                    assert!(
                        req.contains("range: bytes=5-"),
                        "second request must resume at byte 5: {req}"
                    );
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        server_data.len() - 1,
                        server_data.len(),
                        server_data.len() - 5
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&server_data[5..]).unwrap();
                    stream.flush().unwrap();
                }
            }
        });

        let dir =
            std::env::temp_dir().join(format!("ik_llama_ui_hf_resume_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let url = format!("http://{addr}/file.bin");
        let cancel = Arc::new(AtomicBool::new(false));

        // First attempt: interrupted after 5 of 11 bytes, the .part file stays for resume.
        let mut messages = Vec::new();
        download_from_url(
            &url,
            "org/repo",
            "file.bin",
            &dir,
            0,
            "",
            &cancel,
            &mut |m| messages.push(m),
        );
        assert!(
            matches!(messages.last(), Some(DownloadMsg::Failed { .. })),
            "first attempt must fail: {messages:?}"
        );
        let final_path = dir.join("file.bin");
        let part = part_path(&final_path);
        assert_eq!(std::fs::metadata(&part).unwrap().len(), 5);
        assert!(!final_path.exists());

        // Second attempt: resumes with Range and completes.
        let mut messages = Vec::new();
        download_from_url(
            &url,
            "org/repo",
            "file.bin",
            &dir,
            0,
            "",
            &cancel,
            &mut |m| messages.push(m),
        );
        assert!(
            matches!(messages.last(), Some(DownloadMsg::Done { .. })),
            "second attempt must finish: {messages:?}"
        );
        server.join().unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), data);
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smallest_variant_picks_first_shard() {
        let mk = |filename: &str, size: u64, is_mmproj: bool| HfFile {
            filename: filename.to_string(),
            size,
            quant: "Q4_K_M".into(),
            is_mmproj,
        };
        let files = vec![
            mk("mmproj-F16.gguf", 100, true),
            mk("imatrix_unsloth.gguf", 50, false),
            mk("MTP/mtp-model-Q4_K_M.gguf", 75, false),
            mk("model-Q4_K_M-00002-of-00002.gguf", 600, false),
            mk("model-Q4_K_M-00001-of-00002.gguf", 400, false),
            mk("model-Q8_0.gguf", 1_500, false),
        ];
        assert_eq!(
            smallest_variant(&files),
            Some(("model-Q4_K_M-00001-of-00002.gguf".into(), 1_000))
        );
    }

    #[test]
    #[ignore]
    fn live_search_resolves_repo_url() {
        let models = search_models(
            "https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF",
            5,
            "",
        )
        .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "empero-ai/Qwen3.8-2B-Distill-GGUF");
        assert!(!models[0].is_moe());
    }

    #[test]
    #[ignore]
    fn live_fetch_repo_fit_reads_kv_metadata() {
        let fit = fetch_repo_fit("unsloth/Qwen3.8-27B-GGUF", "").unwrap();
        // The smallest real quant (UD-IQ1_S) is used; imatrix/MTP/other quants are ignored.
        assert_eq!(fit.size_bytes, 6_192_222_208);
        let kv = fit.kv.expect("GGUF header prefix should be parsed");
        assert_eq!(kv.ctx_len, 262144);
        assert_eq!(kv.kv_k_per_token, 16 * 4 * 256);
        assert_eq!(kv.kv_v_per_token, 16 * 4 * 256);
    }

    #[test]
    fn repo_min_size_sums_shards_and_skips_mmproj() {
        let mk = |filename: &str, size: u64, is_mmproj: bool| HfFile {
            filename: filename.to_string(),
            size,
            quant: "Q4_K_M".into(),
            is_mmproj,
        };
        let files = vec![
            mk("mmproj-F16.gguf", 100, true),
            mk("imatrix_unsloth.gguf", 50, false),
            mk("MTP/mtp-model-Q4_K_M.gguf", 75, false),
            mk("model-Q4_K_M-00001-of-00002.gguf", 400, false),
            mk("model-Q4_K_M-00002-of-00002.gguf", 600, false),
            mk("model-Q8_0.gguf", 1_500, false),
            mk("unknown-Q4_0.gguf", 0, false),
        ];
        assert_eq!(repo_min_gguf_size(&files), Some(1_000));
    }

    #[test]
    fn repo_min_size_handles_subdirectories_and_empty_lists() {
        assert_eq!(repo_min_gguf_size(&[]), None);
        let files = vec![
            HfFile {
                filename: "Q4/model-00001-of-00002.gguf".into(),
                size: 300,
                quant: "Q4_K_M".into(),
                is_mmproj: false,
            },
            HfFile {
                filename: "Q4/model-00002-of-00002.gguf".into(),
                size: 300,
                quant: "Q4_K_M".into(),
                is_mmproj: false,
            },
            HfFile {
                filename: "Q8/model.gguf".into(),
                size: 900,
                quant: "Q8_0".into(),
                is_mmproj: false,
            },
        ];
        assert_eq!(repo_min_gguf_size(&files), Some(600));
    }

    #[test]
    #[ignore = "requires network access to huggingface.co"]
    fn live_hf_search_files_and_download_tiny_model() {
        let models = search_models("Qwen3 0.6B GGUF", 5, "").expect("search");
        assert!(!models.is_empty());
        assert!(models.iter().any(|m| m.id.to_lowercase().contains("qwen3")));

        let files = fetch_files("ggml-org/tinygemma3-GGUF", "").expect("files");
        assert!(
            files
                .iter()
                .any(|f| f.is_mmproj && f.filename.contains("mmproj"))
        );
        let tiny = files
            .iter()
            .find(|f| f.filename == "tinygemma3-Q8_0.gguf")
            .expect("tiny model file");
        assert!(tiny.size > 1_000_000);

        let dir = std::env::temp_dir().join(format!("ik_llama_ui_hf_live_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cancel = AtomicBool::new(false);
        let mut final_path: Option<PathBuf> = None;
        let mut last_error: Option<String> = None;
        download_file(
            "ggml-org/tinygemma3-GGUF",
            &tiny.filename,
            &dir,
            tiny.size,
            "",
            &cancel,
            &mut |msg| match msg {
                DownloadMsg::Done { path } => final_path = Some(path),
                DownloadMsg::Failed { error } => last_error = Some(error),
                _ => {}
            },
        );
        assert!(last_error.is_none(), "download failed: {last_error:?}");
        let path = final_path.expect("download completes");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), tiny.size);

        let scanned = crate::gguf::scan_models(&[dir.clone()]);
        assert_eq!(scanned.len(), 1, "scanned: {scanned:?}");
        assert_eq!(scanned[0].quant, "Q8_0");
        assert_eq!(scanned[0].arch, "gemma3");
        assert!(scanned[0].ctx_len >= 8192, "ctx: {}", scanned[0].ctx_len);
        assert!(
            scanned[0].params > 10_000_000,
            "params: {}",
            scanned[0].params
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
