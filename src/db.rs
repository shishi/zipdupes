use crate::language::{tr, trf};
use crate::model::*;
use anyhow::{Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS files (
    id TEXT NOT NULL PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    changed INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS file_hashes (
    file_id TEXT NOT NULL PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    hash TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS contents (
    file_id TEXT NOT NULL PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('files', 'encrypted', 'invalid'))
);
CREATE TABLE IF NOT EXISTS content_invalid (
    file_id TEXT NOT NULL PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    message TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS entries (
    file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    idx INTEGER NOT NULL,
    name TEXT NOT NULL,
    crc INTEGER NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY (file_id, idx)
);
CREATE TABLE IF NOT EXISTS entry_strong (
    file_id TEXT NOT NULL,
    idx INTEGER NOT NULL,
    strong TEXT NOT NULL,
    PRIMARY KEY (file_id, idx),
    FOREIGN KEY (file_id, idx) REFERENCES entries(file_id, idx) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS paths (
    path BLOB NOT NULL PRIMARY KEY,
    file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    seen_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS path_roots (
    path BLOB NOT NULL REFERENCES paths(path) ON DELETE CASCADE,
    root BLOB NOT NULL,
    PRIMARY KEY (path, root)
);
";

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn kind_str(content: &Content) -> &'static str {
    match content {
        Content::Files(_) => "files",
        Content::Encrypted => "encrypted",
        Content::Invalid(_) => "invalid",
        Content::Unreadable(_) => unreachable!(),
    }
}

fn count(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

fn fetch_hash(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT hash FROM file_hashes WHERE file_id = ?1")?
        .query_row(params![id], |r| r.get(0))
        .optional()?)
}

fn fetch_content(conn: &Connection, id: &str) -> Result<Option<Content>> {
    let kind: Option<String> = conn
        .prepare_cached("SELECT kind FROM contents WHERE file_id = ?1")?
        .query_row(params![id], |r| r.get(0))
        .optional()?;
    let Some(kind) = kind else {
        return Ok(None);
    };
    match kind.as_str() {
        "encrypted" => Ok(Some(Content::Encrypted)),
        "invalid" => {
            let message: Option<String> = conn
                .prepare_cached("SELECT message FROM content_invalid WHERE file_id = ?1")?
                .query_row(params![id], |r| r.get(0))
                .optional()?;
            Ok(Some(Content::Invalid(message.unwrap_or_default())))
        }
        "files" => {
            let mut stmt = conn.prepare_cached(
                "SELECT e.name, e.crc, e.size, s.strong FROM entries e \
                 LEFT JOIN entry_strong s ON s.file_id = e.file_id AND s.idx = e.idx \
                 WHERE e.file_id = ?1 ORDER BY e.idx",
            )?;
            let rows = stmt.query_map(params![id], |r| {
                Ok(Entry {
                    name: r.get(0)?,
                    crc: r.get(1)?,
                    size: r.get::<_, i64>(2)? as u64,
                    strong: r.get(3)?,
                })
            })?;
            let mut entries = Vec::new();
            for row in rows {
                entries.push(row?);
            }
            Ok(Some(Content::Files(entries)))
        }
        other => Err(anyhow!(trf!(
            "Unknown archive analysis result: {other}",
            "未知の解析結果です: {other}"
        ))),
    }
}

fn same_content(a: &Content, b: &Content) -> bool {
    match (a, b) {
        (Content::Files(xs), Content::Files(ys)) => {
            xs.len() == ys.len()
                && xs
                    .iter()
                    .zip(ys)
                    .all(|(x, y)| x.name == y.name && x.crc == y.crc && x.size == y.size)
        }
        (Content::Encrypted, Content::Encrypted) | (Content::Invalid(_), Content::Invalid(_)) => {
            true
        }
        _ => false,
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version == 0 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "user_version", 1i64)?;
        tx.commit()?;
    } else {
        anyhow::ensure!(
            version == 1,
            tr("Unsupported database version", "未対応の DB バージョンです")
        );
    }
    Ok(())
}

pub struct Db(pub rusqlite::Connection);

impl Db {
    pub fn open(path: Option<&Path>) -> Result<Db> {
        let mut conn = match path {
            Some(p) => Connection::open(p)?,
            None => Connection::open_in_memory()?,
        };
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        if path.is_some() {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        migrate(&mut conn)?;
        Ok(Db(conn))
    }

    #[cfg(unix)]
    pub fn encode(p: &Path) -> Vec<u8> {
        use std::os::unix::ffi::OsStrExt;
        p.as_os_str().as_bytes().to_vec()
    }

    #[cfg(windows)]
    pub fn encode(p: &Path) -> Vec<u8> {
        use std::os::windows::ffi::OsStrExt;
        p.as_os_str()
            .encode_wide()
            .flat_map(|u| u.to_le_bytes())
            .collect()
    }

    #[cfg(not(any(unix, windows)))]
    pub fn encode(p: &Path) -> Vec<u8> {
        p.to_string_lossy().into_owned().into_bytes()
    }

    #[cfg(unix)]
    pub fn decode(b: &[u8]) -> PathBuf {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(b.to_vec()))
    }

    #[cfg(windows)]
    pub fn decode(b: &[u8]) -> PathBuf {
        use std::os::windows::ffi::OsStringExt;
        let wide: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        PathBuf::from(std::ffi::OsString::from_wide(&wide))
    }

    #[cfg(not(any(unix, windows)))]
    pub fn decode(b: &[u8]) -> PathBuf {
        PathBuf::from(String::from_utf8_lossy(b).into_owned())
    }

    pub fn load(&self, s: &Stamp) -> Result<Option<(Option<String>, Content)>> {
        let stamp: Option<(i64, i64, i64)> = self
            .0
            .prepare_cached("SELECT size, mtime, changed FROM files WHERE id = ?1")?
            .query_row(params![s.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((size, mtime, changed)) = stamp else {
            return Ok(None);
        };
        if size != s.size as i64 || mtime != s.modified || changed != s.changed {
            return Ok(None);
        }
        let Some(content) = fetch_content(&self.0, &s.id)? else {
            return Ok(None);
        };
        Ok(Some((fetch_hash(&self.0, &s.id)?, content)))
    }

    pub fn save(&self, a: &Archive) -> Result<()> {
        if matches!(*a.content, Content::Unreadable(_)) {
            return Ok(());
        }
        self.save_content(a)?;
        self.save_path(a, &Db::encode(&a.path))
    }

    pub fn save_content(&self, a: &Archive) -> Result<()> {
        let tx = &self.0;
        let existing_stamp: Option<(i64, i64, i64)> = tx
            .prepare_cached("SELECT size, mtime, changed FROM files WHERE id = ?1")?
            .query_row(params![a.stamp.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let same_stamp =
            existing_stamp == Some((a.stamp.size as i64, a.stamp.modified, a.stamp.changed));
        let existing_content = if same_stamp {
            fetch_content(tx, &a.stamp.id)?
        } else {
            None
        };
        let same_info = existing_content
            .as_ref()
            .map(|c| same_content(c, &a.content))
            .unwrap_or(false);
        if same_info
            && (a.hash.is_none() || a.hash == fetch_hash(tx, &a.stamp.id)?)
            && existing_content
                .as_ref()
                .is_some_and(|old| old == a.content.as_ref())
        {
            return Ok(());
        }
        let existing_hash = if same_info {
            fetch_hash(tx, &a.stamp.id)?
        } else {
            None
        };
        let existing_strong: Vec<Option<String>> = if same_info {
            match &existing_content {
                Some(Content::Files(entries)) => entries.iter().map(|e| e.strong.clone()).collect(),
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };
        tx.execute(
            "INSERT INTO files(id, size, mtime, changed) VALUES(?1, ?2, ?3, ?4) \
             ON CONFLICT(id) DO UPDATE SET size = excluded.size, \
             mtime = excluded.mtime, changed = excluded.changed",
            params![
                a.stamp.id,
                a.stamp.size as i64,
                a.stamp.modified,
                a.stamp.changed
            ],
        )?;
        for sql in [
            "DELETE FROM entry_strong WHERE file_id = ?1",
            "DELETE FROM entries WHERE file_id = ?1",
            "DELETE FROM content_invalid WHERE file_id = ?1",
            "DELETE FROM contents WHERE file_id = ?1",
            "DELETE FROM file_hashes WHERE file_id = ?1",
        ] {
            tx.execute(sql, params![a.stamp.id])?;
        }
        tx.execute(
            "INSERT INTO contents(file_id, kind) VALUES(?1, ?2)",
            params![a.stamp.id, kind_str(&a.content)],
        )?;
        match &*a.content {
            Content::Files(entries) => {
                for (idx, entry) in entries.iter().enumerate() {
                    let idx = idx as i64;
                    tx.execute(
                        "INSERT INTO entries(file_id, idx, name, crc, size) \
                         VALUES(?1, ?2, ?3, ?4, ?5)",
                        params![
                            a.stamp.id,
                            idx,
                            entry.name,
                            i64::from(entry.crc),
                            entry.size as i64
                        ],
                    )?;
                    let strong = entry
                        .strong
                        .clone()
                        .or_else(|| existing_strong.get(idx as usize).cloned().flatten());
                    if let Some(strong) = strong {
                        tx.execute(
                            "INSERT INTO entry_strong(file_id, idx, strong) VALUES(?1, ?2, ?3)",
                            params![a.stamp.id, idx, strong],
                        )?;
                    }
                }
            }
            Content::Invalid(message) => {
                tx.execute(
                    "INSERT INTO content_invalid(file_id, message) VALUES(?1, ?2)",
                    params![a.stamp.id, message],
                )?;
            }
            Content::Encrypted => {}
            Content::Unreadable(_) => unreachable!(),
        }
        if let Some(hash) = a.hash.clone().or(existing_hash) {
            tx.execute(
                "INSERT INTO file_hashes(file_id, hash) VALUES(?1, ?2)",
                params![a.stamp.id, hash],
            )?;
        }
        Ok(())
    }

    fn save_path(&self, a: &Archive, path: &[u8]) -> Result<()> {
        self.0
            .prepare_cached(
                "INSERT INTO paths(path, file_id, seen_at) VALUES(?1, ?2, ?3) \
             ON CONFLICT(path) DO UPDATE SET file_id = excluded.file_id, \
             seen_at = excluded.seen_at",
            )?
            .execute(params![path, a.stamp.id, now()])?;
        Ok(())
    }

    pub fn stats(&self) -> Result<serde_json::Value> {
        Ok(serde_json::json!({
            "files": count(&self.0, "SELECT COUNT(*) FROM files")?,
            "entries": count(&self.0, "SELECT COUNT(*) FROM entries")?,
            "paths": count(&self.0, "SELECT COUNT(*) FROM paths")?,
            "path_roots": count(&self.0, "SELECT COUNT(*) FROM path_roots")?,
            "with_hash": count(&self.0, "SELECT COUNT(*) FROM file_hashes")?,
            "with_strong": count(&self.0, "SELECT COUNT(*) FROM entry_strong")?,
            "encrypted": count(&self.0, "SELECT COUNT(*) FROM contents WHERE kind = 'encrypted'")?,
            "invalid": count(&self.0, "SELECT COUNT(*) FROM contents WHERE kind = 'invalid'")?,
            "user_version": self.0.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        }))
    }

    pub fn prune(&self) -> Result<usize> {
        let paths: Vec<Vec<u8>> = {
            let mut stmt = self.0.prepare("SELECT path FROM paths")?;
            let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
            let mut values = Vec::new();
            for row in rows {
                values.push(row?);
            }
            values
        };
        let mut gone = Vec::new();
        for path in &paths {
            if let Err(error) = std::fs::symlink_metadata(Db::decode(path))
                && error.kind() == std::io::ErrorKind::NotFound
            {
                gone.push(path.clone());
            }
        }
        let tx = self.0.unchecked_transaction()?;
        let mut removed = 0;
        for path in &gone {
            removed += tx.execute("DELETE FROM paths WHERE path = ?1", params![path])?;
        }
        tx.execute(
            "CREATE INDEX IF NOT EXISTS paths_by_file ON paths(file_id)",
            [],
        )?;
        removed += tx.execute(
            "DELETE FROM files WHERE NOT EXISTS \
             (SELECT 1 FROM paths WHERE paths.file_id = files.id)",
            [],
        )?;
        tx.commit()?;
        Ok(removed)
    }

    pub fn bind_roots(&self, a: &Archive, roots: &[PathBuf]) -> Result<()> {
        let resolved: Vec<PathBuf> = if a.roots.is_empty() {
            roots.to_vec()
        } else {
            a.roots
                .iter()
                .map(|&i| {
                    roots.get(i).cloned().ok_or_else(|| {
                        anyhow!(trf!(
                            "Invalid input root index {i}",
                            "入力ルート番号 {i} が不正です"
                        ))
                    })
                })
                .collect::<Result<Vec<_>>>()?
        };
        let tx = &self.0;
        tx.prepare_cached(
            "INSERT OR IGNORE INTO files(id, size, mtime, changed) VALUES(?1, ?2, ?3, ?4)",
        )?
        .execute(params![
            a.stamp.id,
            a.stamp.size as i64,
            a.stamp.modified,
            a.stamp.changed
        ])?;
        let path = Db::encode(&a.path);
        self.save_path(a, &path)?;
        for root in &resolved {
            tx.prepare_cached("INSERT OR IGNORE INTO path_roots(path, root) VALUES(?1, ?2)")?
                .execute(params![path, Db::encode(root)])?;
        }

        Ok(())
    }
}

pub fn open(path: Option<&Path>) -> Result<Db> {
    Db::open(path)
}

pub fn encode(p: &Path) -> Vec<u8> {
    Db::encode(p)
}

pub fn decode(b: &[u8]) -> PathBuf {
    Db::decode(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;

    fn sample(path: PathBuf, id: &str) -> Archive {
        Archive {
            path,
            roots: vec![],
            stamp: Stamp {
                id: id.to_string(),
                size: 10,
                modified: 100,
                changed: 101,
                links: 1,
                allocated: 0,
            },
            hash: Some("whole".to_string()),
            content: Arc::new(Content::Files(vec![
                Entry {
                    name: "a.txt".to_string(),
                    crc: 123,
                    size: 3,
                    strong: Some("s1".to_string()),
                },
                Entry {
                    name: "b.txt".to_string(),
                    crc: 456,
                    size: 4,
                    strong: None,
                },
            ])),
        }
    }

    #[test]
    fn roundtrip_and_stamp_invalidation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.zip");
        fs::write(&path, b"0123456789").unwrap();
        let db = open(None).unwrap();
        let a = sample(path, "id1");
        db.save(&a).unwrap();
        let loaded = db.load(&a.stamp).unwrap();
        assert_eq!(
            loaded,
            Some((Some("whole".to_string()), (*a.content).clone()))
        );
        let mut stale = a.stamp.clone();
        stale.modified = 999;
        assert_eq!(db.load(&stale).unwrap(), None);
        let mut unknown = a.stamp.clone();
        unknown.id = "nope".to_string();
        assert_eq!(db.load(&unknown).unwrap(), None);
    }

    #[test]
    fn preserve_hashes_only_for_same_info() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.zip");
        fs::write(&path, b"0123456789").unwrap();
        let db = Db::open(None).unwrap();
        let mut a = sample(path.clone(), "id1");
        db.save(&a).unwrap();
        a.hash = None;
        let entries = match &*a.content {
            Content::Files(v) => v
                .iter()
                .map(|e| Entry {
                    strong: None,
                    ..e.clone()
                })
                .collect(),
            _ => unreachable!(),
        };
        a.content = Arc::new(Content::Files(entries));
        db.save(&a).unwrap();
        let (hash, content) = db.load(&a.stamp).unwrap().unwrap();
        assert_eq!(hash.as_deref(), Some("whole"));
        match content {
            Content::Files(v) => assert_eq!(v[0].strong.as_deref(), Some("s1")),
            _ => panic!("files"),
        }
        let mut changed = a.clone();
        changed.content = Arc::new(Content::Files(vec![Entry {
            name: "a.txt".to_string(),
            crc: 999,
            size: 3,
            strong: None,
        }]));
        db.save(&changed).unwrap();
        let (hash, _) = db.load(&changed.stamp).unwrap().unwrap();
        assert_eq!(hash, None);
    }

    #[test]
    fn encrypted_and_invalid_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("e.zip");
        let p2 = dir.path().join("i.zip");
        fs::write(&p1, b"x").unwrap();
        fs::write(&p2, b"x").unwrap();
        let db = open(None).unwrap();
        let mut a = sample(p1, "enc");
        a.content = Arc::new(Content::Encrypted);
        a.hash = None;
        db.save(&a).unwrap();
        assert_eq!(db.load(&a.stamp).unwrap(), Some((None, Content::Encrypted)));
        let mut b = sample(p2, "inv");
        b.content = Arc::new(Content::Invalid("broken".to_string()));
        b.hash = None;
        db.save(&b).unwrap();
        assert_eq!(
            db.load(&b.stamp).unwrap(),
            Some((None, Content::Invalid("broken".to_string())))
        );
    }

    #[test]
    fn file_db_reopens_and_migrates() {
        let dir = tempfile::tempdir().unwrap();
        let dbpath = dir.path().join("t.db");
        let apath = dir.path().join("x.zip");
        fs::write(&apath, b"0123456789").unwrap();
        let a = sample(apath, "id1");
        {
            let db = Db::open(Some(&dbpath)).unwrap();
            let version: i64 =
                db.0.query_row("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap();
            assert_eq!(version, 1);
            let fk: i64 =
                db.0.query_row("PRAGMA foreign_keys", [], |r| r.get(0))
                    .unwrap();
            assert_eq!(fk, 1);
            db.save(&a).unwrap();
        }
        let db = Db::open(Some(&dbpath)).unwrap();
        assert!(db.load(&a.stamp).unwrap().is_some());
    }

    #[test]
    fn bind_roots_and_prune_only_gone_paths_and_orphans() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        let p1 = root.join("one.zip");
        let p2 = root.join("two.zip");
        fs::write(&p1, b"0123456789").unwrap();
        fs::write(&p2, b"0123456789").unwrap();
        let db = open(None).unwrap();
        let mut a1 = sample(p1, "id1");
        a1.roots = vec![0];
        let mut a2 = sample(p2.clone(), "id2");
        a2.roots = vec![0];
        db.save(&a1).unwrap();
        db.save(&a2).unwrap();
        db.bind_roots(&a1, std::slice::from_ref(&root)).unwrap();
        db.bind_roots(&a2, std::slice::from_ref(&root)).unwrap();
        let stats = db.stats().unwrap();
        assert_eq!(stats["paths"], 2);
        assert_eq!(stats["path_roots"], 2);
        assert_eq!(stats["files"], 2);
        assert_eq!(stats["entries"], 4);
        fs::remove_file(&p2).unwrap();
        assert_eq!(db.prune().unwrap(), 2);
        assert_eq!(db.load(&a2.stamp).unwrap(), None);
        assert!(db.load(&a1.stamp).unwrap().is_some());
        let stats = db.stats().unwrap();
        assert_eq!(stats["paths"], 1);
        assert_eq!(stats["files"], 1);
        assert_eq!(db.prune().unwrap(), 0);
    }

    #[test]
    fn bind_roots_direct_when_no_indices() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        let p = dir.path().join("x.zip");
        fs::write(&p, b"0123456789").unwrap();
        let db = open(None).unwrap();
        let a = sample(p, "id1");
        db.save(&a).unwrap();
        db.bind_roots(&a, &[root]).unwrap();
        assert_eq!(db.stats().unwrap()["path_roots"], 1);
    }

    #[test]
    fn encode_decode_roundtrip() {
        let p = std::env::temp_dir().join("zipdupes-db-test.zip");
        assert_eq!(decode(&encode(&p)), p);
    }

    #[cfg(unix)]
    #[test]
    fn encode_decode_unix_bytes() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let raw = vec![b'/', b'a', 0xff, b'b'];
        let p = PathBuf::from(OsString::from_vec(raw.clone()));
        assert_eq!(encode(&p), raw);
        assert_eq!(decode(&raw), p);
    }

    #[cfg(windows)]
    #[test]
    fn encode_decode_windows_wide() {
        let p = PathBuf::from(r"C:\tmp\x.zip");
        let encoded = encode(&p);
        assert_eq!(encoded.len() % 2, 0);
        assert_eq!(decode(&encoded), p);
    }
}
