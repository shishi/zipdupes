mod common;

use std::process::Output;

fn run(args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    common::zipdupes(dir.path())
        .env("LC_ALL", "ja_JP.UTF-8")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_defaults_to_english_even_in_a_japanese_locale() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.to_lowercase().contains("duplicate"), "{text}");
    assert_eq!(text.as_bytes(), run(&["--lang=en", "--help"]).stdout);
}

#[test]
fn japanese_help_accepts_language_before_or_after_the_command() {
    for args in [
        ["--lang", "ja", "find", "--help"],
        ["find", "--lang", "ja", "--help"],
    ] {
        let out = run(&args);
        assert!(out.status.success(), "{out:?}");
        assert!(String::from_utf8(out.stdout).unwrap().contains("重複"));
    }
}

#[test]
fn invalid_language_lists_the_supported_choices() {
    let out = run(&["--lang", "fr", "find", "."]);
    assert_eq!(out.status.code(), Some(2));
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains("en") && error.contains("ja"), "{error}");
}

#[test]
fn implicit_find_treats_language_flags_after_double_dash_as_paths() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("--lang=ja"), b"").unwrap();
    for (opts, expected) in [
        (&[][..], "directory"),
        (&["--lang", "ja"][..], "ディレクトリ"),
    ] {
        let out = common::zipdupes(dir.path())
            .args(opts)
            .args(["--no-db", "--", "--lang=ja"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn switching_warning_language_preserves_the_indexed_hash() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("broken.zip");
    std::fs::write(&archive, b"not a zip").unwrap();
    let invoke = |args: &[&str]| {
        let out = common::zipdupes(dir.path())
            .args(args)
            .args(["--db", "index.db"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        out
    };
    let hashes = || {
        let out = invoke(&["db", "stats"]);
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["with_hash"].clone()
    };
    let en = invoke(&["scan", ".", "--hash-all"]);
    assert!(String::from_utf8(en.stderr).unwrap().contains("Warning:"));
    assert_eq!(hashes(), 1);
    let ja = invoke(&["find", ".", "--lang", "ja"]);
    assert!(String::from_utf8(ja.stderr).unwrap().contains("警告:"));
    assert_eq!(hashes(), 1);
    std::fs::write(archive, b"changed").unwrap();
    invoke(&["find", "."]);
    assert_eq!(hashes(), 0);
}

#[test]
fn saved_language_applies_to_help_unless_overridden_for_one_run() {
    let config = tempfile::tempdir().unwrap();
    let dir = config.path().join("zipdupes");
    std::fs::create_dir(&dir).unwrap();
    let ini = dir.join("zipdupes.ini");
    std::fs::write(
        &ini,
        "[display]\r\nlang = ja\r\n[custom#name]\r\nverified=true\r\n",
    )
    .unwrap();
    let help = |args: &[&str]| {
        let out = common::zipdupes(config.path())
            .args(args)
            .arg("--help")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(help(&[]).contains("表示言語"));
    assert!(help(&["--lang=en"]).contains("Display language"));
    assert!(help(&["find"]).contains("表示言語"));
}
