//! Certificates of prefetched loops: why a loop is not certified, and the Lean a loop
//! certificate is (`emit_loop`).

use super::*;

/// Why a prefetched loop is not certified, the first qualification it misses: validated (P5),
/// no guessed call, and a loop certificate (P3, not generated yet).
pub(super) fn loop_unqualified(
    l: &crate::LoopReport,
    guessed: &[(usize, String)],
    validated: bool,
) -> String {
    if !validated {
        return format!(
            "a prefetched loop, not validated: no record that its compiled code runs the plan `{}` (P5)",
            l.plan
        );
    }
    if !guessed.is_empty() {
        let calls: Vec<String> = guessed
            .iter()
            .map(|(line, c)| format!("{c} (line {line})"))
            .collect();
        return format!("a prefetched loop, guessed: {}", calls.join(", "));
    }
    "a prefetched loop, validated (P5): its loop certificate is not generated yet (P3)".into()
}

/// `LoopCert.lean`'s `overlapAcross`: two places of different items. `$item` against `$item` at
/// the same position never meets (P3a); against anything else it may, as a hole does.
pub(super) fn overlap_across(
    holes: &BTreeSet<usize>,
    item: usize,
    a: &[usize],
    b: &[usize],
) -> bool {
    for (&x, &y) in a.iter().zip(b) {
        if x == item && y == item {
            return false;
        }
        if x != y {
            return holes.contains(&x) || holes.contains(&y) || x == item || y == item;
        }
    }
    true
}

/// `LoopCert.lean`'s `indAcross`: block `a` of one item and block `b` of another are independent.
pub(super) fn ind_across(holes: &BTreeSet<usize>, item: usize, a: &Ids, b: &Ids) -> bool {
    let any = |xs: &[Vec<usize>], ys: &[Vec<usize>]| {
        xs.iter()
            .any(|p| ys.iter().any(|q| overlap_across(holes, item, p, q)))
    };
    let b_all: Vec<Vec<usize>> = b.reads.iter().chain(&b.writes).cloned().collect();
    !any(&a.writes, &b_all) && !any(&b.writes, &a.reads)
}

/// Write a prefetched loop's certificate (`def <id> : PsyncLoop.LoopCert`) and the theorem that
/// `checkLoop` decides on it, and return its verdict: safe when accepted; when rejected, unsafe
/// for a loop planted to be (`--expect-unsafe`), otherwise not certified, with the failing check.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_loop(
    out: &mut String,
    interner: &mut Interner,
    id: &str,
    title: &str,
    l: &crate::LoopReport,
    cert: &crate::LoopCertNodes,
    plan_run: &str,
    planted: bool,
) -> Verdict {
    let node = |interner: &mut Interner, n: &crate::CertNode| -> (String, Ids) {
        let text = format!(
            "{{ reads := {}, writes := {} }}",
            interner.places(&n.reads),
            interner.places(&n.writes)
        );
        let ids = Ids {
            reads: n.reads.iter().map(|p| interner.ids(p)).collect(),
            writes: n.writes.iter().map(|p| interner.ids(p)).collect(),
        };
        (text, ids)
    };
    let item = interner.ids(&["$item".to_string()])[0];
    // State measured on purpose (`observed`) is hidden, as in a region's certificate: its order
    // is not kept. The certificate is written without it, and the hidden places are listed.
    let observed: Vec<Vec<String>> = [&cert.pre, &cert.rest, &cert.carried]
        .iter()
        .flat_map(|n| &n.observed)
        .fold(Vec::new(), |mut v, p| {
            if !v.contains(p) {
                v.push(p.clone());
            }
            v
        });
    let (pre_text, pre) = node(interner, &cert.pre);
    let (rest_text, rest) = node(interner, &cert.rest);
    let (carried_text, carried) = node(interner, &cert.carried);
    let observed_ids: Vec<Vec<usize>> = observed.iter().map(|p| interner.ids(p)).collect();
    let own: Vec<Vec<usize>> = cert.own.iter().map(|p| interner.ids(p)).collect();
    let dead: Vec<Vec<usize>> = cert.dead.iter().map(|p| interner.ids(p)).collect();
    let own_text = interner.places(&cert.own);
    let dead_text = interner.places(&cert.dead);
    let holes = interner.1.clone();
    // `checkLoop`, as `LoopCert.lean` decides it.
    let ind = |a: &Ids, b: &Ids| ind_across(&holes, item, a, b);
    let covered = |w: &Vec<usize>, by: &[&Vec<usize>]| by.iter().any(|o| w.starts_with(o));
    let own_refs: Vec<&Vec<usize>> = own.iter().collect();
    let own_dead: Vec<&Vec<usize>> = own.iter().chain(&dead).collect();
    // `LoopCert.hiding`: the blocks without the places under an observed place.
    // Rests on threads (`… streamed par`): `checkParRests` adds `rr`, the rests of two items.
    let par = l.plan.ends_with(" streamed par");
    let checker = if par { "checkParRests" } else { "checkLoop" };
    let failing_of = |pre: &Ids, rest: &Ids, carried: &Ids| -> Vec<&'static str> {
        let mut checks = vec![
            ("pp", cert.independent || ind(pre, pre)),
            ("rp", cert.independent || ind(rest, pre)),
            ("pc", ind(pre, carried)),
            ("rc", ind(rest, carried)),
            (
                "deadOK",
                (!cert.exits || cert.speculate || pre.writes.iter().all(|w| covered(w, &own_refs)))
                    && (!cert.carried_exits
                        || cert.speculate
                        || carried.writes.iter().all(|w| covered(w, &own_dead))),
            ),
        ];
        if par {
            checks.push(("rr", ind(rest, rest)));
        }
        checks
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(n, _)| *n)
            .collect()
    };
    let strict = failing_of(&pre, &rest, &carried);
    let failing = failing_of(
        &hide(&pre, &observed_ids),
        &hide(&rest, &observed_ids),
        &hide(&carried, &observed_ids),
    );
    let mut premises = format!(
        "Validated (P5): `cargo psync check` found the compiled code running the loop plan `{}`: \
each item's prefix runs its statements in order in the body the bounded join runs, the join comes \
before the rest, and each recorded exit is replayed before its item's rest. Premises, not read from \
the compiled code: the join's futures are that body applied to each item in order, and the rest runs \
as written after its marker.\n\nEvery call's effect is decided by the compiler's facts, a declared \
spec or a shipped rule, never a guess. So a statement's effects are its places, and statements \
are not also kept in order as effects (`e`), except one that invokes a macro (its body is not read).\n",
        l.plan
    );
    if cert.item_targets {
        premises.push_str(&match l.check.as_str() {
            "checked at run time" => {
                "\nDistinct items (P3a): the targets marked as the item's own \
are compared at run time, and the loop runs as written when two items share one.\n"
                    .to_string()
            }
            why => format!(
                "\nRelies on P3a, distinct items: two items' targets marked as the item's own are \
different objects{}. A name bound in the loop counts as the item's own, also when it is computed \
from state carried across items.\n",
                why.strip_prefix("assumed distinct")
                    .map(|w| format!(" (not checked at run time{w})"))
                    .unwrap_or_default()
            ),
        });
    }
    if !observed.is_empty() && !strict.is_empty() {
        let shown: Vec<String> = observed
            .iter()
            .map(|p| format!("`{}`", p.join("/")))
            .collect();
        premises.push_str(&format!(
            "\nSafe but for observed state: the places of state measured on purpose ({}) are hidden \
(`{id}_observed`), so their order across items is not kept.\n",
            shown.join(", ")
        ));
    }
    if cert.fission {
        premises.push_str(
            "\nFission: the macro split the loop, and each item's carried part runs for every item \
first, as a plain loop whose exits are replayed at their item's turn. That loop is taken as written \
by the macro; P5 validates the prefetched loop after it, not this one.\n",
        );
    }
    if cert.independent {
        premises.push_str(
            "\nRelies on `#[psync::independent]` (P9): the items are taken not to interfere, which \
waives the checks across items' prefixes and rests (`pp`, `rp`).\n",
        );
    }
    if cert.speculate {
        premises.push_str(
            "\n`#[psync::speculate]`: running later items' prefixes past an exit is harmless.\n",
        );
    }
    // For a loop, a run to its end is this: every started item's prefix ran its statements in
    // order, in that item's own job; then each item had its turn, in order, and its rest started
    // only after its whole prefix.
    premises.push_str(&format!(
        "\n{}\n",
        plan_run.replace(
            "each run of this region to its end must be this plan",
            "each run of this loop to its end must be this plan (each started item's prefix runs its \
statements in order in that item's own job, and each item's turn comes in order, its rest only \
after its whole prefix)"
        )
        .replace("a run of the region", "a run of the loop")
    ));
    let mut fields = format!(
        "  pre := {pre_text}\n  rest := {rest_text}\n  item := {item}\n  own := {own_text}\n"
    );
    if !carried.reads.is_empty() || !carried.writes.is_empty() {
        fields.push_str(&format!("  carried := {carried_text}\n"));
    }
    if !holes.is_empty() {
        let ids: Vec<String> = holes.iter().map(usize::to_string).collect();
        fields.push_str(&format!("  holes := [{}]\n", ids.join(", ")));
    }
    for (flag, on) in [
        ("exits", cert.exits),
        ("speculate", cert.speculate),
        ("carriedExits", cert.carried_exits),
        ("independent", cert.independent),
    ] {
        if on {
            fields.push_str(&format!("  {flag} := true\n"));
        }
    }
    if !cert.dead.is_empty() {
        fields.push_str(&format!("  dead := {dead_text}\n"));
    }
    // The same certificate covers both orders: `LoopRegion.agree` (every prefix first) and
    // `LoopRegion.agree_streamed` (each rest once its own prefix has finished).
    let streamed = if l.plan.ends_with(" streamed par") {
        "Its rests are streamed and the ready ones run together on threads: \
         `ParLoopRegion.agree_par` (`ParRests.lean`) gives the meaning of this certificate for \
         that order, with `rr`, the rests of two items, checked too.\n\n"
    } else if l.plan.ends_with(" streamed") {
        "Its rests are streamed: `LoopRegion.agree_streamed` (`StreamRegion.lean`) gives the \
         meaning of this certificate for that order.\n\n"
    } else {
        ""
    };
    let _ = write!(
        out,
        "\n/-- {title}\n\n{premises}{streamed}-/\ndef {id} : PsyncLoop.LoopCert where\n{fields}"
    );
    // As for a region: the observed places stay in the blocks, and the certificate is checked
    // with them hidden, and also shown to matter (`_strict`) when they do.
    let target = if observed.is_empty() || strict.is_empty() {
        id.to_string()
    } else {
        let _ = write!(
            out,
            "\n/-- The places of `{id}` that hold state measured on purpose. -/\n\
             def {id}_observed : List Place := {}\n",
            interner.places(&observed)
        );
        format!("({id}.hiding {id}_observed)")
    };
    if strict.is_empty() {
        let _ = write!(
            out,
            "\n/-- $$\\mathrm{{{checker}}}(\\mathtt{{{id}}}) = \\mathsf{{true}}$$ -/\n\
             theorem {id}_ok : PsyncLoop.{checker} {id} = true := by decide\n"
        );
        Verdict::Safe
    } else if failing.is_empty() {
        let _ = write!(
            out,
            "\n/-- $$\\mathrm{{{checker}}}(\\mathrm{{hiding}}(\\mathtt{{{id}}})) = \\mathsf{{true}}$$ -/\n\
             theorem {id}_ok : PsyncLoop.{checker} {target} = true := by decide\n\n\
             /-- With the observed state counted, the loop is rejected ({}): the order across items \
             changes that state as sequential code would not. -/\n\
             theorem {id}_strict : PsyncLoop.{checker} {id} = false := by decide\n",
            strict.join(", ")
        );
        Verdict::SafeButObserved
    } else {
        let _ = write!(
            out,
            "\n/-- Rejected: {} fail{}. -/\n\
             theorem {id}_rejected : PsyncLoop.{checker} {target} = false := by decide\n",
            failing.join(", "),
            if failing.len() == 1 { "s" } else { "" }
        );
        if planted {
            Verdict::Unsafe
        } else {
            Verdict::NotCertified(format!(
                "a prefetched loop whose certificate is rejected: {} (P3)",
                failing.join(", ")
            ))
        }
    }
}
