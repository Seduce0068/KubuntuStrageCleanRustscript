//! OS 固有のスキャンルート・システム保護パス・起動前権限チェックの隔離層。
//!
//! Linux/Unix の既存挙動を変更せず、Windows モードを独立モジュールとして提供する。

pub mod unix;
pub mod windows;

use std::path::{Path, PathBuf};

/// 起動時の権限チェックを実行する。
pub fn check_startup_privileges() {
    #[cfg(unix)]
    unix::check_startup_privileges();

    #[cfg(windows)]
    windows::check_startup_privileges();
}

/// 現在の OS 向けのデフォルトスキャン対象ルート一覧を返す。
pub fn default_roots() -> Vec<PathBuf> {
    #[cfg(unix)]
    {
        unix::default_roots()
    }
    #[cfg(windows)]
    {
        windows::default_roots()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Vec::new()
    }
}

/// 現在の OS で保護すべきシステム重要ディレクトリか判定する。
pub fn is_system_essential(path: &Path) -> bool {
    #[cfg(unix)]
    {
        unix::is_system_essential(path)
    }
    #[cfg(windows)]
    {
        windows::is_system_essential(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        false
    }
}

/// 現在の OS でスキップすべき仮想・特殊ディレクトリか判定する。
pub fn is_special_path(path: &Path) -> bool {
    #[cfg(unix)]
    {
        unix::is_special_path(path)
    }
    #[cfg(windows)]
    {
        windows::is_special_path(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        false
    }
}
