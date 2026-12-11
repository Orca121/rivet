//! Commit graph lane layout.
//!
//! The caller passes commits in topological order, children before parents,
//! with each commit's parent object IDs. The layout keeps one lane per branch
//! and places the commit node in the lane that is waiting for it.

/// One row of the graph column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    /// Lane of the commit node, counted from zero.
    pub lane: usize,
    /// Color slot; the same as the lane for now.
    pub color: usize,
    /// Number of live lanes in this row.
    pub width: usize,
    /// Live lanes entering the row from above.
    pub before: Vec<usize>,
    /// Live lanes leaving the row below.
    pub after: Vec<usize>,
    /// Lanes that hold this commit's parents below the row.
    pub parents: Vec<usize>,
}

/// Lay out one page of commits.
///
/// A page that starts in the middle of history begins with an empty lane set.
/// The first commit takes lane zero; its first parent inherits the lane and
/// extra merge parents take free lanes.
pub fn layout(commits: &[(&str, &[String])]) -> Vec<GraphRow> {
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());

    for (oid, parents) in commits {
        let lane = lanes
            .iter()
            .position(|slot| slot.as_deref() == Some(*oid))
            .or_else(|| lanes.iter().position(Option::is_none))
            .unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            });
        let before: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter_map(|(index, lane)| lane.is_some().then_some(index))
            .collect();
        rows.push(GraphRow {
            lane,
            color: lane,
            width: lanes.len().max(1),
            before,
            after: Vec::new(),
            parents: Vec::new(),
        });

        for slot in &mut lanes {
            if slot.as_deref() == Some(*oid) {
                *slot = None;
            }
        }
        lanes[lane] = match parents.first() {
            Some(parent)
                if lanes
                    .iter()
                    .enumerate()
                    .any(|(index, slot)| index != lane && slot.as_deref() == Some(parent.as_str())) =>
            {
                None
            }
            parent => parent.cloned(),
        };

        for parent in parents.iter().skip(1) {
            if lanes.iter().any(|slot| slot.as_deref() == Some(parent.as_str())) {
                continue;
            }
            let free = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            });
            lanes[free] = Some(parent.clone());
        }

        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }

        if let Some(row) = rows.last_mut() {
            row.after = lanes
                .iter()
                .enumerate()
                .filter_map(|(index, lane)| lane.is_some().then_some(index))
                .collect();
            row.parents = parents
                .iter()
                .filter_map(|parent| lanes.iter().position(|lane| lane.as_deref() == Some(parent.as_str())))
                .collect();
            row.width = row.width.max(row.before.iter().max().map_or(0, |lane| lane + 1));
            row.width = row.width.max(row.after.iter().max().map_or(0, |lane| lane + 1));
            row.width = row.width.max(row.parents.iter().max().map_or(0, |lane| lane + 1));
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parents(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn row(lane: usize, width: usize, before: &[usize], after: &[usize], parent_lanes: &[usize]) -> GraphRow {
        GraphRow {
            lane,
            color: lane,
            width,
            before: before.to_vec(),
            after: after.to_vec(),
            parents: parent_lanes.to_vec(),
        }
    }

    #[test]
    fn linear_history_stays_in_one_lane() {
        let a = parents(&["b"]);
        let b = parents(&["c"]);
        let c = parents(&[]);
        let rows = layout(&[("a", a.as_slice()), ("b", b.as_slice()), ("c", c.as_slice())]);
        assert_eq!(
            rows,
            vec![row(0, 1, &[], &[0], &[0]), row(0, 1, &[0], &[0], &[0]), row(0, 1, &[0], &[], &[]),]
        );
    }

    #[test]
    fn merge_parents_take_a_second_lane_until_they_join() {
        let merge = parents(&["a", "b"]);
        let a = parents(&["c"]);
        let b = parents(&["c"]);
        let c = parents(&[]);
        let rows = layout(&[
            ("m", merge.as_slice()),
            ("a", a.as_slice()),
            ("b", b.as_slice()),
            ("c", c.as_slice()),
        ]);
        assert_eq!(rows[0], row(0, 2, &[], &[0, 1], &[0, 1]));
        assert_eq!(rows[1], row(0, 2, &[0, 1], &[0, 1], &[0]));
        assert_eq!(rows[2], row(1, 2, &[0, 1], &[0], &[0]));
        assert_eq!(rows[3], row(0, 1, &[0], &[], &[]));
    }

    #[test]
    fn a_root_commit_frees_its_lane() {
        let a = parents(&[]);
        let rows = layout(&[("a", a.as_slice()), ("b", a.as_slice())]);
        assert_eq!(rows[0], row(0, 1, &[], &[], &[]));
        assert_eq!(rows[1], row(0, 1, &[], &[], &[]));
    }
}
