mod archive;
mod compare;
mod db;
mod execute;
mod history;
mod language;
mod model;
mod os;
mod planner;
mod preferences;
mod progress;
mod scan;
mod tui;

use anyhow::{Context, Result, ensure};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use db::{Db, encode};
use execute::Plan;
use language::{Lang, tr, trf};
use model::*;
use preferences::{Key, Preferences, Sort};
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
    ensure!(
        !CANCEL.load(Ordering::Relaxed),
        tr("Operation cancelled", "処理を中止しました")
    );
    Ok(())
}

#[derive(Parser)]
#[command(
    version,
    about = tr(
        "Find duplicate and contained ZIP and CBZ archives. You can omit find.",
        "ZIP・CBZ の重複と包含を検索します。find は省略できます。"
    )
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
    #[arg(long, global = true, conflicts_with = "no_db")]
    db: Option<PathBuf>,
    #[arg(long, global = true)]
    no_db: bool,
    #[arg(long, global = true, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    stats: bool,
    #[arg(long, global = true)]
    threads: Option<std::num::NonZeroUsize>,
    #[arg(
        long,
        global = true,
        value_enum,
        help = tr(
            "Display language for this run. Overrides zipdupes.toml. Uses English if neither is set.",
            "今回の表示言語。zipdupes.toml より優先し、どちらも未設定なら英語になります"
        )
    )]
    lang: Option<Lang>,
}
#[derive(Subcommand)]
enum Command {
    #[command(about = tr(
        "Show duplicate and contained archives. Changes require an explicit action.",
        "重複・包含候補を表示し、指定時のみ変更します"
    ))]
    Find(Box<Find>),
    #[command(about = tr("Add archives to the index", "書庫を索引に登録します"))]
    Scan(Input),
    #[command(about = tr("Check archives against the saved baseline", "保存した基準と照合します"))]
    Verify {
        #[command(flatten)]
        input: Input,
        #[arg(long)]
        deep: bool,
    },
    #[command(about = tr("Save a verification baseline", "検証基準を登録します"))]
    Baseline {
        #[command(subcommand)]
        command: Baseline,
    },
    #[command(about = tr("Inspect or prune the index", "索引の件数を確認、または整理します"))]
    Db {
        #[command(subcommand)]
        command: Admin,
    },
    #[command(about = tr(
        "Show the saved plan without rechecking archives",
        "書庫を再検証せず、DB に残る計画を表示します"
    ))]
    Show {
        #[arg(long, value_enum, default_value = "text")]
        format: ShowFormat,
    },
    #[command(about = tr(
        "Recheck and execute the latest dry-run plan from the same database",
        "同じ DB の最新の予行結果を再検証して実行します"
    ))]
    Apply {
        #[command(flatten)]
        cleanup: Cleanup,
        #[arg(
            long,
            value_name = "PATH",
            help = tr(
                "Select only the rows left in the deletion dry-run CSV",
                "削除予行の CSV に残した行だけを選択します"
            )
        )]
        csv: Option<PathBuf>,
        #[arg(long, help = tr(
            "Recheck the selected operations and keep the plan and archives intact",
            "選択した操作を再検証し、計画と書庫を維持します"
        ))]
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
    #[arg(long, visible_alias = "detect-extensionless", action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    extensionless: bool,
    #[arg(long)]
    rehash: bool,
    #[arg(long)]
    hash_all: bool,
}
#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum ShowFormat {
    Text,
    Csv,
}
#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum Format {
    Text,
    Json,
    Jsonl,
    #[value(
        alias = "list",
        help = tr(
            "CSV with headers (alias list). A dry run reports only verified operations.",
            "見出し付き CSV（別名 list）。予行時は検証済みの操作だけを出力"
        )
    )]
    Csv,
}
#[derive(ValueEnum, Clone, Copy, PartialEq)]
enum Verification {
    Metadata,
    OnDelete,
    Full,
}

fn csv_delete_scope() -> &'static str {
    tr(
        "By default, a CSV deletion dry run extracts and checks only archives that may be \
         identical, equivalent, or contained. It cannot warn about corrupt entries in archives \
         it skips. Use --verification full to check possible partial overlaps too.",
        "CSV の削除予行では、通常は完全一致・内容一致・包含の可能性がある組だけを展開して検証します。\
         展開しない書庫の内部ファイルが破損していても警告は出ません。\
         部分重複の候補も検証するには --verification full を指定してください。",
    )
}

#[derive(Args)]
struct Cleanup {
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true,
        help = tr("Remove parent directories emptied by deletion, keeping input roots", "削除で空になった親フォルダーを削除します。入力ルートは残します"))]
    remove_empty_dirs: bool,
}

#[derive(Args)]
struct Find {
    #[command(flatten)]
    cleanup: Cleanup,
    #[command(flatten)]
    input: Input,
    #[command(flatten)]
    filters: Filters,
    #[arg(long, default_value = "text")]
    format: Format,
    #[arg(long, help = tr("Initial sort order in the interactive list", "対話一覧の初期の並び順"))]
    sort: Sort,
    #[arg(long, help = csv_delete_scope())]
    verification: Verification,
    #[arg(long, visible_alias = "delete-from", help = tr(
        "Allow changes in this input root. For hard links, specify one root and link only within each directory",
        "変更を許す入力ルート。ハードリンク置換では 1 つだけ指定し、同じフォルダー内の書庫に限ります"
    ))]
    modify_from: Vec<PathBuf>,
    #[arg(long)]
    action: Option<Action>,
    #[arg(long)]
    keep: Keep,
    #[arg(long)]
    allow_equivalent_hardlinks: bool,
    #[arg(long)]
    quarantine_dir: Option<PathBuf>,
    #[arg(long, conflicts_with = "auto")]
    interactive: bool,
    #[arg(long)]
    auto: bool,
    #[arg(
        long,
        help = tr(
            "Keep archives intact and save the verified plan to the database unless --no-db is set",
            "書庫を変更せず、検証済みの計画を DB に保存します（--no-db を除く）"
        )
    )]
    dry_run: bool,
}
fn database(cli: &Cli) -> Result<(Db, Option<fs::File>)> {
    if cli.no_db {
        ensure!(
            matches!(cli.cmd, Command::Find(_)),
            tr(
                "This command requires a database",
                "このコマンドには DB が必要です"
            )
        );
        return Ok((db::open(None)?, None));
    }
    let p = if let Some(p) = &cli.db {
        std::path::absolute(p)?
    } else {
        let base = if cfg!(windows) {
            preferences::local_app_data()
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        }
        .context(tr(
            "Specify the database path with --db",
            "--db で保存先を指定してください",
        ))?;
        base.join("zipdupes/index.sqlite3")
    };
    let dir = p
        .parent()
        .context(tr("Invalid database path", "DB のパスが不正です"))?;
    let read_only = matches!(cli.cmd, Command::Show { .. });
    if read_only {
        ensure!(
            p.is_file(),
            trf!(
                "No database exists at {}",
                "保存済みの DB がありません: {}",
                p.display()
            )
        );
    } else {
        fs::create_dir_all(dir)?;
    }
    os::local_db(&dir.canonicalize()?)?;
    if let Ok(m) = fs::symlink_metadata(&p) {
        ensure!(
            m.is_file() && !os::is_link(&m),
            tr("Invalid database file", "DB の保存先が不正です")
        );
    }
    let mut lock = p.as_os_str().to_owned();
    lock.push(".lock");
    if read_only {
        let lock = match fs::File::open(lock) {
            Ok(file) => {
                file.try_lock_shared().context(tr(
                    "Another process is using the database",
                    "別の処理が DB を使用中です",
                ))?;
                Some(file)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let conn =
            rusqlite::Connection::open_with_flags(&p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(
            version == 1,
            tr("Unsupported database version", "未対応の DB バージョンです")
        );
        return Ok((Db(conn), lock));
    }
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    lock.try_lock().context(tr(
        "Another process is using the database",
        "別の処理が DB を使用中です",
    ))?;
    Ok((db::open(Some(&p))?, Some(lock)))
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", trf!("Error: {e:#}", "エラー: {e:#}"));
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
    let requested = language::from_args(&args);
    if let Some(lang) = requested {
        language::initialize(lang);
    }
    let loaded = Preferences::load();
    let fallback;
    let prefs = match &loaded {
        Ok(prefs) => prefs,
        Err(_) => {
            fallback = Preferences::default();
            &fallback
        }
    };
    if requested.is_none() {
        language::initialize(Lang::from_str(&prefs.get(Key::Lang), false).unwrap_or_default());
    }
    let mut tokens = args.iter().enumerate().skip(1);
    while let Some((index, arg)) = tokens.next() {
        match arg.to_string_lossy().as_ref() {
            "--db" | "--threads" | "--lang" => {
                tokens.next();
            }
            "--no-db" | "--stats" => {}
            s if s.starts_with("--db=")
                || s.starts_with("--stats=")
                || s.starts_with("--threads=")
                || s.starts_with("--lang=") => {}
            "-h" | "--help" | "-V" | "--version" => break,
            s if s == "help" || Command::has_subcommand(s) => {
                ensure!(
                    index == 1 || (s != "apply" && !std::path::Path::new(s).try_exists()?),
                    trf!(
                        "Cannot use {s} after global options. Keep all options and values. For a command, move {s} to the front. For a path, put the options after find {s}.",
                        "共通オプションの後に {s} は指定できません。オプションと値をすべて残し、コマンドなら {s} を先頭に移してください。パスなら find {s} の後にオプションを置いてください。"
                    )
                );
                break;
            }
            _ => {
                args.insert(1, "find".into());
                break;
            }
        }
    }
    let mut matches = prefs.apply_to(Cli::command()).get_matches_from(args);
    loaded?;
    let cli = Cli::from_arg_matches_mut(&mut matches)?;
    ctrlc::set_handler(|| CANCEL.store(true, Ordering::Relaxed))?;
    if let Command::Show { format } = cli.cmd {
        let (db, _lock) = database(&cli)?;
        let plan = Plan::load(&db)?;
        let out = io::stdout().lock();
        return match format {
            ShowFormat::Text => plan.show(&db, io::BufWriter::new(out)),
            ShowFormat::Csv => plan.write_csv(
                &mut csv::WriterBuilder::new()
                    .terminator(csv::Terminator::CRLF)
                    .from_writer(out),
            ),
        };
    }
    let threads = cli.threads.map(usize::from).unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    });
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global()?;
    if io::stderr().is_terminal() {
        eprintln!("{}", tr("Preparing the index…", "索引を準備しています…"));
    }
    let (db, _lock) = database(&cli)?;
    history::init(&db)?;
    if matches!(&cli.cmd, Command::Find(f) if f.needs_plan()) {
        Plan::clear(&db)?;
    }
    if let Command::Find(f) = &cli.cmd
        && f.action == Some(Action::Hardlink)
    {
        f.check_hardlink_scope()?;
    }
    if let Command::Find(f) = &cli.cmd
        && f.format == Format::Csv
    {
        ensure!(
            !f.interactive && (!f.auto || f.dry_run),
            tr(
                "CSV output is unavailable for interactive operations and automatic changes. Use --dry-run to preview a plan.",
                "--format csv は対話操作や自動変更には使えません。予行には --dry-run を指定してください"
            )
        );
    }
    let (input, verify) = match &cli.cmd {
        Command::Db { command } => {
            match command {
                Admin::Stats => println!("{}", db.stats()?),
                Admin::Prune => println!("{}", db.prune()?),
            }
            return Ok(());
        }
        Command::Show { .. } => unreachable!(),
        Command::Apply {
            csv,
            dry_run,
            cleanup,
        } => {
            return Plan::apply(&db, csv.as_deref(), *dry_run, cleanup.remove_empty_dirs);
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
    let progress = progress::Progress::new();
    let mut scanned = scan::scan(
        &db,
        &roots,
        input,
        &allowed,
        verify || input.hash_all,
        verify,
        &progress,
    )?;
    let paths = scanned.items.len();
    let mut plan_candidates = None;
    let writable = match &cli.cmd {
        Command::Find(f) => {
            let mut writable: Vec<_> = scanned
                .items
                .iter()
                .map(|a| scan::selected(&a.roots, &allowed))
                .collect();
            if f.verification == Verification::Full || f.needs_plan() {
                plan_candidates = deepen_find(&db, &mut scanned, &mut writable, f, &progress)?;
            }
            writable
        }
        Command::Verify { deep: true, .. } => {
            let indices = (0..scanned.items.len()).collect();
            scan::deepen(&db, &mut scanned, &indices, &progress)?;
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
            (candidates, results) = find(
                &db,
                &scanned.items,
                &roots,
                &f,
                allowed,
                &writable,
                !cli.no_db,
            )?;
        }
        Command::Scan(_) => println!(
            "{}",
            trf!(
                "Archives scanned: {}",
                "{} 件を走査しました",
                scanned.items.len()
            )
        ),
        Command::Verify { deep, .. } => history::verify(&db, &roots, &scanned, false, deep)?,
        Command::Baseline { .. } => history::verify(&db, &roots, &scanned, true, false)?,
        _ => unreachable!(),
    }
    if cli.stats {
        let candidates = plan_candidates.unwrap_or(candidates);
        let (hashes, hash_bytes, zip_bytes, expanded) = archive::counters();
        eprintln!(
            "STATS {}",
            json!({"paths":paths,"cache_hits":scanned.cache_hits,"warnings":scanned.warnings,"candidates":candidates,"results":results,"hashes":hashes,"hash_bytes":hash_bytes,"zip_bytes":zip_bytes,"expanded":expanded})
        );
    }
    Ok(())
}

impl Find {
    fn check_hardlink_scope(&self) -> Result<()> {
        ensure!(
            self.modify_from.len() == 1,
            tr(
                "Hard links require one writable root. Specify --modify-from exactly once.",
                "ハードリンク置換で変更できる入力ルートは 1 つです。--modify-from を 1 回だけ指定してください。"
            )
        );
        Ok(())
    }

    fn needs_plan(&self) -> bool {
        self.auto || self.interactive || self.dry_run
    }
}

fn prepare_find(roots: &[PathBuf], f: &Find) -> Result<Vec<usize>> {
    let change = f.needs_plan();
    ensure!(
        (0.0..=1.0).contains(&f.filters.min_overlap)
            && (0.0..=1.0).contains(&f.filters.min_jaccard),
        tr("Ratios must be between 0 and 1", "割合は 0 から 1 までです")
    );
    ensure!(
        !change || (!f.modify_from.is_empty() && f.action.is_some()),
        tr(
            "Specify --modify-from and --action to plan or make changes",
            "操作には --modify-from と --action を指定してください"
        )
    );
    ensure!(
        !f.interactive || (io::stdin().is_terminal() && io::stderr().is_terminal()),
        tr(
            "Interactive mode requires a terminal",
            "対話には端末が必要です"
        )
    );
    let action = f.action.unwrap_or(Action::Delete);
    ensure!(
        !change || action != Action::Quarantine || f.quarantine_dir.is_some(),
        tr(
            "Set the quarantine directory with --quarantine-dir or operation.quarantine_dir",
            "隔離先を --quarantine-dir または operation.quarantine_dir で指定してください"
        )
    );
    scan::roots(&f.modify_from)?
        .iter()
        .map(|p| {
            roots.iter().position(|r| r == p).context(tr(
                "Specify an input root with --modify-from",
                "--modify-from には入力ルートを指定してください",
            ))
        })
        .collect()
}

fn deepen_find(
    db: &Db,
    scanned: &mut scan::Scan,
    writable: &mut Vec<bool>,
    f: &Find,
    progress: &progress::Progress,
) -> Result<Option<u64>> {
    let mut indices = HashSet::new();
    let plan_only = f.dry_run
        && f.format == Format::Csv
        && f.action == Some(Action::Delete)
        && f.verification != Verification::Full;
    let mut filters = f.filters.clone();
    filters.no_partial = plan_only;
    filters.min_common = 1;
    filters.min_overlap = 0.;
    filters.min_jaccard = 0.;
    if plan_only {
        eprintln!("{}", csv_delete_scope());
        filters.ignore_multiplicity = false;
        filters.union_coverage = false;
        filters.include_hardlinks = false;
    }
    let candidates = compare::compare(&scanned.items, &filters, false, writable, |h| {
        if plan_only && h.kind == Kind::Disjoint {
            return Ok(());
        }
        indices.extend([h.a, h.b]);
        indices.extend(h.others);
        check()
    })?;
    scan::deepen(db, scanned, &indices, progress)?;
    if !plan_only {
        return Ok(None);
    }
    if indices.len() < scanned.items.len() {
        (scanned.items, *writable) = std::mem::take(&mut scanned.items)
            .into_iter()
            .zip(std::mem::take(writable))
            .enumerate()
            .filter_map(|(i, pair)| indices.contains(&i).then_some(pair))
            .unzip();
    }
    Ok(Some(candidates))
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
    persist: bool,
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
    let plan_list = f.format == Format::Csv && f.dry_run;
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
                if candidate {
                    tr("Candidate", "候補")
                } else {
                    tr("Verified", "確認済")
                },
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
            choices = tui::select(items, &choices, &manual, writable, &mut action, f)?;
        }

        let mut p = Plan::new(
            items,
            &choices,
            roots,
            allowed,
            action,
            f.allow_equivalent_hardlinks,
            f.quarantine_dir
                .as_deref()
                .filter(|_| action == Action::Quarantine),
        )?;
        p.run(db, f.dry_run, f.interactive, f.cleanup.remove_empty_dirs)?;
        if plan_list {
            p.write_csv(&mut csv)?;
            count = choices.len() as u64;
        }
        if f.dry_run && persist {
            check()?;
            p.save(db)?;
        }
    } else if f.format == Format::Csv {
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
