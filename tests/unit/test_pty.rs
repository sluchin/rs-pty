//! `pty.rs` の単体テスト.

use super::*;

/// プログラムと引数から, 環境変数を足さないシェルを作ります.
#[cfg(unix)]
fn shell(program: &str, args: &[&str]) -> Shell {
    Shell {
        program: program.to_string(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        env: Vec::new(),
    }
}
#[cfg(unix)]
use std::sync::mpsc;
#[cfg(unix)]
use std::time::Duration;

/// 出力と終了を, チャネルで受け取れる疑似端末を起動します.
#[cfg(unix)]
fn spawn_collecting(
    program: &str,
    args: &[&str],
) -> (PtySession, mpsc::Receiver<String>, mpsc::Receiver<()>) {
    let (out_tx, out_rx) = mpsc::channel();
    let (exit_tx, exit_rx) = mpsc::channel();
    let session = PtySession::spawn(
        &shell(program, args),
        None,
        24,
        80,
        move |text| {
            let _ = out_tx.send(text);
        },
        move || {
            let _ = exit_tx.send(());
        },
    )
    .expect("spawn");
    (session, out_rx, exit_rx)
}

/// `needle` を含むまで出力を集めます. 時間内に現れなければ, それまでの出力で失敗します.
#[cfg(unix)]
fn wait_for(rx: &mpsc::Receiver<String>, needle: &str) -> String {
    let mut all = String::new();
    while !all.contains(needle) {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(text) => all.push_str(&text),
            Err(_) => panic!("{needle:?} が出力に現れない: {all:?}"),
        }
    }
    all
}

#[test]
fn test_default_shell_returns_a_program() {
    assert!(!default_shell().is_empty());
}

#[test]
fn test_shell_from_prefers_a_non_empty_value() {
    assert_eq!(shell_from(Some("/bin/zsh".into()), false), "/bin/zsh");
}

#[test]
fn test_shell_from_falls_back_per_os() {
    assert_eq!(shell_from(None, false), "/bin/sh");
    assert_eq!(shell_from(Some(String::new()), false), "/bin/sh");
    assert_eq!(shell_from(None, true), "cmd.exe");
}

#[test]
fn test_decode_utf8_complete_text() {
    let mut pending = Vec::new();
    assert_eq!(decode_utf8(&mut pending, "héllo".as_bytes()), "héllo");
    assert!(pending.is_empty());
}

#[test]
fn test_decode_utf8_keeps_a_split_character_until_the_rest_arrives() {
    let bytes = "あ".as_bytes();
    let mut pending = Vec::new();
    assert_eq!(decode_utf8(&mut pending, &bytes[..1]), "");
    assert_eq!(pending, &bytes[..1]);
    assert_eq!(decode_utf8(&mut pending, &bytes[1..]), "あ");
    assert!(pending.is_empty());
}

#[test]
fn test_decode_utf8_replaces_invalid_bytes() {
    let mut pending = Vec::new();
    assert_eq!(decode_utf8(&mut pending, b"a\xffb"), "a\u{FFFD}b");
    assert!(pending.is_empty());
}

#[cfg(unix)]
#[test]
fn test_spawn_reports_output_and_exit() {
    let (_session, out_rx, exit_rx) = spawn_collecting("/bin/sh", &["-c", "printf hello"]);
    wait_for(&out_rx, "hello");
    exit_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("終了が通知される");
}

#[cfg(unix)]
#[test]
fn test_spawn_starts_in_the_given_directory() {
    let dir = std::env::temp_dir().canonicalize().expect("temp dir");
    let (out_tx, out_rx) = mpsc::channel();
    let _session = PtySession::spawn(
        &shell("/bin/sh", &["-c", "pwd"]),
        Some(&dir),
        24,
        80,
        move |text| {
            let _ = out_tx.send(text);
        },
        || {},
    )
    .expect("spawn");
    wait_for(&out_rx, dir.to_str().expect("utf-8 path"));
}

/// 起動の失敗を返します.
#[cfg(unix)]
fn spawn_error(program: &str) -> PtyError {
    PtySession::spawn(&shell(program, &[]), None, 24, 80, |_| {}, || {})
        .err()
        .expect("起動に失敗する")
}

#[cfg(unix)]
#[test]
fn test_spawn_failures_carry_the_os_error_number() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("not-executable");
    std::fs::write(&file, "").expect("write");
    let cases = [
        ("/nonexistent/rsterminal-test", libc::ENOENT),
        (file.to_str().expect("utf-8 path"), libc::EACCES),
    ];
    for (program, code) in cases {
        let expected = PtyError::Spawn {
            program: program.to_string(),
            cause: Cause::Os(code),
        };
        assert_eq!(spawn_error(program), expected);
    }
}

#[cfg(unix)]
#[test]
fn test_spawn_passes_the_environment() {
    let (out_tx, out_rx) = mpsc::channel();
    let mut shell = shell("/bin/sh", &["-c", "echo \"$TERM/$RSPTY_TEST\""]);
    shell.env = vec![("RSPTY_TEST".to_string(), "value".to_string())];
    let _session = PtySession::spawn(
        &shell,
        Some(Path::new("/nonexistent")),
        24,
        80,
        move |text| {
            let _ = out_tx.send(text);
        },
        || {},
    )
    .expect("spawn");
    wait_for(&out_rx, "xterm-256color/value");
}

#[cfg(unix)]
#[test]
fn test_resize_changes_the_size_and_drop_ends_the_process() {
    let (session, out_rx, exit_rx) =
        spawn_collecting("/bin/sh", &["-c", "read line; stty size; read line"]);
    session.resize(40, 100).expect("resize");
    let mut session = session;
    session.write("\n").expect("write");
    wait_for(&out_rx, "40 100");
    drop(session);
    exit_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("手放したあとに終了が通知される");
}

#[cfg(unix)]
#[test]
fn test_write_resize_and_kill() {
    let (mut session, out_rx, exit_rx) = spawn_collecting("/bin/cat", &[]);
    session.write("ping\n").expect("write");
    wait_for(&out_rx, "ping");
    session.resize(40, 100).expect("resize");
    session.kill();
    exit_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("kill のあとに終了が通知される");
    // 終了済みのプロセスへの kill も, 失敗にしない
    session.kill();
}

#[test]
fn test_state_without_a_session() {
    let state = PtyState::default();
    assert!(state.write(1, "x").is_err());
    assert!(state.resize(1, 24, 80).is_err());
    state.stop(1);
}

#[cfg(unix)]
#[test]
fn test_state_replace_stops_the_session_with_the_same_id() {
    let state = PtyState::default();
    let (first, _out1, exit1) = spawn_collecting("/bin/cat", &[]);
    state.replace(1, first);
    let (second, out2, _exit2) = spawn_collecting("/bin/cat", &[]);
    state.replace(1, second);
    // 置き換えられた最初の疑似端末は終了する
    exit1
        .recv_timeout(Duration::from_secs(10))
        .expect("置き換えで終了する");
    state.write(1, "pong\n").expect("write");
    wait_for(&out2, "pong");
    state.resize(1, 30, 90).expect("resize");
    state.stop(1);
    assert!(state.write(1, "x").is_err());
}

#[cfg(unix)]
#[test]
fn test_state_keeps_sessions_apart_by_id() {
    let state = PtyState::default();
    let (a, out_a, _exit_a) = spawn_collecting("/bin/cat", &[]);
    let (b, out_b, exit_b) = spawn_collecting("/bin/cat", &[]);
    state.replace(1, a);
    state.replace(2, b);
    state.write(1, "to-a\n").expect("write a");
    state.write(2, "to-b\n").expect("write b");
    assert!(wait_for(&out_a, "to-a").contains("to-a"));
    assert!(!wait_for(&out_b, "to-b").contains("to-a"));
    // 片方を止めても, もう片方は動き続ける
    state.stop(2);
    exit_b
        .recv_timeout(Duration::from_secs(10))
        .expect("終了が通知される");
    state.write(1, "again\n").expect("write a again");
    wait_for(&out_a, "again");
    state.stop(1);
}

#[cfg(unix)]
#[test]
fn test_spawn_passes_the_extra_environment() {
    let (out_tx, out_rx) = mpsc::channel();
    let mut with_env = shell("/bin/sh", &["-c", "echo $RSTERMINAL_TEST"]);
    with_env.env = vec![("RSTERMINAL_TEST".to_string(), "from-env".to_string())];
    let _session = PtySession::spawn(
        &with_env,
        None,
        24,
        80,
        move |text| {
            let _ = out_tx.send(text);
        },
        || {},
    )
    .expect("spawn");
    wait_for(&out_rx, "from-env");
}

/// 書き込みに失敗する書き込み先.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _data: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("broken pipe"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 何もしない本体側.
struct Idle;

impl Control for Idle {
    fn resize(&self, _rows: u16, _cols: u16) -> Result<(), Cause> {
        Err(Cause::Other("closed".to_string()))
    }

    fn kill(&mut self) {}
}

#[test]
fn test_write_and_resize_failures_are_typed() {
    let mut session = PtySession {
        control: Box::new(Idle),
        writer: PtyWriter {
            inner: Arc::new(Mutex::new(Box::new(Broken))),
        },
    };
    let cause = |text: &str| Cause::Other(text.to_string());
    assert_eq!(
        session.write("a"),
        Err(PtyError::Write(cause("broken pipe")))
    );
    assert_eq!(session.resize(1, 1), Err(PtyError::Resize(cause("closed"))));
    session.kill();
    assert!(Broken.flush().is_ok());
}

#[cfg(unix)]
#[test]
fn test_resize_and_kill_work_while_a_write_is_blocked() {
    // 入力を読まないプログラム
    let (mut session, out_rx, exit_rx) =
        spawn_collecting("/bin/sh", &["-c", "stty raw -echo; echo ready; sleep 30"]);
    wait_for(&out_rx, "ready");
    let writer = session.writer();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done_tx.send(writer.write(&"a".repeat(1_000_000)));
    });
    assert!(done_rx.recv_timeout(Duration::from_millis(500)).is_err());
    session.resize(40, 100).expect("resize");
    session.kill();
    exit_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("kill のあとに終了が通知される");
    let written = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("終了のあとに書き込みが戻る");
    assert!(written.is_err());
}

#[cfg(unix)]
#[test]
fn test_state_is_not_stopped_by_a_program_that_reads_nothing() {
    let (session, out_rx, exit_rx) =
        spawn_collecting("/bin/sh", &["-c", "stty raw -echo; echo ready; sleep 30"]);
    let state = PtyState::default();
    state.replace(1, session);
    wait_for(&out_rx, "ready");
    let start = std::time::Instant::now();
    state.write(1, &"a".repeat(1_000_000)).expect("write");
    state.write(1, "b").expect("write");
    state.resize(1, 40, 100).expect("resize");
    state.stop(1);
    assert!(start.elapsed() < Duration::from_secs(5));
    exit_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("終了が通知される");
}

#[cfg(unix)]
#[test]
fn test_state_keeps_the_order_of_a_large_input() {
    let (session, out_rx, _exit_rx) = spawn_collecting(
        "/bin/sh",
        &[
            "-c",
            "stty raw -echo; echo ready; head -c 1000003 | tail -c 3; read a",
        ],
    );
    let state = PtyState::default();
    state.replace(1, session);
    wait_for(&out_rx, "ready");
    state.write(1, &"a".repeat(1_000_000)).expect("write");
    state.write(1, "xyz").expect("write");
    wait_for(&out_rx, "xyz");
    state.stop(1);
}

#[test]
fn test_state_reports_a_failed_write_on_the_next_one() {
    let state = PtyState::default();
    state.replace(
        1,
        PtySession {
            control: Box::new(Idle),
            writer: PtyWriter {
                inner: Arc::new(Mutex::new(Box::new(Broken))),
            },
        },
    );
    // 書き込みは別のスレッドなので, 失敗が伝わるまで待つ
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut result = state.write(1, "a");
    while result.is_ok() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
        result = state.write(1, "b");
    }
    assert!(matches!(result, Err(PtyError::Write(_))));
}
