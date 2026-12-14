use crate::model::*;
use std::cmp::Ordering;
fn root_min(item: &Archive) -> usize {
    item.roots.iter().min().copied().unwrap_or(usize::MAX)
}

fn keeper_cmp(items: &[Archive], modifiable: &[bool], keep: Keep, a: usize, b: usize) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let pa = !modifiable.get(a).copied().unwrap_or(false);
    let pb = !modifiable.get(b).copied().unwrap_or(false);
    match pb.cmp(&pa) {
        Ordering::Equal => {}
        ord => return ord,
    }
    let ord = match keep {
        Keep::First => Ordering::Equal,
        Keep::Smallest => items[a].stamp.size.cmp(&items[b].stamp.size),
        Keep::Largest => items[b].stamp.size.cmp(&items[a].stamp.size),
        Keep::Oldest => items[a].stamp.modified.cmp(&items[b].stamp.modified),
        Keep::Newest => items[b].stamp.modified.cmp(&items[a].stamp.modified),
    };
    ord.then_with(|| root_min(&items[a]).cmp(&root_min(&items[b])))
        .then_with(|| items[a].path.cmp(&items[b].path))
        .then_with(|| a.cmp(&b))
}

pub struct Planner<'a> {
    items: &'a [Archive],
    modifiable: &'a [bool],
    keep: Keep,
    action: Action,
    allow: bool,
    edges: Vec<Option<(usize, Kind)>>,
}
impl<'a> Planner<'a> {
    pub fn new(
        items: &'a [Archive],
        modifiable: &'a [bool],
        keep: Keep,
        action: Action,
        allow: bool,
    ) -> Self {
        Self {
            items,
            modifiable,
            keep,
            action,
            allow,
            edges: vec![None; items.len()],
        }
    }
    pub fn push(&mut self, h: &Hit) {
        let (mut t, mut k) = (h.a, h.b);
        if self.items[t].path == self.items[k].path
            || (self.action == Action::Hardlink
                && !same_parent(&self.items[t].path, &self.items[k].path))
        {
            return;
        }
        for i in [t, k] {
            if !self.items[i].stamp.reliable() {
                return;
            }
            match &*self.items[i].content {
                Content::Files(e) if !e.is_empty() => {}
                Content::Encrypted if h.kind == Kind::Identical => {}
                _ => return,
            }
        }
        let better = |a, b| keeper_cmp(self.items, self.modifiable, self.keep, a, b).is_lt();
        match h.kind {
            Kind::Subset if self.action != Action::Hardlink => {}
            Kind::Identical | Kind::Equivalent
                if h.kind == Kind::Identical || self.action != Action::Hardlink || self.allow =>
            {
                if better(t, k) {
                    std::mem::swap(&mut t, &mut k)
                }
            }
            _ => return,
        }
        if self.modifiable[t] && self.edges[t].is_none_or(|(prev, _)| better(k, prev)) {
            self.edges[t] = Some((k, h.kind))
        }
    }
    pub fn finish(self) -> Vec<Choice> {
        let mut out = vec![];
        for (target, &edge) in self.edges.iter().enumerate() {
            let Some((mut k, mut kind)) = edge else {
                continue;
            };
            while let Some((next, rel)) = self.edges[k] {
                kind = if kind == Kind::Subset || rel == Kind::Subset {
                    Kind::Subset
                } else if kind == Kind::Equivalent || rel == Kind::Equivalent {
                    Kind::Equivalent
                } else {
                    Kind::Identical
                };
                k = next;
            }
            if self.items[target].stamp.id != self.items[k].stamp.id {
                out.push(Choice {
                    target,
                    keepers: vec![k],
                    kind,
                })
            }
        }
        out
    }
}
#[cfg(test)]
fn plan(
    items: &[Archive],
    hits: &[Hit],
    modifiable: &[bool],
    keep: Keep,
    action: Action,
    allow: bool,
) -> Vec<Choice> {
    let mut p = Planner::new(items, modifiable, keep, action, allow);
    for h in hits {
        p.push(h)
    }
    p.finish()
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn archive(idx: usize, size: u64, modified: i64, entries: usize) -> Archive {
        Archive {
            path: format!("/0/a{idx}.zip").into(),
            roots: vec![0],
            stamp: Stamp {
                id: idx.to_string(),
                size,
                modified,
                changed: modified,
                links: 1,
                allocated: size,
            },
            hash: None,
            content: Arc::new(Content::Files(
                (0..entries)
                    .map(|j| Entry {
                        name: format!("f{j}"),
                        crc: 0,
                        size: 10,
                        strong: None,
                    })
                    .collect(),
            )),
        }
    }

    fn hit(kind: Kind, a: usize, b: usize) -> Hit {
        Hit {
            kind,
            a,
            b,
            others: vec![],
            metrics: Metrics::default(),
        }
    }

    fn choice(target: usize, keeper: usize, kind: Kind) -> (usize, Vec<usize>, Kind) {
        (target, vec![keeper], kind)
    }

    fn summary(got: &[Choice]) -> Vec<(usize, Vec<usize>, Kind)> {
        got.iter()
            .map(|c| (c.target, c.keepers.clone(), c.kind))
            .collect()
    }

    #[test]
    fn hardlink_chooses_a_local_keeper_even_when_a_protected_copy_exists_elsewhere() {
        let mut items = [
            archive(0, 1, 1, 1),
            archive(1, 1, 1, 1),
            archive(2, 1, 1, 1),
        ];
        items[0].path = "/other/a.zip".into();
        for kind in [Kind::Identical, Kind::Equivalent] {
            let hits = [hit(kind, 0, 1), hit(kind, 0, 2), hit(kind, 1, 2)];
            assert_eq!(
                summary(&plan(
                    &items,
                    &hits,
                    &[false, true, true],
                    Keep::First,
                    Action::Hardlink,
                    true
                )),
                vec![choice(2, 1, kind)]
            );
        }
    }

    #[test]
    fn multi_level_subset_points_directly_to_largest() {
        let items = vec![
            archive(0, 10, 0, 1),
            archive(1, 20, 0, 2),
            archive(2, 30, 0, 3),
        ];
        let hits = vec![
            hit(Kind::Subset, 0, 1),
            hit(Kind::Subset, 1, 2),
            hit(Kind::Subset, 0, 2),
        ];
        let got = summary(&plan(
            &items,
            &hits,
            &[true, true, true],
            Keep::First,
            Action::Delete,
            false,
        ));
        assert_eq!(
            got,
            vec![choice(0, 2, Kind::Subset), choice(1, 2, Kind::Subset)]
        );
    }

    #[test]
    fn three_equivalent_keep_largest_and_hardlink_gate() {
        let items = vec![
            archive(0, 10, 1, 2),
            archive(1, 30, 1, 2),
            archive(2, 20, 1, 2),
        ];
        let hits = vec![
            hit(Kind::Equivalent, 0, 1),
            hit(Kind::Equivalent, 0, 2),
            hit(Kind::Equivalent, 1, 2),
        ];
        let ok = vec![true, true, true];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &ok,
                Keep::Largest,
                Action::Delete,
                false
            )),
            vec![
                choice(0, 1, Kind::Equivalent),
                choice(2, 1, Kind::Equivalent)
            ]
        );
        assert!(plan(&items, &hits, &ok, Keep::Largest, Action::Hardlink, false).is_empty());
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &ok,
                Keep::Largest,
                Action::Hardlink,
                true
            )),
            vec![
                choice(0, 1, Kind::Equivalent),
                choice(2, 1, Kind::Equivalent)
            ]
        );
    }

    #[test]
    fn branching_subset_uses_keep_preference() {
        let items = vec![
            archive(0, 10, 0, 1),
            archive(1, 20, 0, 2),
            archive(2, 30, 0, 3),
        ];
        let hits = vec![hit(Kind::Subset, 0, 1), hit(Kind::Subset, 0, 2)];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &[true, true, true],
                Keep::First,
                Action::Delete,
                false
            )),
            vec![choice(0, 1, Kind::Subset)]
        );
    }

    #[test]
    fn protected_wins_over_keep() {
        let items = vec![
            archive(0, 30, 0, 2),
            archive(1, 10, 0, 2),
            archive(2, 20, 0, 2),
        ];
        let hits = vec![
            hit(Kind::Identical, 0, 1),
            hit(Kind::Identical, 0, 2),
            hit(Kind::Identical, 1, 2),
        ];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &[true, false, true],
                Keep::Largest,
                Action::Delete,
                false
            )),
            vec![choice(0, 1, Kind::Identical), choice(2, 1, Kind::Identical)]
        );
    }

    #[test]
    fn protected_subset_smaller_is_not_a_target() {
        let items = vec![archive(0, 10, 0, 1), archive(1, 20, 0, 2)];
        let hits = vec![hit(Kind::Subset, 0, 1)];
        assert!(
            plan(
                &items,
                &hits,
                &[false, true],
                Keep::First,
                Action::Delete,
                false
            )
            .is_empty()
        );
    }

    #[test]
    fn empty_invalid_excluded_and_encrypted_identical_only() {
        let mut items = vec![
            archive(0, 10, 0, 1),
            archive(1, 10, 0, 0),
            archive(2, 10, 0, 1),
            archive(3, 10, 0, 1),
            archive(4, 10, 0, 1),
        ];
        items[2].content = Arc::new(Content::Invalid("broken".into()));
        items[3].content = Arc::new(Content::Encrypted);
        items[4].content = Arc::new(Content::Encrypted);
        let hits = vec![
            hit(Kind::Identical, 0, 1),
            hit(Kind::Identical, 0, 2),
            hit(Kind::Identical, 3, 4),
            hit(Kind::Subset, 0, 3),
        ];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &[true, true, true, true, true],
                Keep::First,
                Action::Delete,
                false
            )),
            vec![choice(4, 3, Kind::Identical)]
        );
    }

    #[test]
    fn chain_only_subset_still_points_directly_to_final() {
        let items = vec![
            archive(0, 10, 0, 1),
            archive(1, 20, 0, 2),
            archive(2, 30, 0, 3),
        ];
        let hits = vec![hit(Kind::Subset, 0, 1), hit(Kind::Subset, 1, 2)];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &[true, true, true],
                Keep::First,
                Action::Quarantine,
                false
            )),
            vec![choice(0, 2, Kind::Subset), choice(1, 2, Kind::Subset)]
        );
    }

    #[test]
    fn root_number_breaks_keep_ties_before_path() {
        let mut items = vec![archive(0, 10, 0, 1), archive(1, 10, 0, 1)];
        items[0].roots = vec![2];
        items[0].path = "/2/a.zip".into();
        items[1].roots = vec![1];
        items[1].path = "/1/z.zip".into();
        let hits = vec![hit(Kind::Identical, 0, 1)];
        assert_eq!(
            summary(&plan(
                &items,
                &hits,
                &[true, true],
                Keep::Largest,
                Action::Delete,
                false
            )),
            vec![choice(0, 1, Kind::Identical)]
        );
    }

    #[test]
    fn same_path_pair_is_not_a_choice() {
        let mut items = vec![archive(0, 10, 0, 1), archive(1, 10, 0, 1)];
        items[1].path = items[0].path.clone();
        let hits = vec![hit(Kind::Identical, 0, 1)];
        assert!(
            plan(
                &items,
                &hits,
                &[true, true],
                Keep::First,
                Action::Delete,
                false
            )
            .is_empty()
        );
    }
}
