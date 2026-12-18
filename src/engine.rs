//! llama-server process supervision, HTTP health probing and metrics parsing.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::events::{Event, EventSender};

pub const AUTHORIZATION_ENV: &str = "IK_LLAMA_UI";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerProps {
    pub model_alias: Option<String>,
    pub model_path: Option<String>,
    pub total_slots: Option<u64>,
    pub ctx_size: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerMetrics {
    pub prompt_tokens_total: u64,
    pub tokens_predicted_total: u64,
    pub prompt_tokens_per_sec: f64,
    pub predicted_tokens_per_sec: f64,
    pub kv_cache_usage: f64,
    pub requests_processing: u32,
    pub requests_deferred: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    Loading(String),
    Ready,
    Unreachable(String),
}

#[derive(Clone, Debug)]
pub struct ProbeResult {
    pub health: Health,
    pub props: Option<ServerProps>,
    pub metrics: Option<ServerMetrics>,
    pub latency_ms: Option<u64>,
}

#[derive(Debug)]
struct CtlInner {
    child: Option<Child>,
    run_id: u64,
    stopping: bool,
}

/// Owns the currently running child process. Cloned as an Arc between UI and worker threads.
pub struct ServerController {
    inner: Mutex<CtlInner>,
    active_run: AtomicU64,
    next_run: AtomicU64,
}

impl ServerController {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(CtlInner {
                child: None,
                run_id: 0,
                stopping: false,
            }),
            active_run: AtomicU64::new(0),
            next_run: AtomicU64::new(0),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CtlInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reserve a run id and mark the controller as starting. Fails if a child is still alive.
    pub fn begin_start(&self) -> Result<u64, String> {
        let mut inner = self.lock();
        if inner.child.is_some() {
            return Err("Сервер уже запущен".into());
        }
        let run_id = self.next_run.fetch_add(1, Ordering::SeqCst) + 1;
        inner.run_id = run_id;
        inner.stopping = false;
        self.active_run.store(run_id, Ordering::SeqCst);
        Ok(run_id)
    }

    /// Called when spawning failed before a child existed.
    pub fn fail_start(&self, run_id: u64) {
        let mut inner = self.lock();
        if inner.run_id == run_id {
            inner.run_id = 0;
            inner.stopping = false;
            inner.child = None;
        }
        let _ = self
            .active_run
            .compare_exchange(run_id, 0, Ordering::SeqCst, Ordering::SeqCst);
    }

    pub fn is_active(&self, run_id: u64) -> bool {
        self.active_run.load(Ordering::SeqCst) == run_id
    }

    /// Ask the process for `run_id` to terminate.
    pub fn stop(&self, run_id: u64) -> bool {
        let mut inner = self.lock();
        if inner.run_id != run_id {
            return false;
        }
        inner.stopping = true;
        if let Some(child) = inner.child.as_mut() {
            let _ = child.kill();
            true
        } else {
            false
        }
    }

    /// Synchronously kill any child (used on window close / drop).
    pub fn kill_now(&self) {
        let mut inner = self.lock();
        inner.stopping = true;
        if let Some(child) = inner.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        inner.child = None;
        inner.run_id = 0;
        self.active_run.store(0, Ordering::SeqCst);
    }
}

impl Drop for ServerController {
    fn drop(&mut self) {
        let mut inner = self.lock();
        if let Some(child) = inner.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Result of probing \`llama-server --version\`.
#[derive(Clone, Debug, Default)]
pub struct EngineCheck {
    pub path: String,
    pub exists: bool,
    pub version: Option<String>,
    pub detail: Option<String>,
}

/// Build the URL this machine should use to talk to a server bound to \`host:port\`.
pub fn base_url(host: &str, port: u16) -> String {
    let h = crate::params::connect_host(host);
    if h.contains(':') && !h.starts_with('[') {
        format!("http://[{h}]:{port}")
    } else {
        format!("http://{h}:{port}")
    }
}

fn http_get(url: &str, api_key: &str, timeout: Duration) -> Result<(u16, String), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(600))
        .timeout_read(timeout)
        .timeout_write(Duration::from_millis(1000))
        .user_agent("ik-llama-ui/0.1")
        .build();
    let mut req = agent
        .get(url)
        .set("Accept", "application/json, text/plain, */*");
    if !api_key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    match req.call() {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.into_string().unwrap_or_default();
            Ok((status, body))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Ok((code, body))
        }
        Err(ureq::Error::Transport(_)) => Err("сервер ещё не отвечает".to_string()),
    }
}

fn find_number(v: &serde_json::Value, key: &str, depth: u8) -> Option<u64> {
    if depth == 0 {
        return None;
    }
    match v {
        serde_json::Value::Object(map) => {
            if let Some(n) = map.get(key).and_then(|x| x.as_u64()) {
                return Some(n);
            }
            if let Some(n) = map.get(key).and_then(|x| x.as_f64()).filter(|f| *f >= 0.0) {
                return Some(n as u64);
            }
            for (_, child) in map {
                if let Some(n) = find_number(child, key, depth - 1) {
                    return Some(n);
                }
            }
            None
        }
        serde_json::Value::Array(items) => {
            items.iter().find_map(|c| find_number(c, key, depth - 1))
        }
        _ => None,
    }
}

pub fn parse_props(body: &str) -> Option<ServerProps> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let model_alias = v
        .get("model_alias")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let model_path = v
        .get("model_path")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let total_slots = v.get("total_slots").and_then(|x| x.as_u64());
    let ctx_size = v
        .get("default_generation_settings")
        .and_then(|g| find_number(g, "n_ctx", 4))
        .or_else(|| find_number(&v, "n_ctx", 2));
    Some(ServerProps {
        model_alias,
        model_path,
        total_slots,
        ctx_size,
    })
}

/// Parse Prometheus text from llama-server's /metrics endpoint. Returns None when the text
/// contains none of the known metrics (for example an HTML error page).
pub fn parse_metrics(body: &str) -> Option<ServerMetrics> {
    let mut out = ServerMetrics::default();
    let mut found = false;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let name = name.split('{').next().unwrap_or(name);
        let key = name.rsplit(':').next().unwrap_or(name);
        match key {
            "prompt_tokens_total" => {
                out.prompt_tokens_total = val.max(0.0) as u64;
                found = true;
            }
            "tokens_predicted_total" => {
                out.tokens_predicted_total = val.max(0.0) as u64;
                found = true;
            }
            "prompt_tokens_seconds" => {
                out.prompt_tokens_per_sec = val.max(0.0);
                found = true;
            }
            "predicted_tokens_seconds" => {
                out.predicted_tokens_per_sec = val.max(0.0);
                found = true;
            }
            "kv_cache_usage_ratio" => {
                out.kv_cache_usage = val.clamp(0.0, 1.0);
                found = true;
            }
            "requests_processing" => {
                out.requests_processing = val.max(0.0) as u32;
                found = true;
            }
            "requests_deferred" => {
                out.requests_deferred = val.max(0.0) as u32;
                found = true;
            }
            _ => {}
        }
    }
    if found { Some(out) } else { None }
}

/// Perform one health/props/metrics probe against a running llama-server.
pub fn probe_once(base: &str, api_key: &str) -> ProbeResult {
    let started = Instant::now();
    let mut result = ProbeResult {
        health: Health::Unreachable("нет ответа".into()),
        props: None,
        metrics: None,
        latency_ms: None,
    };
    match http_get(&format!("{base}/health"), api_key, Duration::from_secs(2)) {
        Ok((200, body)) => {
            let ok = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("status").and_then(|s| s.as_str()).map(|s| s == "ok"))
                .unwrap_or(true);
            if ok {
                result.health = Health::Ready;
            } else {
                result.health = Health::Loading("модель ещё загружается".into());
            }
        }
        Ok((503, body)) => {
            let msg = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "модель загружается".into());
            result.health = Health::Loading(msg);
        }
        Ok((code, _)) => {
            result.health = Health::Unreachable(format!("HTTP {code}"));
        }
        Err(e) => {
            result.health = Health::Unreachable(e);
        }
    }
    if matches!(result.health, Health::Ready) {
        if let Ok((200, body)) = http_get(&format!("{base}/props"), api_key, Duration::from_secs(2))
        {
            result.props = parse_props(&body);
        }
        if let Ok((200, body)) =
            http_get(&format!("{base}/metrics"), api_key, Duration::from_secs(2))
        {
            result.metrics = parse_metrics(&body);
        }
        result.latency_ms = Some(started.elapsed().as_millis() as u64);
    }
    result
}

pub fn probe_loop(
    controller: Arc<ServerController>,
    sender: EventSender,
    run_id: u64,
    base: String,
    api_key: String,
) {
    loop {
        if !controller.is_active(run_id) {
            return;
        }
        let result = probe_once(&base, &api_key);
        sender.send(Event::Probe { run_id, result });
        for _ in 0..10 {
            if !controller.is_active(run_id) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn pump_lines<R: Read + Send + 'static>(reader: R, sender: EventSender, run_id: u64) {
    let buf = BufReader::new(reader);
    for line in buf.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.trim().is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        // Hide our own high-frequency monitoring requests from the log view.
        if (lower.contains("get /health")
            || lower.contains("get /props")
            || lower.contains("get /metrics")
            || lower.contains("get /slots"))
            && (lower.contains("request") || lower.contains("200") || lower.contains("503"))
        {
            continue;
        }
        crate::app_log::server(trimmed);
        sender.send(Event::LogLine {
            run_id,
            line: trimmed.to_string(),
        });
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

/// Spawn llama-server and supervise it until it exits. Runs on a worker thread.
pub fn run_server(
    controller: Arc<ServerController>,
    sender: EventSender,
    run_id: u64,
    exe: String,
    args: Vec<String>,
    base: String,
    api_key: String,
) {
    let preview = std::iter::once(exe.as_str())
        .chain(args.iter().map(String::as_str))
        .map(crate::params::quote_arg)
        .collect::<Vec<_>>()
        .join(" ");
    crate::app_log::info(format!("Запуск llama-server (run {run_id}): {preview}"));
    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env(AUTHORIZATION_ENV, "1");
    hide_console(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            crate::app_log::error(format!("Не удалось запустить {exe}: {e}"));
            controller.fail_start(run_id);
            sender.send(Event::ServerExited {
                run_id,
                code: None,
                error: Some(format!("Не удалось запустить {exe}: {e}")),
                stopping: false,
            });
            return;
        }
    };
    let pid = child.id();
    crate::app_log::info(format!("llama-server запущен: pid {pid} (run {run_id})"));
    if let Some(out) = child.stdout.take() {
        let s = sender.clone();
        thread::spawn(move || pump_lines(out, s, run_id));
    }
    if let Some(err) = child.stderr.take() {
        let s = sender.clone();
        thread::spawn(move || pump_lines(err, s, run_id));
    }

    {
        let mut inner = controller.lock();
        if inner.run_id != run_id {
            // Stopped before the process handle was stored.
            let _ = child.kill();
            let _ = child.wait();
            let _ = controller.active_run.compare_exchange(
                run_id,
                0,
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
            sender.send(Event::ServerExited {
                run_id,
                code: None,
                error: None,
                stopping: true,
            });
            return;
        }
        if inner.stopping {
            let _ = child.kill();
        }
        inner.child = Some(child);
    }

    sender.send(Event::ServerStarted { run_id, pid });

    // Health probes run alongside the supervisor and stop when the run ends.
    {
        let c = controller.clone();
        let s = sender.clone();
        thread::spawn(move || probe_loop(c, s, run_id, base, api_key));
    }

    let mut stopping = false;
    let mut code: Option<i32> = None;
    let mut wait_error: Option<String> = None;
    loop {
        thread::sleep(Duration::from_millis(120));
        let mut inner = controller.lock();
        if inner.run_id != run_id {
            // Replaced or killed synchronously.
            if let Some(child) = inner.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            inner.child = None;
            break;
        }
        stopping = inner.stopping;
        let Some(child) = inner.child.as_mut() else {
            break;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                code = status.code();
                inner.child = None;
                break;
            }
            Ok(None) => {}
            Err(e) => {
                wait_error = Some(format!("Ошибка ожидания процесса: {e}"));
                let _ = child.kill();
                let _ = child.wait();
                inner.child = None;
                break;
            }
        }
    }
    {
        let mut inner = controller.lock();
        if inner.run_id == run_id {
            inner.run_id = 0;
            inner.stopping = false;
            inner.child = None;
        }
    }
    let _ = controller
        .active_run
        .compare_exchange(run_id, 0, Ordering::SeqCst, Ordering::SeqCst);
    let error = wait_error.or_else(|| {
        if !stopping && code.is_some_and(|c| c != 0) {
            Some(format!(
                "llama-server завершился с кодом {} — подробности в журнале",
                code.unwrap_or_default()
            ))
        } else {
            None
        }
    });
    let exit_detail = format!(
        "llama-server завершён (run {run_id}): code={:?}, stopping={}, error={:?}",
        code, stopping, error
    );
    if error.is_some() {
        crate::app_log::error(exit_detail);
    } else {
        crate::app_log::info(exit_detail);
    }
    sender.send(Event::ServerExited {
        run_id,
        code,
        error,
        stopping,
    });
}

/// Check that a path looks like a working llama-server and read its version string.
pub fn check_engine(path: &str) -> EngineCheck {
    let p = path.trim().to_string();
    let mut out = EngineCheck {
        path: p.clone(),
        ..Default::default()
    };
    let file = std::path::Path::new(&p);
    if p.is_empty() || !file.is_file() {
        out.exists = false;
        return out;
    }
    out.exists = true;
    let mut cmd = Command::new(&p);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        out.detail = Some("Файл найден, но не запускается".into());
        return out;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(5) {
                    let _ = child.kill();
                    out.version =
                        Some("версия не определена (--version не завершился за 5 с)".into());
                    return out;
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                out.detail = Some(format!("Не удалось проверить версию: {e}"));
                return out;
            }
        }
    }
    let output = child.wait_with_output().ok();
    if let Some(output) = output {
        let mut text = String::new();
        text.push_str(&String::from_utf8_lossy(&output.stdout));
        if !text.trim().is_empty() {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let version_line = lines
            .iter()
            .find(|l| l.to_lowercase().contains("version"))
            .or_else(|| lines.first())
            .map(|l| {
                let mut s = l.to_string();
                if s.chars().count() > 160 {
                    s = s.chars().take(157).collect::<String>() + "…";
                }
                s
            });
        out.version = version_line;
        if lines.is_empty() {
            out.detail = Some("Бинарник запустился, но не вывел версию".into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ik_style_metrics() {
        let body = "\
# HELP llamacpp:prompt_tokens_total Number of prompt tokens processed.
# TYPE llamacpp:prompt_tokens_total counter
llamacpp:prompt_tokens_total 1280
llamacpp:prompt_seconds_total 10
llamacpp:tokens_predicted_total 640
llamacpp:tokens_predicted_seconds_total 12
llamacpp:prompt_tokens_seconds 128.5
llamacpp:predicted_tokens_seconds 53.25
llamacpp:kv_cache_usage_ratio 0.125
llamacpp:kv_cache_tokens 512
llamacpp:requests_processing 1
llamacpp:requests_deferred 2
";
        let m = parse_metrics(body).unwrap();
        assert_eq!(m.prompt_tokens_total, 1280);
        assert_eq!(m.tokens_predicted_total, 640);
        assert!((m.prompt_tokens_per_sec - 128.5).abs() < 1e-9);
        assert!((m.predicted_tokens_per_sec - 53.25).abs() < 1e-9);
        assert!((m.kv_cache_usage - 0.125).abs() < 1e-9);
        assert_eq!(m.requests_processing, 1);
        assert_eq!(m.requests_deferred, 2);
    }

    #[test]
    fn metrics_without_known_names_is_none() {
        assert!(parse_metrics("<html>not enabled</html>").is_none());
    }

    #[test]
    fn parses_props_shapes() {
        let body = r#"{"model_alias":"qwen3-8b","model_path":"/models/q.gguf","total_slots":2,"default_generation_settings":{"n_ctx":32768,"params":{"n_ctx":16384}}}"#;
        let p = parse_props(body).unwrap();
        assert_eq!(p.model_alias.as_deref(), Some("qwen3-8b"));
        assert_eq!(p.total_slots, Some(2));
        assert_eq!(p.ctx_size, Some(32768));
        let body = r#"{"model_path":"C:\\models\\q.gguf","default_generation_settings":{"params":{"n_ctx":8192}}}"#;
        let p = parse_props(body).unwrap();
        assert_eq!(p.ctx_size, Some(8192));
        assert_eq!(p.total_slots, None);
    }

    #[test]
    fn urls_use_loopback_for_wildcard_bind() {
        assert_eq!(base_url("0.0.0.0", 8080), "http://127.0.0.1:8080");
        assert_eq!(base_url("127.0.0.1", 9000), "http://127.0.0.1:9000");
        assert_eq!(base_url("::", 8080), "http://127.0.0.1:8080");
        assert_eq!(base_url("::1", 8080), "http://[::1]:8080");
        assert_eq!(base_url("192.168.1.5", 8080), "http://192.168.1.5:8080");
    }

    #[test]
    fn server_bind_defaults() {
        use std::collections::BTreeMap;
        let o = BTreeMap::new();
        assert_eq!(
            crate::params::server_bind(&o),
            ("127.0.0.1".to_string(), 8080)
        );
        let mut o = BTreeMap::new();
        o.insert("host".into(), "0.0.0.0".into());
        o.insert("port".into(), "8081".into());
        assert_eq!(
            crate::params::server_bind(&o),
            ("0.0.0.0".to_string(), 8081)
        );
    }
}
