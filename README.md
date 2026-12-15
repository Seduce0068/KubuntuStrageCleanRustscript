# システムストレージスキャン器

システム全体のストレージをスキャンし、巨大で不要なディレクトリを特定する Rust スクリプトです。

## 機能

- **巨大ディレクトリの検出**: 100 MB を超える（100 MiB 超）サイズのディレクトリを特定
- **不要ディレクトリの特定**: キャッシュ、ログ、テストファイル、仮想環境など削除候補となるディレクトリを特定
- **詳細レポート**: 各ディレクトリのサイズと理由を表示

## 使用方法

```bash
# 直接実行（Cargo が依存関係を解決します）
cargo run --release --locked
```

## 対象ディレクトリ

以下のルートディレクトリをスキャンします：
- `/home`
- `/root`
- `/tmp`
- `/var`
- `/opt`
- `/usr`
- `/srv`

## 検出されるカテゴリ

### 大容量ディレクトリ (>100 MB)
- 巨大なプロジェクトディレクトリ
- 古いビルド成果物
- 大きなデータベースキャッシュ
- 他の巨大なアプリケーション

### 不要なディレクトリ（削除候補）
- `node_modules/` - npm/yarn 依存関係（再インストール可能）
- `target/` - Rust/Cargo ビルド成果物（再ビルド可能）
- `build/` - ビルド成果物ディレクトリ（再ビルド可能）
- `.cache/` - ユーザーキャッシュディレクトリ
- `venv/` / `.venv/` / `virtualenv/` - Python 仮想環境（不要な場合再作成可能）
- `test/` / `tests/` / `spec/` / `specs/` - テスト/スペック用ディレクトリ（開発用の場合不要）
- `old/` / `Old/` / `backup/` / `Backup/` / `旧/` / `backups/` - 古いバックアップ/旧バージョンデータ
- `__pycache__/` - Python バイトコードキャッシュ（再生成可能）
- `go-build/` (`.cache/` 以下) - Go ビルドキャッシュ（再生成可能）
- `.local/` - ローカルアプリデータ（キャッシュ含む）
- `*.log` - 名前が `.log` で終わるディレクトリ（個別ログファイル自体は一覧に現れません）
- `tmp/` / `temp/` - 一時ファイル/ディレクトリ
- `.Trash/` / `Trash/` / `.Trash-1000/` - ゴミ箱（空にできる）
- `snap/snapshots/` - Snap 旧バージョンスナップショット

## スキャン対象外

以下のパス配下はスキャンしません（実装の `is_special_path` / `is_system_essential` を参照）:
`/proc`、`/sys`、`/dev`、`/run`、`/snap`、`/boot`、およびシステム必須パス（`/bin`、`/sbin`、`/usr/lib`、`/usr/lib64`、`/usr/bin`、`/usr/sbin`、`/usr/include`、`/usr/share` 等）。

## 出力例

```
=== ストレージスキャン報告 ===
探索ディレクトリ数: 42

所要時間: 12.34 秒

--- 大容量ディレクトリ (100 MB 超え) ---
  パス: /home/user/project/build
    サイズ: 245.6 MB
    理由: サイズが245 MB を超えています（総ストレージに占める割合: 24.6%）

--- 不要なディレクトリ（削除候補） ---
  パス: /home/user/.cache
    サイズ: 12.3 MB
    理由: ユーザーキャッシュディレクトリ
  パス: /home/user/node_modules
    サイズ: 85.2 MB
    理由: npm/yarn 依存関係（再インストール可能）
  パス: /home/user/venv
    サイズ: 45.6 MB
    理由: Python 仮想環境（不要な場合再作成可能）

=== 終了 ===
```

## 注意点

- システムの重要なディレクトリ（/bin, /sbin, /usr/lib, /etc など）はスキャンから除外されます
- 権限のないディレクトリはスキップされます
- 事前ビルドは不要です（`cargo run --release --locked` がビルドして実行します）

## テストと CI

```bash
cargo test
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
```

CI は共通ワークフロー（rust-gates / secret-gates）へ委譲しています（`.github/workflows/ci.yml`）。

## ライセンス

`AGPL-3.0-or-later`（[LICENSE](LICENSE) を参照）。
