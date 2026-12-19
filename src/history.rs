use crate::language::{tr, trf};
use crate::{
    db::{Db, decode, encode},
    model::*,
    os,
    scan::{Scan, member},
};
use anyhow::{Result, ensure};
use rusqlite::params;
use std::{collections::BTreeMap, path::PathBuf};

pub fn finish(
    db: &Db,
    id: i64,
    state: &str,
    target: &std::path::Path,
    link: Option<&str>,
) -> Result<()> {
    let tx = db.0.unchecked_transaction()?;
    if matches!(state, "done" | "recovered") {
        if let Some(link) = link {
            let s = os::stamp(target)?;
            ensure!(
                s.id == link,
                tr("The link target changed", "リンク先が変わりました")
            );
            tx.execute(
                "INSERT OR IGNORE INTO files(id,size,mtime,changed) VALUES(?,?,?,?)",
                params![s.id, i64::try_from(s.size)?, s.modified, s.changed],
            )?;
            tx.execute("INSERT INTO paths VALUES(?,?,unixepoch()) ON CONFLICT(path) DO UPDATE SET file_id=excluded.file_id,seen_at=excluded.seen_at",params![encode(target),link])?;
        } else {
            tx.execute("DELETE FROM paths WHERE path=?", [encode(target)])?;
        }
    }
    tx.execute(
        "UPDATE operations SET state=? WHERE id=?",
        params![state, id],
    )?;
    tx.commit()?;
    Ok(())
}
pub fn init(db: &Db) -> Result<()> {
    db.0.execute_batch("
 CREATE TABLE IF NOT EXISTS saved_plan(slot INTEGER PRIMARY KEY CHECK(slot=1), payload BLOB NOT NULL);
 CREATE TABLE IF NOT EXISTS scans(id INTEGER PRIMARY KEY, at_sec INTEGER NOT NULL DEFAULT(unixepoch()),scope TEXT NOT NULL,state TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS baselines(path BLOB PRIMARY KEY NOT NULL,hash TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS verifications(at_sec INTEGER NOT NULL DEFAULT(unixepoch()),path BLOB NOT NULL,state TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS verification_errors(verification INTEGER PRIMARY KEY,detail TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS operations(id INTEGER PRIMARY KEY,at_sec INTEGER NOT NULL DEFAULT(unixepoch()),action TEXT NOT NULL,target BLOB NOT NULL,original TEXT NOT NULL,state TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS destinations(operation INTEGER PRIMARY KEY REFERENCES operations(id),path BLOB NOT NULL,file_id TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS pending_links(operation INTEGER PRIMARY KEY REFERENCES operations(id),path BLOB NOT NULL);")?;
    let mut stmt=db.0.prepare("SELECT o.id,o.action,o.target,o.original,d.path,d.file_id,t.path FROM operations o LEFT JOIN destinations d ON d.operation=o.id LEFT JOIN pending_links t ON t.operation=o.id WHERE o.state='pending'")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let action: String = row.get(1)?;
        let target = decode(&row.get::<_, Vec<u8>>(2)?);
        let original: String = row.get(3)?;
        let expected: Option<String> = row.get(5)?;
        let current = os::stamp(&target).ok().map(|s| s.id);
        let gone = matches!(target.try_exists(), Ok(false));
        let success = match action.as_str() {
            "Delete" => gone,
            "Hardlink" => expected.is_some() && current == expected,
            "Quarantine" => {
                gone && os::stamp(&decode(&row.get::<_, Vec<u8>>(4)?))
                    .is_ok_and(|s| s.id == original)
            }
            _ => false,
        };
        if let Some(p) = row.get::<_, Option<Vec<u8>>>(6)? {
            let p = decode(&p);
            if p.parent() == target.parent()
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(".zipdupes-"))
                && os::stamp(&p).is_ok_and(|s| Some(s.id) == expected)
            {
                let keeper = decode(&row.get::<_, Vec<u8>>(4)?);
                if keeper != p
                    && os::stamp(&keeper).is_ok_and(|s| s.links > 1 && Some(s.id) == expected)
                    && crate::scan::canonical(&p).is_ok_and(|real| real == p)
                {
                    std::fs::remove_file(p)?;
                } else {
                    eprintln!(
                        "{}",
                        trf!(
                            "Kept the temporary link because the archive to keep could not be verified: {}",
                            "残す書庫を確認できないため一時リンクを残しました: {}",
                            p.display()
                        )
                    );
                }
            }
        }
        let (state, ja) = if success {
            ("recovered", "復旧済み")
        } else if current.as_ref() == Some(&original) {
            ("unchanged", "変更なし")
        } else {
            ("unknown", "不明")
        };
        eprintln!(
            "{}",
            trf!(
                "Checked an interrupted operation: {} {}",
                "中断した操作を確認しました: {} {}",
                target.display(),
                tr(state, ja)
            )
        );
        finish(
            db,
            id,
            state,
            &target,
            if action == "Hardlink" {
                expected.as_deref()
            } else {
                None
            },
        )?;
    }
    Ok(())
}
pub fn verify(db: &Db, roots: &[PathBuf], scan: &Scan, accept: bool, deep: bool) -> Result<()> {
    let tx = db.0.unchecked_transaction()?;
    let mut old = BTreeMap::new();
    let mut stmt = tx.prepare("SELECT path,hash FROM baselines")?;
    for row in stmt.query_map([], |r| {
        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
    })? {
        let (p, h) = row?;
        let path = decode(&p);
        if !member(&path, roots).is_empty() {
            old.insert(path, h);
        }
    }
    let record = |path: &PathBuf, (state, ja), error: Option<&str>| -> Result<()> {
        tx.execute(
            "INSERT INTO verifications(path,state) VALUES(?,?)",
            params![encode(path), state],
        )?;
        if let Some(msg) = error {
            tx.execute(
                "INSERT INTO verification_errors VALUES(?,?)",
                params![tx.last_insert_rowid(), msg],
            )?;
        }
        println!("{}\t{}", tr(state, ja), path.display());
        Ok(())
    };
    for a in &scan.items {
        crate::check()?;
        let prev = old.remove(&a.path);
        let error = match &*a.content {
            Content::Invalid(msg) | Content::Unreadable(msg) => Some(msg.as_str()),
            _ => None,
        };
        let state = if a.hash.is_none()
            || !a.stamp.reliable()
            || matches!(*a.content, Content::Unreadable(_))
        {
            ("UNVERIFIED", "検証不能")
        } else if error.is_some() {
            ("CORRUPTED", "破損")
        } else if accept {
            crate::scan::recheck(a)?;
            tx.execute(
                "INSERT OR REPLACE INTO baselines VALUES(?,?)",
                params![encode(&a.path), a.hash],
            )?;
            ("ACCEPTED", "登録済み")
        } else if prev.is_none() {
            ("NEW", "未登録")
        } else if a.hash != prev {
            ("MODIFIED", "変更あり")
        } else if deep && matches!(*a.content, Content::Encrypted) {
            ("UNVERIFIED", "検証不能")
        } else {
            ("UNCHANGED", "変更なし")
        };
        record(&a.path, state, error)?;
    }
    for p in old.keys() {
        let state = if !scan.unreadable.iter().any(|dir| p.starts_with(dir))
            && matches!(p.try_exists(), Ok(false))
        {
            ("MISSING", "消失")
        } else {
            ("UNVERIFIED", "検証不能")
        };
        record(p, state, None)?;
    }
    drop(stmt);
    tx.commit()?;
    Ok(())
}
