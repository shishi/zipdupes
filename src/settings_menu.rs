use super::{char_width, clean, str_width, term_size, truncate};
use crate::language::{tr, trf};
use crate::preferences::{KEYS, Key, Preferences};
use anyhow::Result;
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    terminal::{self, ClearType},
};
use std::io::Write;

fn label(key: Key) -> &'static str {
    match key {
        Key::Lang => tr("Display language", "表示言語"),
        Key::Sort => tr("Initial list order", "一覧の初期ソート順"),
        Key::Stats => tr("Scan statistics", "走査の統計"),
        Key::DbPath => tr("Database path", "DB のパス"),
        Key::Threads => tr("Worker threads", "スレッド数"),
        Key::Extensionless => tr("ZIP files without extensions", "拡張子のない ZIP"),
        Key::IncludeHardlinks => tr("Hard-linked archives", "ハードリンク済み書庫"),
        Key::NoPartial => tr("Hide partial overlaps", "部分重複を非表示"),
        Key::UnionCoverage => tr("Containment across archives", "複数書庫による包含"),
        Key::MinCommon => tr("Minimum shared entries", "共通件数の下限"),
        Key::MinOverlap => tr("Minimum overlap ratio", "包含率の下限"),
        Key::MinJaccard => tr("Minimum Jaccard score", "ジャッカード係数の下限"),
        Key::Verification => tr("Verification", "検証方式"),
        Key::Keep => tr("Which archive to keep", "保存する書庫"),
        Key::QuarantineDir => tr("Quarantine directory", "隔離先フォルダー"),
    }
}

fn description(key: Key) -> &'static str {
    match key {
        Key::Lang => tr(
            "Choose English (en) or Japanese (ja).",
            "英語 (en) と日本語 (ja) から選びます。",
        ),
        Key::Sort => tr(
            "Order the list by path, descending size, or match type.",
            "一覧をパス順・サイズの降順・判定の種類順に並べます。",
        ),
        Key::Stats => tr(
            "Print scan statistics to standard error.",
            "走査の統計を標準エラー出力に表示します。",
        ),
        Key::DbPath => tr(
            "Enter an absolute path to a local index. Leave blank for the default.",
            "ローカルの索引 DB を絶対パスで指定します。空欄なら既定の場所を使います。",
        ),
        Key::Threads => tr(
            "Enter a positive integer or auto (available CPU count, up to 8).",
            "正の整数か auto (利用可能な CPU 数、最大 8) を入力します。",
        ),
        Key::Extensionless => tr(
            "Scan ZIP files with no file extension as well.",
            "拡張子のない ZIP も探します。",
        ),
        Key::IncludeHardlinks => tr(
            "Include paths that already share one file via hard links.",
            "ハードリンクで同じ実体を参照するパスも結果に含めます。",
        ),
        Key::NoPartial => tr(
            "Skip matches that only partially overlap.",
            "一部だけが重複する候補を除外します。",
        ),
        Key::UnionCoverage => tr(
            "Find archives whose contents are covered by several others together.",
            "複数の書庫を合わせると全内容を含む組も探します。",
        ),
        Key::MinCommon => tr(
            "Require at least this many shared entries for a partial match.",
            "部分重複に必要な共通件数を入力します。",
        ),
        Key::MinOverlap => tr(
            "For partial matches, set the minimum for the larger of the two shared fractions (0–1).",
            "部分重複で左右の包含率のうち大きい方に適用する下限 (0～1) を入力します。",
        ),
        Key::MinJaccard => tr(
            "For partial matches, set the minimum ratio of shared to combined entries (0–1).",
            "部分重複で共通件数を和集合の件数で割った値の下限 (0～1) を入力します。",
        ),
        Key::Verification => tr(
            "Full checks candidate contents during search. All modes recheck before changes.",
            "full は検索中に候補の中身も照合します。書庫を変更する前は全方式で再検証します。",
        ),
        Key::Keep => tr(
            "Prefer input order, file size, or modification time when choosing what to keep.",
            "入力順・書庫のサイズ・更新日時から、保存する書庫の優先順を選びます。",
        ),
        Key::QuarantineDir => tr(
            "Enter the absolute destination for quarantine. Leave blank to clear it.",
            "隔離先を絶対パスで指定します。空欄にすると指定を解除します。",
        ),
    }
}

fn display_value(key: Key, prefs: &Preferences) -> String {
    let value = prefs.get(key);
    match (key, value.as_str()) {
        (Key::DbPath, "") => tr("Default", "既定").into(),
        (Key::QuarantineDir, "") => tr("Unset", "未設定").into(),
        _ => clean(&value),
    }
}

fn wrap(mut text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![];
    while !text.is_empty() {
        let mut used = 0;
        let split = text
            .char_indices()
            .find_map(|(index, c)| {
                used += char_width(c);
                (used > width).then_some(index)
            })
            .unwrap_or(text.len());
        if split == 0 {
            lines.push("…".into());
            text = &text[text.chars().next().unwrap().len_utf8()..];
            continue;
        }
        let split = if split < text.len() {
            text[..split]
                .rfind(' ')
                .filter(|&at| at > 0)
                .unwrap_or(split)
        } else {
            split
        };
        lines.push(text[..split].to_owned());
        text = text[split..].trim_start();
    }
    lines
}

fn draw(out: &mut impl Write, width: usize, lines: &[String]) -> Result<()> {
    queue!(out, terminal::Clear(ClearType::All))?;
    for (row, line) in lines.iter().enumerate() {
        queue!(out, cursor::MoveTo(0, row as u16))?;
        write!(out, "{}", truncate(line, width))?;
    }
    Ok(())
}

fn next_key() -> Result<Option<KeyEvent>> {
    loop {
        match event::read()? {
            Event::Resize(..) => return Ok(None),
            Event::Key(key) if key.kind != KeyEventKind::Release => return Ok(Some(key)),
            _ => {}
        }
    }
}

fn control_c(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn plain_key(key: KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

enum EditResult {
    Accept,
    Back,
    Cancel,
}

fn edit_value(out: &mut impl Write, prefs: &mut Preferences, field: Key) -> Result<EditResult> {
    let mut input: Vec<char> = prefs.get(field).chars().collect();
    let mut pos = input.len();
    let mut error = None;
    loop {
        let (width, height) = term_size();
        let mut lines = vec![];
        if height >= 3 {
            lines.push(label(field).to_string());
        }
        let input_row = lines.len();
        let mut left = pos;
        let mut column = 0;
        while left > 0 {
            let size = char_width(input[left - 1]);
            if column + size >= width {
                break;
            }
            column += size;
            left -= 1;
        }
        lines.push(clean(&input[left..].iter().collect::<String>()));
        let help = tr(
            "Enter Apply  Esc Back  Ctrl+U Clear",
            "Enter 確定  Esc 戻る  Ctrl+U クリア",
        );
        lines.extend(
            wrap(help, width)
                .into_iter()
                .take(height.saturating_sub(lines.len() + 1)),
        );
        let details = error.as_deref().unwrap_or_else(|| description(field));
        lines.extend(
            wrap(details, width)
                .into_iter()
                .take(height.saturating_sub(lines.len())),
        );
        draw(out, width, &lines)?;
        queue!(
            out,
            cursor::MoveTo(column as u16, input_row as u16),
            cursor::Show
        )?;
        out.flush()?;
        let Some(key) = next_key()? else {
            continue;
        };
        if control_c(key) {
            return Ok(EditResult::Cancel);
        }
        if key.code == KeyCode::Char('u') && key.modifiers == KeyModifiers::CONTROL {
            input.clear();
            pos = 0;
            error = None;
            continue;
        }
        if !plain_key(key) {
            continue;
        }
        match key.code {
            KeyCode::Enter => {
                let value = input.iter().collect::<String>();
                match prefs.set(field, &value) {
                    Ok(()) => return Ok(EditResult::Accept),
                    Err(_) => {
                        error = Some(trf!(
                            "Invalid value. {}",
                            "入力値が不正です。{}",
                            description(field)
                        ))
                    }
                }
            }
            KeyCode::Esc => return Ok(EditResult::Back),
            KeyCode::Left => pos = pos.saturating_sub(1),
            KeyCode::Right => pos = (pos + 1).min(input.len()),
            KeyCode::Home => pos = 0,
            KeyCode::End => pos = input.len(),
            KeyCode::Backspace if pos > 0 => {
                pos -= 1;
                input.remove(pos);
                error = None;
            }
            KeyCode::Delete if pos < input.len() => {
                input.remove(pos);
                error = None;
            }
            KeyCode::Char(c) if !c.is_control() => {
                input.insert(pos, c);
                pos += 1;
                error = None;
            }
            _ => {}
        }
    }
}

pub(super) enum Outcome {
    Saved,
    Back,
    Cancel,
}

pub(super) fn edit(out: &mut impl Write) -> Result<Outcome> {
    let mut prefs = Preferences::load()?;
    let mut selected = 0usize;
    let mut first = 0usize;
    let mut error = None;
    loop {
        let (width, height) = term_size();
        let field = KEYS[selected];
        let mut lines = vec![];
        if height >= 4 {
            let title = tr("Settings · Apply on next run", "設定（次回起動から適用）");
            let title_rows = if height >= 7 { 2 } else { 1 };
            lines.extend(wrap(title, width).into_iter().take(title_rows));
        }
        let mut keys = vec![];
        if height >= 3 {
            keys.push(tr("↑↓ Select  ←→ Change", "↑↓ 選択  ←→ 切替").into());
        }
        if height >= 2 {
            let save = tr("s Save  Esc Cancel", "s 保存  Esc 取消");
            let edit = tr("Enter Edit", "Enter 編集");
            if field.choices().is_empty() && str_width(edit) + 2 + str_width(save) <= width {
                keys.push(format!("{edit}  {save}"));
            } else {
                if field.choices().is_empty() && height >= 5 {
                    keys.push(edit.into());
                }
                keys.push(save.into());
            }
        }
        let free = height.saturating_sub(lines.len() + keys.len() + 1);
        let details = wrap(
            error.as_deref().unwrap_or_else(|| description(field)),
            width,
        );
        let detail_count = details.len().min(free.min(4));
        let visible = (free + 1 - detail_count).min(KEYS.len());
        first = first.clamp(
            selected.saturating_sub(visible - 1),
            selected.min(KEYS.len() - visible),
        );
        for (offset, &key) in KEYS[first..first + visible].iter().enumerate() {
            let mark = if first + offset == selected { '>' } else { ' ' };
            let value = display_value(key, &prefs);
            let name = label(key);
            if str_width(name) + 4 + str_width(&value) <= width {
                lines.push(format!("{mark} {name}  {value}"));
            } else {
                let value = truncate(&value, (width / 2).max(1));
                lines.push(format!("{mark} {value}  {name}"));
            }
        }
        lines.extend(details.into_iter().take(detail_count));
        lines.extend(keys);
        draw(out, width, &lines)?;
        out.flush()?;
        let Some(key) = next_key()? else {
            continue;
        };
        if control_c(key) {
            return Ok(Outcome::Cancel);
        }
        if !plain_key(key) {
            continue;
        }
        match key.code {
            KeyCode::Esc => return Ok(Outcome::Back),
            KeyCode::Up => {
                selected = selected.saturating_sub(1);
                error = None;
            }
            KeyCode::Down => {
                selected = (selected + 1).min(KEYS.len() - 1);
                error = None;
            }
            KeyCode::Left | KeyCode::Right if !field.choices().is_empty() => {
                let choices = field.choices();
                let value = prefs.get(field);
                let current = choices
                    .iter()
                    .position(|&choice| choice == value)
                    .unwrap_or(0);
                let step = if key.code == KeyCode::Left {
                    choices.len() - 1
                } else {
                    1
                };
                error = prefs
                    .set(field, choices[(current + step) % choices.len()])
                    .err()
                    .map(|cause| clean(&format!("{cause:#}")));
            }
            KeyCode::Enter if field.choices().is_empty() => {
                let result = edit_value(out, &mut prefs, field);
                queue!(out, cursor::Hide)?;
                match result? {
                    EditResult::Accept => error = None,
                    EditResult::Back => {}
                    EditResult::Cancel => return Ok(Outcome::Cancel),
                }
            }
            KeyCode::Char('s') => match prefs.save() {
                Ok(()) => return Ok(Outcome::Saved),
                Err(cause) => {
                    let cause = clean(&format!("{cause:#}"));
                    error = Some(trf!(
                        "Could not save settings. {cause}",
                        "設定を保存できませんでした。{cause}"
                    ));
                }
            },
            _ => {}
        }
    }
}
