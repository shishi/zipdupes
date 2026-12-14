use crate::preferences::{Key, Preferences};
use clap::ValueEnum;
use std::{ffi::OsString, io, sync::RwLock};

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub enum Lang {
    #[default]
    En,
    Ja,
}

static LANGUAGE: RwLock<Lang> = RwLock::new(Lang::En);

pub fn initialize(lang: Lang) {
    *LANGUAGE.write().unwrap() = lang;
}

pub fn from_args(args: &[OsString]) -> Option<Lang> {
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
    let mut prefs = Preferences::load().map_err(io::Error::other)?;
    prefs.set(Key::Lang, code).map_err(io::Error::other)?;
    prefs.save().map_err(io::Error::other)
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
