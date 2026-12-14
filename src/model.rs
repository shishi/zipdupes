use crate::language::tr;
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn same_parent(a: &Path, b: &Path) -> bool {
    a.parent().is_some_and(|parent| Some(parent) == b.parent())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stamp {
    pub id: String,
    pub size: u64,
    pub modified: i64,
    pub changed: i64,
    pub links: u64,
    pub allocated: u64,
}
impl Stamp {
    pub fn reliable(&self) -> bool {
        !self.id.is_empty()
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub crc: u32,
    pub size: u64,
    pub strong: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Files(Vec<Entry>),
    Encrypted,
    Invalid(String),
    Unreadable(String),
}

#[derive(Debug, Clone)]
pub struct Archive {
    pub path: PathBuf,
    pub roots: Vec<usize>,
    pub stamp: Stamp,
    pub hash: Option<String>,
    pub content: Arc<Content>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Kind {
    Identical,
    Equivalent,
    Subset,
    Partial,
    Disjoint,
    Hardlinked,
    UnionSubset,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Metrics {
    pub left: u64,
    pub right: u64,
    pub common: u64,
    pub left_only: u64,
    pub right_only: u64,
    pub common_bytes: u64,
    pub left_bytes: u64,
    pub right_bytes: u64,
    pub left_ratio: f64,
    pub right_ratio: f64,
    pub jaccard: f64,
}
#[derive(Debug, Clone)]
pub struct Hit {
    pub kind: Kind,
    pub a: usize,
    pub b: usize,
    pub others: Vec<usize>,
    pub metrics: Metrics,
}
#[derive(Debug, Clone, clap::Args)]
pub struct Filters {
    #[arg(long)]
    pub cross_only: bool,
    #[arg(long)]
    pub ignore_multiplicity: bool,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    pub include_hardlinks: bool,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    pub union_coverage: bool,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    pub no_partial: bool,
    #[arg(long)]
    pub min_common: u64,
    #[arg(long)]
    pub min_overlap: f64,
    #[arg(long)]
    pub min_jaccard: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Delete,
    Hardlink,
    Quarantine,
}
impl Action {
    pub fn label(self) -> &'static str {
        let english = match self {
            Self::Delete => "Delete",
            Self::Hardlink => "Hard link",
            Self::Quarantine => "Quarantine",
        };
        tr(english, self.csv_label())
    }

    pub fn csv_label(self) -> &'static str {
        match self {
            Self::Delete => "削除",
            Self::Hardlink => "リンク",
            Self::Quarantine => "隔離",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Keep {
    First,
    Smallest,
    Largest,
    Oldest,
    Newest,
}
#[derive(Debug, Clone)]
pub struct Choice {
    pub target: usize,
    pub keepers: Vec<usize>,
    pub kind: Kind,
}
