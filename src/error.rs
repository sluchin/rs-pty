//! 疑似端末とシェルの失敗の型.
//!
//! 何に失敗したかを [`PtyError`] の種類で, 理由を [`Cause`] で表します. [`std::fmt::Display`] は英語の文です.
//! 別の言語の文は, 種類で分けて, 呼び出し側が作ります.

use std::fmt;
use std::io;

/// 失敗の理由.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    /// OS のエラー番号 (Unix の `errno`, Windows の `GetLastError` の値).
    Os(i32),
    /// 番号が分からないときの, 下の層が返した文.
    Other(String),
}

impl Cause {
    /// OS のエラー番号. 分からなければ [`None`].
    pub fn code(&self) -> Option<i32> {
        match self {
            Self::Os(code) => Some(*code),
            Self::Other(_) => None,
        }
    }
}

impl fmt::Display for Cause {
    /// 番号があれば OS の文 (`... (os error 2)`), 無ければ下の層の文にします.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os(code) => io::Error::from_raw_os_error(*code).fmt(f),
            Self::Other(detail) => f.write_str(detail),
        }
    }
}

impl From<io::Error> for Cause {
    fn from(error: io::Error) -> Self {
        error
            .raw_os_error()
            .map_or_else(|| Self::Other(error.to_string()), Self::Os)
    }
}

/// 疑似端末とシェルの失敗.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyError {
    /// 疑似端末を作れない.
    Open(Cause),
    /// プログラムを起動できない.
    Spawn {
        /// 起動しようとしたプログラム.
        program: String,
        /// 理由.
        cause: Cause,
    },
    /// 出力を読む準備ができない.
    Read(Cause),
    /// 入力を書けない.
    Write(Cause),
    /// 大きさを変えられない.
    Resize(Cause),
    /// 指定した ID の疑似端末が無い.
    NotRunning {
        /// 疑似端末の ID.
        id: u32,
    },
    /// 名前で指定した MinGW 系のシェルが無い.
    ShellNotFound {
        /// 指定した名前.
        name: String,
        /// 見つかったシェルの名前.
        found: Vec<String>,
    },
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(cause) => write!(f, "Could not open a pseudo terminal: {cause}"),
            Self::Spawn { program, cause } => {
                write!(f, "Could not start the program ({program}): {cause}")
            }
            Self::Read(cause) => write!(f, "Could not read the output: {cause}"),
            Self::Write(cause) => write!(f, "Could not write the input: {cause}"),
            Self::Resize(cause) => write!(f, "Could not resize the terminal: {cause}"),
            Self::NotRunning { id } => write!(f, "The pseudo terminal is not running: {id}"),
            Self::ShellNotFound { name, found } if found.is_empty() => {
                write!(f, "The shell {name} was not found")
            }
            Self::ShellNotFound { name, found } => {
                let found = found.join(", ");
                write!(f, "The shell {name} was not found (found: {found})")
            }
        }
    }
}

impl std::error::Error for PtyError {}

impl From<PtyError> for String {
    /// 文字列で失敗を返す呼び出し側 (Tauri のコマンドなど) が, `?` で使えるようにします.
    fn from(error: PtyError) -> Self {
        error.to_string()
    }
}
