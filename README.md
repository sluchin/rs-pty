# rs-pty

疑似端末 (PTY) の起動と、起動するシェルの決定を行う Rust の crate。rs-terminal と rs-editor が共通で使う。Tauri のランタイムには依存しない。

## 内容

- `pty`: 疑似端末の起動、入力、サイズの変更、終了。出力と終了は、呼び出し側が渡す関数で受け取る。ID ごとの管理 (`PtyState`) を含む。
- `shell`: 起動するシェルの決定。Windows では、MinGW / MSYS2 / Git Bash の bash を見つけて使える。

## 使い方

`Cargo.toml` に、git の依存を書く。

```toml
rs-pty = { git = "https://github.com/sluchin/rs-pty" }
```

`ShellChoice` に `specta::Type` を付けるには、`specta` の feature を使う (tauri-specta で TypeScript の型を作るアプリ向け)。

```toml
rs-pty = { git = "https://github.com/sluchin/rs-pty", features = ["specta"] }
```

## 開発

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo tarpaulin --engine llvm --all-features --fail-under 100
```

カバレッジは 100% を保つ。

## ライセンス

GPL-3.0-or-later
