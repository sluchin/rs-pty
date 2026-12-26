//! 失敗の型の文を確かめる.

use std::io;

use rs_pty::error::{Cause, PtyError};

#[test]
fn test_cause_prefers_the_os_error_number() {
    let cause = Cause::from(io::Error::from_raw_os_error(2));
    assert_eq!((cause.code(), &cause), (Some(2), &Cause::Os(2)));
    assert!(cause.to_string().ends_with("(os error 2)"));
    let cause = Cause::from(io::Error::other("broken"));
    assert_eq!(
        (cause.code(), cause.to_string()),
        (None, "broken".to_string())
    );
}

#[test]
fn test_every_error_has_an_english_sentence() {
    let cause = || Cause::Other("why".to_string());
    let found = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    let cases = [
        (
            PtyError::Open(cause()),
            "Could not open a pseudo terminal: why",
        ),
        (
            PtyError::Spawn {
                program: "sh".to_string(),
                cause: cause(),
            },
            "Could not start the program (sh): why",
        ),
        (PtyError::Read(cause()), "Could not read the output: why"),
        (PtyError::Write(cause()), "Could not write the input: why"),
        (
            PtyError::Resize(cause()),
            "Could not resize the terminal: why",
        ),
        (
            PtyError::NotRunning { id: 3 },
            "The pseudo terminal is not running: 3",
        ),
        (
            PtyError::ShellNotFound {
                name: "ucrt64".to_string(),
                found: Vec::new(),
            },
            "The shell ucrt64 was not found",
        ),
        (
            PtyError::ShellNotFound {
                name: "ucrt64".to_string(),
                found: found(&["msys2", "git-bash"]),
            },
            "The shell ucrt64 was not found (found: msys2, git-bash)",
        ),
    ];
    for (error, sentence) in cases {
        assert_eq!(String::from(error), sentence);
    }
}
