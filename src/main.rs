mod archive;
mod compare;
mod db;
mod execute;
mod history;
mod model;
mod os;
mod planner;
mod scan;
mod tui;

use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use db::{Db, encode};
use execute::Plan;
use model::*;
use rusqlite::params;
use serde_json::json;
use std::{
    collections::HashSet,
    fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

static CANCEL: AtomicBool = AtomicBool::new(false);
fn check() -> Result<()> {
    ensure!(!CANCEL.load(Ordering::Relaxed), "処理を中止しました");
    Ok(())
}

#[derive(Parser)]
#[command(
    version,
    about = "ZIP・CBZ の重複と包含を検索します。find は省略できます。"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
    #[arg(long, global = true, conflicts_with = "no_db")]
    db: Option<PathBuf>,
    #[arg(long, global = true)]
    no_db: bool,
    #[arg(long, global = true)]
    stats: bool,
    #[arg(long, global = true)]
    threads: Option<std::num::NonZeroUsize>,
}
#[derive(Subcommand)]
enum Command {
    #[command(about = "重複・包含候補を表示し、指定時のみ変更します")]
    Find(Box<Find>),
    #[command(about = "書庫を索引に登録します")]
    Scan(Input),
    #[command(about = "保存した基準と照合します")]
    Verify {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        deep: bool,
    },
    #[command(about = "検証基準を登録します")]
    Baseline {
        #[command(subcommand)]
        command: Baseline,
    },
    #[command(about = "索引の件数を確認、または整理します")]
    Db {
        #[command(subcommand)]
        command: Admin,
    },
    #[command(about = "保存した計画を再検証して実行します")]
    Apply {
        plan: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
}
#[derive(Subcommand)]
enum Baseline {
    Accept(Input),
}
#[derive(Subcommand)]
enum Admin {
    Stats,
    Prune,
}
#[derive(Args)]
struct Input {
    #[arg(required = true)]
    roots: Vec<PathBuf>,
    #[arg(long, visible_alias = "detect-extensionless")]
    extensionless: bool,
    #[arg(long)]
    rehash: bool,
    #[arg(long)]
    hash_all: bool,
}
#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum Format {
    Text,
    Json,
    Jsonl,
    #[value(
        alias = "list",
        help = "見出し付き CSV（別名 list）。予行または計画保存時は検証済みの操作だけを出力"
    )]
    Csv,
}
#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum Verification {
    Metadata,
    OnDelete,
    Full,
}
#[derive(Args)]
struct Find {
    #[command(flatten)]
    input: Input,
    #[command(flatten)]
    filters: Filters,
    #[arg(long, default_value = "text")]
    format: Format,
    #[arg(long, default_value = "on-delete")]
    verification: Verification,
    #[arg(long, visible_alias = "delete-from")]
    modify_from: Vec<PathBuf>,
    #[arg(long)]
    action: Option<Action>,
    #[arg(long, default_value = "first")]
    keep: Keep,
    #[arg(long)]
    allow_equivalent_hardlinks: bool,
    #[arg(long)]
    quarantine_dir: Option<PathBuf>,
    #[arg(long,conflicts_with_all=["auto","plan"])]
    interactive: bool,
    #[arg(long, conflicts_with = "plan")]
    auto: bool,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    plan: Option<PathBuf>,
}
fn database(cli: &Cli) -> Result<(Db, Option<fs::File>)> {
    if cli.no_db {
        ensure!(
            matches!(cli.cmd, Command::Find(_) | Command::Apply { .. }),
            "このコマンドには DB が必要です"
        );
        return Ok((db::open(None)?, None));
    }
    let p = if let Some(p) = &cli.db {
        std::path::absolute(p)?
    } else {
        let base = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        }
        .context("--db で保存先を指定してください")?;
        base.join("zipdupes/index.sqlite3")
    };
    let dir = p.parent().context("DB のパスが不正です")?;
    fs::create_dir_all(dir)?;
    os::local_db(&dir.canonicalize()?)?;
    if let Ok(m) = fs::symlink_metadata(&p) {
        ensure!(m.is_file() && !os::is_link(&m), "DB の保存先が不正です");
    }
    let mut lock = p.as_os_str().to_owned();
    lock.push(".lock");
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    lock.try_lock().context("別の処理が DB を使用中です")?;
    Ok((db::open(Some(&p))?, Some(lock)))
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e:#}");
            std::process::ExitCode::from(if CANCEL.load(Ordering::Relaxed) {
                130
            } else {
                1
            })
        }
    }
}
fn run() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|x| {
        !matches!(
            x.to_str(),
            Some(
                "find"
                    | "scan"
                    | "verify"
                    | "baseline"
                    | "db"
                    | "apply"
                    | "help"
                    | "-h"
                    | "--help"
                    | "-V"
                    | "--version"
            )
        )
    }) {
        args.insert(1, "find".into());
    }
    let cli = Cli::parse_from(args);
    if let Command::Find(f) = &cli.cmd
        && f.format == Format::Csv
    {
        ensure!(
            !f.interactive && (!f.auto || f.dry_run),
            "--format csv は対話操作や自動変更には使えません。予行には --dry-run を指定してください"
        );
    }
    ctrlc::set_handler(|| CANCEL.store(true, Ordering::Relaxed))?;
    let threads = cli.threads.map(usize::from).unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    });
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global()?;
    if io::stderr().is_terminal() {
        eprintln!("索引を準備しています…");
    }
    let (db, _lock) = database(&cli)?;
    history::init(&db)?;
    let (input, verify) = match &cli.cmd {
        Command::Db { command } => {
            match command {
                Admin::Stats => println!("{}", db.stats()?),
                Admin::Prune => println!("{}", db.prune()?),
            }
            return Ok(());
        }
        Command::Apply { plan, dry_run } => {
            let mut p: Plan = serde_json::from_reader(io::BufReader::new(fs::File::open(plan)?))?;
            return p.run(&db, *dry_run, false);
        }
        Command::Find(f) => (&f.input, false),
        Command::Scan(i) => (i, false),
        Command::Baseline {
            command: Baseline::Accept(i),
        }
        | Command::Verify { input: i, .. } => (i, true),
    };
    let roots = scan::roots(&input.roots)?;
    let allowed = match &cli.cmd {
        Command::Find(f) => prepare_find(&roots, f)?,
        _ => Vec::new(),
    };
    let scope = serde_json::to_string(&roots.iter().map(|p| encode(p)).collect::<Vec<_>>())?;
    db.0.execute(
        "INSERT INTO scans(scope,state) VALUES(?,'started')",
        [scope],
    )?;
    let id = db.0.last_insert_rowid();
    let mut scanned = scan::scan(
        &db,
        &roots,
        input,
        &allowed,
        verify || input.hash_all,
        verify,
    )?;
    let writable = match &cli.cmd {
        Command::Find(f) => {
            let writable: Vec<_> = scanned
                .items
                .iter()
                .map(|a| scan::selected(&a.roots, &allowed))
                .collect();
            if f.verification == Verification::Full || f.needs_plan() {
                deepen_find(&db, &mut scanned, &writable, f)?;
            }
            writable
        }
        Command::Verify { deep: true, .. } => {
            let indices = (0..scanned.items.len()).collect();
            scan::deepen(&db, &mut scanned, &indices)?;
            Vec::new()
        }
        _ => Vec::new(),
    };
    check()?;
    db.0.execute(
        "UPDATE scans SET state=? WHERE id=?",
        params![
            if scanned.warnings == 0 {
                "complete"
            } else {
                "partial"
            },
            id
        ],
    )?;
    let (mut candidates, mut results) = (0, 0);
    match cli.cmd {
        Command::Find(f) => {
            (candidates, results) = find(&db, &scanned.items, &roots, &f, allowed, &writable)?;
        }
        Command::Scan(_) => println!("{} 件を走査しました", scanned.items.len()),
        Command::Verify { deep, .. } => history::verify(&db, &roots, &scanned, false, deep)?,
        Command::Baseline { .. } => history::verify(&db, &roots, &scanned, true, false)?,
        _ => unreachable!(),
    }
    if cli.stats {
        let (hashes, hash_bytes, zip_bytes, expanded) = archive::counters();
        eprintln!(
            "STATS {}",
            json!({"paths":scanned.items.len(),"cache_hits":scanned.cache_hits,"warnings":scanned.warnings,"candidates":candidates,"results":results,"hashes":hashes,"hash_bytes":hash_bytes,"zip_bytes":zip_bytes,"expanded":expanded})
        );
    }
    Ok(())
}

impl Find {
    fn needs_plan(&self) -> bool {
        self.auto || self.interactive || self.plan.is_some() || self.dry_run
    }
}

fn prepare_find(roots: &[PathBuf], f: &Find) -> Result<Vec<usize>> {
    let change = f.needs_plan();
    ensure!(
        (0.0..=1.0).contains(&f.filters.min_overlap)
            && (0.0..=1.0).contains(&f.filters.min_jaccard),
        "割合は 0 から 1 までです"
    );
    ensure!(
        !change || (!f.modify_from.is_empty() && f.action.is_some()),
        "操作には --modify-from と --action を指定してください"
    );
    ensure!(
        !f.interactive || (io::stdin().is_terminal() && io::stderr().is_terminal()),
        "対話には端末が必要です"
    );
    let action = f.action.unwrap_or(Action::Delete);
    ensure!(
        !change || action != Action::Quarantine || f.quarantine_dir.is_some(),
        "隔離には --quarantine-dir が必要です"
    );
    scan::roots(&f.modify_from)?
        .iter()
        .map(|p| {
            roots
                .iter()
                .position(|r| r == p)
                .context("--modify-from には入力ルートを指定してください")
        })
        .collect()
}

fn deepen_find(db: &Db, scanned: &mut scan::Scan, writable: &[bool], f: &Find) -> Result<()> {
    let mut indices = HashSet::new();
    let mut all = f.filters.clone();
    all.no_partial = false;
    all.min_common = 1;
    all.min_overlap = 0.;
    all.min_jaccard = 0.;
    compare::compare(&scanned.items, &all, false, writable, |h| {
        indices.extend([h.a, h.b]);
        indices.extend(h.others);
        check()
    })?;
    scan::deepen(db, scanned, &indices)
}

fn list_path(path: &std::path::Path) -> String {
    use std::fmt::Write;
    let bytes = path.as_os_str().as_encoded_bytes();
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                _ => out.push(c),
            }
        }
        for byte in chunk.invalid() {
            write!(out, "\\x{byte:02x}").unwrap();
        }
    }
    out
}

fn find(
    db: &Db,
    items: &[Archive],
    roots: &[PathBuf],
    f: &Find,
    allowed: Vec<usize>,
    writable: &[bool],
) -> Result<(u64, u64)> {
    let full = f.verification == Verification::Full;
    let change = f.needs_plan();
    let mut action = f.action.unwrap_or(Action::Delete);
    let mut planner = planner::Planner::new(
        items,
        writable,
        f.keep,
        action,
        f.allow_equivalent_hardlinks,
    );
    if change && f.filters.ignore_multiplicity {
        let mut strict = f.filters.clone();
        strict.ignore_multiplicity = false;
        strict.no_partial = true;
        compare::compare(items, &strict, true, writable, |h| {
            planner.push(&h);
            check()
        })?;
    }
    let mut manual = vec![];
    let mut partial = HashSet::new();
    let mut count = 0u64;
    let plan_list = f.format == Format::Csv && (f.dry_run || f.plan.is_some());
    let mut output = io::BufWriter::new(io::stdout());
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(io::stdout());
    if f.format == Format::Json {
        write!(output, "[")?
    } else if f.format == Format::Csv && !plan_list {
        csv.write_record(["分類", "判定", "書庫A", "書庫B"])?;
    }
    let candidates = compare::compare(items, &f.filters, full || change, writable, |h| {
        check()?;
        if change && !f.filters.ignore_multiplicity {
            planner.push(&h);
        }
        if plan_list {
            return Ok(());
        }
        if f.interactive {
            match h.kind {
                Kind::Partial => {
                    for (target, keeper) in [(h.a, h.b), (h.b, h.a)] {
                        if writable[target] && partial.insert(target) {
                            manual.push(Choice {
                                target,
                                keepers: vec![keeper],
                                kind: h.kind,
                            });
                        }
                    }
                }
                Kind::UnionSubset if writable[h.a] => manual.push(Choice {
                    target: h.a,
                    keepers: h.others.clone(),
                    kind: h.kind,
                }),
                _ => {}
            }
        }
        let candidate = matches!(
            h.kind,
            Kind::Equivalent | Kind::Partial | Kind::UnionSubset | Kind::Subset
        ) && !full
            && !change;
        if f.format == Format::Csv {
            let right = if h.kind == Kind::UnionSubset {
                let paths: Vec<_> = h
                    .others
                    .iter()
                    .map(|&i| list_path(&items[i].path))
                    .collect();
                serde_json::to_string(&paths)?
            } else {
                list_path(&items[h.b].path)
            };
            let kind = serde_json::to_value(h.kind)?;
            let left = list_path(&items[h.a].path);
            csv.write_record([
                kind.as_str().unwrap(),
                if candidate { "候補" } else { "確認済" },
                left.as_str(),
                right.as_str(),
            ])?;
            count += 1;
            return Ok(());
        }
        let row = Report {
            kind: h.kind,
            left: items[h.a].path.to_string_lossy(),
            right: items[h.b].path.to_string_lossy(),
            others: h
                .others
                .iter()
                .map(|&i| items[i].path.to_string_lossy())
                .collect(),
            candidate,
            metrics: &h.metrics,
        };
        if f.format == Format::Text {
            writeln!(
                output,
                "{}\t{}\t{}\t{}\t{}\t{}",
                serde_json::to_value(row.kind)?.as_str().unwrap(),
                if candidate { "候補" } else { "確認済" },
                row.left,
                row.right,
                serde_json::to_string(&row.others)?,
                serde_json::to_string(row.metrics)?
            )?;
        } else {
            if f.format == Format::Json && count > 0 {
                write!(output, ",")?
            }
            serde_json::to_writer(&mut output, &row)?;
            if f.format == Format::Jsonl {
                writeln!(output)?
            }
        }
        count += 1;
        Ok(())
    })?;
    if f.format == Format::Json {
        writeln!(output, "]")?
    }
    output.flush()?;
    if change {
        let mut choices = planner.finish();
        if f.filters.cross_only {
            choices.retain(|c| {
                items[c.target]
                    .roots
                    .iter()
                    .any(|r| items[c.keepers[0]].roots.iter().any(|k| r != k))
            });
        }
        if f.interactive {
            manual.sort_by_key(|c| c.kind != Kind::UnionSubset);
            choices = tui::select(
                items,
                &choices,
                &manual,
                writable,
                &mut action,
                f.allow_equivalent_hardlinks,
            )?;
        }

        let mut p = Plan::new(
            items,
            &choices,
            roots,
            allowed,
            action,
            f.allow_equivalent_hardlinks,
            f.quarantine_dir.as_deref(),
        )?;
        p.run(db, f.dry_run || f.plan.is_some(), f.interactive)?;
        if let Some(path) = &f.plan {
            p.save(path)?;
        }
        if plan_list {
            csv.write_record(["操作", "分類", "対象", "残す書庫", "対象サイズ(B)"])?;
            for c in &choices {
                check()?;
                let kind = serde_json::to_value(c.kind)?;
                let target = list_path(&items[c.target].path);
                let keeper = list_path(&items[c.keepers[0]].path);
                let size = items[c.target].stamp.size.to_string();
                csv.write_record([
                    match action {
                        Action::Delete => "削除",
                        Action::Hardlink => "リンク",
                        Action::Quarantine => "隔離",
                    },
                    kind.as_str().unwrap(),
                    target.as_str(),
                    keeper.as_str(),
                    size.as_str(),
                ])?;
            }
            count = choices.len() as u64;
        }
    }
    if f.format == Format::Csv {
        csv.flush()?;
    }
    Ok((candidates, count))
}
#[derive(serde::Serialize)]
struct Report<'a> {
    kind: Kind,
    left: std::borrow::Cow<'a, str>,
    right: std::borrow::Cow<'a, str>,
    others: Vec<std::borrow::Cow<'a, str>>,
    candidate: bool,
    metrics: &'a Metrics,
}
