use std::{path::Path, process::Command};

pub fn zipdupes(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zipdupes"));
    command
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir)
        .env("LOCALAPPDATA", dir)
        .env("APPDATA", dir);
    command
}
