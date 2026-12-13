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
