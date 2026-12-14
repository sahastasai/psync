//! Building the dependency graph of a region and generating its concurrent schedule.
//!
//! A *region* is a run of nodes between barriers. Its graph has an edge `u -> v` whenever `v`
//! must wait for `u` ([`depends`]). Nodes with a single predecessor whose predecessor has a single
//! successor are fused into *chains*, so per-item pipelines (`a1 -> b1`, `a2 -> b2`) proceed
//! independently. Chains are then leveled; each level with two or more chains becomes one join of
//! their futures, and the results are bound in program order.

use crate::RegionReport;
use crate::access::{Set, conflict};
use crate::classify::{HINTS, Node, is_psync_attr};
use crate::exits::{ExitRewriter, Slots};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident, quote};
use std::collections::HashMap;
use syn::{Stmt, visit_mut::VisitMut};

/// Why `b` (later in the program) must wait for `a` (earlier), if it must.
pub(crate) fn depends(a: &Node, b: &Node) -> Option<String> {
    let names = |n: &Node| -> Set { n.defs.iter().map(|(i, _)| i.to_string()).collect() };
    let (a_defs, b_defs) = (names(a), names(b));
    // Data flow: `b` reads a binding `a` creates.
    if let Some(x) = a_defs.intersection(&b.acc.uses).next() {
        return Some(format!("reads `{x}`"));
    }
    // Shadowing: both bind the name, or `b` rebinds a name `a` still reads.
    if let Some(x) = a_defs.intersection(&b_defs).next() {
        return Some(format!("rebinds `{x}`"));
    }
    if let Some(x) = a.acc.uses.intersection(&b_defs).next() {
        return Some(format!("shadows `{x}`"));
    }
    // Conflicting accesses to the same place.
    let b_all: Set = b.acc.rpaths.union(&b.acc.wpaths).cloned().collect();
    if let Some(x) =
        conflict(&a.acc.wpaths, &b_all).or_else(|| conflict(&b.acc.wpaths, &a.acc.rpaths))
    {
        return Some(format!("writes `{x}`"));
    }
    // ANCHOR: hint_edges
    // Effects on the same file, service or other outside resource keep their order. Under
    // `consistency = strict`, also those declared independent: the declaration is about the
    // function, and another client may still see the order.
    let strict = |n: &Node| {
        n.effects
            .iter()
            .any(|e| e.shared == crate::effects::Shared::Strict)
    };
    if (!(a.independent || b.independent) || strict(a) && strict(b))
        && let Some(why) = crate::effects::conflicts(&a.effects, &b.effects)
    {
        return Some(why);
    }
    // A write is not performed before an earlier statement that may leave: sequential code
    // would not have performed it at all.
    if (a.exits || a.panics)
        && !b.speculate
        && let Some(w) = b.effects.iter().find(|e| e.real_write())
    {
        // The call's name; where the effect came from is said with the effect itself.
        let op = w.op.strip_suffix(", per the compiler").unwrap_or(&w.op);
        return Some(format!("may exit before `{op}` runs"));
    }
    // Nor is an ordinary statement that may change something: psync cannot see what it changes,
    // and memory outside the function (`audit.push(id)` on a `&mut` parameter, a global, standard
    // output) outlives the exit just as a file does.
    if (a.exits || a.panics) && b.may_write() && !b.speculate {
        let op = b.label.trim_end_matches(';').trim_end();
        return Some(format!("may exit before `{op}` runs"));
    }
    // ANCHOR_END: hint_edges
    // A move and another use of the same value: they cannot overlap (the borrow checker rejects
    // it). Passing a name whole to a call may move it; whether its type is `Copy` is not known
    // from the tokens, so two such statements keep their order. Two moves need no edge: of a value
    // that is not `Copy` they would not compile in sequence either.
    for (m, o) in [(a, b), (b, a)] {
        if let Some(x) = m.acc.moves().find(|x| o.acc.uses_otherwise(x)) {
            return Some(format!("moves `{x}`"));
        }
    }
    // Ordinary statements keep their order relative to each other. A binding or await may still
    // run ahead of one that might leave the block: that is the speculation the attribute allows,
    // and the exit is still performed in program order.
    if a.effect && b.effect {
        return Some("effect order".into());
    }
    None
}

/// Whether `v` binds a name whose initializer may borrow a binding of `members` (`&x`, `&mut x`,
/// or a method call on `x`): handed back from one chain, both would leave the chain's block
/// together, the borrow with the value it borrows (E0515). Conservative: the tokens do not say
/// whether a method's result borrows its receiver. An awaited initializer (`get(&key).await?`,
/// the pipeline chains exist for) is not counted: its value is a call's output, which borrows
/// its argument only if the callee's signature says so, and then rustc rejects the code.
fn borrows_from<'a>(v: &Node, members: impl Iterator<Item = &'a Node>) -> bool {
    use proc_macro2::TokenTree;
    let Stmt::Local(syn::Local {
        init: Some(init), ..
    }) = &v.stmt
    else {
        return false;
    };
    if v.awaits {
        return false;
    }
    let bound: Set = members
        .flat_map(|m| m.defs.iter().map(|(d, _)| d.to_string()))
        .collect();
    if bound.is_empty() {
        return false;
    }
    fn walk(ts: TokenStream, bound: &Set) -> bool {
        let tts: Vec<TokenTree> = ts.into_iter().collect();
        tts.iter().enumerate().any(|(i, tt)| match tt {
            TokenTree::Group(g) => walk(g.stream(), bound),
            TokenTree::Ident(x) if bound.contains(&x.to_string()) => {
                let amp = |k: usize| matches!(tts.get(k), Some(TokenTree::Punct(p)) if p.as_char() == '&');
                let after_amp = i >= 1 && amp(i - 1)
                    || i >= 2
                        && amp(i - 2)
                        && matches!(&tts[i - 1], TokenTree::Ident(m) if m == "mut");
                let receiver = matches!(tts.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '.')
                    && matches!(tts.get(i + 2), Some(TokenTree::Ident(_)))
                    && matches!(tts.get(i + 3), Some(TokenTree::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis);
                after_amp || receiver
            }
            _ => false,
        })
    }
    walk(init.expr.to_token_stream(), &bound)
}

/// The schedule of one region.
pub(crate) struct Plan {
    /// Fused chains: node indices in program order.
    pub chains: Vec<Vec<usize>>,
    /// Chain indices that run concurrently, level by level.
    pub levels: Vec<Vec<usize>>,
    /// Per chain, the level after which its exits are replayed and its bindings handed back: its
    /// own level, or later when a statement before one of its exits runs in a later level.
    pub release: Vec<usize>,
    pub report: RegionReport,
}

/// Build the graph, fuse chains and level them.
pub(crate) fn plan(nodes: &[Node]) -> Plan {
    let n = nodes.len();
    let mut preds = vec![Vec::new(); n];
    let mut succs = vec![Vec::new(); n];
    let mut edges = Vec::new();
    for j in 0..n {
        for i in 0..j {
            if let Some(why) = depends(&nodes[i], &nodes[j]) {
                preds[j].push(i);
                succs[i].push(j);
                edges.push((i, j, why));
            }
        }
    }
    // Fuse `u -> v` when every edge into `v` comes from the chain that ends in `u` (members of a
    // chain run in order, so `u` running means they all have), and either that is the only way
    // out of `u`, or `u` does not wait and everything else after `u` waits for `v` anyway
    // (`let key = ..;` read by a request and by what uses its response): fusing then delays
    // nothing.
    let mut chain_of = vec![usize::MAX; n];
    let mut chains: Vec<Vec<usize>> = Vec::new();
    for v in 0..n {
        if let Some(&u) = preds[v].iter().max()
            && chains[chain_of[u]].last() == Some(&u)
            && !borrows_from(&nodes[v], chains[chain_of[u]].iter().map(|&m| &nodes[m]))
            && preds[v].iter().all(|p| chain_of[*p] == chain_of[u])
            && (succs[u].len() == 1
                || !nodes[u].awaits && {
                    let after_v = reachable(&succs, v);
                    succs[u].iter().all(|w| *w == v || after_v[*w])
                })
        {
            let c = chain_of[u];
            chains[c].push(v);
            chain_of[v] = c;
        } else {
            chain_of[v] = chains.len();
            chains.push(vec![v]);
        }
    }
    // A chain's level is one past the release of the deepest chain it waits for. A chain's exits
    // are replayed only once every statement before them in program order has run, as sequential
    // code would run those first (and an exit of theirs would win). Until then the chain's
    // bindings are not handed back, so what waits for it starts after its release. Chains are in
    // topological order (only a chain's first member has edges from other chains), and levels
    // only grow, so this settles.
    let mut level = vec![0usize; chains.len()];
    let mut release = vec![0usize; chains.len()];
    // A chain that neither waits nor leaves gains nothing from a join: it runs to completion on
    // its first poll. In a level with other chains it runs first, as written, in a level of its
    // own (one of the orders the join allows: it is independent of them), and what waits for it
    // may join the rest. A chain that may exit or panic stays in the join, which replays its exit
    // only after the statements before it.
    let solo = |c: usize| {
        chains[c].iter().all(|&v| {
            let n = &nodes[v];
            !(n.awaits || n.blocks || n.exits || n.panics)
        })
    };
    loop {
        loop {
            let mut changed = false;
            for (c, members) in chains.iter().enumerate() {
                let mut l = level[c];
                for &v in members {
                    for &p in &preds[v] {
                        if chain_of[p] != c {
                            l = l.max(release[chain_of[p]] + 1);
                        }
                    }
                }
                changed |= l != level[c];
                level[c] = l;
            }
            for (c, members) in chains.iter().enumerate() {
                let mut r = level[c];
                for &v in members.iter().filter(|&&v| nodes[v].exits) {
                    for u in 0..v {
                        r = r.max(level[chain_of[u]]);
                    }
                }
                changed |= r != release[c];
                release[c] = r;
            }
            if !changed {
                break;
            }
        }
        let depth = level.iter().max().map_or(0, |m| m + 1);
        let mut renumbered = vec![0usize; chains.len()];
        let (mut next, mut split) = (0, false);
        for l in 0..depth {
            let members: Vec<usize> = (0..chains.len()).filter(|c| level[*c] == l).collect();
            let (alone, rest): (Vec<usize>, Vec<usize>) = if members.len() >= 2 {
                members.iter().partition(|c| solo(**c))
            } else {
                (Vec::new(), members)
            };
            split |= !alone.is_empty();
            for c in alone {
                renumbered[c] = next;
                next += 1;
            }
            if !rest.is_empty() {
                for c in rest {
                    renumbered[c] = next;
                }
                next += 1;
            }
        }
        if !split {
            break;
        }
        level = renumbered;
        release.clone_from(&level);
    }
    let depth = level.iter().max().map_or(0, |m| m + 1);
    let levels: Vec<Vec<usize>> = (0..depth)
        .map(|l| (0..chains.len()).filter(|c| level[*c] == l).collect())
        .collect();
    let mut relies = Vec::new();
    for level in &levels {
        for (i, a) in level.iter().enumerate() {
            for b in &level[i + 1..] {
                for (&x, &y) in chains[*a]
                    .iter()
                    .flat_map(|x| chains[*b].iter().map(move |y| (x, y)))
                {
                    crate::effects::relies(&nodes[x].effects, &nodes[y].effects, &mut relies);
                }
            }
        }
    }
    let report = RegionReport {
        relies,
        nodes: nodes.iter().map(crate::NodeReport::from).collect(),
        unclassified: nodes
            .iter()
            .flat_map(|n| n.unclassified.iter().map(move |u| (n.line, u.clone())))
            .collect(),
        guessed: nodes
            .iter()
            .flat_map(|n| n.guessed.iter().map(move |u| (n.line, u.clone())))
            .collect(),
        edges,
        chains: chains.clone(),
        levels: levels.clone(),
        changed: levels.iter().any(|l| l.len() > 1),
        cert: cert_nodes(nodes),
        runtime_checks: 0,
        // Set once the gates are known (`plan_text`).
        plan: String::new(),
    };
    Plan {
        chains,
        levels,
        release,
        report,
    }
}

/// Each node's places, for the region's certificate: one place per reason `depends` can give,
/// so that two nodes have no edge only if neither writes a place the other touches (the checker
/// in `verify/Cert.lean` may be stricter than `depends`, never more lenient).
pub(crate) fn cert_nodes(nodes: &[Node]) -> Vec<crate::CertNode> {
    let one = |ns: &str, rest: &[&str]| -> Vec<String> {
        std::iter::once(ns)
            .chain(rest.iter().copied())
            .map(str::to_string)
            .collect()
    };
    let path = |p: &str| -> Vec<String> {
        std::iter::once("p")
            .chain(p.split('.'))
            .map(str::to_string)
            .collect()
    };
    nodes
        .iter()
        .enumerate()
        .map(|(j, n)| {
            let mut c = crate::CertNode::default();
            for (d, _) in &n.defs {
                c.writes.push(one("n", &[&d.to_string()]));
            }
            for u in &n.acc.uses {
                c.reads.push(one("n", &[u]));
            }
            for p in &n.acc.rpaths {
                c.reads.push(path(p));
            }
            for p in &n.acc.wpaths {
                c.writes.push(path(p));
            }
            // ANCHOR: hint_footprint
            for e in &n.effects {
                // `independent` statements commute on the outside world, unless strict
                // (as in `depends`); hidden state is listed either way.
                if n.independent
                    && !matches!(e.domain, crate::effects::Domain::State(_))
                    && e.shared != crate::effects::Shared::Strict
                {
                    continue;
                }
                if e.writes() {
                    c.writes.push(e.place());
                } else {
                    c.reads.push(e.place());
                }
                c.reads.extend(e.extra_reads());
                if e.observed() {
                    c.observed.push(e.place());
                }
            }
            if n.exits || n.panics {
                c.writes.push(one("x", &[&j.to_string()]));
            }
            if !n.speculate && (n.may_write() || n.effects.iter().any(|e| e.real_write())) {
                for (i, m) in nodes[..j].iter().enumerate() {
                    if m.exits || m.panics {
                        c.reads.push(one("x", &[&i.to_string()]));
                    }
                }
            }
            // ANCHOR_END: hint_footprint
            if n.effect {
                c.writes.push(one("e", &[]));
            }
            c
        })
        .collect()
}

/// The nodes that (transitively) depend on `from`; nodes are in program order, so edges go forward.
fn reachable(succs: &[Vec<usize>], from: usize) -> Vec<bool> {
    let mut seen = vec![false; succs.len()];
    for v in from..succs.len() {
        if v == from || seen[v] {
            for &w in &succs[v] {
                seen[w] = true;
            }
        }
    }
    seen
}

/// Generated code for one chain.
pub(crate) struct ChainCode {
    /// The chain's body: evaluates to `(slots..., Option<(bindings...)>)`.
    pub body: TokenStream,
    /// Exit slots per member, in program order.
    pub slots: Vec<Slots>,
    /// Bindings handed back to the enclosing scope, with their `mut` flag.
    pub bindings: Vec<(Ident, bool)>,
}

impl ChainCode {
    /// All slot variables, matching the order of the body's result tuple.
    pub fn slot_idents(&self) -> Vec<Ident> {
        self.slots.iter().flat_map(Slots::idents).collect()
    }
    /// `(mut a, b,)`: the pattern that rebinds the handed-back values.
    pub fn binding_pattern(&self) -> TokenStream {
        let pats = self
            .bindings
            .iter()
            .map(|(id, m)| if *m { quote!(mut #id) } else { quote!(#id) });
        quote!((#(#pats,)*))
    }
}

/// Generate a chain body: the members' statements in order, with early exits recorded instead of
/// taken. `needed` lists names used after the chain; `extra` adds bindings defined outside the
/// members (a loop's pattern) that should be handed back too.
pub(crate) fn chain_code(
    krate: &TokenStream,
    fresh: &std::collections::BTreeMap<String, (Ident, TokenStream)>,
    members: &[&Node],
    needed: &Set,
    k: usize,
    extra: &[(Ident, bool)],
) -> ChainCode {
    chain_code_with(krate, fresh, members, needed, k, extra, None, None)
}

/// [`chain_code`], optionally storing the index of the member about to run in the atomic
/// `progress` (a caught panic is replayed at the member that raised it), and putting each
/// member's `stmt_at` marker (`marks`, one per member) before it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chain_code_with(
    krate: &TokenStream,
    fresh: &std::collections::BTreeMap<String, (Ident, TokenStream)>,
    members: &[&Node],
    needed: &Set,
    k: usize,
    extra: &[(Ident, bool)],
    progress: Option<&Ident>,
    marks: Option<&[TokenStream]>,
) -> ChainCode {
    chain_code_from(krate, fresh, members, needed, k, extra, progress, marks, 0)
}

/// [`chain_code_with`] for the members of a chain from its member `first` on: the tail of a
/// chain split at its last await. Slot names and progress count members from the chain's start.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chain_code_from(
    krate: &TokenStream,
    fresh: &std::collections::BTreeMap<String, (Ident, TokenStream)>,
    members: &[&Node],
    needed: &Set,
    k: usize,
    extra: &[(Ident, bool)],
    progress: Option<&Ident>,
    marks: Option<&[TokenStream]>,
    first: usize,
) -> ChainCode {
    let label = syn::Lifetime::new(&format!("'__psync_chain{k}"), Span::call_site());
    // Bindings are only mutated after the chain hands them back, so `mut` is dropped inside the
    // chain unless the chain itself writes them (the handed-back binding keeps it).
    let written: Set = members
        .iter()
        .flat_map(|n| n.acc.writes.iter().cloned())
        .collect();
    let mut stmts = Vec::new();
    let mut slots = Vec::new();
    for (local, node) in members.iter().enumerate() {
        let m = first + local;
        let mut stmt = node.stmt.clone();
        StripHints.visit_stmt_mut(&mut stmt);
        if let Stmt::Local(l) = &mut stmt {
            DropMut(&written).visit_pat_mut(&mut l.pat);
        }
        let mut rewriter = ExitRewriter::new(&label, format!("{k}_{m}"), krate);
        rewriter.visit_stmt_mut(&mut stmt);
        // A loop body may end in `api.put(x).await` with no `;` (its value is `()`). In a chain the
        // member is followed by more code, so it needs one.
        if let Stmt::Expr(e, semi @ None) = &mut stmt
            && !matches!(
                e,
                syn::Expr::If(_)
                    | syn::Expr::Match(_)
                    | syn::Expr::Block(_)
                    | syn::Expr::ForLoop(_)
                    | syn::Expr::While(_)
                    | syn::Expr::Loop(_)
                    | syn::Expr::Unsafe(_)
            )
        {
            *semi = Some(Default::default());
        }
        if let Some(p) = progress {
            let m = proc_macro2::Literal::usize_unsuffixed(m);
            stmts.push(quote!(#p.store(#m, ::core::sync::atomic::Ordering::Relaxed);));
        }
        if let Some(marks) = marks {
            stmts.push(marks[local].clone());
        }
        stmts.push(stmt.into_token_stream());
        slots.push(rewriter.slots);
    }
    // The last binding of each name wins, as shadowing does in the original.
    let mut bindings: Vec<(Ident, bool)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (id, m) in extra
        .iter()
        .cloned()
        .chain(members.iter().flat_map(|n| n.defs.iter().cloned()))
    {
        let name = id.to_string();
        if !needed.contains(&name) {
            continue;
        }
        match seen.get(&name) {
            Some(&at) => bindings[at] = (id, m),
            None => {
                seen.insert(name, bindings.len());
                bindings.push((id, m));
            }
        }
    }
    let names: Vec<&Ident> = bindings.iter().map(|(i, _)| i).collect();
    let slot_idents: Vec<Ident> = slots.iter().flat_map(Slots::idents).collect();
    // Each chain makes its own copy of the `#[psync::fresh]` bindings it uses.
    // The binding reuses the original identifier so macro hygiene resolves uses to it.
    let fresh_lets = fresh
        .iter()
        .filter(|(name, _)| members.iter().any(|n| n.acc.uses.contains(*name)))
        .map(|(_, (id, init))| quote!(let #id = #init;));
    let body = quote! {
        #(#fresh_lets)*
        #(let mut #slot_idents = ::core::option::Option::None;)*
        #[allow(unused_labels, unreachable_code, clippy::let_unit_value)]
        let __psync_out = #label: {
            #(#stmts)*
            ::core::option::Option::Some((#(#names,)*))
        };
        (#(#slot_idents,)* __psync_out)
    };
    ChainCode {
        body,
        slots,
        bindings,
    }
}

/// The plan a region's code was generated from, as `const __PSYNC_PLAN_<region>: &str`, for
/// `cargo psync check` to compare with the schedule it recovers from the compiled code. Levels
/// are separated by `;`, a level's chains by `|`, a chain's statements (their positions in the
/// block) by `,`. After ` gates `, each gate as `waits<on:pairs`, chains named by their first
/// statement.
fn plan_const(
    region: usize,
    plan: &Plan,
    positions: &[usize],
    gates: &[crate::gates::Gate],
) -> Stmt {
    let text = plan_text(plan, positions, gates);
    let name = format_ident!("__PSYNC_PLAN_{}", region);
    syn::parse_quote! {
        #[allow(dead_code, non_upper_case_globals)]
        const #name: &str = #text;
    }
}

/// The plan as the build carries it: levels `;`, chains `|`, statement positions `,`, then
/// ` gates ` and `waits<on:pairs` per gate, each chain named by its first statement.
pub(crate) fn plan_text(plan: &Plan, positions: &[usize], gates: &[crate::gates::Gate]) -> String {
    let chain = |c: usize| {
        plan.chains[c]
            .iter()
            .map(|&v| positions[v].to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let levels = plan
        .levels
        .iter()
        .map(|l| l.iter().map(|&c| chain(c)).collect::<Vec<_>>().join("|"))
        .collect::<Vec<_>>()
        .join(";");
    let gates = gates
        .iter()
        .map(|g| {
            format!(
                "{}<{}:{}",
                positions[plan.chains[g.waits][0]], positions[plan.chains[g.on][0]], g.pairs
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{levels} gates {gates}")
}

/// For each chain of `level` (level number `l`), the chains of the level that may **cut** it: once
/// one of them has exited or panicked, the join drops the chain instead of awaiting it.
///
/// A chain `c` can be cut by a chain `i` when
/// - every statement of `c` comes after every statement of `i` in the program, so sequential
///   code, leaving at `i`'s exit, never runs any of `c`;
/// - `i` may exit (or panic on purpose), and its exits are replayed right after this join
///   (`release[i] == l`), so the function leaves before anything reads `c`'s output;
/// - `c` only reads: no write, no call psync could not classify, nothing blocking. Dropping a read
///   halfway is harmless; a write is always run to its end, as written.
///
/// Synchronous jobs are never cut: a job runs to its end on its thread.
pub(crate) fn cuts(
    level: &[usize],
    l: usize,
    plan: &Plan,
    nodes: &[Node],
    positions: &[usize],
    sync: bool,
) -> std::collections::BTreeMap<usize, Vec<usize>> {
    let span = |c: usize| {
        let p = plan.chains[c].iter().map(|&v| positions[v]);
        (p.clone().min().unwrap_or(0), p.max().unwrap_or(0))
    };
    let reads_only = |c: usize| {
        plan.chains[c].iter().all(|&v| {
            let n = &nodes[v];
            !n.blocks && n.unclassified.is_empty() && n.effects.iter().all(|e| !e.writes())
        })
    };
    let exits = |i: usize| {
        plan.chains[i]
            .iter()
            .any(|&v| nodes[v].exits || nodes[v].panics)
    };
    level
        .iter()
        .map(|&c| {
            let by = if sync || !reads_only(c) {
                Vec::new()
            } else {
                level
                    .iter()
                    .copied()
                    .filter(|&i| {
                        i != c && plan.release[i] == l && exits(i) && span(i).1 < span(c).0
                    })
                    .collect()
            };
            (c, by)
        })
        .collect()
}

/// Generate a region's statements from its plan. `positions` are the nodes' statement indices
/// in the block and `mentions` what each statement of the block mentions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit(
    sync: bool,
    krate: &TokenStream,
    fresh: &std::collections::BTreeMap<String, (Ident, TokenStream)>,
    nodes: Vec<Node>,
    plan: &Plan,
    positions: &[usize],
    mentions: &[Set],
    ids: &mut usize,
    gates: &[crate::gates::Gate],
    function: &str,
) -> Vec<Stmt> {
    let mut out = Vec::new();
    // Exit replays and bindings deferred to a later level: (level, position, tokens).
    let mut late_reraises: Vec<(usize, usize, TokenStream)> = Vec::new();
    let mut late_binds: Vec<(usize, TokenStream)> = Vec::new();
    // Chains are numbered across the region, so a deferred chain's slots are not shadowed.
    let mut chain_no = 0usize;
    // The region's number, for its `stmt_at` markers and its embedded plan: the id its first join
    // will take. A region psync changed has at least one join, so no other region takes it.
    let region = *ids + 1;
    // The region's site: its plan, as a `static` the `trace` feature tells regions apart by.
    let site = format_ident!("__PSYNC_SITE_{}", region);
    let mark = |v: usize| -> TokenStream {
        let (r, p) = (
            proc_macro2::Literal::usize_unsuffixed(region),
            proc_macro2::Literal::usize_unsuffixed(positions[v]),
        );
        quote!(#krate::__private::stmt_at::<#r, #p>(&#site);)
    };
    out.push(plan_const(region, plan, positions, gates));
    let plan_name = format_ident!("__PSYNC_PLAN_{}", region);
    out.push(syn::parse_quote! {
        #[allow(non_upper_case_globals)]
        static #site: #krate::__private::Site =
            #krate::__private::Site(#plan_name, ::core::file!(), ::core::line!(), #function);
    });
    out.push(syn::parse_quote!(#krate::__private::region_at(&#site);));
    for (l, level) in plan.levels.iter().enumerate() {
        let mut reraises: Vec<(usize, TokenStream)> = Vec::new();
        let mut binds = Vec::new();
        for (at, pos, r) in std::mem::take(&mut late_reraises) {
            if at == l {
                reraises.push((pos, r))
            } else {
                late_reraises.push((at, pos, r))
            }
        }
        for (at, b) in std::mem::take(&mut late_binds) {
            if at == l {
                binds.push(b)
            } else {
                late_binds.push((at, b))
            }
        }
        // A level with one chain runs exactly as written.
        if let [only] = level[..]
            && plan.release[only] == l
        {
            for &v in &plan.chains[only] {
                out.push(syn::parse2(mark(v)).expect("psync::graph generated an invalid marker"));
                out.push(nodes[v].stmt.clone());
            }
            reraises.sort_by_key(|(p, _)| *p);
            let (r, b) = (reraises.into_iter().map(|(_, r)| r), binds);
            let block: syn::Block = syn::parse2(quote!({ #(#r)* #(#b)* }))
                .expect("psync::graph generated an invalid level");
            out.extend(block.stmts);
            continue;
        }
        let mut futures = Vec::new();
        let mut takes = Vec::new();
        let cuts = cuts(level, l, plan, &nodes, positions, sync);
        // Each chain's output, as the join takes it.
        let mut outputs = Vec::new();
        let mut tailed_level = false;
        // Whether each chain of the level is split into a head and a tail (a `Tailed`).
        let mut tailed = Vec::new();
        *ids += 1;
        let level_id = proc_macro2::Literal::usize_unsuffixed(*ids);
        let gate_of = |c: usize| format_ident!("__psync_gate{}_{}", *ids, c);
        for &c in level {
            if gates.iter().any(|g| g.on == c) {
                let g = gate_of(c);
                if sync {
                    futures.push(quote!(let #g = #krate::__private::SyncGate::new();));
                } else {
                    futures.push(quote!(let #g = #krate::__private::Gate::new();));
                }
            }
        }
        for (k, &c) in level.iter().enumerate() {
            let members: Vec<&Node> = plan.chains[c].iter().map(|&v| &nodes[v]).collect();
            let chain_positions: Vec<usize> =
                plan.chains[c].iter().map(|&v| positions[v]).collect();
            // Bindings needed later: mentioned by any later statement outside this chain.
            let needed: Set = mentions
                .iter()
                .enumerate()
                .filter(|(i, _)| *i > chain_positions[0] && !chain_positions.contains(i))
                .flat_map(|(_, m)| m.iter().cloned())
                .collect();
            let progress = format_ident!("__psync_at{}", chain_no);
            let marks: Vec<TokenStream> = plan.chains[c].iter().map(|&v| mark(v)).collect();
            // Phase II in async code: a chain whose members after its last await include one
            // marked `#[psync::par]` is split there. Its tail runs on a thread, beside the tails
            // of other chains whose heads finish in the same poll (`poll_tailed`). Not for a
            // chain with a gate (its opener must outlive the tail) or one whose tail uses a
            // `#[psync::fresh]` binding (the tail would make a second copy).
            let split =
                (!sync && level.len() > 1 && !gates.iter().any(|g| g.on == c || g.waits == c))
                    .then(|| {
                        members
                            .iter()
                            .rposition(|n| n.awaits && !n.par)
                            .map_or(0, |i| i + 1)
                    })
                    .filter(|&h| {
                        members[h..].iter().any(|n| n.par)
                            && !fresh
                                .keys()
                                .any(|f| members[h..].iter().any(|n| n.acc.uses.contains(f)))
                    });
            let mut tail_code = None;
            let code = match split {
                None => chain_code_with(
                    krate,
                    fresh,
                    &members,
                    &needed,
                    chain_no,
                    &[],
                    Some(&progress),
                    Some(&marks),
                ),
                Some(h) => {
                    // The head hands the tail what the tail mentions, and what is needed later.
                    let mut head_needed = needed.clone();
                    for &p in &chain_positions[h..] {
                        head_needed.extend(mentions[p].iter().cloned());
                    }
                    let head = chain_code_with(
                        krate,
                        fresh,
                        &members[..h],
                        &head_needed,
                        chain_no,
                        &[],
                        Some(&progress),
                        Some(&marks[..h]),
                    );
                    let tail = chain_code_from(
                        krate,
                        fresh,
                        &members[h..],
                        &needed,
                        chain_no,
                        &head.bindings,
                        Some(&progress),
                        Some(&marks[h..]),
                        h,
                    );
                    tail_code = Some((
                        head.slot_idents(),
                        tail.slot_idents(),
                        head.binding_pattern(),
                        tail.body,
                    ));
                    ChainCode {
                        body: head.body,
                        slots: head.slots.into_iter().chain(tail.slots).collect(),
                        bindings: tail.bindings,
                    }
                }
            };
            tailed_level |= tail_code.is_some();
            tailed.push(tail_code.is_some());
            let (f, out_k) = (
                format_ident!("__psync_f{}", k),
                format_ident!("__psync_out{}", chain_no),
            );
            let panic = format_ident!("__psync_panic{}", chain_no);
            chain_no += 1;
            let at = plan.release[c];
            let body = &code.body;
            // `maybe_done_at` is `maybe_done` plus what the analysis assumed, as const generics,
            // for `cargo psync check` to verify against the compiled callees.
            let order = proc_macro2::Literal::usize_unsuffixed(chain_positions[0]);
            let last = proc_macro2::Literal::usize_unsuffixed(*chain_positions.last().unwrap());
            let exits = members.iter().any(|n| n.exits);
            // Where the chain's first early exit is, in program order (0 when it has none).
            let exit_at = proc_macro2::Literal::usize_unsuffixed(
                members
                    .iter()
                    .zip(&chain_positions)
                    .find(|(n, _)| n.exits)
                    .map_or(0, |(_, p)| *p),
            );
            let spec = members.iter().any(|n| n.speculate);
            let indep = members.iter().any(|n| n.independent);
            let slot_idents = code.slot_idents();
            let f_k = format_ident!("__psync_f{}", k);
            outputs.push(if cuts[&c].is_empty() {
                quote!(#f_k.take_caught())
            } else {
                // A cut chain's output: every slot empty, as `cut_checks` below explains.
                let nones = slot_idents
                    .iter()
                    .map(|_| quote!(::core::option::Option::None));
                quote!(#f_k.take_caught_or(|| (#(#nones,)* ::core::option::Option::None)))
            });
            let taken = format_ident!("__psync_taken{}", k);
            // Gated: wait for an earlier chain whose targets turned out to overlap this one's,
            // and let later chains waiting for this one go when it ends.
            // `gated_by::<ORDER, PAIRS>()` names the chain waited on (by its first statement) for
            // `cargo psync check`, which then knows the pair's targets are compared, and how many
            // pairs the condition compares (at least one; check trusts no marker with zero).
            let waits: Vec<TokenStream> = gates
                .iter()
                .filter(|g| g.waits == c)
                .map(|g| {
                    let (gate, cond) = (gate_of(g.on), &g.cond);
                    let pairs = proc_macro2::Literal::usize_unsuffixed(g.pairs.get());
                    let on =
                        proc_macro2::Literal::usize_unsuffixed(positions[plan.chains[g.on][0]]);
                    let wait = if sync {
                        quote!(#gate.wait();)
                    } else {
                        quote!(#gate.wait().await;)
                    };
                    quote! {
                        #krate::__private::gated_by::<#on, #pairs>();
                        if #cond { #wait }
                    }
                })
                .collect();
            let opens = gates.iter().any(|g| g.on == c);
            if sync {
                // A job: the chain as a closure, run once, its panic caught with the member
                // that raised it. A gate it opens is opened by a guard, so a panic opens it too.
                let opener = opens.then(|| {
                    let gate = gate_of(c);
                    quote!(let __psync_opener = #gate.opener();)
                });
                futures.push(quote!(let mut #f = ::core::option::Option::Some(
                    #krate::__private::job_at::<#level_id, #order, #last, #exits, #exit_at, #spec, #indep, _>(|| {
                        #(#waits)*
                        #opener
                        #body
                    })
                );));
                let nones = slot_idents
                    .iter()
                    .map(|_| quote!(::core::option::Option::None));
                takes.push(quote! {
                    let mut #panic = ::core::option::Option::None;
                    let (#(#slot_idents,)* #out_k) = match #taken {
                        (::core::result::Result::Ok(v), _) => v,
                        (::core::result::Result::Err(p), at) => {
                            #panic = ::core::option::Option::Some((at, p));
                            (#(#nones,)* ::core::option::Option::None)
                        }
                    };
                });
            } else {
                // A gate is opened by a guard, so a chain that panics (caught by the join) opens
                // it too.
                let opener = opens.then(|| {
                    let gate = gate_of(c);
                    quote!(let __psync_opener = #gate.opener();)
                });
                let body = quote! {
                    #(#waits)*
                    #opener
                    #body
                };
                let head = quote!(#krate::__private::maybe_done_at::<#level_id, #order, #last, #exits, #exit_at, #spec, #indep, _>(async { #body }));
                match &tail_code {
                    None => futures.push(quote!(let mut #f = #head;)),
                    Some((hs, ts, pattern, tail_body)) => {
                        let nones = ts.iter().map(|_| quote!(::core::option::Option::None));
                        futures.push(quote! {
                            let mut #f = #krate::__private::tailed(#head, |(#(#hs,)* __psync_head)| {
                                match __psync_head {
                                    #[allow(unused_mut)]
                                    ::core::option::Option::Some(#pattern) => {
                                        let (#(#ts,)* __psync_out) = { #tail_body };
                                        (#(#hs,)* #(#ts,)* __psync_out)
                                    }
                                    ::core::option::Option::None => {
                                        (#(#hs,)* #(#nones,)* ::core::option::Option::None)
                                    }
                                }
                            }, {
                                // This chain's tail's recent run times: threads only when they
                                // save more than they cost.
                                static __PSYNC_COST: #krate::__private::TailCost =
                                    #krate::__private::TailCost::new();
                                &__PSYNC_COST
                            });
                        });
                    }
                }
                let nones = slot_idents
                    .iter()
                    .map(|_| quote!(::core::option::Option::None));
                takes.push(quote! {
                    let mut #panic = ::core::option::Option::None;
                    let (#(#slot_idents,)* #out_k) = match #taken {
                        (::core::result::Result::Ok(v), _) => v,
                        #[allow(unreachable_patterns)]
                        (::core::result::Result::Err(p), at) => {
                            #panic = ::core::option::Option::Some((at, p));
                            (#(#nones,)* ::core::option::Option::None)
                        }
                    };
                });
            }
            // A panic is replayed like an exit, at the member that raised it.
            let panic_at = |m: usize| {
                let m = proc_macro2::Literal::usize_unsuffixed(m);
                quote! {
                    if ::core::matches!(&#panic, ::core::option::Option::Some((#m, _))) {
                        #krate::__private::resume(#panic.take().unwrap().1);
                    }
                }
            };
            let pattern = code.binding_pattern();
            let bind = quote!(#[allow(unused_mut)] let #pattern = #out_k.unwrap(););
            for (m, (slots, pos)) in code.slots.iter().zip(chain_positions).enumerate() {
                let mut r = TokenStream::new();
                r.extend(panic_at(m));
                r.extend(slots.reraise(krate, Some((region, pos))));
                if at == l {
                    reraises.push((pos, r));
                } else {
                    late_reraises.push((at, pos, r));
                }
            }
            if at == l {
                binds.push(bind);
            } else {
                late_binds.push((at, bind));
            }
        }
        // Exits are performed in program order, so the first one sequential code would hit wins.
        reraises.sort_by_key(|(p, _)| *p);
        let reraises = reraises.into_iter().map(|(_, r)| r);
        let fs = (0..level.len()).map(|k| format_ident!("__psync_f{}", k));
        let done: Vec<Ident> = (0..level.len())
            .map(|k| format_ident!("__psync_done{}", k))
            .collect();
        let fs: Vec<Ident> = fs.collect();
        let taken = (0..level.len()).map(|k| format_ident!("__psync_taken{}", k));
        // A chain the join may cut: dropped once a chain before it has exited, its output then
        // every slot empty.
        let cut_checks: Vec<(TokenStream, TokenStream)> = level
            .iter()
            .enumerate()
            .filter(|(_, c)| !cuts[c].is_empty())
            .map(|(k, c)| {
                let exited: Vec<TokenStream> = cuts[c]
                    .iter()
                    .map(|i| {
                        let pos = level.iter().position(|x| x == i).unwrap();
                        let fi = &fs[pos];
                        if tailed[pos] {
                            // A split chain exited if its tail (or its head) ended in an exit, or
                            // either panicked.
                            quote! {
                                ::core::matches!(
                                    #fi.result(),
                                    ::core::option::Option::Some(
                                        ::core::result::Result::Err(_)
                                            | ::core::result::Result::Ok((.., ::core::option::Option::None))
                                    )
                                )
                            }
                        } else {
                            quote! {
                                ::core::matches!(
                                    &#fi,
                                    #krate::__private::MaybeDone::Panicked(_)
                                        | #krate::__private::MaybeDone::Done((.., ::core::option::Option::None))
                                )
                            }
                        }
                    })
                    .collect();
                let (f, d) = (&fs[k], &done[k]);
                (
                    quote! {
                        if !#d && (false #(|| #exited)*) {
                            #f.cut();
                            #d = true;
                        }
                    },
                    quote! {
                        if !#krate::__private::TailBranch::finished(&#f) && (false #(|| #exited)*) {
                            #f.cut();
                        }
                    },
                )
            })
            .collect();
        let (cut_checks, tailed_cut_checks): (Vec<_>, Vec<_>) = cut_checks.into_iter().unzip();
        let progress: Vec<Ident> = (chain_no - level.len()..chain_no)
            .map(|c| format_ident!("__psync_at{}", c))
            .collect();
        // Synchronous code: the chains run as jobs, the first on this thread and the others on
        // psync's pool; each job's result and the member it reached are taken in an inner block,
        // so the closures' borrows end with it.
        let tokens = if sync {
            let results: Vec<Ident> = (0..level.len())
                .map(|k| format_ident!("__psync_r{}", k))
                .collect();
            quote! {{
                let (#(#taken,)*) = {
                    #(let #progress = ::core::sync::atomic::AtomicUsize::new(0);)*
                    #(#futures)*
                    #(let mut #results = ::core::option::Option::None;)*
                    #krate::__private::par_run(&mut [#(
                        &mut || {
                            #results = ::core::option::Option::Some(::std::panic::catch_unwind(
                                ::core::panic::AssertUnwindSafe(#fs.take().unwrap()),
                            ));
                        }
                    ),*]);
                    (#((
                        #results.unwrap(),
                        #progress.load(::core::sync::atomic::Ordering::Relaxed),
                    ),)*)
                };
                #(#takes)*
                #(#reraises)*
                #(#binds)*
            }}
        } else {
            // With a split chain, one poll polls every head, then runs the tails whose heads
            // finished in it side by side, before it returns (`poll_tailed`).
            let poll = if tailed_level {
                quote! {
                    ::core::future::poll_fn(|__psync_cx| {
                        // A chain is cut once a chain before it has exited, as below; a split
                        // chain only while its head is pending.
                        #krate::__private::poll_tailed(
                            &mut [#(&mut #fs as &mut dyn #krate::__private::TailBranch),*],
                            __psync_cx,
                        );
                        #(#tailed_cut_checks)*
                        if true #(&& #krate::__private::TailBranch::finished(&#fs))* {
                            ::core::task::Poll::Ready(())
                        } else {
                            ::core::task::Poll::Pending
                        }
                    })
                }
            } else {
                quote! {
                    ::core::future::poll_fn(|__psync_cx| {
                        #(#[allow(unused_mut)] let mut #done = #fs.poll_step(__psync_cx);)*
                        #(#cut_checks)*
                        if true #(&& #done)* { ::core::task::Poll::Ready(()) } else { ::core::task::Poll::Pending }
                    })
                }
            };
            // The futures live in an inner block: they (and whatever they borrow) are dropped as
            // soon as their outputs are taken, so later statements may move what they borrowed.
            // Each chain's output, or its caught panic with the member it reached.
            quote! {{
                let (#(#taken,)*) = {
                    #(let #progress = ::core::sync::atomic::AtomicUsize::new(0);)*
                    #(#futures)*
                    #poll
                    .await;
                    (#((
                        #outputs,
                        #progress.load(::core::sync::atomic::Ordering::Relaxed),
                    ),)*)
                };
                #(#takes)*
                #(#reraises)*
                #(#binds)*
            }}
        };
        let block: syn::Block =
            syn::parse2(tokens).expect("psync::graph generated an invalid level");
        out.extend(block.stmts);
    }
    debug_assert!(*ids >= region, "a changed region has a join");
    out
}

/// Drops `mut` from bindings the chain does not write.
pub(crate) struct DropMut<'a>(pub &'a Set);
impl VisitMut for DropMut<'_> {
    fn visit_pat_ident_mut(&mut self, p: &mut syn::PatIdent) {
        if !self.0.contains(&p.ident.to_string()) {
            p.mutability = None;
        }
        syn::visit_mut::visit_pat_ident_mut(self, p);
    }
}

/// Removes psync's hint attributes (`seq`, `fresh`, `independent`), which only guide the analysis.
pub(crate) struct StripHints;
impl VisitMut for StripHints {
    fn visit_attributes_mut(&mut self, attrs: &mut Vec<syn::Attribute>) {
        // Branches use their own copy of a `fresh` binding, so the original may go unused.
        for a in attrs.iter_mut().filter(|a| is_psync_attr(a, "fresh")) {
            *a = syn::parse_quote!(#[allow(unused_variables)]);
        }
        attrs.retain(|a| !HINTS.iter().any(|h| is_psync_attr(a, h)));
    }
    fn visit_expr_for_loop_mut(&mut self, f: &mut syn::ExprForLoop) {
        self.visit_attributes_mut(&mut f.attrs);
        syn::visit_mut::visit_expr_for_loop_mut(self, f);
    }
    fn visit_local_mut(&mut self, l: &mut syn::Local) {
        self.visit_attributes_mut(&mut l.attrs);
        syn::visit_mut::visit_local_mut(self, l);
    }
    fn visit_stmt_mut(&mut self, s: &mut Stmt) {
        if let Stmt::Expr(e, _) = s {
            strip_expr_hints(e);
        }
        syn::visit_mut::visit_stmt_mut(self, s);
    }
    fn visit_expr_while_mut(&mut self, w: &mut syn::ExprWhile) {
        self.visit_attributes_mut(&mut w.attrs);
        syn::visit_mut::visit_expr_while_mut(self, w);
    }
    fn visit_stmt_macro_mut(&mut self, m: &mut syn::StmtMacro) {
        self.visit_attributes_mut(&mut m.attrs);
    }
}

/// Removes hints from an expression statement's own attributes.
fn strip_expr_hints(e: &mut syn::Expr) {
    use syn::Expr::*;
    let attrs = match e {
        Try(t) => &mut t.attrs,
        Await(a) => &mut a.attrs,
        MethodCall(m) => &mut m.attrs,
        Call(c) => &mut c.attrs,
        If(i) => &mut i.attrs,
        Match(m) => &mut m.attrs,
        Assign(a) => &mut a.attrs,
        Block(b) => &mut b.attrs,
        _ => return,
    };
    attrs.retain(|a| !HINTS.iter().any(|h| is_psync_attr(a, h)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::{Class, Scope, classify};

    #[test]
    fn fanout_keeps_independent_consumers_in_parallel() {
        let block: syn::Block = syn::parse_quote!({
            let k = key();
            let r = api.get(&k).await;
            let m = other.get(&k).await;
        });
        let scope = Scope {
            mutable: Default::default(),
            handles: Default::default(),
            owned: Default::default(),
            fresh: Default::default(),
            effects: Default::default(),
            sync: false,
        };
        let nodes: Vec<Node> = block
            .stmts
            .iter()
            .map(|stmt| match classify(stmt, &scope, false) {
                Class::Node(node) => *node,
                Class::Barrier(why) => panic!("expected a movable node: {why:?}"),
            })
            .collect();
        let plan = plan(&nodes);
        let edges: Vec<_> = plan.report.edges.iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(edges, [(0, 1), (0, 2)]);
        assert_eq!(plan.chains, [vec![0], vec![1], vec![2]]);
        assert_eq!(plan.levels, [vec![0], vec![1, 2]]);
    }
}
