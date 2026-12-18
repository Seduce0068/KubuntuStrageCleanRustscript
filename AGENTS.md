# AGENTS.md

Repository-level instructions for AI coding agents working on
`Seduce0068/KubuntuStrageCleanRustscript` (`storage-scanner`, AGPL-3.0-or-later).

## Scope & Safety Invariants

- This tool is a **read-only** filesystem scanner (`src/main.rs`) that reports
  large (>100 MiB) and cleanup-candidate directories. Never add destructive
  deletion behavior (`remove_dir_all`, `remove_file`, etc.) unless explicitly
  requested by the user.
- Preserve exclusion of virtual/system paths (`/proc`, `/sys`, `/dev`, `/run`,
  `/snap`, `/boot`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/etc`, `/usr/lib`,
  `/usr/lib64`, `/usr/bin`, `/usr/sbin`, `/usr/include`, `/usr/share`) and
  avoid descending into excluded trees.
- Keep external dependencies minimal (`walkdir` only unless justified) and keep
  `Cargo.lock` committed and consistent with `--locked` builds.

## Verification Gates

Run the same gates enforced by `.github/workflows/ci.yml` before opening a PR:

```bash
cargo fmt --all --check
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings -D clippy::undocumented_unsafe_blocks
```

## CI & PR Governance

- Pin reusable workflows in `.github/workflows/ci.yml` to a full 40-char commit
  SHA of `Seduce0068/workflows` with explicit `runner` and `timeout_minutes`.
- Never embed local `/home/<user>/` paths, hostnames, tokens, or secrets in
  code, tests, or documentation.
- Every PR body must include an `Author-Harness: <dsh|agy|opencode|gemini|human>`
  line (enforced by `.github/workflows/pr-harness-guard.yml`).
