//! Windows モード向けのデフォルトルート・保護パス・権限方針。
//!
//! 既定では現在ユーザー領域（`%USERPROFILE%` および重複しない一時ディレクトリ）のみを
//! スキャン対象とし、全ユーザー領域（`Users` / `ProgramData`）への拡大は
//! `SCS_ALLOW_ROOT=1` の明示オプトイン時のみ許可する。
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Windows のドライブ付き絶対パス（`C:\...` や `\\?\C:\...`）から
/// ASCII 小文字化したドライブ文字とパス要素列を抽出する。
///
/// Linux 上のユニットテストでも同一ロジックを検証できるよう文字列ベースで正規化する。
fn split_windows_drive_path(raw: &str) -> Option<(char, Vec<String>)> {
    let trimmed = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix("//?/"))
        .unwrap_or(raw);
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = &trimmed[2..];
    if !rest.is_empty() && !rest.starts_with('\\') && !rest.starts_with('/') {
        // 相対ドライブパス（例: `C:foo`）は対象外
        return None;
    }
    let segments = rest
        .split(['\\', '/'])
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    Some((drive, segments))
}

fn has_segment_prefix(segments: &[String], prefix: &[&str]) -> bool {
    segments.len() >= prefix.len()
        && segments
            .iter()
            .zip(prefix.iter())
            .all(|(seg, expected)| seg == expected)
}

/// Windows モードでは既定スキャン範囲がユーザー領域に限定されるため、
/// 起動時の一律ブロックは行わない。
pub fn check_startup_privileges() {}

/// Windows の重要システムディレクトリ（スキャン対象外）を大文字小文字無視で判定する。
pub fn is_system_essential(path: &Path) -> bool {
    let Some((_, segments)) = split_windows_drive_path(&path.to_string_lossy()) else {
        return false;
    };
    const ESSENTIAL: &[&[&str]] = &[
        &["windows"],
        &["program files"],
        &["program files (x86)"],
        &["recovery"],
        &["boot"],
        &["efi"],
        &["system volume information"],
    ];
    ESSENTIAL
        .iter()
        .any(|prefix| has_segment_prefix(&segments, prefix))
}

/// Windows の特殊・保護領域（ACL エラーやハードリンク多重構造を避ける対象）を判定する。
pub fn is_special_path(path: &Path) -> bool {
    let Some((_, segments)) = split_windows_drive_path(&path.to_string_lossy()) else {
        return false;
    };
    const SPECIAL: &[&[&str]] = &[
        &["system volume information"],
        &["$recycle.bin"],
        &["config.msi"],
        &["msocache"],
        &["windows", "winsxs"],
        &["windows", "servicing"],
    ];
    SPECIAL
        .iter()
        .any(|prefix| has_segment_prefix(&segments, prefix))
}

fn is_nested_or_same(candidate: &Path, existing: &Path) -> bool {
    match (
        split_windows_drive_path(&candidate.to_string_lossy()),
        split_windows_drive_path(&existing.to_string_lossy()),
    ) {
        (Some((c_drive, c_segs)), Some((e_drive, e_segs))) => {
            c_drive == e_drive
                && c_segs.len() >= e_segs.len()
                && c_segs.iter().zip(e_segs.iter()).all(|(a, b)| a == b)
        }
        _ => candidate == existing || candidate.starts_with(existing),
    }
}

fn normalize_system_drive(system_drive: Option<&OsStr>) -> String {
    let raw = system_drive
        .and_then(|v| v.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("C:");
    let trimmed = raw.trim_end_matches(['\\', '/']);
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        format!("{trimmed}\\")
    } else {
        "C:\\".to_string()
    }
}

fn push_non_overlapping(roots: &mut Vec<PathBuf>, candidate: PathBuf) {
    if candidate.as_os_str().is_empty() {
        return;
    }
    if roots
        .iter()
        .any(|existing| is_nested_or_same(&candidate, existing))
    {
        return;
    }
    roots.retain(|existing| !is_nested_or_same(existing, &candidate));
    roots.push(candidate);
}

/// 環境変数から Windows モードのスキャン対象ルートを重複なく組み立てる。
pub fn default_roots_from_env(
    userprofile: Option<&OsStr>,
    temp: Option<&OsStr>,
    tmp: Option<&OsStr>,
    system_drive: Option<&OsStr>,
    allow_all_users: bool,
) -> Vec<PathBuf> {
    let drive_root = normalize_system_drive(system_drive);
    let mut roots: Vec<PathBuf> = Vec::new();

    if allow_all_users {
        push_non_overlapping(&mut roots, PathBuf::from(format!("{drive_root}Users")));
        push_non_overlapping(
            &mut roots,
            PathBuf::from(format!("{drive_root}ProgramData")),
        );
    } else if let Some(profile) = userprofile.filter(|v| !v.is_empty()) {
        push_non_overlapping(&mut roots, PathBuf::from(profile));
    }

    if let Some(t) = temp.filter(|v| !v.is_empty()) {
        push_non_overlapping(&mut roots, PathBuf::from(t));
    }
    if let Some(t) = tmp.filter(|v| !v.is_empty()) {
        push_non_overlapping(&mut roots, PathBuf::from(t));
    }
    push_non_overlapping(&mut roots, PathBuf::from(format!("{drive_root}Temp")));

    roots
}

/// 現在の環境変数から Windows モードのデフォルトスキャンルートを返す。
pub fn default_roots() -> Vec<PathBuf> {
    let allow_all_users =
        super::unix::scs_root_allowed(std::env::var_os("SCS_ALLOW_ROOT").as_deref());
    default_roots_from_env(
        std::env::var_os("USERPROFILE").as_deref(),
        std::env::var_os("TEMP").as_deref(),
        std::env::var_os("TMP").as_deref(),
        std::env::var_os("SystemDrive").as_deref(),
        allow_all_users,
    )
}
