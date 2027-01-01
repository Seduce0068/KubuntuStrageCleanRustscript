//! Unix (Linux/Kubuntu) 向けのデフォルトルート・保護パス・権限チェック。
#![cfg_attr(not(unix), allow(dead_code))]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// `SCS_ALLOW_ROOT=1` が明示指定されているか判定する。
pub fn scs_root_allowed(raw: Option<&OsStr>) -> bool {
    raw == Some(OsStr::new("1"))
}

/// Fail-closed effective-UID check: returns true (treat as privileged) if
/// `/proc/self/status` cannot be read or does not contain a valid `Uid:` euid.
pub fn is_euid_zero_or_unknown(proc_status: Option<&str>) -> bool {
    let Some(status) = proc_status else {
        return true;
    };
    status
        .lines()
        .find(|l| l.starts_with("Uid:"))
        .and_then(|l| l.split_whitespace().nth(2))
        .and_then(|v| v.parse::<u32>().ok())
        .map(|euid| euid == 0)
        .unwrap_or(true)
}

/// Root 実行時は全ユーザー領域へスキャン範囲が広がるため、`SCS_ALLOW_ROOT=1` なしでは拒否する。
pub fn check_startup_privileges() {
    let proc_status = std::fs::read_to_string("/proc/self/status").ok();
    let euid_zero = is_euid_zero_or_unknown(proc_status.as_deref());
    if euid_zero && !scs_root_allowed(std::env::var_os("SCS_ALLOW_ROOT").as_deref()) {
        eprintln!(
            "error: refusing to run as root (or undetermined euid) without SCS_ALLOW_ROOT=1 (scan scope would widen to all users)"
        );
        std::process::exit(1);
    }
}

/// Unix 向けのデフォルトスキャン対象ルートディレクトリ。
pub fn default_roots() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/home"),
        PathBuf::from("/root"),
        PathBuf::from("/tmp"),
        PathBuf::from("/var"),
        PathBuf::from("/opt"),
        PathBuf::from("/usr"),
        PathBuf::from("/srv"),
    ]
}

/// システムの重要ディレクトリ（スキャン対象外）
pub fn is_system_essential(path: &Path) -> bool {
    // 絶対的に重要なシステムディレクトリのみ除外
    // /usr 以下はスキャン対象とするが、重要なサブディレクトリは除外
    const ESSENTIAL: &[&str] = &[
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/etc",
        "/dev",
        "/proc",
        "/sys",
        "/run",
        "/boot",
        "/usr/lib",
        "/usr/lib64",
        "/usr/bin",
        "/usr/sbin",
        "/usr/include",
        "/usr/share",
    ];
    ESSENTIAL.iter().any(|e| path.starts_with(e))
}

/// 仮想ファイルシステムまたは特別ディレクトリか判定する
pub fn is_special_path(path: &Path) -> bool {
    const SPECIAL: &[&str] = &["/proc", "/sys", "/dev", "/run", "/snap", "/boot"];
    SPECIAL.iter().any(|s| path.starts_with(s))
}
