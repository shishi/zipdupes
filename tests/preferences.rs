mod common;

use std::{fs, path::Path, process::Output};

fn configure(dir: &Path, toml: &str) {
    let settings = dir.join("zipdupes");
    fs::create_dir_all(&settings).unwrap();
    fs::write(settings.join("zipdupes.toml"), toml).unwrap();
}

fn run(dir: &Path, args: &[&str]) -> Output {
    common::zipdupes(dir)
        .env("XDG_DATA_HOME", dir)
        .env("LOCALAPPDATA", dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn settings_has_its_own_entry_point() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["settings", "--help"]);
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("zipdupes settings")
    );
}

#[test]
fn saved_database_and_stats_apply_to_implicit_find() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let db = dir.join("selected.sqlite3");
    configure(
        dir,
        &format!(
            "[display]\nstats=true\n[database]\npath='{}'\n",
            db.display()
        ),
    );
    let once = run(dir, &["--stats=false", "--no-db", "."]);
    assert!(once.status.success(), "{once:?}");
    assert!(!db.exists());
    assert!(!String::from_utf8(once.stderr).unwrap().contains("STATS "));

    let out = run(dir, &["."]);
    assert!(out.status.success(), "{out:?}");
    assert!(db.is_file());
    assert!(String::from_utf8(out.stderr).unwrap().contains("STATS "));
}

#[test]
fn invalid_ratio_is_rejected_before_opening_the_index() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    configure(dir, "[search]\nmin_jaccard=1.2\n");
    assert!(run(dir, &["--help"]).status.success());
    let out = run(dir, &["find", ".", "--db", "state.db", "--lang", "ja"]);
    assert!(!out.status.success());
    assert!(!dir.join("state.db").exists());
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("search.min_jaccard の値が不正")
    );
}

#[test]
fn toml_overrides_legacy_language_without_rewriting_either_file() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let text = "[display]\nlang = \"ja\" # saved\n";
    configure(dir, text);
    let ini = dir.join("zipdupes/zipdupes.ini");
    let old = "[display]\nlang=en\n";
    fs::write(&ini, old).unwrap();
    let help = |args: &[&str]| {
        let out = run(dir, args);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(help(&["--lang", "en", "--help"]).contains("Display language"));
    assert!(help(&["--help"]).contains("表示言語"));
    assert_eq!(fs::read_to_string(ini).unwrap(), old);
    assert_eq!(
        fs::read_to_string(dir.join("zipdupes/zipdupes.toml")).unwrap(),
        text
    );
}

#[test]
fn stale_quarantine_directory_does_not_block_deletion_plans() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    configure(
        dir,
        &format!(
            "[operation]\nquarantine_dir='{}'\n",
            dir.join("missing").display()
        ),
    );
    let out = run(
        dir,
        &[
            "find",
            ".",
            "--modify-from",
            ".",
            "--action",
            "delete",
            "--dry-run",
            "--no-db",
        ],
    );
    assert!(out.status.success(), "{out:?}");
}
