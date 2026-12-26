//! Windows の疑似端末 (ConPTY). `portable-pty` を使います.
//!
//! `portable-pty` は多くの失敗を文にするので, OS のエラー番号が分からない失敗があります.

use std::path::Path;

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::error::{Cause, PtyError};
use crate::pty::{Control, Opened};
use crate::shell::Shell;

// Windows でだけコンパイルするので, Linux で測るカバレッジからは外す (Windows の CI の試験で確かめる).
#[cfg(not(tarpaulin_include))]
/// `portable-pty` の失敗を理由にします. 元が OS の失敗なら, 番号を使います.
fn cause<E: std::ops::Deref<Target = dyn std::error::Error + Send + Sync>>(error: E) -> Cause {
    error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::raw_os_error)
        .map_or_else(|| Cause::Other(error.to_string()), Cause::Os)
}

// Windows でだけコンパイルするので, Linux で測るカバレッジからは外す (Windows の CI の試験で確かめる).
#[cfg(not(tarpaulin_include))]
/// 端末の大きさ.
fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// 疑似端末の本体側と, プロセスを終了させるもの.
struct Master {
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

// Windows でだけコンパイルするので, Linux で測るカバレッジからは外す (Windows の CI の試験で確かめる).
#[cfg(not(tarpaulin_include))]
impl Control for Master {
    fn resize(&self, rows: u16, cols: u16) -> Result<(), Cause> {
        self.master.resize(size(rows, cols)).map_err(cause)
    }

    fn kill(&mut self) {
        // 終了済みのプロセスへの kill は失敗するが, 目的 (終わっていること) は満たされている
        let _ = self.killer.kill();
    }
}

// Windows でだけコンパイルするので, Linux で測るカバレッジからは外す (Windows の CI の試験で確かめる).
#[cfg(not(tarpaulin_include))]
/// 疑似端末を作って, プログラムを起動します.
pub(crate) fn open(
    shell: &Shell,
    cwd: Option<&Path>,
    rows: u16,
    cols: u16,
) -> Result<Opened, PtyError> {
    let pair = native_pty_system()
        .openpty(size(rows, cols))
        .map_err(|e| PtyError::Open(cause(e)))?;
    let mut command = CommandBuilder::new(&shell.program);
    command.args(&shell.args);
    command.env("TERM", "xterm-256color");
    for (name, value) in &shell.env {
        command.env(name, value);
    }
    if let Some(cwd) = cwd {
        command.cwd(cwd);
    }
    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|e| PtyError::Spawn {
            program: shell.program.clone(),
            cause: cause(e),
        })?;
    let killer = child.clone_killer();
    // 子プロセスの側の端末を手元で閉じないと, 子の終了を, 読み取りが検知できない
    drop(pair.slave);
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| PtyError::Read(cause(e)))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|e| PtyError::Write(cause(e)))?;
    Ok(Opened {
        control: Box::new(Master {
            master: pair.master,
            killer,
        }),
        reader,
        writer,
        wait: Box::new(move || {
            // 待てなかったとき (失敗) も, プロセスはもう扱えないので, 終了として扱う
            let _ = child.wait();
        }),
    })
}
