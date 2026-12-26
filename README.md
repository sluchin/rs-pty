# rs-pty

疑似端末 (PTY) の起動と、起動するシェルの決定を行う Rust の crate。rs-terminal と rs-editor が共通で使う。Tauri のランタイムには依存しない。

## 内容

- `pty`: 疑似端末の起動、入力、サイズの変更、終了。出力と終了は、呼び出し側が渡す関数で受け取る。ID ごとの管理 (`PtyState`) を含む。Linux と macOS は `libc` で、Windows は `portable-pty` で実装する。
- `error`: 失敗の型。
- `shell`: 起動するシェルの決定。Windows では、MinGW / MSYS2 / Git Bash の bash を見つけて使える。

## 失敗の扱い

失敗は `error::PtyError` で返す。種類が「何に失敗したか」を、`error::Cause` が理由を表す。

- `Cause::Os` は OS のエラー番号 (Unix の `errno`、Windows の `GetLastError` の値)。表示すると、OS の文になる。OS の言語で出すには、アプリで `setlocale` を呼ぶ。
- `Cause::Other` は、番号が分からないときの、下の層が返した文。Windows では、`portable-pty` が多くの失敗を文にする。

`PtyError` を表示すると英語の文になる。ほかの言語の文は、種類で場合分けして、呼び出し側が作る。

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
