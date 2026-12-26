//! `appimage.rs` の単体テスト.

use super::*;

/// 変数の組を作って, 戻した後の変更を返します.
fn changes(vars: &[(&str, &str)], executable: Option<&str>) -> Vec<(String, Option<String>)> {
    let vars: Vec<(OsString, OsString)> = vars
        .iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    let mut command = Command::new("sh");
    restore_environment(&mut command, &vars, executable.map(Path::new));
    let text = |value: &OsStr| value.to_string_lossy().into_owned();
    command
        .get_envs()
        .map(|(name, value)| (text(name), value.map(text)))
        .collect()
}

#[test]
fn test_restore_environment_removes_what_the_appimage_added() {
    let vars = [
        ("APPDIR", "/tmp/app"),
        ("GTK_THEME", "Adwaita:light"),
        ("HOME", "/home/user"),
        ("PATH", "/tmp/app/usr/bin/:/usr/local/bin:/usr/bin"),
        ("PYTHONHOME", "/tmp/app/usr/"),
        ("XDG_DATA_DIRS", "/tmp/app/usr/share/:/usr/share:"),
        ("LD_LIBRARY_PATH", "/tmp/app/usr/lib/:/tmp/app/lib/:"),
        ("OTHER", "/tmp/application"),
    ];
    let expected = [
        ("APPDIR", None),
        ("GTK_THEME", None),
        ("LD_LIBRARY_PATH", None),
        ("PATH", Some("/usr/local/bin:/usr/bin")),
        ("PYTHONHOME", None),
        ("XDG_DATA_DIRS", Some("/usr/share")),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|(name, value)| (name.to_string(), value.map(str::to_string)))
        .collect();
    assert_eq!(changes(&vars, Some("/tmp/app/usr/bin/app")), expected);
}

#[test]
fn test_restore_environment_keeps_everything_outside_an_appimage() {
    let path = ("PATH", "/tmp/app/usr/bin:/usr/bin");
    assert!(changes(&[path], Some("/tmp/app/usr/bin/app")).is_empty());
    for appdir in ["", "/", "relative"] {
        let vars = [("APPDIR", appdir), path];
        assert!(changes(&vars, Some("/usr/bin/app")).is_empty());
    }
    let vars = [("APPDIR", "/tmp/app"), path];
    assert!(changes(&vars, Some("/usr/bin/app")).is_empty());
    assert!(changes(&vars, None).is_empty());
}
