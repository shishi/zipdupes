use crate::model::*;
use anyhow::Result;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Weak(u32, u64),
    Strong(String, u64),
}

impl Key {
    fn size(&self) -> u64 {
        match self {
            Key::Weak(_, size) | Key::Strong(_, size) => *size,
        }
    }
}

struct Prep {
    files: bool,
    counts: HashMap<Key, u64>,
    total: u64,
    bytes: u64,
}

#[derive(Clone, Copy, Default)]
struct Common {
    count: u64,
    bytes: u64,
}

fn entry_key(e: &Entry, strong: bool) -> Key {
    if strong && let Some(s) = &e.strong {
        return Key::Strong(s.clone(), e.size);
    }
    Key::Weak(e.crc, e.size)
}

fn ratio(num: u64, den: u64) -> f64 {
    if den == 0 {
        0.0
    } else {
        num as f64 / den as f64
    }
}

fn pair_metrics(a: &Prep, b: &Prep, common: Common) -> Metrics {
    Metrics {
        left: a.total,
        right: b.total,
        common: common.count,
        left_only: a.total - common.count,
        right_only: b.total - common.count,
        common_bytes: common.bytes,
        left_bytes: a.bytes - common.bytes,
        right_bytes: b.bytes - common.bytes,
        left_ratio: ratio(common.count, a.total),
        right_ratio: ratio(common.count, b.total),
        jaccard: ratio(common.count, a.total + b.total - common.count),
    }
}

fn swapped(m: &Metrics) -> Metrics {
    Metrics {
        left: m.right,
        right: m.left,
        common: m.common,
        left_only: m.right_only,
        right_only: m.left_only,
        common_bytes: m.common_bytes,
        left_bytes: m.right_bytes,
        right_bytes: m.left_bytes,
        left_ratio: m.right_ratio,
        right_ratio: m.left_ratio,
        jaccard: m.jaccard,
    }
}

fn same_entity(items: &[Archive], a: usize, b: usize) -> bool {
    let x = &items[a].stamp.id;
    !x.is_empty() && x == &items[b].stamp.id
}

fn same_hash(items: &[Archive], a: usize, b: usize) -> bool {
    match (&items[a].hash, &items[b].hash) {
        (Some(x), Some(y)) => !x.is_empty() && x == y,
        _ => false,
    }
}

fn cross_ok(items: &[Archive], a: usize, b: usize) -> bool {
    items[a]
        .roots
        .iter()
        .any(|ra| items[b].roots.iter().any(|rb| ra != rb))
}

fn covers(cover: &Prep, target: &Prep) -> bool {
    target
        .counts
        .iter()
        .all(|(k, &need)| cover.counts.get(k).copied().unwrap_or(0) >= need)
}

pub fn compare(
    items: &[Archive],
    f: &Filters,
    strong: bool,
    writable: &[bool],
    mut emit: impl FnMut(Hit) -> Result<()>,
) -> Result<u64> {
    let preps: Vec<Prep> = items
        .iter()
        .map(|item| {
            let Content::Files(entries) = &*item.content else {
                return Prep {
                    files: false,
                    counts: HashMap::new(),
                    total: 0,
                    bytes: 0,
                };
            };
            let mut counts: HashMap<Key, u64> = HashMap::new();
            for e in entries {
                *counts.entry(entry_key(e, strong)).or_insert(0) += 1;
            }
            if f.ignore_multiplicity {
                for v in counts.values_mut() {
                    *v = 1;
                }
            }
            let (mut total, mut bytes) = (0, 0);
            for (key, &count) in &counts {
                total += count;
                bytes += count * key.size();
            }
            Prep {
                files: true,
                counts,
                total,
                bytes,
            }
        })
        .collect();

    let mut index: HashMap<&Key, Vec<(usize, u64)>> = HashMap::new();
    for (i, prep) in preps.iter().enumerate() {
        for (key, &count) in &prep.counts {
            index.entry(key).or_default().push((i, count));
        }
    }

    let mut by_entity: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_hash: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        if !item.stamp.id.is_empty() {
            by_entity.entry(&item.stamp.id).or_default().push(i);
        }
        if let Some(h) = &item.hash
            && !h.is_empty()
        {
            by_hash.entry(h).or_default().push(i);
        }
    }

    let mut candidates_total: u64 = 0;
    let mut common_by_archive = vec![Common::default(); items.len()];
    let mut cand = Vec::new();
    for b in 0..items.len() {
        crate::check()?;
        if !writable[b] {
            continue;
        }
        for (key, &count) in &preps[b].counts {
            let size = key.size();
            for &(a, other_count) in &index[key] {
                if a >= b && writable[a] {
                    continue;
                }
                let common = &mut common_by_archive[a];
                if common.count == 0 {
                    cand.push(a);
                }
                let matched = count.min(other_count);
                common.count += matched;
                common.bytes += matched * size;
            }
        }
        let mut add = |list: &[usize]| {
            cand.extend(list.iter().copied().filter(|&a| a < b || !writable[a]));
        };
        if let Some(list) = by_entity.get(items[b].stamp.id.as_str()) {
            add(list);
        }
        if let Some(h) = &items[b].hash
            && let Some(list) = by_hash.get(h.as_str())
        {
            add(list);
        }

        cand.sort_unstable();
        cand.dedup();
        for a in cand.drain(..) {
            let common = std::mem::take(&mut common_by_archive[a]);
            let (a, b) = (a.min(b), a.max(b));
            candidates_total += 1;
            if same_entity(items, a, b) {
                if f.include_hardlinks && (!f.cross_only || cross_ok(items, a, b)) {
                    let metrics = if preps[a].files && preps[b].files {
                        pair_metrics(&preps[a], &preps[b], common)
                    } else {
                        Metrics::default()
                    };
                    emit(Hit {
                        kind: Kind::Hardlinked,
                        a,
                        b,
                        others: Vec::new(),
                        metrics,
                    })?;
                }
                continue;
            }
            if same_hash(items, a, b) {
                if !f.cross_only || cross_ok(items, a, b) {
                    let metrics = if preps[a].files && preps[b].files {
                        pair_metrics(&preps[a], &preps[b], common)
                    } else {
                        Metrics::default()
                    };
                    emit(Hit {
                        kind: Kind::Identical,
                        a,
                        b,
                        others: Vec::new(),
                        metrics,
                    })?;
                }
                continue;
            }
            if !preps[a].files || !preps[b].files {
                continue;
            }
            let m = pair_metrics(&preps[a], &preps[b], common);
            if m.common == 0 {
                continue;
            }
            let (kind, ha, hb, hm) = if m.left_only == 0 && m.right_only == 0 {
                (Kind::Equivalent, a, b, m)
            } else if m.left_only == 0 {
                (Kind::Subset, a, b, m)
            } else if m.right_only == 0 {
                (Kind::Subset, b, a, swapped(&m))
            } else {
                (Kind::Partial, a, b, m)
            };
            if f.cross_only && !cross_ok(items, a, b) {
                continue;
            }
            if kind == Kind::Partial
                && (f.no_partial
                    || hm.common < f.min_common
                    || hm.left_ratio.max(hm.right_ratio) < f.min_overlap
                    || hm.jaccard < f.min_jaccard)
            {
                continue;
            }
            emit(Hit {
                kind,
                a: ha,
                b: hb,
                others: Vec::new(),
                metrics: hm,
            })?;
        }
    }

    if items.len() == 2
        && candidates_total == 0
        && (writable[0] || writable[1])
        && preps.iter().all(|p| p.files && p.total > 0)
        && (!f.cross_only || cross_ok(items, 0, 1))
    {
        emit(Hit {
            kind: Kind::Disjoint,
            a: 0,
            b: 1,
            others: vec![],
            metrics: pair_metrics(&preps[0], &preps[1], Common::default()),
        })?;
    }
    if f.union_coverage {
        for target in 0..items.len() {
            if !writable[target]
                || !items[target].stamp.reliable()
                || !preps[target].files
                || preps[target].total == 0
            {
                continue;
            }
            let mut cand: BTreeSet<usize> = BTreeSet::new();
            for key in preps[target].counts.keys() {
                cand.extend(index[key].iter().map(|&(archive, _)| archive));
            }
            if let Some(h) = &items[target].hash
                && !h.is_empty()
                && let Some(list) = by_hash.get(h.as_str())
            {
                cand.extend(list.iter().copied());
            }
            cand.remove(&target);

            let mut single = false;
            let mut seen_entities: HashSet<String> = HashSet::new();
            let mut reps: Vec<usize> = Vec::new();
            for c in cand {
                if !items[c].stamp.reliable()
                    || same_entity(items, target, c)
                    || (f.cross_only && !cross_ok(items, target, c))
                {
                    continue;
                }
                if same_hash(items, target, c)
                    || (preps[c].files && covers(&preps[c], &preps[target]))
                {
                    single = true;
                    break;
                }
                let entity = if items[c].stamp.id.is_empty() {
                    format!("\0{c}")
                } else {
                    items[c].stamp.id.clone()
                };
                if seen_entities.insert(entity) {
                    reps.push(c);
                }
            }
            if single || reps.len() < 2 {
                continue;
            }
            let reps: Vec<usize> = reps.into_iter().filter(|&c| preps[c].files).collect();
            if reps.len() < 2 {
                continue;
            }

            let mut pool: HashMap<Key, u64> = HashMap::new();
            for &c in &reps {
                for (key, &count) in &preps[c].counts {
                    let entry = pool.entry(key.clone()).or_insert(0);
                    if f.ignore_multiplicity {
                        *entry = (*entry).max(count);
                    } else {
                        *entry += count;
                    }
                }
            }
            let covered = preps[target]
                .counts
                .iter()
                .all(|(k, &need)| pool.get(k).copied().unwrap_or(0) >= need);
            if !covered {
                continue;
            }
            if f.cross_only && !reps.iter().any(|&c| cross_ok(items, target, c)) {
                continue;
            }

            let left = preps[target].total;
            let right: u64 = pool.values().sum();
            let pool_bytes: u64 = pool.iter().map(|(k, &c)| c * k.size()).sum();
            let mut common_bytes = 0u64;
            for (key, &need) in &preps[target].counts {
                let have = pool.get(key).copied().unwrap_or(0);
                common_bytes += need.min(have) * key.size();
            }
            let metrics = Metrics {
                left,
                right,
                common: left,
                left_only: 0,
                right_only: right.saturating_sub(left),
                common_bytes,
                left_bytes: 0,
                right_bytes: pool_bytes.saturating_sub(common_bytes),
                left_ratio: ratio(left, left),
                right_ratio: ratio(left, right),
                jaccard: ratio(left, left + right - left),
            };
            emit(Hit {
                kind: Kind::UnionSubset,
                a: target,
                b: reps[0],
                others: reps,
                metrics,
            })?;
        }
    }

    Ok(candidates_total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::{path::PathBuf, sync::Arc};

    fn entry(crc: u32, size: u64) -> Entry {
        Entry {
            name: String::new(),
            crc,
            size,
            strong: None,
        }
    }

    fn sentry(crc: u32, size: u64, strong: &str) -> Entry {
        Entry {
            strong: Some(strong.to_string()),
            ..entry(crc, size)
        }
    }

    fn arch(
        idx: usize,
        entity: &str,
        roots: &[usize],
        hash: Option<&str>,
        entries: Vec<Entry>,
    ) -> Archive {
        Archive {
            path: PathBuf::from(format!("{idx}.zip")),
            roots: roots.to_vec(),
            stamp: Stamp {
                id: entity.to_string(),
                size: 0,
                modified: 0,
                changed: 0,
                links: 1,
                allocated: 0,
            },
            hash: hash.map(str::to_string),
            content: Arc::new(Content::Files(entries)),
        }
    }

    fn filters() -> Filters {
        Filters {
            cross_only: false,
            ignore_multiplicity: false,
            include_hardlinks: false,
            union_coverage: false,
            no_partial: false,
            min_common: 1,
            min_overlap: 0.0,
            min_jaccard: 0.0,
        }
    }

    fn run_scoped(
        items: &[Archive],
        f: &Filters,
        strong: bool,
        writable: &[bool],
    ) -> (u64, Vec<Hit>) {
        let mut hits = Vec::new();
        let n = compare(items, f, strong, writable, |h| {
            hits.push(h);
            Ok(())
        })
        .unwrap();
        (n, hits)
    }

    fn run(items: &[Archive], f: &Filters, strong: bool) -> (u64, Vec<Hit>) {
        let writable = vec![true; items.len()];
        run_scoped(items, f, strong, &writable)
    }

    #[test]
    #[ignore = "100,000 archives"]
    fn scale_sparse() {
        let items: Vec<_> = (0..100_000)
            .map(|i| {
                arch(
                    i,
                    &i.to_string(),
                    &[0],
                    None,
                    vec![entry((i / 2) as u32, 100)],
                )
            })
            .collect();
        let (n, hits) = run(&items, &filters(), false);
        assert_eq!((n, hits.len()), (50_000, 50_000));
        assert!(
            hits.iter()
                .all(|h| h.kind == Kind::Equivalent && h.b == h.a + 1)
        );
    }
    fn pairs(hits: &[Hit]) -> Vec<(Kind, usize, usize)> {
        hits.iter().map(|h| (h.kind, h.a, h.b)).collect()
    }

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} != {b}");
    }

    #[test]
    fn identical_and_hardlinked_precedence() {
        let items = vec![
            arch(0, "e0", &[], Some("h"), vec![entry(1, 10)]),
            arch(1, "e1", &[], Some("h"), vec![entry(2, 20)]),
            arch(2, "e0", &[], None, vec![entry(1, 10)]),
        ];
        let (n, hits) = run(&items, &filters(), false);
        assert_eq!(n, 2);
        assert_eq!(pairs(&hits), vec![(Kind::Identical, 0, 1)]);

        let mut f = filters();
        f.include_hardlinks = true;
        let (n, hits) = run(&items, &f, false);
        assert_eq!(n, 2);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Identical, 0, 1), (Kind::Hardlinked, 0, 2)]
        );
        assert_eq!(hits[1].metrics.common, 1);
    }

    #[test]
    fn subset_swaps_and_metrics() {
        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(2, 20), entry(2, 20)],
            ),
            arch(1, "e1", &[], None, vec![entry(2, 20)]),
        ];
        let (n, hits) = run(&items, &filters(), false);
        assert_eq!(n, 1);
        assert_eq!(pairs(&hits), vec![(Kind::Subset, 1, 0)]);
        let m = &hits[0].metrics;
        assert_eq!(
            (m.left, m.right, m.common, m.left_only, m.right_only),
            (1, 3, 1, 0, 2)
        );
        assert_eq!((m.common_bytes, m.left_bytes, m.right_bytes), (20, 0, 30));
        approx(m.left_ratio, 1.0);
        approx(m.right_ratio, 1.0 / 3.0);
        approx(m.jaccard, 1.0 / 3.0);
    }

    #[test]
    fn equivalent_multiplicity_and_strong() {
        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(1, 10), entry(2, 20)],
            ),
            arch(
                1,
                "e1",
                &[],
                None,
                vec![entry(2, 20), entry(1, 10), entry(1, 10)],
            ),
        ];
        let (_, hits) = run(&items, &filters(), false);
        assert_eq!(pairs(&hits), vec![(Kind::Equivalent, 0, 1)]);

        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(1, 10), entry(2, 20)],
            ),
            arch(1, "e1", &[], None, vec![entry(1, 10)]),
        ];
        let mut f = filters();
        f.ignore_multiplicity = true;
        let (_, hits) = run(&items, &f, false);
        assert_eq!(pairs(&hits), vec![(Kind::Subset, 1, 0)]);
        let m = &hits[0].metrics;
        assert_eq!((m.left, m.right, m.common), (1, 2, 1));
        assert_eq!((m.common_bytes, m.left_bytes, m.right_bytes), (10, 0, 20));

        let items = vec![
            arch(0, "e0", &[], None, vec![sentry(7, 10, "x")]),
            arch(1, "e1", &[], None, vec![sentry(7, 10, "y")]),
        ];
        let (n, hits) = run(&items, &filters(), true);
        assert_eq!(n, 0);
        assert_eq!(pairs(&hits), vec![(Kind::Disjoint, 0, 1)]);

        let items = vec![
            arch(0, "e0", &[], None, vec![sentry(7, 10, "x")]),
            arch(1, "e1", &[], None, vec![sentry(8, 10, "x")]),
        ];
        let (_, hits) = run(&items, &filters(), true);
        assert_eq!(pairs(&hits), vec![(Kind::Equivalent, 0, 1)]);
    }

    #[test]
    fn partial_thresholds_only_for_partial() {
        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(2, 10), entry(3, 10)],
            ),
            arch(
                1,
                "e1",
                &[],
                None,
                vec![entry(2, 10), entry(3, 10), entry(4, 10)],
            ),
        ];
        let (n, hits) = run(&items, &filters(), false);
        assert_eq!(n, 1);
        assert_eq!(pairs(&hits), vec![(Kind::Partial, 0, 1)]);
        let m = &hits[0].metrics;
        assert_eq!(
            (m.left, m.right, m.common, m.left_only, m.right_only),
            (3, 3, 2, 1, 1)
        );
        assert_eq!((m.common_bytes, m.left_bytes, m.right_bytes), (20, 10, 10));
        approx(m.jaccard, 0.5);

        let mut f = filters();
        f.min_overlap = 0.7;
        let (n, hits) = run(&items, &f, false);
        assert_eq!(n, 1);
        assert!(hits.is_empty());

        let mut f = filters();
        f.min_jaccard = 0.6;
        let (_, hits) = run(&items, &f, false);
        assert!(hits.is_empty());

        let mut f = filters();
        f.min_common = 3;
        let (_, hits) = run(&items, &f, false);
        assert!(hits.is_empty());

        let mut f = filters();
        f.no_partial = true;
        let (_, hits) = run(&items, &f, false);
        assert!(hits.is_empty());

        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(
                1,
                "e1",
                &[],
                None,
                vec![entry(1, 10), entry(3, 10), entry(4, 10), entry(5, 10)],
            ),
        ];
        let mut f = filters();
        f.min_overlap = 0.4;
        let (_, hits) = run(&items, &f, false);
        assert_eq!(pairs(&hits), vec![(Kind::Partial, 0, 1)]);

        let mut f = filters();
        f.min_common = 99;
        f.min_overlap = 1.0;
        f.min_jaccard = 1.0;
        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(1, "e1", &[], None, vec![entry(1, 10)]),
        ];
        let (_, hits) = run(&items, &f, false);
        assert_eq!(pairs(&hits), vec![(Kind::Subset, 1, 0)]);
    }

    #[test]
    fn cross_only_uses_any_different_root_pair() {
        let items = vec![
            arch(0, "e0", &[0], None, vec![entry(1, 10)]),
            arch(1, "e1", &[0], None, vec![entry(1, 10), entry(2, 10)]),
            arch(2, "e2", &[0, 1], None, vec![entry(1, 10)]),
            arch(3, "e3", &[1], None, vec![entry(9, 10)]),
        ];
        let mut f = filters();
        f.cross_only = true;
        let (n, hits) = run(&items, &f, false);
        assert_eq!(n, 3);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Equivalent, 0, 2), (Kind::Subset, 2, 1)]
        );
    }

    #[test]
    fn union_subset_and_entity_dedup() {
        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(2, 10), entry(3, 10)],
            ),
            arch(1, "e1", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(2, "e2", &[], None, vec![entry(3, 10)]),
            arch(3, "e2", &[], None, vec![entry(3, 10)]),
        ];
        let (_, hits) = run(&items, &filters(), false);
        assert!(hits.iter().all(|h| h.kind != Kind::UnionSubset));

        let mut f = filters();
        f.union_coverage = true;
        let (_, hits) = run(&items, &f, false);
        let unions: Vec<_> = hits
            .iter()
            .filter(|h| h.kind == Kind::UnionSubset)
            .collect();
        assert_eq!(unions.len(), 1);
        assert_eq!((unions[0].a, unions[0].b), (0, 1));
        assert_eq!(unions[0].others, vec![1, 2]);
        let m = &unions[0].metrics;
        assert_eq!(
            (m.left, m.right, m.common, m.left_only, m.right_only),
            (3, 3, 3, 0, 0)
        );

        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(1, "e1", &[], None, vec![entry(1, 10)]),
            arch(2, "e1", &[], None, vec![entry(2, 10)]),
        ];
        let (_, hits) = run(&items, &f, false);
        assert!(hits.iter().all(|h| h.kind != Kind::UnionSubset));

        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(
                1,
                "e1",
                &[],
                None,
                vec![entry(1, 10), entry(2, 10), entry(3, 10)],
            ),
            arch(2, "e2", &[], None, vec![entry(1, 10)]),
        ];
        let (_, hits) = run(&items, &f, false);
        assert!(hits.iter().all(|h| h.kind != Kind::UnionSubset));
    }

    #[test]
    fn writable_excludes_protected_pairs() {
        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10)]),
            arch(1, "e1", &[], None, vec![entry(1, 10)]),
            arch(2, "e2", &[], None, vec![entry(1, 10)]),
        ];
        let (n, hits) = run_scoped(&items, &filters(), false, &[true, false, false]);
        assert_eq!(n, 2);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Equivalent, 0, 1), (Kind::Equivalent, 0, 2)]
        );

        let (n, hits) = run_scoped(&items, &filters(), false, &[false, false, true]);
        assert_eq!(n, 2);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Equivalent, 0, 2), (Kind::Equivalent, 1, 2)]
        );

        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10)]),
            arch(1, "e1", &[], None, vec![entry(2, 10)]),
        ];
        let (n, hits) = run_scoped(&items, &filters(), false, &[false, false]);
        assert_eq!(n, 0);
        assert!(hits.is_empty());
        let (n, hits) = run_scoped(&items, &filters(), false, &[false, true]);
        assert_eq!(n, 0);
        assert_eq!(pairs(&hits), vec![(Kind::Disjoint, 0, 1)]);
        let (n, hits) = run_scoped(&items, &filters(), false, &[true, false]);
        assert_eq!(n, 0);
        assert_eq!(pairs(&hits), vec![(Kind::Disjoint, 0, 1)]);

        let items = vec![
            arch(0, "e0", &[0], None, vec![entry(1, 10)]),
            arch(1, "e1", &[0], None, vec![entry(1, 10)]),
            arch(2, "e2", &[1], None, vec![entry(1, 10)]),
        ];
        let mut f = filters();
        f.cross_only = true;
        let (n, hits) = run_scoped(&items, &f, false, &[true, false, false]);
        assert_eq!(n, 2);
        assert_eq!(pairs(&hits), vec![(Kind::Equivalent, 0, 2)]);

        let items = vec![
            arch(0, "e0", &[], Some("h"), vec![entry(1, 10)]),
            arch(1, "e1", &[], Some("h"), vec![entry(2, 10)]),
            arch(2, "e2", &[], Some("h"), vec![entry(3, 10)]),
        ];
        let (n, hits) = run_scoped(&items, &filters(), false, &[true, false, false]);
        assert_eq!(n, 2);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Identical, 0, 1), (Kind::Identical, 0, 2)]
        );

        let items = vec![
            arch(0, "e0", &[], None, vec![entry(1, 10)]),
            arch(1, "e0", &[], None, vec![entry(1, 10)]),
            arch(2, "e0", &[], None, vec![entry(1, 10)]),
        ];
        let mut f = filters();
        f.include_hardlinks = true;
        let (n, hits) = run_scoped(&items, &f, false, &[true, false, false]);
        assert_eq!(n, 2);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Hardlinked, 0, 1), (Kind::Hardlinked, 0, 2)]
        );
    }

    #[test]
    fn writable_union_subset_target_only() {
        let items = vec![
            arch(
                0,
                "e0",
                &[],
                None,
                vec![entry(1, 10), entry(2, 10), entry(3, 10)],
            ),
            arch(1, "e1", &[], None, vec![entry(1, 10), entry(2, 10)]),
            arch(2, "e2", &[], None, vec![entry(3, 10)]),
        ];
        let mut f = filters();
        f.union_coverage = true;

        let (_, hits) = run_scoped(&items, &f, false, &[true, false, false]);
        let unions: Vec<_> = hits
            .iter()
            .filter(|h| h.kind == Kind::UnionSubset)
            .collect();
        assert_eq!(unions.len(), 1);
        assert_eq!((unions[0].a, unions[0].b), (0, 1));
        assert_eq!(unions[0].others, vec![1, 2]);

        let (_, hits) = run_scoped(&items, &f, false, &[false, true, true]);
        assert_eq!(
            pairs(&hits),
            vec![(Kind::Subset, 1, 0), (Kind::Subset, 2, 0)]
        );
        assert!(hits.iter().all(|h| h.kind != Kind::UnionSubset));
    }

    #[test]
    fn random_multisets_match_naive() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                self.0 >> 33
            }
        }
        let mut rng = Rng(0x1234_5678_9abc_def0);
        let mut items = Vec::new();
        for i in 0..12 {
            let len = (rng.next() % 9) as usize;
            let entries = (0..len)
                .map(|_| {
                    let crc = (rng.next() % 5) as u32;
                    entry(crc, (crc as u64 + 1) * 10)
                })
                .collect();
            items.push(arch(i, &format!("e{i}"), &[], None, entries));
        }

        fn naive_counts(item: &Archive, ignore: bool) -> BTreeMap<(u32, u64), u64> {
            let Content::Files(entries) = &*item.content else {
                panic!()
            };
            let mut map = BTreeMap::new();
            for e in entries {
                *map.entry((e.crc, e.size)).or_insert(0) += 1;
            }
            if ignore {
                for v in map.values_mut() {
                    *v = 1;
                }
            }
            map
        }

        fn naive_metrics(a: &Archive, b: &Archive, ignore: bool) -> Metrics {
            let ca = naive_counts(a, ignore);
            let cb = naive_counts(b, ignore);
            let mut m = Metrics {
                left: ca.values().sum(),
                right: cb.values().sum(),
                ..Metrics::default()
            };
            for (k, &x) in &ca {
                let y = cb.get(k).copied().unwrap_or(0);
                let common = x.min(y);
                m.common += common;
                m.common_bytes += common * k.1;
                m.left_only += x - common;
                m.left_bytes += (x - common) * k.1;
                m.right_only += y - common;
                m.right_bytes += (y - common) * k.1;
            }
            for (k, &y) in &cb {
                if !ca.contains_key(k) {
                    m.right_only += y;
                    m.right_bytes += y * k.1;
                }
            }
            let ratio = |x: u64, y: u64| if y == 0 { 0.0 } else { x as f64 / y as f64 };
            m.left_ratio = ratio(m.common, m.left);
            m.right_ratio = ratio(m.common, m.right);
            m.jaccard = ratio(m.common, m.left + m.right - m.common);
            m
        }

        for ignore in [false, true] {
            let mut f = filters();
            f.ignore_multiplicity = ignore;
            let (n, mut got) = run(&items, &f, false);

            let mut expected: Vec<Hit> = Vec::new();
            let mut expected_candidates = 0;
            for a in 0..items.len() {
                for b in a + 1..items.len() {
                    let m = naive_metrics(&items[a], &items[b], ignore);
                    if m.common == 0 {
                        continue;
                    }
                    expected_candidates += 1;
                    let (kind, ha, hb, hm) = if m.left_only == 0 && m.right_only == 0 {
                        (Kind::Equivalent, a, b, m)
                    } else if m.left_only == 0 {
                        (Kind::Subset, a, b, m)
                    } else if m.right_only == 0 {
                        let hm = Metrics {
                            left: m.right,
                            right: m.left,
                            left_only: m.right_only,
                            right_only: m.left_only,
                            left_bytes: m.right_bytes,
                            right_bytes: m.left_bytes,
                            left_ratio: m.right_ratio,
                            right_ratio: m.left_ratio,
                            ..m
                        };
                        (Kind::Subset, b, a, hm)
                    } else {
                        (Kind::Partial, a, b, m)
                    };
                    expected.push(Hit {
                        kind,
                        a: ha,
                        b: hb,
                        others: Vec::new(),
                        metrics: hm,
                    });
                }
            }
            assert_eq!(n, expected_candidates, "ignore={ignore}");
            let key = |h: &Hit| (h.a, h.b, format!("{:?}", h.kind));
            got.sort_by_key(key);
            expected.sort_by_key(key);
            assert_eq!(got.len(), expected.len(), "ignore={ignore}");
            for (g, e) in got.iter().zip(&expected) {
                assert_eq!((g.kind, g.a, g.b), (e.kind, e.a, e.b));
                assert_eq!(g.metrics.left, e.metrics.left);
                assert_eq!(g.metrics.right, e.metrics.right);
                assert_eq!(g.metrics.common, e.metrics.common);
                assert_eq!(g.metrics.left_only, e.metrics.left_only);
                assert_eq!(g.metrics.right_only, e.metrics.right_only);
                assert_eq!(g.metrics.common_bytes, e.metrics.common_bytes);
                assert_eq!(g.metrics.left_bytes, e.metrics.left_bytes);
                assert_eq!(g.metrics.right_bytes, e.metrics.right_bytes);
                approx(g.metrics.left_ratio, e.metrics.left_ratio);
                approx(g.metrics.right_ratio, e.metrics.right_ratio);
                approx(g.metrics.jaccard, e.metrics.jaccard);
            }
        }
    }
}
