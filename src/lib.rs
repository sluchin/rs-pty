//! 疑似端末 (PTY) の起動と, 起動するシェルの決定.
//!
//! rs-terminal と rs-editor が共通で使う. Tauri のランタイムには依存しない.

/// 疑似端末 (PTY) を起動して, 入出力とサイズ変更を扱うモジュール.
pub mod pty;
/// 起動するシェルを決めるモジュール (MinGW 系の bash を含む).
pub mod shell;
