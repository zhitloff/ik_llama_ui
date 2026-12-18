//! Append-only application log written into `./logs` next to the app (or `<data_dir>/logs`
//! when `IK_LLAMA_UI_DATA_DIR` is set).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOGGER: OnceLock<Mutex<File>> = OnceLock::new();

pub fn logs_dir() -> PathBuf {
    crate::config::default_logs_dir()
}

pub fn logs_file() -> PathBuf {
    logs_dir().join("ik-llama-ui.log")
}

/// Initialise the log file. Safe to call more than once; the first call wins.
pub fn init() {
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = logs_file();
    let file = OpenOptions::new().create(true).append(true).open(&path);
    if let Ok(file) = file {
        let _ = LOGGER.set(Mutex::new(file));
        info(format!(
            "=== ik Llama UI {} запуск ===",
            crate::version::version_tag()
        ));
        info(format!("Папка логов: {}", dir.display()));
    }
}

fn utc_timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let millis = now.subsec_millis();
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!(
        "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03} UTC"
    )
}

pub fn write(level: &str, message: &str) {
    let Some(lock) = LOGGER.get() else {
        return;
    };
    let mut file = match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let ts = utc_timestamp();
    if message.is_empty() {
        let _ = writeln!(file, "{ts} [{level}]");
    } else {
        for line in message.lines() {
            let _ = writeln!(file, "{ts} [{level}] {line}");
        }
    }
    let _ = file.flush();
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}

/// Output from the supervised llama-server process.
pub fn server(message: &str) {
    write("SERVER", message);
}
