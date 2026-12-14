mod common;

use std::{fs, io::Write};
use zip::{ZipWriter, write::SimpleFileOptions};

#[test]
fn csv_deletes_only_selected_preview_rows_in_batches() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let keeper = root.join("a.zip");
    let mut zip = ZipWriter::new(fs::File::create(&keeper).unwrap());
    zip.start_file("entry", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"same").unwrap();
    zip.finish().unwrap();
    fs::create_dir(root.join("batch")).unwrap();
    let one = root.join("batch/b,copy.zip");
    let two = root.join("c.zip");
    fs::copy(&keeper, &one).unwrap();
    fs::hard_link(&one, &two).unwrap();

    let run = |args: &[&str], success: bool| {
        let out = common::zipdupes(root)
            .args(args)
            .args(["--db", "state.db"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            success,
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    run(&["show"], false);
    assert!(!root.join("state.db").exists());
    let report = run(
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
        ],
        true,
    );
    let show_csv = ["show", "--format", "csv"];
    let text = run(&["show"], true);
    let created = text.lines().find(|line| line.contains("UTC")).unwrap();
    assert!(text.contains("Action: Delete") && text.contains("Planned operations: 2"));
    assert!(text.contains("b,copy.zip") && text.contains("c.zip"));
    assert_eq!(run(&show_csv, true), report);
    let lines: Vec<_> = report.lines().collect();
    assert_eq!(lines.len(), 3);
    let first = lines.iter().find(|s| s.contains("b,copy.zip")).unwrap();
    let second = lines.iter().find(|s| s.contains("c.zip")).unwrap();
    let apply = ["apply", "--csv", "batch.csv", "--remove-empty-dirs"];
    let csv = root.join("batch.csv");
    for invalid in [
        first.to_string(),
        second.replace("a.zip", "wrong.zip"),
        second.replace("削除", "隔離"),
        second.replace("IDENTICAL", "SUBSET"),
    ] {
        fs::write(&csv, format!("{}\n{first}\n{invalid}\n", lines[0])).unwrap();
        run(&apply, false);
        assert!(one.exists() && two.exists());
    }
    fs::write(&csv, format!("{}\n", lines[0])).unwrap();
    run(&apply, false);
    fs::write(&csv, format!("{}\n{first}\n", lines[0])).unwrap();
    run(
        &[
            "apply",
            "--csv",
            "batch.csv",
            "--dry-run",
            "--remove-empty-dirs",
        ],
        true,
    );
    assert!(one.exists() && two.exists());
    run(&apply, true);
    assert!(!one.exists() && two.exists() && keeper.exists());
    assert!(!root.join("batch").exists());
    run(&apply, false);
    let remaining = run(&["show"], true);
    assert!(remaining.contains(created) && remaining.contains("Planned operations: 1"));
    assert_eq!(
        run(&show_csv, true),
        format!("{}\r\n{second}\r\n", lines[0])
    );
    fs::write(&csv, format!("{}\n{second}\n", lines[0])).unwrap();
    run(&apply, true);
    assert!(!two.exists() && keeper.exists());
    run(&["apply"], false);
    run(&["show"], false);
}
