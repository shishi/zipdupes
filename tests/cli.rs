use std::{fs, io::Write, path::Path, process::Command};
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
        let out = Command::new(env!("CARGO_BIN_EXE_zipdupes"))
            .current_dir(dir)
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
        Command::new(env!("CARGO_BIN_EXE_zipdupes"))
            .current_dir(dir)
            .args(args)
            .arg("--no-db")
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
        "--plan",
        "plan.json"
    ]));
    fs::remove_file(keep).unwrap();
    assert!(!invoke(&["apply", "plan.json"]));
    assert_eq!(fs::read(target).unwrap(), before);
}

#[test]
fn deepen_warning_matches_stats_and_scan_state() {
    fn run(dir: &Path, args: &[&str]) -> (usize, u64, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_zipdupes"))
            .current_dir(dir)
            .args(args)
            .args(["--db", "state.db", "--stats"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        let warnings = err.lines().filter(|l| l.starts_with("警告:")).count();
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
    let out = Command::new(env!("CARGO_BIN_EXE_zipdupes"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    (String::from_utf8(out.stdout).unwrap(), stderr)
}

fn stats_results(stderr: &str) -> u64 {
    let stats = stderr
        .lines()
        .find_map(|l| l.strip_prefix("STATS "))
        .expect("STATS");
    serde_json::from_str::<serde_json::Value>(stats).unwrap()["results"]
        .as_u64()
        .unwrap()
}

fn list_path(p: &Path) -> String {
    fs::canonicalize(p)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "\\\\")
}

#[test]
fn list_outputs_tsv_header_rows_and_stats() {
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
        stdout.lines().collect::<Vec<_>>(),
        [
            "分類\t判定\t書庫A\t書庫B",
            &format!("IDENTICAL\t確認済\t{}\t{}", list_path(&a), list_path(&b))
        ]
    );
    assert_eq!(stats_results(&stderr), 1);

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
    assert_eq!(stdout, "分類\t判定\t書庫A\t書庫B\n");
    assert_eq!(stats_results(&stderr), 0);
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
        stdout.lines().collect::<Vec<_>>(),
        [
            "操作\t分類\t対象\t残す書庫\t対象サイズ(B)",
            &format!(
                "削除\tIDENTICAL\t{}\t{}\t{}",
                list_path(&target),
                list_path(&keeper),
                size
            )
        ]
    );
    assert_eq!(stats_results(&stderr), 1);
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
