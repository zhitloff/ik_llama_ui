//! Application version and build metadata embedded at compile time by `build.rs`.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD_DATE: &str = env!("IK_BUILD_DATE");
pub const BUILD_TIME: &str = env!("IK_BUILD_TIME");
pub const GIT_HASH: &str = env!("IK_GIT_HASH");
pub const GIT_DIRTY: bool = matches!(env!("IK_GIT_DIRTY").as_bytes(), b"1");
pub const BUILD_PROFILE: &str = env!("IK_BUILD_PROFILE");

pub const WINDOW_TITLE: &str = concat!("ik Llama UI v", env!("CARGO_PKG_VERSION"));

pub fn version_tag() -> String {
    format!("v{VERSION}")
}

pub fn has_git() -> bool {
    !GIT_HASH.is_empty() && GIT_HASH != "unknown"
}

pub fn git_label() -> String {
    if !has_git() {
        "нет данных".into()
    } else if GIT_DIRTY {
        format!("{GIT_HASH}-dirty")
    } else {
        GIT_HASH.to_string()
    }
}

/// Compact line under the sidebar: build date and git hash (or profile when no git is available).
pub fn sidebar_build_line() -> String {
    if has_git() {
        format!("сборка {BUILD_DATE} · {}", git_label())
    } else {
        format!("сборка {BUILD_DATE} · {BUILD_PROFILE}")
    }
}

/// Full details shown in the Settings "About" card.
pub fn about_details() -> String {
    format!(
        "Версия {}. Сборка: {} {} UTC, профиль {}. Git: {}.",
        version_tag(),
        BUILD_DATE,
        BUILD_TIME,
        BUILD_PROFILE,
        git_label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_metadata_is_embedded() {
        assert!(!VERSION.is_empty());
        assert_eq!(WINDOW_TITLE, format!("ik Llama UI v{VERSION}"));
        assert_eq!(version_tag(), format!("v{VERSION}"));
        assert_eq!(BUILD_DATE.len(), 10);
        assert_eq!(BUILD_TIME.len(), 8);
        assert!(sidebar_build_line().contains(BUILD_DATE));
        assert!(about_details().contains(&version_tag()));
    }
}
