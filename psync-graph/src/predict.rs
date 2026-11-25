//! What psync's schedule would make of a measured run: a what-if prediction.
//!
//! The input is a [`Report`] and a trace of one sequential run: every measured call, with the
//! source line it was made from and what it cost (in any unit: milliseconds, polls). The trace
//! already says which path the run took, because a call on a branch that was not taken has no
//! sample. The prediction replays psync's schedule for that path:
//!
//! - in a region, every level costs its slowest chain, and a chain costs the sum of its nodes;
//! - in a prefetched loop, the prefixes of all items run first, at most `bound` at once, each
//!   starting when a slot frees; the rest of each body then runs in order;
//! - every other call costs what it cost.
//!
//! The levels' slowest chains are the critical path. The model is psync's own: a level waits for
//! all of its chains (see [Levels](https://psync.sahasta.com/internals/schedule#levels)), so it
//! predicts what psync does, not what a dataflow schedule could do.
//!
//! A sample belongs to the statement whose lines contain it. A loop's items are told apart by
//! where its prefix starts again, and its runs (one per iteration of an enclosing loop) by the
//! samples between them.

use crate::{LoopReport, RegionReport, Report};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// One measured call: the line it was made from, and its cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub line: usize,
    pub cost: u64,
}

/// The prediction for one region.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegionTiming {
    pub sequential: u64,
    pub predicted: u64,
    /// For each level, its cost and the chain (an index into the region's `chains`) that sets it.
    pub levels: Vec<(u64, usize)>,
}

/// The prediction for one prefetched loop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoopTiming {
    pub label: String,
    pub items: usize,
    pub sequential: u64,
    pub predicted: u64,
}

/// The prediction for one run of a function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prediction {
    /// The run as measured: the sum of every sample.
    pub sequential: u64,
    /// The same path under psync's schedule.
    pub predicted: u64,
    pub regions: Vec<RegionTiming>,
    pub loops: Vec<LoopTiming>,
}

/// Predict the time of the run that produced `trace`, under the schedule `report` describes.
pub fn predict(report: &Report, trace: &[Sample]) -> Prediction {
    let sequential: u64 = trace.iter().map(|s| s.cost).sum();
    let mut used = vec![false; trace.len()];
    let mut out = Prediction {
        sequential,
        ..Default::default()
    };
    let mut saved: u64 = 0;
    for l in report.loops.iter().filter(|l| l.changed) {
        let t = predict_loop(l, trace, &mut used);
        saved += t.sequential - t.predicted;
        out.loops.push(t);
    }
    for r in &report.regions {
        let t = predict_region(r, trace, &mut used);
        saved += t.sequential - t.predicted;
        out.regions.push(t);
    }
    out.predicted = sequential - saved;
    out
}

/// Whether `line` falls in the lines `first..=last` of a statement (never for unknown lines).
fn within(line: usize, (first, last): (usize, usize)) -> bool {
    first != 0 && first <= line && line <= last.max(first)
}

fn predict_region(r: &RegionReport, trace: &[Sample], used: &mut [bool]) -> RegionTiming {
    let mut cost = vec![0u64; r.nodes.len()];
    for (i, s) in trace.iter().enumerate() {
        if used[i] {
            continue;
        }
        // A sample belongs to the node whose statement contains its line: a profiled statement may
        // sit inside the node's `if` or block.
        if let Some(n) = r
            .nodes
            .iter()
            .position(|n| within(s.line, (n.line, n.end_line)))
        {
            cost[n] += s.cost;
            used[i] = true;
        }
    }
    let sequential = cost.iter().sum();
    let chain_cost = |c: &[usize]| c.iter().map(|&n| cost[n]).sum::<u64>();
    let levels: Vec<(u64, usize)> = r
        .levels
        .iter()
        .map(|level| {
            level
                .iter()
                .map(|&c| (chain_cost(&r.chains[c]), c))
                // The slowest chain; among equals, the first.
                .max_by_key(|&(t, c)| (t, Reverse(c)))
                .unwrap_or((0, 0))
        })
        .collect();
    RegionTiming {
        sequential,
        predicted: levels.iter().map(|l| l.0).sum(),
        levels,
    }
}

/// A loop's samples are split into runs of the loop (a sample outside it ends a run: an outer
/// loop's next iteration), and each run into items: an item starts with a prefix sample that comes
/// after the rest of the body, or after a sample of the same or a later prefix statement.
fn predict_loop(l: &LoopReport, trace: &[Sample], used: &mut [bool]) -> LoopTiming {
    let prefix_of = |line| {
        l.prefetched_lines
            .iter()
            .position(|&range| within(line, range))
    };
    let mut runs: Vec<Vec<u64>> = Vec::new();
    let mut rest: u64 = 0;
    let mut in_run = false;
    // The current item's last prefix statement, and whether its body has gone past the prefix.
    let mut at: Option<usize> = None;
    let mut past = false;
    for (i, s) in trace.iter().enumerate() {
        if !within(s.line, (l.line, l.end_line)) {
            in_run = false;
            continue;
        }
        if used[i] {
            continue;
        }
        used[i] = true;
        if !in_run {
            runs.push(Vec::new());
            (in_run, at, past) = (true, None, false);
        }
        let items = runs.last_mut().expect("in a run");
        match prefix_of(s.line) {
            Some(k) if !past && at.is_some_and(|a| k > a) => {
                *items.last_mut().expect("an item") += s.cost;
                at = Some(k);
            }
            Some(k) => {
                items.push(s.cost);
                (at, past) = (Some(k), false);
            }
            None => {
                rest += s.cost;
                past = true;
            }
        }
    }
    let prefixes: u64 = runs.iter().flatten().sum();
    let slots = l.bound.max(1);
    LoopTiming {
        label: l.label.clone(),
        items: runs.iter().map(Vec::len).sum(),
        sequential: prefixes + rest,
        predicted: runs.iter().map(|r| makespan(r, slots)).sum::<u64>() + rest,
    }
}

/// When the last of `jobs` ends, if they start in order, each as soon as one of `slots` frees.
pub fn makespan(jobs: &[u64], slots: usize) -> u64 {
    let mut free: BinaryHeap<Reverse<u64>> = (0..slots.max(1)).map(|_| Reverse(0)).collect();
    let mut end = 0;
    for &j in jobs {
        let Reverse(at) = free.pop().expect("at least one slot");
        end = end.max(at + j);
        free.push(Reverse(at + j));
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makespan_fills_slots_in_order() {
        assert_eq!(makespan(&[], 4), 0);
        assert_eq!(makespan(&[10, 10, 10], 16), 10);
        assert_eq!(makespan(&[10; 6], 4), 20);
        // The long job starts first and holds its slot; the short ones share the other.
        assert_eq!(makespan(&[30, 10, 10, 10], 2), 30);
        // The long job starts last, when the first two end.
        assert_eq!(makespan(&[10, 10, 10, 30], 2), 40);
    }

    #[test]
    fn a_level_costs_its_slowest_chain() {
        let node = |line| crate::NodeReport {
            line,
            awaits: true,
            ..Default::default()
        };
        let r = RegionReport {
            nodes: vec![node(3), node(4), node(5), node(6)],
            chains: vec![vec![0, 2], vec![1], vec![3]],
            levels: vec![vec![0, 1, 2]],
            ..Default::default()
        };
        let report = Report {
            regions: vec![r],
            ..Default::default()
        };
        let trace =
            [(3, 10), (4, 10), (5, 10), (6, 10), (9, 5)].map(|(line, cost)| Sample { line, cost });
        let p = predict(&report, &trace);
        // 45 sequentially; the region (40) becomes its slowest chain, 3 then 5 (20); line 9 is
        // outside every region and costs what it cost.
        assert_eq!((p.sequential, p.predicted), (45, 25));
        assert_eq!(p.regions[0].levels, vec![(20, 0)]);
    }
}
