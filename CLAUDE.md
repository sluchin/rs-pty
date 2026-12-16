# プロジェクト設定

rs-pty は、疑似端末 (PTY) の起動と、起動するシェルの決定を行う Rust の crate。rs-terminal と rs-editor が git 依存で使う。

## 構成

- `src/pty.rs`: 疑似端末 (`portable-pty`)。Tauri に依存しない。
- `src/shell.rs`: 起動するシェルの決定。ファイルと環境変数の調べ方は、関数で渡して、テストする。
- `tests/unit/test_pty.rs`: `pty.rs` の単体テスト (`#[path]` の子モジュールとして組み込む)。`tests/test_shell.rs`: 結合テスト。

## 規約

- カバレッジは 100% を保つ (`cargo tarpaulin --engine llvm --all-features --fail-under 100`)。タイミングで通る行が変わる枝は、作らない。
- 公開する関数と構造体には、`///` のドキュメントコメントを付ける (日本語、文末は「.」)。
- 実行時のコードで `unwrap()` と `expect()` を避ける。
- 公開する API を変えたら、rs-terminal と rs-editor の両方で動くことを確かめる。

## コミット

- コミットメッセージは英語で、Conventional Commits の形式 (`type(scope): description`)。`Co-Authored-By` などの帰属行は付けない。
- ユーザーに依頼されたときだけ、commit と push をする。
