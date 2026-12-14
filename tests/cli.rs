mod common;

use std::{fs, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn zip(p: &Path, entries: &[(&str, &str)]) {
    let mut w = ZipWriter::new(fs::File::create(p).unwrap());
    for &(name, text) in entries {
        w.start_file(name, SimpleFileOptions::default()).unwrap();
        w.write_all(text.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn prior_scan_never_masks_modified_data() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let f = dir.join("one.zip");
    zip(&f, &[("a", "before")]);
    let run = |args: &[&str]| {
        let out = common::zipdupes(dir)
            .args(args)
            .args(["--db", "state.db"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        String::from_utf8(out.stdout).unwrap()
    };
    run(&["baseline", "accept", "."]);
    zip(&f, &[("a", "after!")]);
    run(&["scan", ".", "--hash-all"]);
    assert!(run(&["verify", ".", "--deep"]).starts_with("MODIFIED"));
}

#[test]
fn changed_or_missing_keeper_never_authorizes_deletion() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let target = dir.join("b.zip");
    let keep = dir.join("a.zip");
    zip(&target, &[("file", "keep me")]);
    fs::copy(&target, &keep).unwrap();
    let before = fs::read(&target).unwrap();
    let invoke = |args: &[&str]| {
        common::zipdupes(dir)
            .args(args)
            .args(["--db", "state.db"])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(invoke(&[
        "find",
        ".",
        "--modify-from",
        ".",
        "--action",
        "delete",
        "--dry-run"
    ]));
    assert!(invoke(&["apply", "--dry-run"]));
    fs::remove_file(keep).unwrap();
    assert!(invoke(&["show"]));
    assert!(!invoke(&["apply"]));
    assert_eq!(fs::read(target).unwrap(), before);
}

#[test]
fn deepen_warning_matches_stats_and_scan_state() {
    fn run(dir: &Path, args: &[&str]) -> (usize, u64, String) {
        let out = common::zipdupes(dir)
            .args(args)
            .args(["--db", "state.db", "--stats"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        let warnings = err.lines().filter(|l| l.starts_with("Warning:")).count();
        let stats = err
            .lines()
            .find_map(|l| l.strip_prefix("STATS "))
            .expect("STATS");
        let stats: serde_json::Value = serde_json::from_str(stats).unwrap();
        let conn = rusqlite::Connection::open(dir.join("state.db")).unwrap();
        let state: String = conn
            .query_row(
                "SELECT state FROM scans ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        (warnings, stats["warnings"].as_u64().unwrap(), state)
    }
    for bad in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let good = dir.join("a.zip");
        zip(&good, &[("a", "hello")]);
        let other = dir.join("b.zip");
        if bad {
            let mut bytes = fs::read(&good).unwrap();
            bytes[14..18].copy_from_slice(&[0; 4]);
            fs::write(&other, bytes).unwrap();
        } else {
            fs::copy(&good, &other).unwrap();
        }
        for args in [
            &[
                "find",
                ".",
                "--action",
                "delete",
                "--dry-run",
                "--modify-from",
                ".",
            ][..],
            &["verify", ".", "--deep"][..],
        ] {
            let (printed, stats, state) = run(dir, args);
            assert_eq!(printed, usize::from(bad), "{args:?}");
            assert_eq!(stats, u64::from(bad), "{args:?}");
            assert_eq!(state, if bad { "partial" } else { "complete" }, "{args:?}");
        }
    }
}

fn run_success(dir: &Path, args: &[&str]) -> (String, String) {
    let out = common::zipdupes(dir).args(args).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    (String::from_utf8(out.stdout).unwrap(), stderr)
}

fn stats(stderr: &str) -> serde_json::Value {
    let stats = stderr
        .lines()
        .find_map(|l| l.strip_prefix("STATS "))
        .expect("STATS");
    serde_json::from_str(stats).unwrap()
}

fn stats_results(stderr: &str) -> u64 {
    stats(stderr)["results"].as_u64().unwrap()
}

fn run_failure(dir: &Path, args: &[&str]) -> String {
    let out = common::zipdupes(dir).args(args).output().unwrap();
    assert!(!out.status.success(), "{args:?} {out:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn global_options_can_precede_subcommands() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    zip(&dir.join("a.zip"), &[("file", "same")]);
    fs::copy(dir.join("a.zip"), dir.join("b.zip")).unwrap();
    let (csv, log) = run_success(
        dir,
        &[
            "--db=state.db",
            "--stats",
            "--threads",
            "1",
            "find",
            ".",
            "--modify-from=.",
            "--action=delete",
            "--dry-run",
            "--format=csv",
        ],
    );
    assert_eq!(stats_results(&log), 1);
    assert_eq!(
        run_success(dir, &["--db", "state.db", "show", "--format", "csv"]).0,
        csv
    );
    for exists in [false, true] {
        if exists {
            fs::create_dir(dir.join("apply")).unwrap();
        }
        let err = run_failure(dir, &["--db", "state.db", "apply"]);
        assert!(err.contains("find apply"));
        assert!(dir.join("a.zip").exists() && dir.join("b.zip").exists());
    }
}

#[test]
fn command_name_matching_a_path_requires_explicit_usage() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir(dir.join("scan")).unwrap();
    let err = run_failure(dir, &["--db=state.db", "scan", "."]);
    assert!(err.contains("find scan"));
    run_success(dir, &["scan", "--db=state.db", "."]);
    run_success(dir, &["--no-db", "--", "scan"]);
}

#[test]
fn empty_delete_preview_replaces_the_previous_plan() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    zip(&dir.join("a.zip"), &[("file", "same")]);
    fs::copy(dir.join("a.zip"), dir.join("b.zip")).unwrap();
    let preview = |input| {
        run_success(
            dir,
            &[
                "find",
                input,
                "--modify-from",
                input,
                "--action=delete",
                "--dry-run",
                "--format=csv",
                "--stats",
                "--db=state.db",
            ],
        )
    };
    assert_eq!(stats_results(&preview(".").1), 1);
    fs::create_dir(dir.join("empty")).unwrap();
    let (csv, log) = preview("empty");
    assert_eq!(stats_results(&log), 0);
    assert_eq!(csv, "操作,分類,対象,残す書庫,対象サイズ(B)\r\n");
    let (text, _) = run_success(dir, &["show", "--db", "state.db"]);
    assert!(text.contains("Planned operations: 0"));
    assert_eq!(
        run_success(dir, &["show", "--format", "csv", "--db", "state.db"]).0,
        csv
    );
    run_success(dir, &["apply", "--dry-run", "--db", "state.db"]);
    let err = run_failure(dir, &["apply", "--db", "state.db"]);
    assert!(err.contains("contains no targets"));
    assert_eq!(run_success(dir, &["show", "--db", "state.db"]).0, text);
    assert!(dir.join("a.zip").exists() && dir.join("b.zip").exists());
}

#[test]
fn csv_delete_plan_skips_partial_only_archives_unless_full() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    zip(&dir.join("a.zip"), &[("cover", "shared"), ("page", "A")]);
    fs::copy(dir.join("a.zip"), dir.join("b.zip")).unwrap();
    zip(&dir.join("c.zip"), &[("cover", "shared"), ("page", "B")]);
    let run = |mode| {
        run_success(
            dir,
            &[
                "find",
                ".",
                "--modify-from",
                ".",
                "--action",
                "delete",
                "--dry-run",
                "--format",
                "csv",
                "--verification",
                mode,
                "--db",
                "state.db",
                "--stats",
            ],
        )
    };
    let (plan, log) = run("on-delete");
    assert_eq!(log.matches("--verification full").count(), 1, "{log}");
    assert!(log.contains("identical, equivalent, or contained"), "{log}");
    assert!(log.contains("cannot warn about corrupt entries"), "{log}");
    assert_eq!(stats(&log)["expanded"], 2);
    assert_eq!(stats(&log)["candidates"], 3);
    assert_eq!(stats(&log)["paths"], 3);
    let (full, log) = run("full");
    assert!(!log.contains("--verification full"), "{log}");
    assert_eq!(stats(&log)["expanded"], 4);
    assert_eq!(stats_results(&log), 1);
    assert_eq!(plan, full);
}

#[test]
fn find_help_explains_csv_verification_limits() {
    let dir = tempfile::tempdir().unwrap();
    let (help, _) = run_success(dir.path(), &["find", "--help"]);
    assert!(help.contains("cannot warn about corrupt entries"));
    assert!(help.contains("--verification full"));
}

fn list_path(p: &Path) -> String {
    fs::canonicalize(p)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "\\\\")
}

#[test]
fn list_outputs_csv_header_rows_and_stats() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let a = dir.join("a.zip");
    zip(&a, &[("file", "keep me")]);
    let b = dir.join("b.zip");
    fs::copy(&a, &b).unwrap();
    let (stdout, stderr) = run_success(
        dir,
        &["find", ".", "--format", "list", "--no-db", "--stats"],
    );
    assert_eq!(
        stdout,
        format!(
            "分類,判定,書庫A,書庫B\r\nIDENTICAL,確認済,{},{}\r\n",
            list_path(&a),
            list_path(&b)
        )
    );
    assert_eq!(stats_results(&stderr), 1);
    let (csv_stdout, _) = run_success(dir, &["find", ".", "--format", "csv", "--no-db"]);
    assert_eq!(csv_stdout, stdout);

    let empty = dir.join("empty");
    fs::create_dir(&empty).unwrap();
    let (stdout, stderr) = run_success(
        dir,
        &[
            "find",
            empty.to_str().unwrap(),
            "--format",
            "list",
            "--no-db",
            "--stats",
        ],
    );
    assert_eq!(stdout, "分類,判定,書庫A,書庫B\r\n");
    assert_eq!(stats_results(&stderr), 0);
    let (stdout, _) = run_success(
        dir,
        &[
            "find",
            empty.to_str().unwrap(),
            "--format",
            "csv",
            "--no-db",
        ],
    );
    assert_eq!(stdout, "分類,判定,書庫A,書庫B\r\n");
}

#[test]
fn list_dry_run_delete_shows_only_modifiable_target() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let keep_dir = dir.join("keep");
    let mod_dir = dir.join("mod");
    fs::create_dir_all(&keep_dir).unwrap();
    fs::create_dir_all(&mod_dir).unwrap();
    let keeper = keep_dir.join("keeper.zip");
    zip(&keeper, &[("file", "keep me")]);
    let duplicate = keep_dir.join("z-duplicate.zip");
    fs::copy(&keeper, &duplicate).unwrap();
    let target = mod_dir.join("target.zip");
    fs::copy(&keeper, &target).unwrap();
    let partial = mod_dir.join("partial.zip");
    zip(&partial, &[("file", "keep me"), ("extra", "extra")]);
    let paths = [&keeper, &duplicate, &target, &partial];
    let before: Vec<_> = paths.iter().map(|p| fs::read(p).unwrap()).collect();
    let size = fs::metadata(&target).unwrap().len();
    let (stdout, stderr) = run_success(
        dir,
        &[
            "find",
            keep_dir.to_str().unwrap(),
            mod_dir.to_str().unwrap(),
            "--format",
            "list",
            "--modify-from",
            mod_dir.to_str().unwrap(),
            "--action",
            "delete",
            "--dry-run",
            "--no-db",
            "--stats",
        ],
    );
    assert_eq!(
        stdout,
        format!(
            "操作,分類,対象,残す書庫,対象サイズ(B)\r\n削除,IDENTICAL,{},{},{}\r\n",
            list_path(&target),
            list_path(&keeper),
            size
        )
    );
    assert_eq!(stats_results(&stderr), 1);
    let (csv_stdout, _) = run_success(
        dir,
        &[
            "find",
            keep_dir.to_str().unwrap(),
            mod_dir.to_str().unwrap(),
            "--format",
            "csv",
            "--modify-from",
            mod_dir.to_str().unwrap(),
            "--action",
            "delete",
            "--dry-run",
            "--no-db",
        ],
    );
    assert_eq!(csv_stdout, stdout);
    for (path, bytes) in paths.iter().zip(&before) {
        assert_eq!(fs::read(path).unwrap(), *bytes);
    }
}

#[cfg(unix)]
#[test]
fn list_distinguishes_invalid_bytes_from_literal_names() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let first = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"file\xff.zip"));
    zip(&first, &[("file", "shared")]);
    for name in ["file�.zip", r"file\xff.zip"] {
        fs::copy(&first, dir.path().join(name)).unwrap();
    }
    let (rows, _) = run_success(dir.path(), &["find", ".", "--format", "list", "--no-db"]);
    assert!(rows.contains(r"file\xff.zip"));
    assert!(rows.contains(r"file\\xff.zip"));
    assert!(rows.contains("file�.zip"));
}

#[test]
fn list_csv_quotes_comma_in_path() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let a = dir.join("a,b.zip");
    zip(&a, &[("file", "keep me")]);
    let b = dir.join("c,d.zip");
    fs::copy(&a, &b).unwrap();
    let (stdout, _) = run_success(dir, &["find", ".", "--format", "list", "--no-db"]);
    assert!(stdout.starts_with("分類,判定,書庫A,書庫B\r\n"));
    assert!(stdout.ends_with("\r\n"));
    assert!(stdout.contains(&format!("\"{}\"", list_path(&a))));
    assert!(stdout.contains(&format!("\"{}\"", list_path(&b))));
}

#[cfg(unix)]
#[test]
fn list_csv_quotes_quote_in_path() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let a = dir.join("a\"b.zip");
    zip(&a, &[("file", "keep me")]);
    let b = dir.join("c\"d.zip");
    fs::copy(&a, &b).unwrap();
    let (stdout, _) = run_success(dir, &["find", ".", "--format", "csv", "--no-db"]);
    assert!(stdout.starts_with("分類,判定,書庫A,書庫B\r\n"));
    assert!(stdout.ends_with("\r\n"));
    assert!(stdout.contains(&format!("\"{}\"", list_path(&a).replace('"', "\"\""))));
    assert!(stdout.contains(&format!("\"{}\"", list_path(&b).replace('"', "\"\""))));
}

#[test]
fn modify_from_skips_protected_pairs_before_hashing_and_expansion() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for name in ["A", "B", "C"] {
        fs::create_dir(dir.join(name)).unwrap();
    }
    zip(&dir.join("A/unique.zip"), &[("f", "X")]);
    zip(&dir.join("B/one.zip"), &[("f", "shared")]);
    fs::copy(dir.join("B/one.zip"), dir.join("C/two.zip")).unwrap();
    let stats = |extra: &[&str]| {
        let result = common::zipdupes(dir)
            .args([
                "find",
                "B",
                "A",
                "C",
                "--verification",
                "full",
                "--stats",
                "--no-db",
            ])
            .args(extra)
            .output()
            .unwrap();
        let log = String::from_utf8(result.stderr).unwrap();
        assert!(result.status.success(), "{log}");
        let s = log.lines().find_map(|l| l.strip_prefix("STATS ")).unwrap();
        serde_json::from_str::<serde_json::Value>(s).unwrap()
    };
    let protected = stats(&["--modify-from", "A"]);
    for key in ["results", "candidates", "expanded", "hash_bytes"] {
        assert_eq!(protected[key], 0, "{key}");
    }
    assert_eq!(stats(&[])["results"], 1);
    assert_eq!(
        stats(&["--modify-from", "A", "--modify-from", "C"])["results"],
        1
    );
    fs::copy(dir.join("B/one.zip"), dir.join("A/three.zip")).unwrap();
    assert_eq!(stats(&["--modify-from", "A"])["results"], 2);
    assert_eq!(
        stats(&["--modify-from", "A", "--modify-from", "C"])["results"],
        3
    );
}

#[cfg(target_os = "linux")]
#[test]
fn quarantine_rejects_another_volume_before_writing() {
    use std::os::unix::fs::MetadataExt;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let Ok(other) = fs::metadata("/dev/shm") else {
        return;
    };
    if dir.metadata().unwrap().dev() == other.dev() {
        return;
    }
    let target = dir.join("b.zip");
    zip(&target, &[("file", "keep me")]);
    fs::copy(&target, dir.join("a.zip")).unwrap();
    for mode in ["--dry-run", "--auto"] {
        run_success(
            dir,
            &[
                "find",
                ".",
                "--modify-from",
                ".",
                "--action",
                "delete",
                "--dry-run",
                "--db",
                "state.db",
            ],
        );
        let out = common::zipdupes(dir)
            .args([
                "find",
                ".",
                "--modify-from",
                ".",
                "--action",
                "quarantine",
                "--quarantine-dir",
                "/dev/shm",
                "--db",
                "state.db",
            ])
            .arg(mode)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && err.contains("different volume"),
            "{mode:?}: {err}"
        );
        let apply = common::zipdupes(dir)
            .args(["apply", "--db", "state.db"])
            .output()
            .unwrap();
        assert!(!apply.status.success());
        assert!(target.exists() && dir.join("a.zip").exists());
        let conn = rusqlite::Connection::open(dir.join("state.db")).unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM operations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}

fn preview_stats(dir: &Path) -> serde_json::Value {
    let args = [
        "find",
        ".",
        "--action",
        "delete",
        "--modify-from",
        ".",
        "--dry-run",
        "--format",
        "csv",
        "--db",
        "state.db",
        "--stats",
    ];
    run_success(dir, &args);
    let (csv, log) = run_success(dir, &args);
    assert_eq!(csv.lines().count(), 3);
    serde_json::from_str(log.lines().find_map(|l| l.strip_prefix("STATS ")).unwrap()).unwrap()
}

#[test]
fn exact_copies_share_one_integrity_check_but_rehash_both_paths_per_operation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let a = dir.join("a.zip");
    zip(&a, &[("file", "same data")]);
    for name in ["b.zip", "c.zip"] {
        fs::copy(&a, dir.join(name)).unwrap();
    }
    let stats = preview_stats(dir);
    assert_eq!(stats["expanded"], 1);
    assert_eq!(stats["hash_bytes"], 4 * a.metadata().unwrap().len());
}

#[test]
fn shared_keeper_is_expanded_only_once_during_revalidation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for name in ["a.zip", "b.zip", "c.zip"] {
        zip(&dir.join(name), &[(name, "same data")]);
    }
    let stats = preview_stats(dir);
    assert_eq!(stats["expanded"], 6);
    assert_eq!(
        stats["hash_bytes"],
        4 * dir.join("a.zip").metadata().unwrap().len()
    );
}

#[test]
fn planning_hashes_a_unique_size_keeper_once_before_revalidation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let keeper = dir.join("a.zip");
    zip(&keeper, &[("longer entry name", "same data")]);
    for name in ["b.zip", "c.zip"] {
        zip(&dir.join(name), &[(name, "same data")]);
    }
    let stats = preview_stats(dir);
    assert_eq!(
        stats["hash_bytes"],
        3 * keeper.metadata().unwrap().len() + 2 * dir.join("b.zip").metadata().unwrap().len()
    );
}

#[test]
fn remove_empty_dirs_only_prunes_deleted_archives_up_to_the_input_root() {
    for (setting, flag, removed) in [
        (false, None, false),
        (false, Some("--remove-empty-dirs"), true),
        (true, None, true),
        (true, Some("--remove-empty-dirs=false"), false),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for path in [
            "keep",
            "input/a/b",
            "input/unrelated",
            "input/other",
            "input/nested",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        zip(&dir.join("keep/a.zip"), &[("file", "same")]);
        for path in ["input/a/b", "input/other", "input/nested"] {
            fs::copy(dir.join("keep/a.zip"), dir.join(path).join("copy.zip")).unwrap();
        }
        fs::write(dir.join("input/other/.hidden"), b"keep").unwrap();
        if setting {
            fs::create_dir(dir.join("zipdupes")).unwrap();
            fs::write(
                dir.join("zipdupes/zipdupes.toml"),
                "[operation]\nremove_empty_dirs = true\n",
            )
            .unwrap();
        }
        let out = common::zipdupes(dir)
            .args([
                "find",
                "keep",
                "input",
                "input/nested",
                "--modify-from",
                "input",
                "--modify-from",
                "input/nested",
                "--action",
                "delete",
                "--auto",
                "--no-db",
            ])
            .args(flag)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!dir.join("input/a/b/copy.zip").exists());
        assert_eq!(dir.join("input/a").exists(), !removed);
        assert!(dir.join("input/unrelated").is_dir());
        assert!(dir.join("input/other/.hidden").is_file());
        assert!(dir.join("input/nested").is_dir());
        assert!(!dir.join("input/nested/copy.zip").exists());
    }
}

#[test]
fn hardlink_rejects_multiple_modify_from_before_scanning() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::create_dir(dir.join("other")).unwrap();
    let err = run_failure(
        dir,
        &[
            "find",
            ".",
            "other",
            "--modify-from=.",
            "--modify-from=other",
            "--action=hardlink",
            "--dry-run",
            "--db=state.db",
        ],
    );
    assert!(err.contains("--modify-from"), "{err}");
    let db = rusqlite::Connection::open(dir.join("state.db")).unwrap();
    let scans: i64 = db
        .query_row("SELECT COUNT(*) FROM scans", [], |r| r.get(0))
        .unwrap();
    assert_eq!(scans, 0);
}
