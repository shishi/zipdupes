use crate::language::{tr, trf};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};
use toml_edit::{DocumentMut, Item, Table, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Sort {
    Path,
    Size,
    Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Lang,
    Sort,
    Stats,
    DbPath,
    Threads,
    Extensionless,
    IncludeHardlinks,
    NoPartial,
    UnionCoverage,
    MinCommon,
    MinOverlap,
    MinJaccard,
    Verification,
    Keep,
    QuarantineDir,
}

use Key::*;

pub const KEYS: [Key; 15] = [
    Lang,
    Sort,
    Stats,
    DbPath,
    Threads,
    Extensionless,
    IncludeHardlinks,
    NoPartial,
    UnionCoverage,
    MinCommon,
    MinOverlap,
    MinJaccard,
    Verification,
    Keep,
    QuarantineDir,
];

impl Key {
    fn location(self) -> (&'static str, &'static str) {
        match self {
            Lang => ("display", "lang"),
            Sort => ("display", "sort"),
            Stats => ("display", "stats"),
            DbPath => ("database", "path"),
            Threads => ("performance", "threads"),
            Extensionless => ("search", "extensionless"),
            IncludeHardlinks => ("search", "include_hardlinks"),
            NoPartial => ("search", "no_partial"),
            UnionCoverage => ("search", "union_coverage"),
            MinCommon => ("search", "min_common"),
            MinOverlap => ("search", "min_overlap"),
            MinJaccard => ("search", "min_jaccard"),
            Verification => ("verification", "mode"),
            Keep => ("operation", "keep"),
            QuarantineDir => ("operation", "quarantine_dir"),
        }
    }

    fn argument(self) -> &'static str {
        match self {
            DbPath => "db",
            Verification => "verification",
            _ => self.location().1,
        }
    }

    pub fn choices(self) -> &'static [&'static str] {
        match self {
            Lang => &["en", "ja"],
            Sort => &["path", "size", "kind"],
            Verification => &["metadata", "on-delete", "full"],
            Keep => &["first", "smallest", "largest", "oldest", "newest"],
            Stats | Extensionless | IncludeHardlinks | NoPartial | UnionCoverage => {
                &["false", "true"]
            }
            DbPath | Threads | MinCommon | MinOverlap | MinJaccard | QuarantineDir => &[],
        }
    }

    fn parse(self, text: &str) -> Result<Value> {
        Ok(match self {
            Threads if text == "auto" => Value::from(text),
            Threads | MinCommon => Value::from(text.parse::<i64>()?),
            MinOverlap | MinJaccard => Value::from(text.parse::<f64>()?),
            Stats | Extensionless | IncludeHardlinks | NoPartial | UnionCoverage => {
                Value::from(text.parse::<bool>()?)
            }
            _ => Value::from(text),
        })
    }

    fn check(self, item: &Item) -> Result<()> {
        let (section, name) = self.location();
        let valid = match self {
            DbPath | QuarantineDir => item.as_str().is_some_and(|s| {
                s.is_empty() || (Path::new(s).is_absolute() && !s.contains(['\0', '\r', '\n']))
            }),
            Threads => {
                item.as_str() == Some("auto")
                    || item
                        .as_integer()
                        .is_some_and(|n| n > 0 && usize::try_from(n).is_ok())
            }
            MinCommon => item.as_integer().is_some_and(|n| n >= 0),
            MinOverlap | MinJaccard => {
                item.as_float().is_some_and(|n| (0.0..=1.0).contains(&n))
                    || matches!(item.as_integer(), Some(0 | 1))
            }
            Stats | Extensionless | IncludeHardlinks | NoPartial | UnionCoverage => item.is_bool(),
            _ => item.as_str().is_some_and(|s| self.choices().contains(&s)),
        };
        ensure!(
            valid,
            trf!(
                "Invalid value for {section}.{name} in zipdupes.toml",
                "zipdupes.toml の {section}.{name} の値が不正です"
            )
        );
        Ok(())
    }
}

static DEFAULTS: LazyLock<DocumentMut> = LazyLock::new(|| {
    include_str!("../zipdupes.toml")
        .parse()
        .expect("invalid bundled zipdupes.toml")
});

#[derive(Clone)]
pub struct Preferences {
    document: DocumentMut,
    original: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            document: DEFAULTS.clone(),
            original: None,
        }
    }
}

impl Preferences {
    pub fn load() -> Result<Self> {
        let path = config_path();
        let original = path.as_deref().map(read_file).transpose()?.flatten();
        let document = match original.as_deref() {
            Some(source) => source.parse::<DocumentMut>().context(tr(
                "Cannot parse zipdupes.toml",
                "zipdupes.toml を解析できません",
            ))?,
            None => DEFAULTS.clone(),
        };
        for key in KEYS {
            let (section, name) = key.location();
            if let Some(table) = document.get(section) {
                ensure!(
                    table.is_table_like(),
                    trf!(
                        "Expected a [{section}] table in zipdupes.toml",
                        "zipdupes.toml の [{section}] はテーブルで指定してください"
                    )
                );
                if let Some(item) = table.get(name) {
                    key.check(item)?;
                }
            }
        }
        let mut prefs = Self { document, original };
        if prefs.original.is_none()
            && let Some(path) = path
            && let Ok(Some(ini)) = read_file(&path.with_extension("ini"))
            && let Some(code) = legacy_language(&ini)
        {
            prefs.set(Lang, code)?;
        }
        Ok(prefs)
    }

    pub fn get(&self, key: Key) -> String {
        let (section, name) = key.location();
        let item = self
            .document
            .get(section)
            .and_then(|t| t.get(name))
            .unwrap_or_else(|| &DEFAULTS[section][name]);
        if let Some(s) = item.as_str() {
            s.to_owned()
        } else if let Some(n) = item.as_integer() {
            n.to_string()
        } else if let Some(n) = item.as_float() {
            n.to_string()
        } else {
            item.as_bool().unwrap().to_string()
        }
    }

    pub fn set(&mut self, key: Key, text: &str) -> Result<()> {
        let (section, name) = key.location();
        let mut item = Item::Value(key.parse(text)?);
        key.check(&item)?;
        let table = self.document[section].or_insert(Item::Table(Table::new()));
        if let Some(old) = table.get(name).and_then(Item::as_value) {
            *item.as_value_mut().unwrap().decor_mut() = old.decor().clone();
        }
        table[name] = item;
        Ok(())
    }

    pub fn apply_to(&self, command: clap::Command) -> clap::Command {
        command
            .mut_args(|arg| {
                let Some(key) = KEYS
                    .into_iter()
                    .find(|k| k.argument() == arg.get_id().as_str())
                else {
                    return arg;
                };
                let value = self.get(key);
                if value.is_empty() || (key == Threads && value == "auto") {
                    return arg;
                }
                arg.required(false)
                    .default_value(value)
                    .hide_default_value(matches!(key, DbPath | QuarantineDir))
            })
            .mut_subcommands(|sub| self.apply_to(sub))
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path().context(tr(
            "The user config directory is unavailable",
            "ユーザー設定フォルダーが見つかりません",
        ))?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        let mut text = self.document.to_string();
        if let Some(original) = &self.original {
            if original.starts_with('\u{feff}') {
                text.insert(0, '\u{feff}');
            }
            if original.contains("\r\n") {
                text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            }
        }
        temp.write_all(text.as_bytes())?;
        temp.as_file().sync_all()?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("toml.lock"))?;
        lock.try_lock().context(tr(
            "Settings are being saved by another process",
            "別のプロセスが設定を保存中です",
        ))?;
        ensure!(
            !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink()),
            tr(
                "zipdupes.toml is a symbolic link",
                "zipdupes.toml はシンボリックリンクです",
            )
        );
        ensure!(
            read_file(&path)? == self.original,
            tr(
                "zipdupes.toml changed. Reopen settings before saving.",
                "zipdupes.toml が変更されました。設定画面を開き直してください",
            )
        );
        temp.persist(path)?;
        Ok(())
    }
}

fn config_path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        absolute("APPDATA")
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")))
    }?;
    Some(base.join("zipdupes").join("zipdupes.toml"))
}

fn read_file(path: &Path) -> Result<Option<String>> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(
            fs::read_to_string(path).with_context(|| path.display().to_string())?,
        )),
        Ok(_) => anyhow::bail!(trf!(
            "{} must be a regular file",
            "{} は通常ファイルで指定してください",
            path.display()
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(error) => Err(error).with_context(|| path.display().to_string()),
    }
}

fn legacy_language(ini: &str) -> Option<&str> {
    let mut display = false;
    let mut language = None;
    for raw in ini.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if let Some(header) = line.strip_prefix('[') {
            let (name, trailing) = header.split_once(']')?;
            let trailing = trailing.trim();
            if name.trim().is_empty() || (!trailing.is_empty() && !trailing.starts_with([';', '#']))
            {
                return None;
            }
            display = name.trim().eq_ignore_ascii_case("display");
        } else if display
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("lang")
        {
            language = Some(value.split([';', '#']).next()?.trim());
        }
    }
    language.filter(|s| Lang.choices().contains(s))
}
