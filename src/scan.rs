use crate::language::{tr, trf};
use crate::{archive, check, db::Db, model::*, os};
use anyhow::{Result, ensure};
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use walkdir::WalkDir;

fn failure(error: anyhow::Error) -> Content {
    if error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|e| {
            !matches!(
                e.kind(),
                std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof
            )
        })
    }) {
        Content::Unreadable(error.to_string())
    } else {
        Content::Invalid(error.to_string())
    }
}

pub fn canonical(p: &Path) -> Result<PathBuf> {
    let mut dir = PathBuf::new();
    for c in std::path::absolute(p)?.components() {
        dir.push(c);
        if matches!(c, std::path::Component::Prefix(_)) {
            continue;
        }
        ensure!(
            !os::is_link(&fs::symlink_metadata(&dir)?),
            trf!(
                "The path passes through a link: {}",
                "リンク経由のパスは使用できません: {}",
                p.display()
            )
        );
    }
    Ok(p.canonicalize()?)
}
pub fn roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in paths {
        let p = canonical(p)?;
        ensure!(
            p.is_dir(),
            tr(
                "Specify a directory as input",
                "入力にはディレクトリを指定してください"
            )
        );
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}
pub fn member(p: &Path, roots: &[PathBuf]) -> Vec<usize> {
    roots
        .iter()
        .enumerate()
        .filter_map(|(i, r)| p.starts_with(r).then_some(i))
        .collect()
}
fn zip(p: &Path, extra: bool) -> std::io::Result<bool> {
    if let Some(ext) = p.extension() {
        return Ok(ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("cbz"));
    }
    if !extra {
        return Ok(false);
    }
    let mut sig = [0; 4];
    Ok(fs::File::open(p)?.read(&mut sig)? == 4 && matches!(&sig, b"PK\x03\x04" | b"PK\x05\x06"))
}
#[derive(Default)]
pub struct Scan {
    pub items: Vec<Archive>,
    pub warnings: usize,
    pub unreadable: Vec<PathBuf>,
    pub cache_hits: usize,
}
impl Scan {
    fn warn(&mut self, e: impl std::fmt::Display) {
        self.warnings += 1;
        eprintln!("{}", trf!("Warning: {e}", "警告: {e}"));
    }
}
struct File {
    paths: Vec<PathBuf>,
    stamp: Stamp,
    hash: Option<String>,
    content: Option<Arc<Content>>,
    cached: bool,
}
pub fn selected(membership: &[usize], allowed: &[usize]) -> bool {
    allowed.is_empty() || membership.iter().all(|i| allowed.contains(i))
}

pub fn scan(
    db: &Db,
    roots: &[PathBuf],
    opt: &crate::Input,
    allowed: &[usize],
    hash_all: bool,
    fresh: bool,
) -> Result<Scan> {
    let mut out = Scan::default();
    let mut files = BTreeMap::<String, File>::new();
    let mut sizes = HashMap::<u64, (usize, bool)>::new();
    let progress = std::io::stderr().is_terminal();
    if progress {
        eprintln!("{}", tr("Searching for archives…", "書庫を検索しています…"));
    }
    for root in roots {
        for entry in WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|d| {
                if d.depth() > 0 && d.file_type().is_dir() && roots.iter().any(|r| r == d.path()) {
                    return false;
                }
                !d.file_type().is_symlink()
                    && !fs::symlink_metadata(d.path()).is_ok_and(|m| os::is_link(&m))
            })
        {
            check()?;
            let e = match entry {
                Ok(e) => e,
                Err(e) => {
                    out.unreadable.push(e.path().unwrap_or(root).to_owned());
                    out.warn(e);
                    continue;
                }
            };
            if !e.file_type().is_file() {
                continue;
            }
            let p = e.path();
            match zip(p, opt.extensionless) {
                Ok(false) => continue,
                Err(e) => {
                    out.warn(format!("{}: {e}", p.display()));
                    continue;
                }
                _ => {}
            }
            let in_scope = allowed.is_empty() || selected(&member(p, roots), allowed);
            let stamp = match os::stamp(p) {
                Ok(s) => s,
                Err(e) => {
                    out.warn(format!("{}: {e}", p.display()));
                    if out.items.iter().any(|a| a.path == p) {
                        continue;
                    }
                    let Ok(meta) = fs::symlink_metadata(p) else {
                        continue;
                    };
                    if !meta.is_file() || os::is_link(&meta) {
                        continue;
                    }
                    let content = archive::parse(p, false).unwrap_or_else(failure);
                    let stamp = Stamp {
                        id: String::new(),
                        size: meta.len(),
                        modified: 0,
                        changed: 0,
                        links: 0,
                        allocated: 0,
                    };
                    out.items.push(Archive {
                        path: p.to_owned(),
                        roots: member(p, roots),
                        stamp,
                        hash: None,
                        content: Arc::new(content),
                    });
                    let group = sizes.entry(meta.len()).or_default();
                    group.0 += 1;
                    group.1 |= in_scope;
                    continue;
                }
            };
            let group = sizes.entry(stamp.size).or_default();
            group.1 |= in_scope;
            let f = files.entry(stamp.id.clone()).or_insert_with(|| {
                group.0 += 1;
                File {
                    paths: vec![],
                    stamp,
                    hash: None,
                    content: None,
                    cached: false,
                }
            });
            if !f.paths.iter().any(|v| v == p) {
                f.paths.push(p.to_owned())
            }
        }
    }
    let needs_hash = |size| {
        let (count, selected) = sizes[&size];
        hash_all || (count > 1 && selected)
    };
    for item in &mut out.items {
        check()?;
        if needs_hash(item.stamp.size) {
            item.hash = archive::hash(&item.path).ok();
        }
    }
    let mut files: Vec<_> = files.into_values().collect();
    if !opt.rehash && !fresh {
        let tx = db.0.unchecked_transaction()?;
        for f in &mut files {
            check()?;
            if let Some((hash, content)) = db.load(&f.stamp)?
                && !matches!(content, Content::Invalid(_))
            {
                f.hash = hash;
                f.content = Some(Arc::new(content));
                f.cached = true;
                out.cache_hits += 1;
            }
        }
        tx.commit()?;
    }
    if progress {
        eprintln!(
            "{}",
            trf!(
                "Checking {} files. Cache hits: {}",
                "{} 実体を照合します。キャッシュ {} 件",
                files.len(),
                out.cache_hits
            )
        )
    }
    files.par_iter_mut().try_for_each(|f| -> Result<()> {
        check()?;
        if needs_hash(f.stamp.size) && f.hash.is_none() {
            f.cached = false;
            match archive::hash(&f.paths[0]) {
                Ok(h) => f.hash = Some(h),
                Err(e) => f.content = Some(Arc::new(Content::Unreadable(e.to_string()))),
            }
        }
        Ok(())
    })?;
    let mut groups = BTreeMap::<String, Vec<File>>::new();
    for f in files {
        groups
            .entry(
                f.hash
                    .clone()
                    .unwrap_or_else(|| format!("id:{}", f.stamp.id)),
            )
            .or_default()
            .push(f);
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.par_iter_mut().try_for_each(|group| -> Result<()> {
        check()?;
        let content = group
            .iter()
            .find_map(|f| f.content.clone())
            .unwrap_or_else(|| {
                Arc::new(archive::parse(&group[0].paths[0], false).unwrap_or_else(failure))
            });
        for f in group {
            f.cached = f.cached && f.content.as_ref() == Some(&content);
            f.content = Some(content.clone())
        }
        Ok(())
    })?;
    let mut changed = Vec::new();
    for f in groups.into_iter().flatten() {
        let content = f.content.unwrap();
        for path in f.paths {
            let mut item = Archive {
                roots: member(&path, roots),
                path,
                stamp: f.stamp.clone(),
                hash: f.hash.clone(),
                content: content.clone(),
            };
            match recheck(&item) {
                Ok(stamp) => item.stamp = stamp,
                Err(_) => {
                    check()?;
                    out.warn(trf!(
                        "The file changed during scanning: {}",
                        "走査中に変更されました: {}",
                        item.path.display()
                    ));
                    continue;
                }
            }
            if let Content::Invalid(msg) | Content::Unreadable(msg) = content.as_ref() {
                out.warn(format!("{}: {msg}", item.path.display()));
            }
            if (!f.cached || item.stamp != f.stamp) && !matches!(*content, Content::Unreadable(_)) {
                changed.push(out.items.len());
            }
            out.items.push(item);
        }
    }
    let tx = db.0.unchecked_transaction()?;
    check()?;
    for i in changed {
        check()?;
        db.save_content(&out.items[i])?;
    }
    for a in &out.items {
        check()?;
        if !a.stamp.reliable() || matches!(*a.content, Content::Unreadable(_)) {
            continue;
        }
        db.bind_roots(a, roots)?
    }
    check()?;
    tx.commit()?;
    out.items
        .sort_by(|a, b| (&a.roots[0], &a.path).cmp(&(&b.roots[0], &b.path)));
    Ok(out)
}
pub fn deepen(db: &Db, scan: &mut Scan, indices: &std::collections::HashSet<usize>) -> Result<()> {
    let mut known = HashMap::new();
    let tx = db.0.unchecked_transaction()?;
    for i in 0..scan.items.len() {
        if !indices.contains(&i) {
            continue;
        }
        check()?;
        let a = &mut scan.items[i];
        if !matches!(&*a.content, Content::Files(_)) {
            continue;
        }
        if !a.stamp.reliable() {
            a.content = Arc::new(archive::parse(&a.path, true).unwrap_or_else(failure));
            check()?;
        } else {
            let key = a
                .hash
                .clone()
                .unwrap_or_else(|| format!("id:{}", a.stamp.id));
            let content = known
                .entry(key)
                .or_insert_with(|| Arc::new(archive::parse(&a.path, true).unwrap_or_else(failure)))
                .clone();
            check()?;
            let stamp = recheck(a)?;
            if stamp != a.stamp {
                ensure!(
                    *content == archive::parse(&a.path, true)? && os::stamp(&a.path)? == stamp,
                    trf!(
                        "The archive changed during extraction: {}",
                        "展開中に書庫が変更されました: {}",
                        a.path.display()
                    )
                );
                a.stamp = stamp;
            }
            a.content = content;
            db.save(a)?;
        }
        if let Content::Invalid(msg) | Content::Unreadable(msg) = &*a.content {
            let warning = format!("{}: {msg}", a.path.display());
            scan.warn(warning);
        }
    }
    check()?;
    tx.commit()?;
    Ok(())
}

pub fn recheck(a: &Archive) -> Result<Stamp> {
    let current = os::stamp(&a.path)?;
    if current == a.stamp {
        return Ok(current);
    }
    ensure!(
        os::inode_drift(&a.path, &a.stamp, &current) && canonical(&a.path)? == a.path,
        trf!(
            "The file or its timestamps changed: {}",
            "実体または更新情報が変わりました: {}",
            a.path.display()
        )
    );
    ensure!(
        archive::matches_previous(a)? && os::stamp(&a.path)? == current,
        trf!(
            "Recheck failed: {}",
            "再検証に失敗しました: {}",
            a.path.display()
        )
    );
    Ok(current)
}
