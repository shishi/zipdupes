use crate::language::{tr, trf};
use crate::{
    archive, check,
    db::{Db, decode, encode},
    model::*,
    os,
    scan::{canonical, member, recheck},
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    path: Vec<u8>,
    stamp: Stamp,
    hash: String,
}
impl Snapshot {
    fn new<'a>(a: &'a Archive, hashes: &mut HashMap<&'a Stamp, String>) -> Result<Self> {
        let stamp = recheck(a)?;
        let hash = match a.hash.as_ref().or_else(|| hashes.get(&a.stamp)) {
            Some(h) => h.clone(),
            None => {
                let hash = archive::hash(&a.path)?;
                ensure!(
                    os::stamp(&a.path)? == stamp,
                    tr(
                        "The archive changed after scanning",
                        "走査後に変更されました"
                    )
                );
                hashes.insert(&a.stamp, hash.clone());
                hash
            }
        };
        Ok(Self {
            path: encode(&a.path),
            stamp,
            hash,
        })
    }
    fn register(&self, db: &Db, roots: &[PathBuf], updates: &HashMap<String, Stamp>) -> Result<()> {
        let path = self.validate(updates)?;
        let stamp = os::stamp(&path)?;
        db.0.execute(
            "INSERT OR IGNORE INTO files(id,size,mtime,changed) VALUES(?,?,?,?)",
            params![
                stamp.id,
                i64::try_from(stamp.size)?,
                stamp.modified,
                stamp.changed
            ],
        )?;
        db.0.execute("INSERT INTO paths VALUES(?,?,unixepoch()) ON CONFLICT(path) DO UPDATE SET file_id=excluded.file_id,seen_at=excluded.seen_at", params![self.path,stamp.id])?;
        for i in member(&path, roots) {
            db.0.execute(
                "INSERT OR IGNORE INTO path_roots VALUES(?,?)",
                params![self.path, encode(&roots[i])],
            )?;
        }
        Ok(())
    }
    fn checked_path(&self) -> Result<PathBuf> {
        let p = decode(&self.path);
        ensure!(
            canonical(&p)? == p && p.is_file() && encode(&p) == self.path,
            tr("The path does not match", "パスが一致しません")
        );
        Ok(p)
    }
    fn validate(&self, updates: &HashMap<String, Stamp>) -> Result<PathBuf> {
        let p = self.checked_path()?;
        ensure!(
            &os::stamp(&p)? == updates.get(&self.stamp.id).unwrap_or(&self.stamp),
            trf!(
                "The file or its timestamps changed: {}",
                "実体または更新情報が変わりました: {}",
                p.display()
            )
        );
        Ok(p)
    }
    fn refresh(&mut self) -> Result<PathBuf> {
        let p = self.checked_path()?;
        let current = os::stamp(&p)?;
        if current != self.stamp {
            ensure!(
                os::inode_drift(&p, &self.stamp, &current),
                trf!(
                    "The file or its timestamps changed: {}",
                    "実体または更新情報が変わりました: {}",
                    p.display()
                )
            );
            ensure!(
                archive::hash(&p)? == self.hash && os::stamp(&p)? == current,
                trf!(
                    "The archive changed: {}",
                    "書庫が変更されました: {}",
                    p.display()
                )
            );
            self.stamp = current;
        }
        Ok(p)
    }
    fn check_hash(&self, updates: &HashMap<String, Stamp>) -> Result<PathBuf> {
        let p = self.validate(updates)?;
        ensure!(
            archive::hash(&p)? == self.hash,
            trf!(
                "The archive changed: {}",
                "書庫が変更されました: {}",
                p.display()
            )
        );
        self.validate(updates)?;
        Ok(p)
    }
    fn read(&self, updates: &HashMap<String, Stamp>) -> Result<Content> {
        let p = self.check_hash(updates)?;
        let content = archive::parse(&p, true)?;
        ensure!(
            matches!(&content, Content::Encrypted)
                || matches!(&content,Content::Files(x) if !x.is_empty()),
            tr("The archive is empty or invalid", "空または無効な書庫です")
        );
        self.validate(updates)?;
        Ok(content)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    target: Snapshot,
    keepers: Vec<Snapshot>,
    kind: Kind,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created_at: Option<i64>,
    roots: Vec<Vec<u8>>,
    allowed: Vec<usize>,
    action: Action,
    allow_equivalent: bool,
    quarantine: Option<Vec<u8>>,
    operations: Vec<Operation>,
}
const COLUMNS: [&str; 5] = ["操作", "分類", "対象", "残す書庫", "対象サイズ(B)"];

impl Operation {
    fn csv_row(&self, action: Action) -> Result<[String; 5]> {
        let kind = serde_json::to_value(self.kind)?;
        let keeper = self
            .keepers
            .first()
            .context(tr("No archive to keep", "残す書庫がありません"))?;
        Ok([
            action.csv_label().to_owned(),
            kind.as_str()
                .context(tr("Invalid match type", "分類が不正です"))?
                .to_owned(),
            crate::list_path(&decode(&self.target.path)),
            crate::list_path(&decode(&keeper.path)),
            self.target.stamp.size.to_string(),
        ])
    }
}

impl Plan {
    pub fn new(
        items: &[Archive],
        choices: &[Choice],
        roots: &[PathBuf],
        allowed: Vec<usize>,
        action: Action,
        allow_equivalent: bool,
        quarantine: Option<&Path>,
    ) -> Result<Self> {
        let mut hashes = HashMap::new();
        let operations = choices
            .iter()
            .map(|c| {
                Ok(Operation {
                    target: Snapshot::new(&items[c.target], &mut hashes)?,
                    keepers: c
                        .keepers
                        .iter()
                        .map(|&i| Snapshot::new(&items[i], &mut hashes))
                        .collect::<Result<_>>()?,
                    kind: c.kind,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            version: 1,
            created_at: Some(crate::db::now()),
            roots: roots.iter().map(|p| encode(p)).collect(),
            allowed,
            action,
            allow_equivalent,
            quarantine: quarantine.map(canonical).transpose()?.map(|p| encode(&p)),
            operations,
        })
    }
    pub fn clear(db: &Db) -> Result<()> {
        db.0.execute("DELETE FROM saved_plan", [])?;
        Ok(())
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        if self
            .operations
            .iter()
            .any(|op| matches!(op.kind, Kind::Partial | Kind::UnionSubset))
        {
            eprintln!(
                "{}",
                tr(
                    "The plan requires interactive confirmation and will not be saved.",
                    "対話での確認が必要な操作を含むため、計画を保存しません。"
                )
            );
            return Ok(());
        }
        db.0.execute(
            "INSERT INTO saved_plan(slot,payload) VALUES(1,?)",
            [serde_json::to_vec(self)?],
        )?;
        eprintln!(
            "{}",
            trf!(
                "Saved the plan to the database with {} operations.",
                "DB に計画を保存しました（{} 件）。",
                self.operations.len()
            )
        );
        Ok(())
    }

    pub fn write_csv(&self, csv: &mut csv::Writer<impl Write>) -> Result<()> {
        csv.write_record(COLUMNS)?;
        for op in &self.operations {
            check()?;
            csv.write_record(op.csv_row(self.action)?)?;
        }
        csv.flush()?;
        Ok(())
    }

    fn select_csv(&mut self, path: &Path) -> Result<Self> {
        ensure!(
            self.action == Action::Delete,
            tr(
                "CSV selection is only available for deletion plans",
                "CSV で選択できるのは削除計画だけです"
            )
        );
        let mut reader = csv::Reader::from_path(path)?;
        ensure!(
            reader.headers()?.iter().eq(COLUMNS),
            tr(
                "The CSV must have the header from the deletion dry run",
                "削除予行の CSV 見出しが必要です"
            )
        );
        let mut rows = HashMap::new();
        for (index, record) in reader.records().enumerate() {
            check()?;
            let record = record?;
            ensure!(
                rows.insert(record[2].to_owned(), (index, record)).is_none(),
                tr(
                    "The CSV lists the same target more than once",
                    "CSV に同じ対象が複数あります"
                )
            );
        }
        ensure!(
            !rows.is_empty(),
            tr(
                "The CSV contains no targets to delete",
                "CSV に削除対象がありません"
            )
        );
        let mut selected = Vec::with_capacity(rows.len());
        let mut remaining = Vec::new();
        for op in std::mem::take(&mut self.operations) {
            let row = op.csv_row(self.action)?;
            if let Some((index, record)) = rows.remove(&row[2]) {
                ensure!(
                    record.iter().eq(row.iter().map(String::as_str)),
                    trf!(
                        "The CSV does not match the saved plan: {}",
                        "CSV の内容が計画と一致しません: {}",
                        row[2]
                    )
                );
                selected.push((index, op));
            } else {
                remaining.push(op);
            }
        }
        ensure!(
            rows.is_empty(),
            tr(
                "The CSV contains a target missing from the saved plan",
                "CSV に保存済みの計画にない対象があります"
            )
        );
        selected.sort_unstable_by_key(|(index, _)| *index);
        self.operations = remaining;
        Ok(Self {
            version: self.version,
            created_at: self.created_at,
            roots: self.roots.clone(),
            allowed: self.allowed.clone(),
            action: self.action,
            allow_equivalent: self.allow_equivalent,
            quarantine: self.quarantine.clone(),
            operations: selected.into_iter().map(|(_, op)| op).collect(),
        })
    }

    fn refresh_remaining_links(&mut self, deleted: &Self) -> Result<()> {
        let mut removed = HashMap::new();
        for op in &deleted.operations {
            let stamp = &op.target.stamp;
            if stamp.links > 1 {
                *removed.entry(&stamp.id).or_insert(0u64) += 1;
            }
        }
        if removed.is_empty() {
            return Ok(());
        }
        for op in &mut self.operations {
            for file in std::iter::once(&mut op.target).chain(&mut op.keepers) {
                let Some(&count) = removed.get(&file.stamp.id) else {
                    continue;
                };
                let path = file.checked_path()?;
                let current = os::stamp(&path)?;
                let mut expected = file.stamp.clone();
                expected.links = expected
                    .links
                    .checked_sub(count)
                    .context(tr("Invalid link count", "リンク数が不正です"))?;
                expected.changed = current.changed;
                ensure!(
                    current == expected
                        && archive::hash(&path)? == file.hash
                        && os::stamp(&path)? == current,
                    trf!(
                        "A remaining hard link changed: {}",
                        "残りのハードリンクが変更されました: {}",
                        path.display()
                    )
                );
                file.stamp = current;
            }
        }
        Ok(())
    }

    pub fn load(db: &Db) -> Result<Self> {
        ensure!(
            db.0.table_exists(None, "saved_plan")?,
            tr(
                "No saved plan exists. Run find --dry-run with the same database.",
                "保存済みの計画がありません。同じ DB で find --dry-run を実行してください"
            )
        );
        let bytes: Vec<u8> =
            db.0.query_row("SELECT payload FROM saved_plan WHERE slot=1", [], |row| {
                row.get(0)
            })
            .optional()?
            .context(tr(
                "No saved plan exists. Run find --dry-run with the same database.",
                "保存済みの計画がありません。同じ DB で find --dry-run を実行してください",
            ))?;
        let plan: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            plan.version == 1,
            tr("Unknown plan version", "不明な計画バージョンです")
        );
        Ok(plan)
    }

    pub fn apply(db: &Db, csv: Option<&Path>, dry: bool, remove_empty_dirs: bool) -> Result<()> {
        let mut plan = Self::load(db)?;
        let mut selected = csv.map(|path| plan.select_csv(path)).transpose()?;
        if !dry {
            ensure!(
                selected.is_some() || !plan.operations.is_empty(),
                tr(
                    "The saved plan contains no targets. Run show to inspect it.",
                    "保存した計画の対象が 0 件です。show で計画を確認してください。"
                )
            );
            Self::clear(db)?;
        }
        if let Some(batch) = &mut selected {
            batch.run(db, dry, false, remove_empty_dirs)?;
            if !dry && !plan.operations.is_empty() {
                plan.refresh_remaining_links(batch)?;
                plan.save(db)?;
            }
        } else {
            plan.run(db, dry, false, remove_empty_dirs)?;
        }
        Ok(())
    }

    fn summary(&self) -> Result<String> {
        let mut remaining = HashMap::new();
        let mut logical = 0u128;
        let mut physical = 0u128;
        for op in &self.operations {
            let s = &op.target.stamp;
            let n = remaining.entry(&s.id).or_insert(s.links);
            ensure!(*n > 0, tr("Invalid link count", "リンク数が不正です"));
            *n -= 1;
            if *n == 0 && self.action != Action::Quarantine {
                logical += u128::from(s.size);
                physical += u128::from(s.allocated)
            }
        }
        Ok(trf!(
            "Planned operations: {}. Estimated savings: {logical} B logical / {physical} B physical",
            "計画 {} 件、削減見込み 論理 {logical} B / 物理 {physical} B",
            self.operations.len()
        ))
    }

    pub fn show(&self, db: &Db, mut out: impl Write) -> Result<()> {
        let created = match self.created_at {
            Some(t) => {
                db.0.query_row("SELECT datetime(?, 'unixepoch') || ' UTC'", [t], |row| {
                    row.get::<_, String>(0)
                })?
            }
            None => tr("Unknown (older plan)", "不明（旧版の計画）").to_owned(),
        };
        writeln!(out, "{}", trf!("Created: {created}", "作成日時: {created}"))?;
        writeln!(
            out,
            "{}",
            trf!("Action: {}", "操作: {}", self.action.label())
        )?;
        for (i, root) in self.roots.iter().enumerate() {
            let mode = if self.allowed.contains(&i) {
                tr("Modifiable", "変更対象")
            } else {
                tr("Protected", "保護")
            };
            writeln!(
                out,
                "{}",
                trf!(
                    "Input ({mode}): {}",
                    "入力（{mode}）: {}",
                    crate::list_path(&decode(root))
                )
            )?;
        }
        if self.action == Action::Quarantine
            && let Some(dir) = &self.quarantine
        {
            writeln!(
                out,
                "{}",
                trf!(
                    "Quarantine directory: {}",
                    "隔離先: {}",
                    crate::list_path(&decode(dir))
                )
            )?;
        }
        writeln!(
            out,
            "{}",
            trf!(
                "{} (saved data, before rechecking)",
                "{}（保存時の情報・再検証なし）",
                self.summary()?
            )
        )?;
        for op in &self.operations {
            check()?;
            let [_, kind, target, keeper, size] = op.csv_row(self.action)?;
            let action = self.action.label();
            writeln!(
                out,
                "{}",
                trf!(
                    "{action} {target}  Keep {keeper}  {kind}  {size} B",
                    "{action} {target}  保存 {keeper}  {kind}  {size} B"
                )
            )?;
        }
        out.flush()?;
        Ok(())
    }

    pub fn run(
        &mut self,
        db: &Db,
        dry: bool,
        interactive: bool,
        remove_empty_dirs: bool,
    ) -> Result<()> {
        let roots: Vec<_> = self.roots.iter().map(|p| decode(p)).collect();
        if self.action == Action::Hardlink {
            ensure!(
                self.allowed.len() == 1 && self.allowed[0] < roots.len(),
                tr(
                    "Hard links require exactly one --modify-from directory",
                    "ハードリンク置換には --modify-from を 1 つだけ指定してください"
                )
            );
        }
        ensure!(
            crate::scan::roots(&roots)? == roots,
            tr("The input roots changed", "入力ルートが変更されました")
        );
        let quarantine = if self.action == Action::Quarantine && !self.operations.is_empty() {
            let dir = decode(self.quarantine.as_ref().context(tr(
                "Specify a quarantine directory",
                "隔離先を指定してください",
            ))?);
            ensure!(
                canonical(&dir)? == dir
                    && dir.is_dir()
                    && member(&dir, &roots)
                        .iter()
                        .all(|i| self.allowed.contains(i)),
                tr("Invalid quarantine directory", "隔離先が不正です")
            );
            let volume = os::volume_prefix(&dir)?;
            Some((dir, volume))
        } else {
            None
        };
        let mut targets = HashSet::new();
        let mut destinations = HashSet::new();
        let mut updates = HashMap::new();
        for op in &mut self.operations {
            check()?;
            let p = op
                .target
                .refresh()
                .with_context(|| decode(&op.target.path).display().to_string())?;
            if let Some((_, volume)) = &quarantine {
                ensure!(
                    op.target.stamp.id.starts_with(volume),
                    trf!(
                        "{} is on a different volume from the quarantine directory. Specify a directory on the same volume.",
                        "{} と隔離先のボリュームが異なります。同じボリュームの隔離先を指定してください。",
                        p.display()
                    )
                );
                ensure!(
                    destinations.insert(p.file_name().unwrap().to_owned()),
                    tr(
                        "Multiple targets have the same file name in the quarantine directory",
                        "隔離先でファイル名が重複します"
                    )
                );
            }
            let m = member(&p, &roots);
            ensure!(
                !m.is_empty()
                    && m.iter().all(|i| self.allowed.contains(i))
                    && targets.insert(p.clone()),
                tr(
                    "The target is outside the allowed roots or occurs more than once",
                    "変更対象外または重複したパスです"
                )
            );
            ensure!(
                matches!(op.kind, Kind::Identical | Kind::Equivalent | Kind::Subset)
                    || (interactive
                        && self.action == Action::Delete
                        && matches!(op.kind, Kind::Partial | Kind::UnionSubset)),
                tr(
                    "This match type requires manual confirmation",
                    "自動実行できない分類です"
                )
            );
            ensure!(
                !op.keepers.is_empty() && (op.kind == Kind::UnionSubset || op.keepers.len() == 1),
                tr("Invalid archive to keep", "残す書庫が不正です")
            );
            if self.action == Action::Hardlink {
                ensure!(
                    op.kind == Kind::Identical
                        || (self.allow_equivalent && op.kind == Kind::Equivalent),
                    tr(
                        "This match type does not support hard links",
                        "リンク化できない分類です"
                    )
                );
            }
        }
        for op in &mut self.operations {
            for k in &mut op.keepers {
                check()?;
                let p = k
                    .refresh()
                    .with_context(|| decode(&k.path).display().to_string())?;
                if self.action == Action::Hardlink {
                    let target = decode(&op.target.path);
                    ensure!(
                        same_parent(&target, &p),
                        trf!(
                            "Hard links require the same parent directory: {} and {}",
                            "同じフォルダー内の書庫だけをハードリンクにできます: {} と {}",
                            target.display(),
                            p.display()
                        )
                    );
                    check_link(&target, &p)?;
                }
                ensure!(
                    !targets.contains(&p)
                        && !member(&p, &roots).is_empty()
                        && k.stamp.id != op.target.stamp.id,
                    tr("The archive to keep is invalid", "残す書庫が無効です")
                );
            }
        }
        if self.action == Action::Hardlink {
            eprintln!(
                "{}",
                tr(
                    "Hard links share content and attributes. Edits through either path affect both.",
                    "リンク後は内容と属性を共有し、一方の編集が他方にも反映されます。"
                )
            );
            if self.allow_equivalent {
                eprintln!(
                    "{}",
                    tr(
                        "The hard link uses the entry names, structure, compression, and attributes of the archive you keep.",
                        "内部名・構造・圧縮・属性は残す書庫のものに置き換わります。"
                    )
                )
            }
        }
        let mut keepers = HashMap::new();
        for op in &self.operations {
            if op.kind != Kind::Identical {
                for keeper in &op.keepers {
                    keepers
                        .entry(keeper.hash.as_str())
                        .or_insert_with(KeeperCheck::default)
                        .remaining += 1;
                }
            }
        }
        eprintln!("{}", self.summary()?);
        for op in &self.operations {
            check()?;
            let p = op.target.validate(&updates)?;
            let k = op.keepers[0].validate(&updates)?;
            eprintln!(
                "{}",
                trf!(
                    "{} {}  Keep {}",
                    "{} {}  保存 {}",
                    self.action.label(),
                    p.display(),
                    k.display()
                )
            );
            let dst = if let Some((dir, _)) = &quarantine {
                ensure!(
                    canonical(dir)? == *dir && dir.is_dir(),
                    tr("Invalid quarantine directory", "隔離先が不正です")
                );
                let dest = dir.join(p.file_name().unwrap());
                ensure!(
                    fs::symlink_metadata(&dest).is_err() && !dest.try_exists()?,
                    tr(
                        "A file with the same name already exists in the quarantine directory",
                        "隔離先に同名ファイルがあります"
                    )
                );
                Some(dest)
            } else {
                None
            };
            if self.action == Action::Hardlink && !dry {
                check_link(&p, &k)?;
            }
            if !verify(op, &updates, dry, &mut keepers)? || dry {
                continue;
            }
            let tmp = if self.action == Action::Hardlink {
                Some(p.with_file_name(format!(
                        ".zipdupes-{}-{}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)?
                            .as_nanos()
                    )))
            } else {
                None
            };
            let tx = db.0.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO operations(action,target,original,state) VALUES(?,?,?,'pending')",
                params![
                    format!("{:?}", self.action),
                    op.target.path,
                    op.target.stamp.id
                ],
            )?;
            let id = tx.last_insert_rowid();
            if self.action == Action::Hardlink {
                op.target.register(db, &roots, &updates)?;
                op.keepers[0].register(db, &roots, &updates)?;
            }
            if let Some(t) = &tmp {
                tx.execute(
                    "INSERT INTO pending_links VALUES(?,?)",
                    params![id, encode(t)],
                )?;
            }
            if self.action != Action::Delete {
                let (path, s) = if let Some(d) = &dst {
                    (d, &op.target)
                } else {
                    (&k, &op.keepers[0])
                };
                tx.execute(
                    "INSERT INTO destinations VALUES(?,?,?)",
                    params![id, encode(path), s.stamp.id],
                )?;
            }
            tx.commit()?;
            for s in &op.keepers {
                s.validate(&updates)?;
            }
            let parents = if remove_empty_dirs && self.action == Action::Delete {
                parent_directories(&p, &roots)
            } else {
                Vec::new()
            };
            op.target.validate(&updates)?;
            check()?;
            let old = os::stamp(&p)?;
            match self.action {
                Action::Delete => fs::remove_file(&p)?,
                Action::Quarantine => {
                    let to = dst.as_ref().unwrap();
                    fs::hard_link(&p, to)?;
                    ensure!(
                        os::stamp(to)?.id == old.id && os::stamp(&p)?.id == old.id,
                        tr(
                            "The quarantined file does not match the original",
                            "隔離先の実体が一致しません"
                        )
                    );
                    fs::remove_file(&p)?;
                }
                Action::Hardlink => {
                    let t = tmp.as_ref().unwrap();
                    let keeper = &op.keepers[0].stamp;
                    let before = os::stamp(&k)?;
                    ensure!(
                        &before == updates.get(&keeper.id).unwrap_or(keeper),
                        trf!(
                            "The archive to keep changed: {}",
                            "残す書庫が変更されました: {}",
                            k.display()
                        )
                    );
                    fs::hard_link(&k, t).with_context(|| {
                        trf!(
                            "Cannot create a hard link for {} to {}",
                            "{} から {} へのハードリンクを作成できません",
                            p.display(),
                            k.display()
                        )
                    })?;
                    let replace = (|| -> Result<()> {
                        let now = os::stamp(&k)?;
                        let verified = if now.links == 1 && now == before && os::is_unc(&k) {
                            os::stamp(t)? == now
                                && archive::hash(t)? == op.keepers[0].hash
                                && os::stamp(t)? == now
                                && os::stamp(&k)? == now
                        } else {
                            now.id == before.id
                                && now.modified == before.modified
                                && now.size == before.size
                                && now.links == before.links + 1
                                && os::stamp(t)? == now
                        };
                        ensure!(
                            verified,
                            tr(
                                "The temporary link does not match the archive to keep",
                                "一時リンクが一致しません"
                            )
                        );
                        op.target.validate(&updates)?;
                        os::compatible(&p, &k)?;
                        fs::rename(t, &p)?;
                        ensure!(
                            os::stamp(&p)?.id == before.id,
                            tr(
                                "The replacement does not match the expected file",
                                "置換後の実体が違います"
                            )
                        );
                        updates.insert(before.id.clone(), os::stamp(&k)?);
                        Ok(())
                    })();
                    if replace.is_err() && t.try_exists().unwrap_or(true) {
                        if os::stamp(t).is_ok_and(|s| s.id == before.id && s.links > 1)
                            && os::stamp(&k).is_ok_and(|s| s.id == before.id)
                        {
                            if let Err(error) = fs::remove_file(t) {
                                eprintln!(
                                    "{}",
                                    trf!(
                                        "Cannot remove temporary link {}: {error}",
                                        "一時リンクを削除できません: {} ({error})",
                                        t.display()
                                    )
                                );
                            }
                        } else {
                            eprintln!(
                                "{}",
                                trf!(
                                    "Could not verify the temporary link. Check {}",
                                    "一時リンクを確認できないため残しました: {}",
                                    t.display()
                                )
                            );
                        }
                    }
                    replace.with_context(|| {
                        trf!(
                            "Hard link replacement failed for {} using {}",
                            "{} を {} へのハードリンクに置換する処理に失敗しました",
                            p.display(),
                            k.display()
                        )
                    })?;
                }
            }
            crate::history::finish(
                db,
                id,
                "done",
                &p,
                if self.action == Action::Hardlink {
                    Some(&op.keepers[0].stamp.id)
                } else {
                    None
                },
            )?;
            remove_empty_parents(parents);
            if old.links > 1 {
                for s in self
                    .operations
                    .iter()
                    .flat_map(|o| std::iter::once(&o.target).chain(&o.keepers))
                    .filter(|s| s.stamp.id == old.id)
                {
                    if let Ok(cur) = os::stamp(&decode(&s.path))
                        && cur.id == old.id
                        && cur.modified == old.modified
                        && cur.links == old.links - u64::from(self.action != Action::Quarantine)
                    {
                        updates.insert(old.id.clone(), cur);
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

fn check_link(target: &Path, keeper: &Path) -> Result<()> {
    os::compatible(target, keeper).with_context(|| {
        trf!(
            "Cannot link {} to {}",
            "{} を {} へのハードリンクにできません",
            target.display(),
            keeper.display()
        )
    })
}

fn parent_directories<'a>(target: &'a Path, roots: &[PathBuf]) -> Vec<(&'a Path, fs::File)> {
    target
        .ancestors()
        .skip(1)
        .take_while(|dir| !roots.iter().any(|root| root.starts_with(dir)))
        .map_while(|dir| os::open_directory(dir).ok().map(|handle| (dir, handle)))
        .collect()
}

fn remove_empty_parents(parents: Vec<(&Path, fs::File)>) {
    for (dir, original) in parents {
        if !canonical(dir).is_ok_and(|path| path == dir)
            || !os::same_directory(&original, dir).unwrap_or(false)
        {
            break;
        }
        match fs::remove_dir(dir) {
            Ok(()) => eprintln!(
                "{}",
                trf!(
                    "Removed empty directory: {}",
                    "空のフォルダーを削除しました: {}",
                    dir.display()
                )
            ),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
                ) =>
            {
                break;
            }
            Err(e) => {
                eprintln!(
                    "{}",
                    trf!(
                        "Could not remove directory {}: {e}",
                        "フォルダーを削除できませんでした {}: {e}",
                        dir.display()
                    )
                );
                break;
            }
        }
    }
}

#[derive(Default)]
struct KeeperCheck {
    remaining: usize,
    entries: Option<Vec<(String, u64)>>,
}

fn verify(
    op: &Operation,
    updates: &HashMap<String, Stamp>,
    dry: bool,
    keepers: &mut HashMap<&str, KeeperCheck>,
) -> Result<bool> {
    if op.kind == Kind::Identical {
        let keeper = &op.keepers[0];
        ensure!(
            keeper.hash == op.target.hash,
            tr(
                "The files do not match byte for byte",
                "バイナリが一致しません"
            )
        );
        op.target.check_hash(updates)?;
        keeper.check_hash(updates)?;
        return Ok(true);
    }

    let source = op.target.read(updates)?;
    let mut seen = HashSet::new();
    let mut pool = HashMap::new();
    for k in &op.keepers {
        ensure!(
            seen.insert(&k.stamp.id),
            tr(
                "The same file appears more than once",
                "同じ実体を複数回指定できません"
            )
        );
        let cache = keepers.get_mut(k.hash.as_str()).context(tr(
            "No verification data for the archive to keep",
            "残す書庫の検証情報がありません",
        ))?;
        cache.remaining -= 1;
        let entries = if let Some(entries) = cache.entries.take() {
            k.check_hash(updates)?;
            entries
        } else {
            let Content::Files(entries) = k.read(updates)? else {
                bail!(tr(
                    "Cannot compare the contents of encrypted archives",
                    "暗号化書庫を内容比較できません"
                ))
            };
            entries
                .into_iter()
                .map(|e| {
                    Ok((
                        e.strong.context(tr(
                            "Cannot verify this archive entry",
                            "検証できないエントリです",
                        ))?,
                        e.size,
                    ))
                })
                .collect::<Result<Vec<_>>>()?
        };
        if cache.remaining > 0 {
            cache.entries = Some(entries.clone());
        }
        for key in entries {
            *pool.entry(key).or_insert(0usize) += 1;
        }
    }
    let Content::Files(entries) = source else {
        bail!(tr("Cannot verify the contents", "内容を検証できません"))
    };
    let mut missing = vec![];
    let mut common = 0;
    for e in entries {
        let count = pool
            .entry((
                e.strong
                    .clone()
                    .context(tr("Missing strong hash", "強ハッシュがありません"))?,
                e.size,
            ))
            .or_default();
        if *count > 0 {
            *count -= 1;
            common += 1
        } else {
            missing.push(e)
        }
    }
    let extra = pool.values().any(|&n| n > 0);
    if op.kind == Kind::Partial {
        ensure!(
            common > 0 && extra && !missing.is_empty(),
            tr(
                "The partially overlapping contents changed",
                "部分重複の内容が変わりました"
            )
        );
        eprintln!(
            "{}",
            trf!(
                "Unique files to be lost: {} ({} B)",
                "失う固有ファイル {} 件、{} B",
                missing.len(),
                missing.iter().map(|e| e.size).sum::<u64>()
            )
        );
        for e in missing {
            eprintln!("{:?} {} B", e.name, e.size);
        }
        if dry {
            return Ok(false);
        }
        eprint!(
            "{}",
            trf!(
                "Type DELETE to delete {}: ",
                "{} を削除するには DELETE と入力してください: ",
                decode(&op.target.path).display()
            )
        );
        io::stderr().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        return Ok(line.trim() == "DELETE");
    }
    ensure!(
        missing.is_empty() && (op.kind != Kind::Equivalent || !extra),
        tr(
            "The contents of the archive to keep do not match",
            "残す書庫の内容が一致しません"
        )
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_preserves_a_replacement_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let parent = root.join("parent");
        let file = parent.join("copy.zip");
        fs::create_dir(&parent).unwrap();
        fs::write(&file, b"").unwrap();
        let parents = parent_directories(&file, std::slice::from_ref(&root));
        fs::remove_file(&file).unwrap();
        fs::rename(&parent, root.join("moved")).unwrap();
        fs::create_dir(&parent).unwrap();
        remove_empty_parents(parents);
        assert!(parent.is_dir());
    }
}
