use crate::language::{self, tr, trf};
use crate::model::*;
use crate::preferences::Sort;
use anyhow::{Result, ensure};
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{self, ClearType},
};
use std::{
    collections::{HashMap, HashSet},
    io::{self, IsTerminal, Write},
};

#[path = "settings_menu.rs"]
mod settings_menu;

impl Sort {
    fn next(self) -> Self {
        match self {
            Self::Path => Self::Size,
            Self::Size => Self::Kind,
            Self::Kind => Self::Path,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Path => tr("Path", "パス"),
            Self::Size => tr("Size↓", "サイズ↓"),
            Self::Kind => tr("Type", "種類"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Row {
    target: usize,
    keepers: Vec<usize>,
    kind: Kind,
    manual: bool,
    equivalent_link: bool,
}

struct Group {
    key: String,
    keepers: Vec<usize>,
    rows: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Line {
    Header(usize),
    Row(usize),
}

struct State<'a> {
    items: &'a [Archive],
    modifiable: &'a [bool],
    action: &'a mut Action,
    allow_equivalent_hardlinks: bool,
    notice: Option<String>,
    rows: Vec<Row>,
    groups: Vec<Group>,
    selected: HashSet<usize>,
    folded: HashSet<String>,
    cursor: usize,
    scroll: usize,
    horizontal: usize,
    detail_scroll: usize,
    sort: Sort,
    query: String,
    searching: bool,
    confirm: bool,
    help: bool,
}

struct Guard;

impl Guard {
    fn new(out: &mut impl Write) -> Result<Self> {
        terminal::enable_raw_mode()?;
        if let Err(e) = execute!(out, terminal::EnterAlternateScreen, cursor::Hide) {
            let _ = terminal::disable_raw_mode();
            return Err(e.into());
        }
        Ok(Self)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut out = io::stderr();
        let _ = terminal::disable_raw_mode();
        let _ = execute!(out, terminal::LeaveAlternateScreen, cursor::Show);
        let _ = out.flush();
    }
}

fn is_modifiable(items: usize, modifiable: &[bool], idx: usize) -> bool {
    if modifiable.is_empty() {
        idx < items
    } else {
        modifiable.get(idx).copied().unwrap_or(false)
    }
}

fn eligible(items: &[Archive], modifiable: &[bool], row: &Row, action: Action) -> bool {
    let Some(target) = items.get(row.target) else {
        return false;
    };
    if !is_modifiable(items.len(), modifiable, row.target) {
        return false;
    }
    if row.manual {
        return action == Action::Delete && matches!(row.kind, Kind::Partial | Kind::UnionSubset);
    }
    if action == Action::Hardlink {
        if row.kind == Kind::Equivalent && row.equivalent_link {
            return true;
        }
        if row.kind != Kind::Identical {
            return false;
        }
        if let Some(th) = &target.hash {
            for keeper in &row.keepers {
                if let Some(kh) = items.get(*keeper).and_then(|a| a.hash.as_ref())
                    && kh != th
                {
                    return false;
                }
            }
        }
    }
    true
}

fn ineligible_reason(
    items: &[Archive],
    modifiable: &[bool],
    row: &Row,
    action: Action,
) -> &'static str {
    if items.get(row.target).is_some() && !is_modifiable(items.len(), modifiable, row.target) {
        return tr("Protected", "保護");
    }
    if row.manual && action != Action::Delete {
        return tr(
            "Manual selection is available only for deletion",
            "手動は削除のみ",
        );
    }
    if row.manual && !matches!(row.kind, Kind::Partial | Kind::UnionSubset) {
        return tr("Unavailable for manual selection", "手動対象外");
    }
    if action == Action::Hardlink && row.kind != Kind::Identical && !row.equivalent_link {
        return tr("Hard links require identical archives", "リンクは同一のみ");
    }
    if !eligible(items, modifiable, row, action) {
        return tr("Ineligible", "条件外");
    }
    ""
}

fn estimate(items: &[Archive], selected: &HashSet<usize>) -> (u64, u64) {
    let mut groups: HashMap<String, (u64, u64, u64, u64)> = HashMap::new();
    for &idx in selected {
        let Some(item) = items.get(idx) else {
            continue;
        };
        let key = if item.stamp.id.is_empty() {
            format!("path:{idx}")
        } else {
            format!("id:{}", item.stamp.id)
        };
        let entry = groups.entry(key).or_insert((0, 0, 0, 1));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.max(item.stamp.size);
        entry.2 = entry.2.max(item.stamp.allocated);
        entry.3 = entry.3.max(item.stamp.links.max(1));
    }
    let mut logical = 0u64;
    let mut physical = 0u64;
    for (count, size, allocated, links) in groups.values() {
        if count >= links {
            logical = logical.saturating_add(*size);
            physical = physical.saturating_add(*allocated);
        }
    }
    (logical, physical)
}

fn kind_labels(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Identical => ("Identical", "同一"),
        Kind::Equivalent => ("Equivalent", "等価"),
        Kind::Subset => ("Contained", "包含"),
        Kind::Partial => ("Partial overlap", "部分"),
        Kind::Disjoint => ("Unrelated", "無関係"),
        Kind::Hardlinked => ("Hard-linked", "リンク済"),
        Kind::UnionSubset => ("Contained across archives", "複数書庫による包含"),
    }
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn path_of(items: &[Archive], idx: usize) -> String {
    items
        .get(idx)
        .map(|a| clean(&a.path.display().to_string()))
        .unwrap_or_else(|| format!("?{idx}"))
}

fn base_of(items: &[Archive], idx: usize) -> String {
    items
        .get(idx)
        .and_then(|a| a.path.file_name())
        .map(|s| clean(&s.to_string_lossy()))
        .unwrap_or_else(|| path_of(items, idx))
}

fn keeper_label(items: &[Archive], keepers: &[usize]) -> String {
    match keepers.len() {
        0 => tr("None", "なし").to_string(),
        1 => path_of(items, keepers[0]),
        n => trf!(
            "{} and {} more",
            "{} 他{}件",
            path_of(items, keepers[0]),
            n - 1
        ),
    }
}

fn row_key(row: &Row) -> String {
    row.keepers
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn fmt_size(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut unit = 0;
    let mut value = n as f64;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn char_width(c: char) -> usize {
    match c as u32 {
        0 => 0,
        0x0300..=0x036F | 0x200B..=0x200F | 0xFE20..=0xFE2F => 0,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE10..=0xFE19
        | 0xFE30..=0xFE6B
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x2FFFD
        | 0x30000..=0x3FFFD => 2,
        _ => 1,
    }
}

fn str_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

fn truncate(s: &str, max: usize) -> String {
    if max == 0 || str_width(s) <= max {
        return s.to_string();
    }
    let budget = max.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0usize;
    for c in s.chars() {
        let w = char_width(c);
        if used + w > budget {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

fn term_size() -> (usize, usize) {
    if let Ok((w, h)) = terminal::size()
        && w > 0
        && h > 0
    {
        return (w as usize, h as usize);
    }
    let parse = |name: &str, fallback: usize| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(fallback)
    };
    (parse("COLUMNS", 80), parse("LINES", 24))
}

impl<'a> State<'a> {
    fn new(
        items: &'a [Archive],
        modifiable: &'a [bool],
        action: &'a mut Action,
        safe: &[Choice],
        manual: &[Choice],
        allow: bool,
        sort: Sort,
    ) -> Self {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for (choices, manual_flag) in [(safe, false), (manual, true)] {
            for choice in choices {
                if choice.target >= items.len() {
                    continue;
                }
                let key = format!(
                    "{}:{:?}:{}",
                    choice.target,
                    choice.kind,
                    choice
                        .keepers
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(",")
                );
                if seen.insert(key) {
                    rows.push(Row {
                        target: choice.target,
                        keepers: choice.keepers.clone(),
                        kind: choice.kind,
                        manual: manual_flag,
                        equivalent_link: allow,
                    });
                }
            }
        }
        let mut state = Self {
            items,
            modifiable,
            action,
            allow_equivalent_hardlinks: allow,
            notice: None,
            rows,
            groups: Vec::new(),
            selected: HashSet::new(),
            folded: HashSet::new(),
            cursor: 0,
            scroll: 0,
            horizontal: 0,
            detail_scroll: 0,
            sort,
            query: String::new(),
            searching: false,
            confirm: false,
            help: false,
        };
        state.rebuild();
        let action = *state.action;
        state.selected = state
            .rows
            .iter()
            .filter(|row| !row.manual && eligible(state.items, state.modifiable, row, action))
            .map(|row| row.target)
            .collect();
        state
    }

    fn rebuild(&mut self) {
        let current = self.rows.get(self.cursor).cloned();
        let items = self.items;
        match self.sort {
            Sort::Path => self.rows.sort_by(|a, b| {
                path_of(items, a.target)
                    .cmp(&path_of(items, b.target))
                    .then_with(|| kind_labels(a.kind).1.cmp(kind_labels(b.kind).1))
            }),
            Sort::Size => self.rows.sort_by(|a, b| {
                items[b.target]
                    .stamp
                    .size
                    .cmp(&items[a.target].stamp.size)
                    .then_with(|| path_of(items, a.target).cmp(&path_of(items, b.target)))
            }),
            Sort::Kind => self.rows.sort_by(|a, b| {
                kind_labels(a.kind)
                    .1
                    .cmp(kind_labels(b.kind).1)
                    .then_with(|| path_of(items, a.target).cmp(&path_of(items, b.target)))
            }),
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (idx, row) in self.rows.iter().enumerate() {
            let key = row_key(row);
            let gi = *index.entry(key.clone()).or_insert_with(|| {
                groups.push(Group {
                    key: key.clone(),
                    keepers: row.keepers.clone(),
                    rows: Vec::new(),
                });
                groups.len() - 1
            });
            groups[gi].rows.push(idx);
        }
        let items = self.items;
        if self.sort == Sort::Size {
            groups.sort_by_key(|group| {
                std::cmp::Reverse(
                    group
                        .rows
                        .iter()
                        .map(|&r| items[self.rows[r].target].stamp.size)
                        .sum::<u64>(),
                )
            });
        } else {
            groups.sort_by(|a, b| {
                a.keepers
                    .first()
                    .map(|&k| path_of(items, k))
                    .unwrap_or_default()
                    .cmp(
                        &b.keepers
                            .first()
                            .map(|&k| path_of(items, k))
                            .unwrap_or_default(),
                    )
            });
        }
        self.groups = groups;
        if let Some(current) = current
            && let Some(pos) = self.rows.iter().position(|row| row == &current)
        {
            self.cursor = pos;
        }
        self.fix_cursor();
    }

    fn visible_lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        for (gi, group) in self.groups.iter().enumerate() {
            out.push(Line::Header(gi));
            if !self.folded.contains(&group.key) {
                out.extend(group.rows.iter().map(|&r| Line::Row(r)));
            }
        }
        out
    }

    fn visible_rows(&self) -> Vec<usize> {
        self.visible_lines()
            .into_iter()
            .filter_map(|line| match line {
                Line::Row(r) => Some(r),
                Line::Header(g) if self.folded.contains(&self.groups[g].key) => {
                    self.groups[g].rows.first().copied()
                }
                Line::Header(_) => None,
            })
            .collect()
    }

    fn ordered_rows(&self) -> Vec<usize> {
        self.groups
            .iter()
            .flat_map(|g| g.rows.iter().copied())
            .collect()
    }

    fn fix_cursor(&mut self) {
        if self.rows.is_empty() {
            self.cursor = 0;
            return;
        }
        let visible = self.visible_rows();
        if visible.contains(&self.cursor) {
            return;
        }
        if let Some(&next) = visible.iter().find(|&&r| r > self.cursor) {
            self.cursor = next;
        } else if let Some(&prev) = visible.iter().rev().find(|&&r| r < self.cursor) {
            self.cursor = prev;
        } else if let Some(&first) = visible.first() {
            self.cursor = first;
        }
    }

    fn move_by(&mut self, delta: isize) {
        let visible = self.visible_rows();
        if visible.is_empty() {
            return;
        }
        let Some(pos) = visible.iter().position(|&r| r == self.cursor) else {
            self.fix_cursor();
            return;
        };
        let next = ((pos as isize + delta).clamp(0, visible.len() as isize - 1)) as usize;
        self.cursor = visible[next];
    }

    fn current_group_key(&self) -> Option<String> {
        self.rows.get(self.cursor).map(row_key)
    }

    fn set_fold(&mut self, folded: Option<bool>) {
        let Some(key) = self.current_group_key() else {
            return;
        };
        let target = folded.unwrap_or_else(|| !self.folded.contains(&key));
        if target {
            if let Some(g) = self.groups.iter().find(|g| g.key == key) {
                self.cursor = g.rows[0];
            }
            self.folded.insert(key);
        } else {
            self.folded.remove(&key);
        }
        self.fix_cursor();
    }

    fn selected_targets(&self) -> HashSet<usize> {
        let action = *self.action;
        self.rows
            .iter()
            .filter(|row| {
                self.selected.contains(&row.target)
                    && eligible(self.items, self.modifiable, row, action)
            })
            .map(|row| row.target)
            .collect()
    }

    fn toggle_cursor(&mut self) {
        let Some(row) = self.rows.get(self.cursor).cloned() else {
            return;
        };
        if self.folded.contains(&row_key(&row)) {
            self.set_fold(Some(false));
            return;
        }
        if !eligible(self.items, self.modifiable, &row, *self.action) {
            return;
        }
        if self.selected.contains(&row.target) {
            self.selected.remove(&row.target);
        } else {
            self.selected.insert(row.target);
        }
    }

    fn toggle_safe_all(&mut self) {
        let action = *self.action;
        let targets: HashSet<usize> = self
            .rows
            .iter()
            .filter(|row| !row.manual && eligible(self.items, self.modifiable, row, action))
            .map(|row| row.target)
            .collect();
        if !targets.is_empty() && targets.iter().all(|t| self.selected.contains(t)) {
            for target in &targets {
                self.selected.remove(target);
            }
        } else {
            self.selected.extend(targets);
        }
    }

    fn set_action(&mut self, action: Action) {
        *self.action = action;
        let items = self.items;
        let modifiable = self.modifiable;
        self.selected.retain(|target| {
            self.rows
                .iter()
                .any(|row| row.target == *target && eligible(items, modifiable, row, action))
        });
    }

    fn cycle_action(&mut self) {
        let next = match *self.action {
            Action::Delete => Action::Hardlink,
            Action::Hardlink => Action::Quarantine,
            Action::Quarantine => Action::Delete,
        };
        self.set_action(next);
    }

    fn matches_query(&self, row: &Row, query_lower: &str) -> bool {
        let (en, ja) = kind_labels(row.kind);
        path_of(self.items, row.target)
            .to_lowercase()
            .contains(query_lower)
            || row
                .keepers
                .iter()
                .any(|&k| path_of(self.items, k).to_lowercase().contains(query_lower))
            || tr(en, ja).to_lowercase().contains(query_lower)
    }

    fn jump_search(&mut self, forward: bool) {
        if self.query.is_empty() || self.rows.is_empty() {
            return;
        }
        let query_lower = self.query.to_lowercase();
        let ordered = self.ordered_rows();
        let Some(pos) = ordered.iter().position(|&r| r == self.cursor) else {
            return;
        };
        for step in 1..=ordered.len() {
            let idx = if forward {
                (pos + step) % ordered.len()
            } else {
                (pos + ordered.len() - step) % ordered.len()
            };
            let row = self.rows[ordered[idx]].clone();
            if self.matches_query(&row, &query_lower) {
                self.folded.remove(&row_key(&row));
                self.cursor = ordered[idx];
                return;
            }
        }
    }

    fn results(&self) -> Vec<Choice> {
        let mut seen = HashSet::new();
        self.rows
            .iter()
            .filter(|r| {
                self.selected.contains(&r.target)
                    && eligible(self.items, self.modifiable, r, *self.action)
                    && seen.insert(r.target)
            })
            .map(|r| Choice {
                target: r.target,
                keepers: r.keepers.clone(),
                kind: r.kind,
            })
            .collect()
    }

    fn help_lines(&self) -> Vec<String> {
        [
            tr(
                "Keys  [ ] Scroll sideways  ↑↓ Scroll vertically",
                "キー一覧  [ ] 横移動  ↑↓ 縦移動",
            ),
            tr(
                "l  Switch to Japanese and save for future runs",
                "l: 英語に切り替え、次回起動時の設定として保存",
            ),
            tr(
                "p  Edit settings for future runs",
                "p: 次回起動時の設定を編集",
            ),
            tr("↑/↓ or j/k  Move", "↑/↓・j/k: 移動"),
            tr(
                "Space  Toggle selection for eligible targets",
                "Space: 個別選択 (保護・保存先は不可)",
            ),
            tr("a  Toggle all safe targets", "a: 安全一括切替"),
            tr(
                "Tab/z or ←/→  Collapse or expand the current group",
                "Tab/z・←/→: 現在のグループを折りたたむ/展開する",
            ),
            tr(
                "/  Search paths   Enter  Next match   Esc  Cancel",
                "/: パス検索 Enter: 次の一致 Esc: 取消",
            ),
            tr("n/N  Next or previous match", "n/N: 次/前の検索一致"),
            tr(
                "s  Cycle sort order (path, size, type)",
                "s: ソート切替 (パス→サイズ→種類)",
            ),
            tr(
                "PgUp/PgDn  Page up or down   Home/End  Start or end",
                "PgUp/PgDn: ページ移動 Home/End: 先頭/末尾",
            ),
            tr(
                "d  Delete   h  Hard link   v  Quarantine   t  Cycle action",
                "d: 削除 h: リンク v: 隔離 t: 動作切替",
            ),
            tr("Enter  Review selected operations", "Enter: 実行前確認"),
            tr("Esc/q  Cancel", "Esc/q: キャンセル"),
            tr("?  Close help", "?: この一覧を閉じる"),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn confirm_lines(&self) -> Vec<String> {
        let targets = self.selected_targets();
        let (logical, physical) = if *self.action == Action::Quarantine {
            (0, 0)
        } else {
            estimate(self.items, &targets)
        };
        let action = *self.action;
        let safe_count = self.selected_safe_rows();
        let manual_count = targets.len() - safe_count;
        let mut lines = vec![
            tr("Review selected operations", "実行前確認").to_string(),
            trf!(
                "Action: {}  Selected: {} ({} safe, {} manual)",
                "動作:{} 選択:{}件 (安全{}件 手動{}件)",
                action.label(),
                targets.len(),
                safe_count,
                manual_count
            ),
            trf!(
                "Estimated savings: {} logical, {} physical (last link only)",
                "削減見込み 論理:{} 物理:{} (最後のリンクのみ)",
                fmt_size(logical),
                fmt_size(physical)
            ),
            String::new(),
        ];
        if action == Action::Hardlink {
            lines.push(tr("Hard links share content and attributes. Edits through either path affect both.", "内容と属性を共有します。一方の編集は両方に反映されます。").into());
            if self
                .rows
                .iter()
                .any(|r| r.kind == Kind::Equivalent && targets.contains(&r.target))
            {
                lines.push(tr("The hard link uses the entry names, structure, and compression of the archive you keep.", "内部名・構造・圧縮方式も保存先のものに置き換わります。").into());
            }
        }
        let mut sorted: Vec<usize> = targets.into_iter().collect();
        sorted.sort_by_key(|&a| path_of(self.items, a));
        for target in &sorted {
            lines.push(format!(
                "{} ({})",
                path_of(self.items, *target),
                fmt_size(self.items[*target].stamp.size)
            ));
        }
        lines.push(String::new());
        lines.push(
            tr(
                "Enter/y  Execute   n/Esc/q  Back",
                "Enter/y: 実行  n/Esc/q: 戻る",
            )
            .to_string(),
        );
        lines
    }

    fn selected_safe_rows(&self) -> usize {
        let action = *self.action;
        self.rows
            .iter()
            .filter(|row| {
                !row.manual
                    && self.selected.contains(&row.target)
                    && eligible(self.items, self.modifiable, row, action)
            })
            .count()
    }

    fn main_lines(&mut self, width: usize, height: usize) -> Vec<String> {
        let _ = width;
        let targets = self.selected_targets();
        let (logical, physical) = if *self.action == Action::Quarantine {
            (0, 0)
        } else {
            estimate(self.items, &targets)
        };
        let instructions = tr(
            "[ ] Scroll sideways. Safe targets start selected. Select manual targets individually for deletion. Protected archives and archives to keep are ineligible.",
            "[ ] で横移動。安全は初期選択済み / 手動(部分・複数書庫による包含)は削除時のみ個別選択 / 保護・保存先は選択不可",
        );
        let hints = if self.searching {
            instructions.to_string()
        } else if let Some(notice) = &self.notice {
            notice.clone()
        } else {
            let keys = tr(
                "p Settings  l 日本語 (save)  ? Help",
                "p: 設定  l English (保存)  ? キー",
            );
            format!("{keys}  {instructions}")
        };
        let mut lines = vec![
            trf!(
                "zipdupes  Action: {}  Selected: {}  Rows: {}",
                "zipdupes 動作:{} 選択:{}件 対象:{}行",
                self.action.label(),
                targets.len(),
                self.rows.len()
            ),
            trf!(
                "Estimated savings: {} logical, {} physical (last link only)  Sort: {}  Search: {}",
                "削減見込み 論理:{} 物理:{} (最後のリンクのみ) ソート:{} 検索:{}",
                fmt_size(logical),
                fmt_size(physical),
                self.sort.label(),
                if self.query.is_empty() {
                    "-".to_string()
                } else {
                    self.query.clone()
                }
            ),
            hints,
        ];
        let body_len = height.saturating_sub(5).max(1);
        let visible = self.visible_lines();
        if self.rows.is_empty() {
            lines.push(tr("No targets to select", "選択対象がありません").to_string());
        } else {
            let cursor_line = visible
                .iter()
                .position(|line| match line {
                    Line::Row(r) => *r == self.cursor,
                    Line::Header(g) => {
                        self.folded.contains(&self.groups[*g].key)
                            && self.groups[*g].rows.contains(&self.cursor)
                    }
                })
                .unwrap_or(0);
            if cursor_line < self.scroll {
                self.scroll = cursor_line;
            }
            if cursor_line >= self.scroll + body_len {
                self.scroll = cursor_line + 1 - body_len;
            }
            while lines.len() < 3 + body_len {
                let visible_idx = self.scroll + (lines.len() - 3);
                let Some(line) = visible.get(visible_idx) else {
                    lines.push(String::new());
                    continue;
                };
                lines.push(match *line {
                    Line::Header(gi) => {
                        let group = &self.groups[gi];
                        let arrow = if self.folded.contains(&group.key) {
                            if group.rows.contains(&self.cursor) {
                                ">▶"
                            } else {
                                "▶"
                            }
                        } else {
                            "▼"
                        };
                        let protected = group
                            .keepers
                            .iter()
                            .any(|&k| !is_modifiable(self.items.len(), self.modifiable, k));
                        let selected_in_group = group
                            .rows
                            .iter()
                            .filter(|&&r| {
                                let row = &self.rows[r];
                                self.selected.contains(&row.target)
                                    && eligible(self.items, self.modifiable, row, *self.action)
                            })
                            .count();
                        trf!(
                            "{}{} Keep: {}  Targets: {}  Selected: {}",
                            "{}{} 保存先: {} 対象{}件 選択{}件",
                            arrow,
                            if protected {
                                tr("[Protected]", "[保護]")
                            } else {
                                ""
                            },
                            keeper_label(self.items, &group.keepers),
                            group.rows.len(),
                            selected_in_group
                        )
                    }
                    Line::Row(ri) => {
                        let row = &self.rows[ri];
                        let target = &self.items[row.target];
                        let mark = if ri == self.cursor { ">" } else { " " };
                        let check = if !is_modifiable(self.items.len(), self.modifiable, row.target)
                        {
                            tr("[Protected]", "[保護]")
                        } else if self.selected.contains(&row.target) {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        let source = if row.manual {
                            tr("Manual", "手動")
                        } else {
                            tr("Safe", "安全")
                        };
                        let reason =
                            ineligible_reason(self.items, self.modifiable, row, *self.action);
                        let (en, ja) = kind_labels(row.kind);
                        let kind = tr(en, ja);
                        let keeper = row
                            .keepers
                            .first()
                            .map(|&k| base_of(self.items, k))
                            .unwrap_or_else(|| tr("None", "なし").to_string());
                        if reason.is_empty() {
                            format!(
                                "{} {} {} {} {} ({}) -> {}",
                                mark,
                                check,
                                source,
                                kind,
                                clean(&target.path.display().to_string()),
                                fmt_size(target.stamp.size),
                                keeper
                            )
                        } else {
                            format!(
                                "{} {} {} {} {} ({}) -> {} [{}]",
                                mark,
                                check,
                                source,
                                kind,
                                clean(&target.path.display().to_string()),
                                fmt_size(target.stamp.size),
                                keeper,
                                reason
                            )
                        }
                    }
                });
            }
        }
        while lines.len() < 3 + body_len {
            lines.push(String::new());
        }
        lines.push(
            tr("↑↓/jk Move  Space Select  a Safe  Tab Fold  / Search  s Sort  PgUp/PgDn Page  Enter Review  Esc/q Cancel  d Delete  h Hard link  v Quarantine  ? Help", "↑↓/jk:移動 Space:選択 a:安全一括 Tab:折りたたみ /:検索 s:ソート PgUp/PgDn:ページ Enter:確認 Esc/q:中止 d:削除 h:リンク v:隔離 ?:キー")
                .to_string(),
        );
        if self.searching {
            lines.push(trf!(
                "Search: {}_  Enter Next match  Esc Cancel",
                "検索中: {}_ Enter:移動 Esc:取消",
                self.query
            ));
        } else {
            let hardlink_hint = if self.allow_equivalent_hardlinks {
                tr("identical or equivalent", "同一・等価")
            } else {
                tr("identical only", "同一のみ")
            };
            lines.push(trf!(
                "d Delete  h Hard link ({})  v Quarantine  Current: {}",
                "d:削除 h:リンク({}) v:隔離 現在:{}",
                hardlink_hint,
                self.action.label()
            ));
        }
        lines
    }

    fn draw(&mut self, out: &mut impl Write) -> Result<()> {
        let (width, height) = term_size();
        let lines = if self.confirm {
            self.confirm_lines()
        } else if self.help {
            self.help_lines()
        } else {
            self.main_lines(width, height)
        };
        if self.help || self.confirm {
            self.detail_scroll = self.detail_scroll.min(lines.len().saturating_sub(height))
        } else {
            self.detail_scroll = 0;
        }
        self.horizontal = self.horizontal.min(
            lines
                .iter()
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
                .saturating_sub(1),
        );
        for y in 0..height {
            execute!(
                out,
                cursor::MoveTo(0, y as u16),
                terminal::Clear(ClearType::UntilNewLine)
            )?;
            if let Some(line) = lines.get(y + self.detail_scroll) {
                let section: String = line.chars().skip(self.horizontal).collect();
                write!(out, "{}", truncate(&section, width))?;
            }
        }
        out.flush()?;
        Ok(())
    }
}

fn settings_saved() -> &'static str {
    tr(
        "Settings saved. Changes apply on the next run.",
        "設定を保存しました。次回起動から適用します。",
    )
}

pub fn settings() -> Result<()> {
    let mut out = io::stderr();
    ensure!(
        io::stdin().is_terminal() && out.is_terminal(),
        tr(
            "Settings require a terminal",
            "設定の対話編集には端末が必要です"
        )
    );
    let saved = {
        let _guard = Guard::new(&mut out)?;
        settings_menu::edit(&mut out)?
    };
    if matches!(saved, settings_menu::Outcome::Saved) {
        writeln!(out, "{}", settings_saved())?;
    }
    Ok(())
}

pub fn select(
    items: &[Archive],
    safe: &[Choice],
    manual: &[Choice],
    modifiable: &[bool],
    action: &mut Action,
    allow: bool,
    sort: Sort,
) -> Result<Vec<Choice>> {
    let mut state = State::new(items, modifiable, action, safe, manual, allow, sort);
    let mut out = io::stderr();
    let _guard = Guard::new(&mut out)?;
    loop {
        state.draw(&mut out)?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(Vec::new());
        }
        state.notice = None;
        if !state.searching
            && !state.confirm
            && !state.help
            && key.kind == KeyEventKind::Press
            && key.code == KeyCode::Char('p')
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            match settings_menu::edit(&mut out) {
                Ok(settings_menu::Outcome::Saved) => {
                    state.notice = Some(settings_saved().to_string())
                }
                Ok(settings_menu::Outcome::Back) => {}
                Ok(settings_menu::Outcome::Cancel) => return Ok(Vec::new()),
                Err(error) => {
                    let error = clean(&format!("{error:#}"));
                    state.notice = Some(trf!(
                        "Could not open settings. {error}",
                        "設定を開けませんでした。{error}"
                    ));
                }
            }
            continue;
        }
        if !state.searching {
            let step = (term_size().0 / 4).max(1);
            match key.code {
                KeyCode::Char('[') => {
                    state.horizontal = state.horizontal.saturating_sub(step);
                    continue;
                }
                KeyCode::Char(']') => {
                    state.horizontal += step;
                    continue;
                }
                KeyCode::Up if state.confirm || state.help => {
                    state.detail_scroll = state.detail_scroll.saturating_sub(1);
                    continue;
                }
                KeyCode::Down if state.confirm || state.help => {
                    state.detail_scroll += 1;
                    continue;
                }
                _ => {
                    state.horizontal = 0;
                }
            }
        }
        if state.confirm {
            match key.code {
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    return Ok(state.results());
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Char('q') => {
                    state.confirm = false;
                }
                _ => {}
            }
            continue;
        }
        if state.help {
            state.help = false;
            continue;
        }
        if state.searching {
            match key.code {
                KeyCode::Enter => {
                    state.searching = false;
                    state.jump_search(true);
                }
                KeyCode::Esc => {
                    state.searching = false;
                    state.query.clear();
                }
                KeyCode::Backspace => {
                    state.query.pop();
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    state.query.push(c);
                }
                _ => {}
            }
            continue;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Ok(Vec::new()),
            KeyCode::Char('/') => state.searching = true,
            KeyCode::Char('?') => state.help = true,
            KeyCode::Char('l')
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                state.notice = language::switch_and_save().err().map(|error| {
                    let error = clean(&error.to_string());
                    trf!(
                        "Could not save the display language to zipdupes.toml. {error}",
                        "表示言語を zipdupes.toml に保存できませんでした。{error}"
                    )
                });
            }
            KeyCode::Down | KeyCode::Char('j') => state.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => state.move_by(-1),
            KeyCode::PageDown => {
                let page = term_size().1.saturating_sub(5).max(1) as isize;
                state.move_by(page);
            }
            KeyCode::PageUp => {
                let page = term_size().1.saturating_sub(5).max(1) as isize;
                state.move_by(-page);
            }
            KeyCode::Home => {
                if let Some(&first) = state.visible_rows().first() {
                    state.cursor = first;
                }
            }
            KeyCode::End => {
                if let Some(&last) = state.visible_rows().last() {
                    state.cursor = last;
                }
            }
            KeyCode::Left => state.set_fold(Some(true)),
            KeyCode::Right => state.set_fold(Some(false)),
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('z') => state.set_fold(None),
            KeyCode::Char(' ') => state.toggle_cursor(),
            KeyCode::Char('a') => state.toggle_safe_all(),
            KeyCode::Char('s') => {
                state.sort = state.sort.next();
                state.rebuild();
            }
            KeyCode::Char('d') => state.set_action(Action::Delete),
            KeyCode::Char('h') => state.set_action(Action::Hardlink),
            KeyCode::Char('v') => state.set_action(Action::Quarantine),
            KeyCode::Char('t') => state.cycle_action(),
            KeyCode::Char('n') => state.jump_search(true),
            KeyCode::Char('N') => state.jump_search(false),
            KeyCode::Enter if !state.selected_targets().is_empty() => {
                state.confirm = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn archive(
        path: &str,
        id: &str,
        size: u64,
        links: u64,
        allocated: u64,
        hash: Option<&str>,
    ) -> Archive {
        Archive {
            path: path.into(),
            roots: vec![],
            stamp: Stamp {
                id: id.into(),
                size,
                modified: 0,
                changed: 0,
                links,
                allocated,
            },
            hash: hash.map(ToString::to_string),
            content: Arc::new(Content::Files(vec![])),
        }
    }

    fn row(target: usize, keepers: Vec<usize>, kind: Kind, manual: bool) -> Row {
        Row {
            target,
            keepers,
            kind,
            manual,
            equivalent_link: false,
        }
    }

    #[test]
    fn hardlink_hint_matches_equivalent_selection() {
        let items = [
            archive("a.zip", "1", 10, 1, 10, Some("a")),
            archive("b.zip", "2", 10, 1, 10, Some("b")),
        ];
        let choices = [Choice {
            target: 1,
            keepers: vec![0],
            kind: Kind::Equivalent,
        }];
        for (allow, hint) in [(false, "identical only"), (true, "identical or equivalent")] {
            let mut action = Action::Hardlink;
            let mut state = State::new(
                &items,
                &[true, true],
                &mut action,
                &choices,
                &[],
                allow,
                Sort::Path,
            );
            assert_eq!(state.selected.contains(&1), allow);
            assert!(state.main_lines(100, 24).last().unwrap().contains(hint));
        }
    }

    #[test]
    fn eligible_rules() {
        let items = vec![
            archive("a.zip", "1", 10, 1, 10, Some("h")),
            archive("b.zip", "2", 10, 1, 10, Some("h")),
            archive("c.zip", "3", 10, 1, 10, Some("other")),
        ];
        let open = [true, true, true];
        assert!(eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Identical, false),
            Action::Hardlink
        ));
        assert!(!eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Equivalent, false),
            Action::Hardlink
        ));
        assert!(!eligible(
            &items,
            &open,
            &row(0, vec![2], Kind::Identical, false),
            Action::Hardlink
        ));
        assert!(eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Partial, true),
            Action::Delete
        ));
        assert!(eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::UnionSubset, true),
            Action::Delete
        ));
        assert!(!eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Partial, true),
            Action::Hardlink
        ));
        assert!(!eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Partial, true),
            Action::Quarantine
        ));
        assert!(!eligible(
            &items,
            &open,
            &row(0, vec![1], Kind::Identical, true),
            Action::Delete
        ));
        assert!(!eligible(
            &items,
            &[false, true, true],
            &row(0, vec![1], Kind::Identical, false),
            Action::Delete
        ));
    }

    #[test]
    fn estimate_counts_only_for_last_link() {
        let items = vec![
            archive("a.zip", "same", 10, 2, 100, None),
            archive("b.zip", "same", 10, 2, 100, None),
            archive("c.zip", "other", 10, 1, 50, None),
        ];
        assert_eq!(estimate(&items, &HashSet::from([0])), (0, 0));
        assert_eq!(estimate(&items, &HashSet::from([0, 1])), (10, 100));
        assert_eq!(estimate(&items, &HashSet::from([0, 1, 2])), (20, 150));
    }

    #[test]
    fn truncate_uses_display_width() {
        assert_eq!(truncate("あいうえお", 5), "あい…");
        assert_eq!(truncate("abc", 5), "abc");
        assert_eq!(str_width("あa"), 3);
    }

    #[test]
    fn shared_selection_by_target_index() {
        let items = vec![
            archive("a.zip", "1", 10, 1, 10, None),
            archive("b.zip", "2", 10, 1, 10, None),
            archive("c.zip", "3", 10, 1, 10, None),
        ];
        let safe = vec![Choice {
            target: 0,
            keepers: vec![1],
            kind: Kind::Identical,
        }];
        let manual = vec![Choice {
            target: 0,
            keepers: vec![2],
            kind: Kind::Partial,
        }];
        let mut action = Action::Delete;
        let mut state = State::new(
            &items,
            &[true, true, true],
            &mut action,
            &safe,
            &manual,
            false,
            Sort::Path,
        );
        assert!(state.selected.contains(&0));
        assert_eq!(state.groups.len(), 2);
        assert_eq!(state.results().len(), 1);
        state.selected.remove(&0);
        assert!(state.results().is_empty());
        state.set_action(Action::Hardlink);
        state.selected.insert(0);
        assert_eq!(state.results().len(), 1);
    }
}
