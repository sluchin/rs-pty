//! AppImage で動くアプリの環境変数を, 端末の中のプロセスに引き継がせないようにします.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::process::Command;

/// AppImage の起動の仕組みが値を決める変数. 元の値は分からないので, 取り除く.
const REMOVED: [&str; 7] = [
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "GDK_BACKEND",
    "GTK_THEME",
    "PYTHONDONTWRITEBYTECODE",
];

/// `:` で区切った値から, `appdir` の下の場所を取り除きます.
///
/// 戻り値の外側の `None` は変更なし, 内側の `None` は変数ごと取り除くことを表します.
fn without_appdir(value: &OsStr, appdir: &Path) -> Option<Option<OsString>> {
    let parts: Vec<&[u8]> = value.as_bytes().split(|&byte| byte == b':').collect();
    let inside = |part: &[u8]| Path::new(OsStr::from_bytes(part)).starts_with(appdir);
    if !parts.iter().any(|part| inside(part)) {
        return None;
    }
    let kept: Vec<&[u8]> = parts
        .into_iter()
        .filter(|part| !part.is_empty() && !inside(part))
        .collect();
    Some((!kept.is_empty()).then(|| OsString::from_vec(kept.join(&b':'))))
}

/// 実行ファイルが AppImage の中にあれば, AppImage が足した環境変数を `command` から戻します.
pub(crate) fn restore_environment(
    command: &mut Command,
    vars: &[(OsString, OsString)],
    executable: Option<&Path>,
) {
    let Some(appdir) = vars
        .iter()
        .find(|(name, _)| name == "APPDIR")
        .map(|(_, value)| Path::new(value))
        // 空や `/` では, すべての場所が中にあることになる
        .filter(|appdir| appdir.is_absolute() && appdir.parent().is_some())
    else {
        return;
    };
    // AppImage の中の端末から起動した別のアプリでは, 変数を変えない
    if !executable.is_some_and(|path| path.starts_with(appdir)) {
        return;
    }
    for (name, value) in vars {
        if REMOVED.iter().any(|removed| name == removed) {
            command.env_remove(name);
            continue;
        }
        match without_appdir(value, appdir) {
            Some(Some(restored)) => {
                command.env(name, restored);
            }
            Some(None) => {
                command.env_remove(name);
            }
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/test_appimage.rs"]
mod tests;
