//! 疑似端末 (PTY) を起動して, 入出力とサイズ変更を扱うモジュール.
//!
//! Tauri のランタイムに依存しない (出力は, 呼び出し側が渡す関数で受け取る).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(windows)]
use crate::portable as backend;
#[cfg(unix)]
use crate::unix as backend;

use crate::error::{Cause, PtyError};
use crate::shell::Shell;

/// 1 回の読み取りで受け取る最大のバイト数.
const READ_BUFFER_BYTES: usize = 4096;

/// OS ごとの疑似端末の, 本体側の操作.
pub(crate) trait Control: Send {
    /// 大きさを変えます.
    fn resize(&self, rows: u16, cols: u16) -> Result<(), Cause>;
    /// 中のプロセスを終了します. すでに終了していても, 何もしません.
    fn kill(&mut self);
}

/// OS ごとの処理が作った, 起動済みの疑似端末.
pub(crate) struct Opened {
    /// 本体側の操作.
    pub(crate) control: Box<dyn Control>,
    /// 出力の読み取り側.
    pub(crate) reader: Box<dyn Read + Send>,
    /// 入力の書き込み側.
    pub(crate) writer: Box<dyn Write + Send>,
    /// プロセスの終了を待つ処理.
    pub(crate) wait: Box<dyn FnOnce() + Send>,
}

/// 起動するシェルの既定値を返します.
///
/// 環境変数 `SHELL` (Windows では `COMSPEC`) があればその値, 無ければ `/bin/sh` (Windows では `cmd.exe`).
///
/// # Returns
///
/// シェルの実行ファイルのパス.
pub fn default_shell() -> String {
    let name = if cfg!(windows) { "COMSPEC" } else { "SHELL" };
    shell_from(std::env::var(name).ok(), cfg!(windows))
}

/// 環境変数の値から, シェルを決めます.
///
/// # Arguments
///
/// * `value` - 環境変数の値. 未設定なら [`None`].
/// * `windows` - Windows かどうか.
///
/// # Returns
///
/// 値が空でなければその値. 未設定か空なら, OS の既定のシェル.
fn shell_from(value: Option<String>, windows: bool) -> String {
    match value {
        Some(shell) if !shell.is_empty() => shell,
        _ if windows => "cmd.exe".to_string(),
        _ => "/bin/sh".to_string(),
    }
}

/// 読み取ったバイト列を, UTF-8 の文字列にします.
///
/// 読み取りの区切りで, 1 文字の途中で切れたバイト列は `pending` に残し, 次の呼び出しで続きと結合します.
/// 不正なバイト列は U+FFFD に置き換えます.
///
/// # Arguments
///
/// * `pending` - 前回までに残った, 文字の途中のバイト列. 今回の残りで更新される.
/// * `chunk` - 今回読み取ったバイト列.
///
/// # Returns
///
/// 完全な文字になった部分の文字列.
pub fn decode_utf8(pending: &mut Vec<u8>, chunk: &[u8]) -> String {
    pending.extend_from_slice(chunk);
    let mut out = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(text) => {
                out.push_str(text);
                pending.clear();
                return out;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                out.push_str(std::str::from_utf8(&pending[..valid]).unwrap_or_default());
                match error.error_len() {
                    Some(invalid) => {
                        out.push(char::REPLACEMENT_CHARACTER);
                        pending.drain(..valid + invalid);
                    }
                    None => {
                        pending.drain(..valid);
                        return out;
                    }
                }
            }
        }
    }
}

/// 終了の知らせを, まだ出していなければ, 出します (2 つのスレッドから呼ばれても, 1 回だけ).
///
/// # Arguments
///
/// * `on_exit` - 終了を受け取る関数 (出したあとは, 空になる).
fn notify_exit<E: FnOnce()>(on_exit: &Mutex<Option<E>>) {
    let callback = on_exit.lock().ok().and_then(|mut slot| slot.take());
    if let Some(callback) = callback {
        callback();
    }
}

/// 疑似端末への書き込み側. 写しは, 同じ書き込み側を使います.
///
/// 中のプログラムが入力を読まないと, 書き込みは戻りません. 画面を止めたくないアプリは,
/// これを別のスレッドに渡して書きます. その間も, [`PtySession`] の大きさの変更と終了は使えます.
#[derive(Clone)]
pub struct PtyWriter {
    inner: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl PtyWriter {
    /// 疑似端末に文字列を書き込みます.
    ///
    /// # Arguments
    ///
    /// * `data` - 書き込む文字列.
    ///
    /// # Returns
    ///
    /// 成功した場合は [`Ok`]. 書き込みに失敗した場合は, [`PtyError::Write`].
    pub fn write(&self, data: &str) -> Result<(), PtyError> {
        let mut writer = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        writer
            .write_all(data.as_bytes())
            .and_then(|()| writer.flush())
            .map_err(|e| PtyError::Write(e.into()))
    }
}

/// 起動した 1 つの疑似端末 (と, その中で動くプロセス).
pub struct PtySession {
    /// 本体側の操作 (大きさの変更と, 終了).
    control: Box<dyn Control>,
    /// 疑似端末への書き込み側.
    writer: PtyWriter,
}

impl PtySession {
    /// 疑似端末を作って, プログラムを起動します.
    ///
    /// 出力は別のスレッドで読み取り, `on_output` に文字列で渡します. プログラムが終了して読み取りが終わったら, `on_exit` を 1 回呼びます.
    ///
    /// # Arguments
    ///
    /// * `shell` - 起動するプログラムと, 引数と, 追加する環境変数.
    /// * `cwd` - プログラムを起動するディレクトリ. [`None`] なら, 引き継ぐ.
    /// * `rows` - 行数.
    /// * `cols` - 桁数.
    /// * `on_output` - 出力を受け取る関数.
    /// * `on_exit` - 終了を受け取る関数.
    ///
    /// # Returns
    ///
    /// 成功した場合は起動した [`PtySession`]. 疑似端末の作成かプログラムの起動に失敗した場合は, [`PtyError`].
    pub fn spawn<O, E>(
        shell: &Shell,
        cwd: Option<&Path>,
        rows: u16,
        cols: u16,
        on_output: O,
        on_exit: E,
    ) -> Result<Self, PtyError>
    where
        O: Fn(String) + Send + 'static,
        E: FnOnce() + Send + 'static,
    {
        let opened = backend::open(shell, cwd, rows, cols)?;
        let (control, writer, wait) = (opened.control, opened.writer, opened.wait);
        let mut reader = opened.reader;
        // 終了の知らせは, 読み取りの終わりと, プロセスの終了の, 早いほうで 1 回だけ出す.
        // Windows (ConPTY) は, プロセスが終わっても, 疑似端末を閉じるまで読み取りが終わらないので, プロセスの終了も待つ.
        let on_exit = Arc::new(Mutex::new(Some(on_exit)));
        let exit_after_wait = Arc::clone(&on_exit);
        thread::spawn(move || {
            wait();
            notify_exit(&exit_after_wait);
        });
        thread::spawn(move || {
            let mut buffer = [0u8; READ_BUFFER_BYTES];
            let mut pending = Vec::new();
            // 読み取りの失敗 (子プロセスの終了を含む) は, 出力の終わりとして扱う
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                let text = decode_utf8(&mut pending, &buffer[..read]);
                if !text.is_empty() {
                    on_output(text);
                }
            }
            notify_exit(&on_exit);
        });
        let writer = PtyWriter {
            inner: Arc::new(Mutex::new(writer)),
        };
        Ok(Self { control, writer })
    }

    /// 疑似端末に文字列を書き込みます (キー入力の送信).
    ///
    /// # Arguments
    ///
    /// * `data` - 書き込む文字列.
    ///
    /// # Returns
    ///
    /// 成功した場合は [`Ok`]. 書き込みに失敗した場合は, [`PtyError::Write`].
    pub fn write(&mut self, data: &str) -> Result<(), PtyError> {
        self.writer.write(data)
    }

    /// 書き込み側を返します (別のスレッドで書くとき).
    pub fn writer(&self) -> PtyWriter {
        self.writer.clone()
    }

    /// 疑似端末の大きさを変えます.
    ///
    /// # Arguments
    ///
    /// * `rows` - 行数.
    /// * `cols` - 桁数.
    ///
    /// # Returns
    ///
    /// 成功した場合は [`Ok`]. 失敗した場合は, [`PtyError::Resize`].
    pub fn resize(&self, rows: u16, cols: u16) -> Result<(), PtyError> {
        self.control.resize(rows, cols).map_err(PtyError::Resize)
    }

    /// 疑似端末の中のプロセスを終了します. すでに終了していても, エラーにしません.
    pub fn kill(&mut self) {
        self.control.kill();
    }
}

/// アプリが管理する疑似端末. ID (フロントエンドが決める) ごとに 1 つ持つ.
#[derive(Default)]
pub struct PtyState {
    /// 起動中の疑似端末.
    sessions: Mutex<HashMap<u32, Entry>>,
}

/// [`PtyState`] が持つ, 1 つの疑似端末.
struct Entry {
    /// 疑似端末.
    session: PtySession,
    /// 書き込みのスレッドへの送り先.
    input: Sender<String>,
}

impl PtyState {
    /// 疑似端末を登録します. 同じ ID の疑似端末があれば, 終了させて置き換えます.
    ///
    /// # Arguments
    ///
    /// * `id` - 疑似端末の ID.
    /// * `session` - 新しい疑似端末.
    pub fn replace(&self, id: u32, session: PtySession) {
        // 読まないプログラムへの書き込みは戻らないので, 疑似端末ごとのスレッドで順に書く
        let writer = session.writer();
        let (input, queue) = channel::<String>();
        // 書けなかったら終える. 以後の送りが失敗して, 呼び出し側に伝わる
        thread::spawn(move || queue.iter().try_for_each(|data| writer.write(&data)));
        if let Some(mut old) = self.lock().insert(id, Entry { session, input }) {
            old.session.kill();
        }
    }

    /// 指定した疑似端末に文字列を書き込みます. 書き終わるのを待ちません (順に, 別のスレッドで書きます).
    ///
    /// # Arguments
    ///
    /// * `id` - 疑似端末の ID.
    /// * `data` - 書き込む文字列.
    ///
    /// # Returns
    ///
    /// 成功した場合は [`Ok`]. 疑似端末が無いか, 前の書き込みに失敗していた場合は, [`PtyError`].
    pub fn write(&self, id: u32, data: &str) -> Result<(), PtyError> {
        self.lock()
            .get(&id)
            .ok_or(PtyError::NotRunning { id })?
            .input
            .send(data.to_string())
            .map_err(|_| {
                PtyError::Write(std::io::Error::from(std::io::ErrorKind::BrokenPipe).into())
            })
    }

    /// 指定した疑似端末の大きさを変えます.
    ///
    /// # Arguments
    ///
    /// * `id` - 疑似端末の ID.
    /// * `rows` - 行数.
    /// * `cols` - 桁数.
    ///
    /// # Returns
    ///
    /// 成功した場合は [`Ok`]. 疑似端末が無いか, 失敗した場合は, [`PtyError`].
    pub fn resize(&self, id: u32, rows: u16, cols: u16) -> Result<(), PtyError> {
        self.lock()
            .get(&id)
            .ok_or(PtyError::NotRunning { id })?
            .session
            .resize(rows, cols)
    }

    /// 指定した疑似端末を終了して, 手放します. 無ければ何もしません.
    ///
    /// # Arguments
    ///
    /// * `id` - 疑似端末の ID.
    pub fn stop(&self, id: u32) {
        if let Some(mut entry) = self.lock().remove(&id) {
            entry.session.kill();
        }
    }

    /// 内部の錠を取ります. 他のスレッドが錠を持ったまま失敗していても, 中身をそのまま使います.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Entry>> {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "../tests/unit/test_pty.rs"]
mod tests;
