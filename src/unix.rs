//! Linux と macOS の疑似端末. 失敗の理由を, OS のエラー番号で返します.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{Cause, PtyError};
use crate::pty::{Control, Opened};
use crate::shell::Shell;

/// 子プロセスに引き継がせないように調べる, ファイル記述子の上限.
const MAX_DESCRIPTORS: libc::c_long = 65_536;

/// libc の関数の戻り値が失敗 (-1) なら, `errno` を理由にします.
fn check(result: libc::c_int) -> Result<(), Cause> {
    if result == -1 {
        return Err(Cause::from(io::Error::last_os_error()));
    }
    Ok(())
}

/// 端末の大きさ.
fn window_size(rows: u16, cols: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// 子プロセスに引き継がないようにします.
fn close_on_exec(fd: &OwnedFd) -> Result<(), Cause> {
    // SAFETY: 開いているファイル記述子に, フラグを付けるだけ
    check(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })
}

/// 疑似端末を作って, (本体側, 端末側) を返します.
fn open_pair(rows: u16, cols: u16) -> Result<(OwnedFd, OwnedFd), Cause> {
    let (mut master, mut slave) = (-1, -1);
    let mut size = window_size(rows, cols);
    // SAFETY: 出力先は有効な変数で, 名前と端末の設定は指定しない
    check(unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            // macOS は *mut, Linux は *const を受け取るので, 生のポインターで渡す
            std::ptr::addr_of_mut!(size),
        )
    })?;
    // SAFETY: openpty が成功したので, どちらも開いていて, ほかに持ち主はいない
    let pair = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    close_on_exec(&pair.0)?;
    close_on_exec(&pair.1)?;
    Ok(pair)
}

/// 子プロセスの, プログラムに切り替える直前の準備. シグナルを戻し, 端末を制御端末にします.
// fork した子プロセスの中で動くので, カバレッジを計測できない (起動の試験が, 動きを確かめている).
#[cfg(not(tarpaulin_include))]
fn prepare_child(descriptors: libc::c_int) -> io::Result<()> {
    // SAFETY: どれも, fork のあとに呼んでよい (async-signal-safe な) 関数
    unsafe {
        for signal in [
            libc::SIGCHLD,
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGALRM,
        ] {
            libc::signal(signal, libc::SIG_DFL);
        }
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigprocmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
        if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
            return Err(io::Error::last_os_error());
        }
        // 閉じずにフラグを付ける (起動の失敗を親へ知らせる経路は, 切り替えるまで残す)
        for fd in 3..descriptors {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    Ok(())
}

/// 端末側を入出力にして, プログラムを起動します.
fn start(shell: &Shell, cwd: Option<&Path>, slave: &OwnedFd) -> io::Result<Child> {
    let mut command = Command::new(&shell.program);
    command.args(&shell.args);
    crate::appimage::restore_environment(
        &mut command,
        &std::env::vars_os().collect::<Vec<_>>(),
        std::env::current_exe().ok().as_deref(),
    );
    command.env("TERM", "xterm-256color");
    command.env(
        "SHELL",
        std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()),
    );
    command.envs(shell.env.iter().map(|(name, value)| (name, value)));
    // 指定したディレクトリが無ければ, ホームで起動する
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let Some(directory) = cwd.filter(|path| path.is_dir()).or(home.as_deref()) {
        command.current_dir(directory);
    }
    command.stdin(Stdio::from(slave.try_clone()?));
    command.stdout(Stdio::from(slave.try_clone()?));
    command.stderr(Stdio::from(slave.try_clone()?));
    // SAFETY: sysconf は, 値を調べるだけ
    let limit = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) };
    let descriptors = limit.clamp(3, MAX_DESCRIPTORS) as libc::c_int;
    // SAFETY: prepare_child は, async-signal-safe な関数だけを呼ぶ
    unsafe { command.pre_exec(move || prepare_child(descriptors)) };
    // command は, ここで捨てる. 端末側を手元に残すと, 子の終了を読み取りで検知できない
    command.spawn()
}

/// 起動したプロセスと, 疑似端末の本体側.
struct Master {
    file: File,
    pid: libc::pid_t,
    /// プロセスの終了を待ち終えたか (終えたあとの番号は, ほかのプロセスのものになりうる).
    reaped: Arc<AtomicBool>,
}

impl Control for Master {
    fn resize(&self, rows: u16, cols: u16) -> Result<(), Cause> {
        let size = window_size(rows, cols);
        // SAFETY: 開いている本体側に, 有効な大きさを渡す
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), libc::TIOCSWINSZ as _, &size) })
    }

    fn kill(&mut self) {
        if !self.reaped.load(Ordering::SeqCst) {
            // SAFETY: 待ち終えていない子プロセスに, シグナルを送る
            unsafe { libc::kill(self.pid, libc::SIGHUP) };
        }
    }
}

impl Drop for Master {
    fn drop(&mut self) {
        self.kill();
    }
}

/// 疑似端末を作って, プログラムを起動します.
pub(crate) fn open(
    shell: &Shell,
    cwd: Option<&Path>,
    rows: u16,
    cols: u16,
) -> Result<Opened, PtyError> {
    let (master, slave) = open_pair(rows, cols).map_err(PtyError::Open)?;
    let master = File::from(master);
    let reader = master.try_clone().map_err(|e| PtyError::Read(e.into()))?;
    let writer = master.try_clone().map_err(|e| PtyError::Write(e.into()))?;
    let mut child = start(shell, cwd, &slave).map_err(|e| PtyError::Spawn {
        program: shell.program.clone(),
        cause: e.into(),
    })?;
    let reaped = Arc::new(AtomicBool::new(false));
    let control = Master {
        file: master,
        pid: child.id() as libc::pid_t,
        reaped: Arc::clone(&reaped),
    };
    Ok(Opened {
        control: Box::new(control),
        reader: Box::new(reader),
        writer: Box::new(writer),
        wait: Box::new(move || {
            // 待てなかったとき (失敗) も, プロセスはもう扱えないので, 終了として扱う
            let _ = child.wait();
            reaped.store(true, Ordering::SeqCst);
        }),
    })
}

#[cfg(test)]
#[path = "../tests/unit/test_unix.rs"]
mod tests;
