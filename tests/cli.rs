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
