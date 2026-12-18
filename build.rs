//! Build-time version metadata and Windows PE version resource.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let (git_hash, git_dirty) = git_info();
    let now = build_time_utc();
    let date = format!("{:04}-{:02}-{:02}", now.year, now.month, now.day);
    let time = format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second);

    println!("cargo:rustc-env=IK_GIT_HASH={git_hash}");
    println!(
        "cargo:rustc-env=IK_GIT_DIRTY={}",
        if git_dirty { "1" } else { "0" }
    );
    println!("cargo:rustc-env=IK_BUILD_DATE={date}");
    println!("cargo:rustc-env=IK_BUILD_TIME={time}");
    println!("cargo:rustc-env=IK_BUILD_PROFILE={profile}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        emit_windows_resource(&version, &profile, &date, &time, &git_hash, git_dirty);
    }
}

struct UtcTime {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

fn build_time_utc() -> UtcTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    UtcTime {
        year,
        month,
        day,
        hour: (rem / 3600) as u32,
        minute: ((rem % 3600) / 60) as u32,
        second: (rem % 60) as u32,
    }
}

/// Convert days since 1970-01-01 to a civil UTC date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32)
}

fn command_output(mut cmd: Command) -> Option<String> {
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn git_info() -> (String, bool) {
    let hash = command_output({
        let mut cmd = Command::new("git");
        cmd.args(["rev-parse", "--short=7", "HEAD"]);
        cmd
    });
    let Some(hash) = hash else {
        return ("unknown".into(), false);
    };
    let dirty = command_output({
        let mut cmd = Command::new("git");
        cmd.args(["status", "--porcelain", "--untracked-files=no"]);
        cmd
    })
    .is_some();
    (hash, dirty)
}

fn numeric_version(version: &str) -> [u16; 4] {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut out = [0u16; 4];
    for (slot, part) in out.iter_mut().zip(core.split('.')) {
        *slot = part.parse::<u16>().unwrap_or(0);
    }
    out
}

fn rc_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn find_rc() -> Option<PathBuf> {
    if let Ok(rc) = env::var("RC") {
        let candidate = PathBuf::from(&rc);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            for name in ["rc.exe", "rc"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let host = env::var("HOST").unwrap_or_default();
    let arch = if host.starts_with("x86_64") {
        "x64"
    } else if host.starts_with("aarch64") {
        "arm64"
    } else {
        "x86"
    };
    let mut roots = Vec::new();
    for key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(root) = env::var(key) {
            roots.push(PathBuf::from(root).join("Windows Kits").join("10").join("bin"));
        }
    }
    for root in roots {
        let Ok(read) = fs::read_dir(&root) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = read
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        for dir in versions.iter().rev() {
            for candidate_arch in [arch, "x64", "x86"] {
                let candidate = dir.join(candidate_arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn emit_windows_resource(
    version: &str,
    profile: &str,
    date: &str,
    time: &str,
    git_hash: &str,
    git_dirty: bool,
) {
    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=rc.exe not found; Windows version resource is skipped");
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out_dir.join("version.rc");
    let res_path = out_dir.join("version.res");
    let [v0, v1, v2, v3] = numeric_version(version);
    let file_version = format!("{v0}.{v1}.{v2}.{v3}");
    let git_tag = if git_hash == "unknown" || git_hash.is_empty() {
        "no-git".to_string()
    } else if git_dirty {
        format!("{git_hash}-dirty")
    } else {
        git_hash.to_string()
    };
    let product_version = format!("{version} ({git_tag})");
    let comments = format!("Build {date} {time} UTC, profile {profile}, git {git_tag}");
    let rc = format!(
        r#"1 VERSIONINFO
FILEVERSION {v0},{v1},{v2},{v3}
PRODUCTVERSION {v0},{v1},{v2},{v3}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "ik Llama UI"
            VALUE "FileDescription", "ik Llama UI"
            VALUE "FileVersion", "{file_version}"
            VALUE "InternalName", "ik-llama-ui"
            VALUE "LegalCopyright", "MIT License"
            VALUE "OriginalFilename", "ik-llama-ui.exe"
            VALUE "ProductName", "ik Llama UI"
            VALUE "ProductVersion", "{product_version}"
            VALUE "Comments", "{comments}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        product_version = rc_escape(&product_version),
        comments = rc_escape(&comments),
    );
    if let Err(err) = fs::write(&rc_path, rc) {
        println!("cargo:warning=failed to write version.rc: {err}");
        return;
    }
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    match status {
        Ok(s) if s.success() && res_path.is_file() => {
            let arg = res_path.to_string_lossy().replace('\\', "/");
            let arg = if arg.contains(' ') {
                format!("\"{arg}\"")
            } else {
                arg
            };
            println!("cargo:rustc-link-arg-bins={arg}");
        }
        Ok(s) => println!("cargo:warning=rc.exe failed with status {s}"),
        Err(err) => println!("cargo:warning=failed to run rc.exe: {err}"),
    }
}
