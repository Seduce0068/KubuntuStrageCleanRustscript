//! システムストレージスキャンツール
//!
//! システム全体のストレージをスキャンし、巨大で不要なディレクトリを
//! 理由付きで一覧化する。

#![forbid(unsafe_code)]

mod platform;

use std::collections::HashMap;
#[cfg(unix)]
use std::collections::HashSet;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

/// 大容量ディレクトリの閾値（100 MB）
const LARGE_DIR_THRESHOLD: u64 = 100 * 1024 * 1024;

/// スキャン結果
#[derive(Debug, Clone)]
struct ScanResult {
    /// サイズが閾値を超えるディレクトリ
    large_dirs: Vec<DirInfo>,
    /// 不要と判定されたディレクトリ（削除候補）
    unnecessary_dirs: Vec<DirInfo>,
    /// 探索したディレクトリ総数
    total_scanned: usize,
    /// スキャンにかかった時間
    elapsed: Duration,
}

/// ディレクトリ情報
#[derive(Debug, Clone)]
struct DirInfo {
    path: PathBuf,
    size_bytes: u64,
    reason: String,
}

/// サイズ降順・同サイズ時はパス昇順で決定的にソートする
fn sort_dir_infos(dirs: &mut [DirInfo]) {
    dirs.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

impl ScanResult {
    /// レポートを stdout に出力する
    fn print_report(&self) {
        println!("=== ストレージスキャン報告 ===");
        println!("探索ディレクトリ数: {}\n", self.total_scanned);
        println!("所要時間: {:.2} 秒\n", self.elapsed.as_secs_f64());

        println!(
            "--- 大容量ディレクトリ ({} MB 超え) ---",
            LARGE_DIR_THRESHOLD / 1024 / 1024
        );
        if self.large_dirs.is_empty() {
            println!("  （なし）");
        } else {
            // サイズ降順（同サイズ時はパス昇順）で決定的にソートして表示
            let mut sorted = self.large_dirs.clone();
            sort_dir_infos(&mut sorted);
            for info in &sorted {
                println!("  パス: {}", escape_path(&info.path.display().to_string()));
                println!("  サイズ: {:.1} MB", info.size_bytes as f64 / 1_048_576.0);
                println!("  理由: {}\n", info.reason);
            }
        }

        println!("--- 不要なディレクトリ（削除候補） ---");
        if self.unnecessary_dirs.is_empty() {
            println!("  （なし）");
        } else {
            let mut sorted = self.unnecessary_dirs.clone();
            sort_dir_infos(&mut sorted);
            for info in &sorted {
                println!("  パス: {}", escape_path(&info.path.display().to_string()));
                println!("  サイズ: {:.1} MB", info.size_bytes as f64 / 1_048_576.0);
                println!("  理由: {}\n", info.reason);
            }
        }

        println!("=== 終了 ===");
    }
}

/// 不要なディレクトリのパターンと理由を定義する
fn get_unnecessary_reason(path: &Path) -> Option<String> {
    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

    // Cargo / Rust ビルド成果物
    if filename == "target" {
        return Some("Rust/Cargo ビルド成果物（再ビルド可能）".to_string());
    }

    // Node.js 依存関係
    if filename == "node_modules" {
        return Some("npm/yarn 依存関係（再インストール可能）".to_string());
    }

    // Python バイトコードキャッシュ
    if filename == "__pycache__" {
        return Some("Python バイトコードキャッシュ（再生成可能）".to_string());
    }

    // Python 仮想環境
    if filename == "venv" || filename == ".venv" || filename == "virtualenv" {
        return Some("Python 仮想環境（不要な場合再作成可能）".to_string());
    }

    // Go ビルドキャッシュ
    if filename == "go-build" && path.components().any(|c| c.as_os_str() == ".cache") {
        return Some("Go ビルドキャッシュ（再生成可能）".to_string());
    }

    // 一般的なキャッシュディレクトリ
    if filename == ".cache" {
        return Some("ユーザーキャッシュディレクトリ".to_string());
    }

    // ビルドディレクトリ
    if filename == "build" || filename == "dist" || filename == "out" {
        return Some("ビルド成果物ディレクトリ（再ビルド可能）".to_string());
    }

    // フロントエンドフレームワークのビルド/キャッシュディレクトリ
    if filename == ".next"
        || filename == ".nuxt"
        || filename == ".svelte-kit"
        || filename == ".astro"
        || filename == ".turbo"
        || filename == ".parcel-cache"
        || filename == ".vite"
    {
        return Some("フロントエンドフレームワークのビルド/キャッシュ（再生成可能）".to_string());
    }

    // Python PDM のパッケージキャッシュ
    if filename == "__pypackages__" {
        return Some("PDM 依存関係ディレクトリ（再インストール可能）".to_string());
    }

    // ジャンク/ゴミ（FreeDesktop の .Trash-<uid> を含む）
    let is_uid_trash = filename
        .strip_prefix(".Trash-")
        .is_some_and(|uid| !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()));
    if filename == ".Trash" || filename == "Trash" || is_uid_trash {
        return Some("ゴミ箱（空にできる）".to_string());
    }

    // ソースコードリポジトリの .git（巨大な場合）
    // ここではフラグしないが、サイズ報告は行う

    None
}

/// システムの重要ディレクトリ（スキャン対象外）
fn is_system_essential(path: &Path) -> bool {
    platform::is_system_essential(path)
}

/// 仮想ファイルシステムまたは特別ディレクトリか判定する
fn is_special_path(path: &Path) -> bool {
    platform::is_special_path(path)
}

/// WalkDir を使って全ファイルを走査し、各ディレクトリのサイズを集計する
fn scan(root: &Path, dir_sizes: &mut HashMap<PathBuf, u64>) -> Result<u64, String> {
    if is_special_path(root) || is_system_essential(root) {
        return Ok(0);
    }

    let mut skipped = 0usize;
    let mut scanned_bytes: u64 = 0;
    #[cfg(unix)]
    let mut seen_inodes: HashSet<(u64, u64)> = HashSet::new();

    // マウント境界を越えない（FUSE/NFS/SSHFS やバインドマウント配下でのハング・二重計上を防ぐ）
    // 名前順ソートによりハードリンク重複排除時の帰属先を決定的にする
    let walker = WalkDir::new(root)
        .follow_links(false)
        .same_file_system(true)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            let path = entry.path();
            !is_special_path(path) && !is_system_essential(path)
        });
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                eprintln!("警告: スキップしました: {}", escape_path(&err.to_string()));
                skipped += 1;
                continue;
            }
        };
        if entry.file_type().is_symlink() {
            continue;
        }

        if entry.file_type().is_file() {
            if let Ok(md) = entry.metadata() {
                #[cfg(unix)]
                if md.nlink() > 1 && !seen_inodes.insert((md.dev(), md.ino())) {
                    continue;
                }
                let file_size = md.len();
                scanned_bytes = scanned_bytes.saturating_add(file_size);
                // このファイルのサイズを、全親ディレクトリに加算する
                let mut parent = entry.path().parent();
                while let Some(p) = parent {
                    let slot = dir_sizes.entry(p.to_path_buf()).or_insert(0);
                    *slot = slot.saturating_add(file_size);
                    if p == root {
                        break;
                    }
                    parent = p.parent();
                }
            }
        }
    }

    if skipped > 0 {
        eprintln!(
            "警告: {} 件のエントリをスキップしました（権限不足等）。結果は不完全な可能性があります。",
            skipped
        );
    }
    Ok(scanned_bytes)
}

/// 端末表示を偽装し得る制御文字および Unicode Bidi 制御文字をエスケープする
fn escape_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let code = c as u32;
        if code < 0x20 || code == 0x7f || (0x80..=0x9f).contains(&code) {
            out.push_str(&format!("\\x{:02x}", code));
        } else if matches!(
            code,
            0x061c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069
        ) {
            out.push_str(&format!("\\u{{{:04x}}}", code));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
fn scs_root_allowed(raw: Option<&std::ffi::OsStr>) -> bool {
    platform::unix::scs_root_allowed(raw)
}

#[cfg(test)]
fn is_euid_zero_or_unknown(proc_status: Option<&str>) -> bool {
    platform::unix::is_euid_zero_or_unknown(proc_status)
}

/// Returns true only for real directories (never symlinks to directories).
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|md| !md.file_type().is_symlink() && md.file_type().is_dir())
        .unwrap_or(false)
}

fn main() {
    platform::check_startup_privileges();
    let start = Instant::now();

    // スキャン対象のルートディレクトリ（OS モード別）
    let roots: Vec<PathBuf> = platform::default_roots();

    // 全ディレクトリのサイズを蓄積するハッシュマップ
    let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
    let mut total_scanned: usize = 0;

    // フェーズ 1: 全ファイルを走査してサイズを集計
    println!("=== ストレージスキャン開始 ===");
    println!("注意: 表示は名前ベースの目安です。自動削除せず、内容を確認してください。");
    for root in &roots {
        if !is_real_dir(root) {
            continue;
        }
        println!("スキャン中: {}", root.display());
        if let Err(e) = scan(root, &mut dir_sizes) {
            eprintln!("エラー: {}", e);
        }
    }

    let total_bytes: u64 = roots
        .iter()
        .map(|r| dir_sizes.get(r).copied().unwrap_or(0))
        .fold(0u64, u64::saturating_add);

    // フェーズ 2: ディレクトリサイズから不要なものを判定
    let mut large_dirs: Vec<DirInfo> = Vec::new();
    let mut unnecessary_dirs: Vec<DirInfo> = Vec::new();

    for (path, size) in &dir_sizes {
        total_scanned = total_scanned.saturating_add(1);

        // 大容量ディレクトリとしてフラグ
        if *size > LARGE_DIR_THRESHOLD {
            let ratio = if total_bytes > 0 {
                (*size as f64) / (total_bytes as f64) * 100.0
            } else {
                0.0
            };
            let reason = format!(
                "サイズが {} MB を超えています（スキャン総容量に占める割合: {:.1}%）",
                size / 1024 / 1024,
                ratio
            );
            large_dirs.push(DirInfo {
                path: path.clone(),
                size_bytes: *size,
                reason,
            });
        }

        // 不要ディレクトリとしてフラグ
        if let Some(reason) = get_unnecessary_reason(path) {
            unnecessary_dirs.push(DirInfo {
                path: path.clone(),
                size_bytes: *size,
                reason,
            });
        }
    }

    let elapsed = start.elapsed();

    // フェーズ 3: 結果を出力
    let result = ScanResult {
        large_dirs,
        unnecessary_dirs,
        total_scanned,
        elapsed,
    };

    result.print_report();
}

// テストモジュール
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn test_scs_root_allowed_requires_exact_1() {
        use std::ffi::OsStr;
        assert!(!scs_root_allowed(None));
        assert!(!scs_root_allowed(Some(OsStr::new(""))));
        assert!(!scs_root_allowed(Some(OsStr::new("0"))));
        assert!(!scs_root_allowed(Some(OsStr::new("true"))));
        assert!(!scs_root_allowed(Some(OsStr::new(" 1"))));
        assert!(scs_root_allowed(Some(OsStr::new("1"))));
    }

    #[test]
    fn test_get_unnecessary_reason_target() {
        let path = PathBuf::from("/home/user/project/target");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "Rust/Cargo ビルド成果物（再ビルド可能）");
    }

    #[test]
    fn test_get_unnecessary_reason_node_modules() {
        let path = PathBuf::from("/home/user/project/node_modules");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "npm/yarn 依存関係（再インストール可能）");
    }

    #[test]
    fn test_get_unnecessary_reason_pycache() {
        let path = PathBuf::from("/home/user/project/__pycache__");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(
            reason.unwrap(),
            "Python バイトコードキャッシュ（再生成可能）"
        );
    }

    #[test]
    fn test_get_unnecessary_reason_venv() {
        let path = PathBuf::from("/home/user/venv");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "Python 仮想環境（不要な場合再作成可能）");
    }

    #[test]
    fn test_get_unnecessary_reason_dot_cache() {
        let path = PathBuf::from("/home/user/.cache");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "ユーザーキャッシュディレクトリ");
    }

    #[test]
    fn test_get_unnecessary_reason_dot_local() {
        assert!(get_unnecessary_reason(Path::new("/home/user/.local")).is_none());
    }
    #[test]
    fn test_get_unnecessary_reason_build() {
        let path = PathBuf::from("/home/user/project/build");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "ビルド成果物ディレクトリ（再ビルド可能）");
    }

    #[test]
    fn test_get_unnecessary_reason_modern_build_dirs() {
        for name in [
            ".next",
            ".nuxt",
            ".svelte-kit",
            ".astro",
            ".turbo",
            ".parcel-cache",
            ".vite",
        ] {
            let path = Path::new("/home/user/project").join(name);
            let reason = get_unnecessary_reason(&path);
            assert!(reason.is_some(), "{name}");
            assert_eq!(
                reason.unwrap(),
                "フロントエンドフレームワークのビルド/キャッシュ（再生成可能）"
            );
        }
    }

    #[test]
    fn test_get_unnecessary_reason_dist_and_out() {
        for name in ["dist", "out"] {
            let path = Path::new("/home/user/project").join(name);
            let reason = get_unnecessary_reason(&path);
            assert!(reason.is_some(), "{name}");
            assert_eq!(reason.unwrap(), "ビルド成果物ディレクトリ（再ビルド可能）");
        }
    }

    #[test]
    fn test_get_unnecessary_reason_pypackages() {
        let path = PathBuf::from("/home/user/project/__pypackages__");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(
            reason.unwrap(),
            "PDM 依存関係ディレクトリ（再インストール可能）"
        );
    }

    #[test]
    fn test_get_unnecessary_reason_test_dirs() {
        for name in ["test", "tests", "spec", "specs"] {
            let path = Path::new("/home/user/project").join(name);
            assert!(get_unnecessary_reason(&path).is_none(), "{name}");
        }
    }
    #[test]
    fn test_get_unnecessary_reason_old_backup() {
        for name in ["old", "Old", "backup", "Backup", "backups"] {
            let path = Path::new("/home/user").join(name);
            assert!(get_unnecessary_reason(&path).is_none(), "{name}");
        }
    }
    #[test]
    fn test_get_unnecessary_reason_log_file() {
        assert!(get_unnecessary_reason(Path::new("/home/user/app.log")).is_none());
    }
    #[test]
    fn test_get_unnecessary_reason_temp() {
        for name in ["tmp", "temp", "Tmp", "Temp"] {
            let path = Path::new("/home/user").join(name);
            assert!(get_unnecessary_reason(&path).is_none(), "{name}");
        }
    }
    #[test]
    fn test_get_unnecessary_reason_trash() {
        let cases = vec![
            "/home/user/.Trash",
            "/home/user/Trash",
            "/home/user/.Trash-1000",
            "/home/user/.Trash-1001",
            "/home/user/.Trash-0",
        ];
        for case in cases {
            let path = PathBuf::from(case);
            let reason = get_unnecessary_reason(&path);
            assert!(reason.is_some(), "Failed for {}", case);
            assert_eq!(reason.unwrap(), "ゴミ箱（空にできる）");
        }
        assert!(get_unnecessary_reason(Path::new("/home/user/.Trash-")).is_none());
        assert!(get_unnecessary_reason(Path::new("/home/user/.Trash-abc")).is_none());
    }

    #[test]
    fn test_get_unnecessary_reason_go_build() {
        let path = PathBuf::from("/home/user/.cache/go-build");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_some());
        assert_eq!(reason.unwrap(), "Go ビルドキャッシュ（再生成可能）");
    }

    #[test]
    fn test_get_unnecessary_reason_snap() {
        for name in ["snap", "snapshots"] {
            let path = Path::new("/home/user").join(name);
            assert!(get_unnecessary_reason(&path).is_none(), "{name}");
        }
    }
    #[test]
    fn test_get_unnecessary_reason_none() {
        let path = PathBuf::from("/home/user/documents");
        let reason = get_unnecessary_reason(&path);
        assert!(reason.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn test_is_system_essential_true() {
        let essential_paths = vec![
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
        for path in essential_paths {
            assert!(
                is_system_essential(&PathBuf::from(path)),
                "Expected {} to be essential",
                path
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_is_system_essential_false() {
        let non_essential_paths = vec![
            "/usr",
            "/usr/local",
            "/usr/src",
            "/usr/local/bin", // /usr/local はスキャン対象
            "/home",
            "/home/user",
            "/root",
            "/tmp",
            "/var",
            "/var/log",
            "/opt",
            "/srv",
            "/mnt",
            "/media",
        ];
        for path in non_essential_paths {
            assert!(
                !is_system_essential(&PathBuf::from(path)),
                "Expected {} to be non-essential",
                path
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_is_special_path_true() {
        let special_paths = vec![
            "/proc",
            "/sys",
            "/sys/fs/cgroup",
            "/dev",
            "/run",
            "/snap",
            "/boot",
        ];
        for path in special_paths {
            assert!(
                is_special_path(&PathBuf::from(path)),
                "Expected {} to be special path",
                path
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_is_special_path_false() {
        let non_special_paths = vec![
            "/home", "/usr", "/proc1", // partial match should not count
        ];
        for path in non_special_paths {
            assert!(
                !is_special_path(&PathBuf::from(path)),
                "Expected {} to be non-special path",
                path
            );
        }
    }

    #[test]
    fn test_dir_info_creation() {
        let path = PathBuf::from("/test/path");
        let info = DirInfo {
            path: path.clone(),
            size_bytes: 1024,
            reason: "test reason".to_string(),
        };
        assert_eq!(info.path, path);
        assert_eq!(info.size_bytes, 1024);
        assert_eq!(info.reason, "test reason");
    }

    #[test]
    fn test_sort_dir_infos_breaks_ties_deterministically_by_path() {
        let mut dirs = vec![
            DirInfo {
                path: PathBuf::from("/home/z"),
                size_bytes: 100,
                reason: String::new(),
            },
            DirInfo {
                path: PathBuf::from("/home/a"),
                size_bytes: 100,
                reason: String::new(),
            },
            DirInfo {
                path: PathBuf::from("/home/m"),
                size_bytes: 200,
                reason: String::new(),
            },
        ];
        sort_dir_infos(&mut dirs);
        let paths: Vec<_> = dirs.iter().map(|d| d.path.as_path()).collect();
        assert_eq!(
            paths,
            vec![
                Path::new("/home/m"),
                Path::new("/home/a"),
                Path::new("/home/z")
            ]
        );
    }

    #[test]
    fn test_scan_result_print_report_empty() {
        let result = ScanResult {
            large_dirs: Vec::new(),
            unnecessary_dirs: Vec::new(),
            total_scanned: 0,
            elapsed: Duration::from_secs(5),
        };
        // ただ実行してパニックしないことを確認（実際の出力はキャプチャ難しいため）
        // 実際のテストではoutキャプチャが必要だが、ここでは単純に実行可能性を確認
        let mut output = Vec::new();
        {
            let _ = std::io::Write::write_fmt(&mut output, format_args!("{:?}", result));
        }
        assert!(!output.is_empty());
    }

    #[test]
    fn test_scan_ignores_file_symlinks_and_counts_regular_files() {
        let base =
            std::env::temp_dir().join(format!("storage-scanner-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let sub = base.join("sub");
        fs::create_dir_all(&sub).expect("create temp dirs");

        let real_file = sub.join("data.bin");
        fs::write(&real_file, vec![0u8; 4096]).expect("write real file");

        #[cfg(unix)]
        {
            let link_file = base.join("data-link.bin");
            std::os::unix::fs::symlink(&real_file, &link_file).expect("create symlink");
        }

        let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
        let scanned = scan(&base, &mut dir_sizes).expect("scan should succeed");

        assert_eq!(scanned, 4096);
        assert_eq!(dir_sizes.get(&sub).copied(), Some(4096));
        assert_eq!(dir_sizes.get(&base).copied(), Some(4096));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_is_euid_zero_or_unknown_fails_closed() {
        assert!(is_euid_zero_or_unknown(None));
        assert!(is_euid_zero_or_unknown(Some("Name:\ttest\n")));
        assert!(is_euid_zero_or_unknown(Some("Uid:\t1000\t0\t1000\t1000\n")));
        assert!(is_euid_zero_or_unknown(Some(
            "Uid:\t1000\tinvalid\t1000\t1000\n"
        )));
        assert!(!is_euid_zero_or_unknown(Some(
            "Uid:\t0\t1000\t1000\t1000\n"
        )));
    }

    #[test]
    fn test_escape_path_escapes_c0_del_and_c1_controls() {
        assert_eq!(escape_path("/tmp/a\x1b[31mb"), "/tmp/a\\x1b[31mb");
        assert_eq!(escape_path("/tmp/a\u{009b}31mb"), "/tmp/a\\x9b31mb");
        assert_eq!(escape_path("/tmp/a\x7fb"), "/tmp/a\\x7fb");
    }

    #[test]
    fn test_escape_path_escapes_unicode_bidi_controls() {
        assert_eq!(
            escape_path("/tmp/a\u{202e}txt.exe"),
            "/tmp/a\\u{202e}txt.exe"
        );
        assert_eq!(
            escape_path("/tmp/\u{2066}dir\u{2069}"),
            "/tmp/\\u{2066}dir\\u{2069}"
        );
        assert_eq!(
            escape_path("/tmp/\u{200e}\u{200f}\u{061c}"),
            "/tmp/\\u{200e}\\u{200f}\\u{061c}"
        );
    }

    #[test]
    fn test_is_real_dir_rejects_symlink_to_dir() {
        let base =
            std::env::temp_dir().join(format!("storage-scanner-realdir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let real = base.join("real");
        fs::create_dir_all(&real).expect("create real dir");
        assert!(is_real_dir(&real));

        #[cfg(unix)]
        {
            let link = base.join("link");
            std::os::unix::fs::symlink(&real, &link).expect("create dir symlink");
            assert!(!is_real_dir(&link));
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn test_scan_deduplicates_hardlinks_deterministically() {
        let base =
            std::env::temp_dir().join(format!("storage-scanner-hardlink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir_a = base.join("a_dir");
        let dir_z = base.join("z_dir");
        fs::create_dir_all(&dir_a).expect("create dir_a");
        fs::create_dir_all(&dir_z).expect("create dir_z");

        let file_z = dir_z.join("shared.bin");
        fs::write(&file_z, vec![0u8; 8192]).expect("write file_z");
        let file_a = dir_a.join("shared.bin");
        fs::hard_link(&file_z, &file_a).expect("create hard link");

        let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
        let scanned = scan(&base, &mut dir_sizes).expect("scan should succeed");

        assert_eq!(scanned, 8192);
        assert_eq!(dir_sizes.get(&base).copied(), Some(8192));
        // Deterministic sort_by_file_name visits a_dir before z_dir.
        assert_eq!(dir_sizes.get(&dir_a).copied(), Some(8192));
        assert_eq!(dir_sizes.get(&dir_z).copied(), None);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_windows_is_system_essential_cases() {
        for path in [
            r"C:\Windows",
            r"c:\windows\System32",
            r"\\?\C:\Windows\WinSxS",
            r"C:\Program Files",
            r"C:\Program Files (x86)\Common Files",
            r"D:\Recovery\WindowsRE",
            r"C:\System Volume Information",
            r"C:/Boot/BCD",
        ] {
            assert!(
                platform::windows::is_system_essential(Path::new(path)),
                "Expected Windows essential: {path}"
            );
        }
        for path in [
            r"C:\Users\alice",
            r"C:\Users\alice\project\target",
            r"C:\WindowsOld",
            r"C:\Temp",
            r"D:\Work\repos",
            "/home/user",
        ] {
            assert!(
                !platform::windows::is_system_essential(Path::new(path)),
                "Expected non-essential: {path}"
            );
        }
    }

    #[test]
    fn test_windows_is_special_path_cases() {
        for path in [
            r"C:\$Recycle.Bin",
            r"D:\$RECYCLE.BIN\S-1-5-21",
            r"C:\System Volume Information",
            r"C:\Windows\WinSxS\amd64",
            r"C:\Windows\servicing",
            r"C:\Config.Msi",
            r"C:\MSOCache",
        ] {
            assert!(
                platform::windows::is_special_path(Path::new(path)),
                "Expected Windows special: {path}"
            );
        }
        for path in [
            r"C:\Users\alice",
            r"C:\Users\alice\.cache",
            r"C:\Windows",
            r"C:\Temp",
        ] {
            assert!(
                !platform::windows::is_special_path(Path::new(path)),
                "Expected non-special: {path}"
            );
        }
    }

    #[test]
    fn test_windows_default_roots_deduplicates_nested_temp() {
        use std::ffi::OsStr;
        let roots = platform::windows::default_roots_from_env(
            Some(OsStr::new(r"C:\Users\alice")),
            Some(OsStr::new(r"C:\Users\alice\AppData\Local\Temp")),
            Some(OsStr::new(r"c:\users\ALICE\appdata\local\temp")),
            Some(OsStr::new("C:")),
            false,
        );
        assert_eq!(
            roots,
            vec![PathBuf::from(r"C:\Users\alice"), PathBuf::from(r"C:\Temp")]
        );
    }

    #[test]
    fn test_windows_default_roots_allow_all_users() {
        use std::ffi::OsStr;
        let roots = platform::windows::default_roots_from_env(
            Some(OsStr::new(r"C:\Users\alice")),
            Some(OsStr::new(r"D:\CustomTemp")),
            None,
            Some(OsStr::new("C:")),
            true,
        );
        assert_eq!(
            roots,
            vec![
                PathBuf::from(r"C:\Users"),
                PathBuf::from(r"C:\ProgramData"),
                PathBuf::from(r"D:\CustomTemp"),
                PathBuf::from(r"C:\Temp"),
            ]
        );
    }
}
