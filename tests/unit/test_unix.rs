//! `unix.rs` の単体テスト.

use super::*;

#[test]
fn test_check_reports_errno_as_the_cause() {
    assert_eq!(check(0), Ok(()));
    // SAFETY: 閉じている番号を閉じて, errno を作る
    let failed = check(unsafe { libc::close(-1) });
    assert_eq!(failed, Err(Cause::Os(libc::EBADF)));
}
