use clap::ValueEnum;
use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::RwLock,
};

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub enum Lang {
    #[default]
    En,
    Ja,
}

static LANGUAGE: RwLock<Lang> = RwLock::new(Lang::En);

pub fn initialize(args: &[OsString]) {
    let lang = from_args(args)
        .or_else(|| {
            let ini = read_ini(&config_path()?).ok()?;
            if let IniLanguage::Value(range) = ini_language(&ini).ok()? {
                Lang::from_str(&ini[range], false).ok()
            } else {
                None
            }
        })
        .unwrap_or_default();
    *LANGUAGE.write().unwrap() = lang;
}

fn from_args(args: &[OsString]) -> Option<Lang> {
    let mut tokens = args.iter().skip(1);
    let mut language = None;
    while let Some(arg) = tokens.next() {
        if arg == "--" {
            break;
        }
        let value = if arg == "--lang" {
            tokens.next().and_then(|value| value.to_str())
        } else {
            arg.to_str().and_then(|arg| arg.strip_prefix("--lang="))
        };
        if value == Some("--") {
            break;
        }
        if let Some(lang) = value.and_then(|value| Lang::from_str(value, false).ok()) {
            language = Some(lang);
        }
    }
    language
}

pub fn current() -> Lang {
    *LANGUAGE.read().unwrap()
}

pub fn switch_and_save() -> io::Result<()> {
    let code = {
        let mut current = LANGUAGE.write().unwrap();
        let (next, code) = match *current {
            Lang::En => (Lang::Ja, "ja"),
            Lang::Ja => (Lang::En, "en"),
        };
        *current = next;
        code
    };
    let path = config_path().ok_or_else(|| {
        io::Error::other(tr(
            "The user config directory is unavailable",
            "ユーザー設定フォルダーが見つかりません",
        ))
    })?;
    if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink()) {
        return Err(io::Error::other(tr(
            "zipdupes.ini is a symbolic link",
            "zipdupes.ini はシンボリックリンクです",
        )));
    }
    let mut ini = read_ini(&path)?;
    let newline = if ini.contains("\r\n") { "\r\n" } else { "\n" };
    match ini_language(&ini)? {
        IniLanguage::Value(range) if &ini[range.clone()] == code => return Ok(()),
        IniLanguage::Value(range) => ini.replace_range(range, code),
        IniLanguage::MissingKey(at) => {
            let preceding_newline = if ini[..at].ends_with('\n') {
                ""
            } else {
                newline
            };
            ini.insert_str(at, &format!("{preceding_newline}lang={code}{newline}"));
        }
        IniLanguage::MissingSection => {
            if !ini.is_empty() && !ini.ends_with('\n') {
                ini.push_str(newline);
            }
            ini.push_str(&format!("[display]{newline}lang={code}{newline}"));
        }
    }
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(ini.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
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
    Some(base.join("zipdupes").join("zipdupes.ini"))
}

fn read_ini(path: &Path) -> io::Result<String> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => fs::read_to_string(path),
        Ok(_) => Err(io::Error::other(tr(
            "zipdupes.ini must be a regular file",
            "zipdupes.ini は通常ファイルである必要があります",
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

enum IniLanguage {
    Value(Range<usize>),
    MissingKey(usize),
    MissingSection,
}

fn ini_language(ini: &str) -> io::Result<IniLanguage> {
    let mut location = IniLanguage::MissingSection;
    let mut in_display = false;
    let mut offset = 0;
    for raw in ini.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.trim_start_matches('\u{feff}').trim();
        if let Some(header) = line.strip_prefix('[') {
            let (name, trailing) = header.split_once(']').ok_or_else(invalid_section)?;
            let trailing = trailing.trim();
            if name.trim().is_empty() || (!trailing.is_empty() && !trailing.starts_with([';', '#']))
            {
                return Err(invalid_section());
            }
            in_display = name.trim().eq_ignore_ascii_case("display");
            if in_display && !matches!(location, IniLanguage::Value(_)) {
                location = IniLanguage::MissingKey(offset);
            }
        } else if in_display {
            if let Some((key, value)) = raw.split_once('=')
                && key.trim().eq_ignore_ascii_case("lang")
            {
                let value = value.trim_end_matches(['\r', '\n']);
                let value = value.split([';', '#']).next().unwrap_or_default();
                let value_start = start + key.len() + 1 + value.len() - value.trim_start().len();
                location = IniLanguage::Value(value_start..value_start + value.trim().len());
            } else if matches!(location, IniLanguage::MissingKey(_)) {
                location = IniLanguage::MissingKey(offset);
            }
        }
    }
    Ok(location)
}

fn invalid_section() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        tr(
            "Invalid section in zipdupes.ini",
            "zipdupes.ini のセクション名が不正です",
        ),
    )
}

pub fn tr<T>(en: T, ja: T) -> T {
    match current() {
        Lang::En => en,
        Lang::Ja => ja,
    }
}

macro_rules! trf {
    ($en:literal, $ja:literal $(, $($args:tt)*)?) => {
        match $crate::language::current() {
            $crate::language::Lang::En => format!($en $(, $($args)*)?),
            $crate::language::Lang::Ja => format!($ja $(, $($args)*)?),
        }
    };
}

pub(crate) use trf;
