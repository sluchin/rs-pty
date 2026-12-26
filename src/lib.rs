//! 疑似端末 (PTY) の起動と, 起動するシェルの決定.
//!
//! rs-terminal と rs-editor が共通で使う. Tauri のランタイムには依存しない.

#[cfg(unix)]
mod appimage;
/// 疑似端末とシェルの失敗の型.
pub mod error;
#[cfg(windows)]
mod portable;
/// 疑似端末 (PTY) を起動して, 入出力とサイズ変更を扱うモジュール.
pub mod pty;
/// 起動するシェルを決めるモジュール (MinGW 系の bash を含む).
pub mod shell;
#[cfg(unix)]
mod unix;
