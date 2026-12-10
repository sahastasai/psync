//! Running loop iterations ahead.
//!
//! **Prefetch.** When the awaited statements at the front of a `for` loop body (its *prefix*) only
//! touch per-iteration data, psync starts the prefixes of up to `bound` later iterations while the
//! rest of the body still runs in order:
//!
//! ```text
//! for x in xs { let y = fetch(x).await?; out.push(y); }
//! // becomes
//! let each = over(&xs, async |x| { <prefix, exits recorded> });
//! let items = join_all_bounded(xs.into_iter().map(|x| each(x)).collect::<Vec<_>>(), bound).await;
//! for (exits.., bindings) in items { <re-raise exits>; let (x, y) = bindings; out.push(y); }
//! ```
//!
//! **Guards.** `if c { .. }` around awaited work becomes a prefix binding
//! `let g = if c { Some(<work>) } else { None };`, and an early exit `if c { ..; continue; }`
//! followed by awaited work becomes `let g = if c { None } else { Some(<work>) };` (with `c`
//! pure), so the work runs ahead exactly for the items that reach it.
//!
//! **Fission.** When the body starts with statements that update loop-carried state without
//! awaiting (dedupe sets, map removals, permit reservations), those run first for every item in a
//! plain loop, and the remaining body is prefetched. Exits in that first loop that would end the
//! whole loop (`return`, `?`, `break` to an outer loop) are deferred until the items before them
//! have been processed, which is where sequential code performs them.

use crate::access::{Access, Set, conflict, mentions, root, scan};
use crate::classify::{
    Class, Exits, Node, bindings_in, classify, is_psync_attr, line_of, pat_has_ref, pat_idents,
};
use crate::effects::{self, Effect};
use crate::exits::ExitRewriter;
use crate::rewrite::Rewriter;
use crate::schedule::chain_code;
use crate::{LoopReport, hoist};
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::{Block, Expr, ExprForLoop, Stmt, spanned::Spanned, visit_mut::VisitMut};

mod items;
mod shape;
pub(crate) use items::*;
use shape::*;

impl Rewriter<'_> {
    /// Rewrite a `for` loop by prefetching or by fission then prefetching; `None` (recorded in
    /// the report) leaves it as written.
    pub(crate) fn rewrite_loop(&mut self, f: &ExprForLoop) -> Option<Expr> {
        let (label, line, end_line) = (
            describe(f),
            line_of(f.for_token.span()),
            crate::classify::end_line_of(f.span()),
        );
        // `#[psync::seq]` keeps the loop as written (its body is still rewritten inside).
        if f.attrs.iter().any(|a| is_psync_attr(a, "seq")) {
            self.report.loops.push(LoopReport {
                label,
                line,
                end_line,
                reason: "marked #[psync::seq]".into(),
                ..Default::default()
            });
            return None;
        }
        // A loop whose body is only another loop is treated as one loop over the pairs, so the
        // awaited work of later outer items can run ahead too.
        let flat = flatten(f);
        let f = flat.as_ref().unwrap_or(f);
        let outcome = self.prefetch(f).or_else(|why| self.fission(f).ok_or(why));
        match outcome {
            Ok((expr, prefetched)) => {
                let bound = self.options.bound;
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    prefetched,
                    bound,
                    changed: true,
                    reason: String::new(),
                    check: std::mem::take(&mut self.loop_check),
                    stream: std::mem::take(&mut self.loop_stream),
                    prefetched_lines: std::mem::take(&mut self.loop_lines),
                    prefetched_cols: std::mem::take(&mut self.loop_cols),
                    flattened: flat.is_some(),
                    relies: std::mem::take(&mut self.loop_relies),
                    plan: std::mem::take(&mut self.loop_plan),
                    guessed: std::mem::take(&mut self.loop_guessed),
                    cert: self.loop_cert.take(),
                });
                Some(expr)
            }
            Err(reason) => {
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    reason,
                    ..Default::default()
                });
                None
            }
        }
    }

    /// Rewrite a `while`/`while let` loop by fission. Only with `#[psync::independent]`: the
    /// condition must be driven by the statements before the first await, which tokens cannot show.
    pub(crate) fn rewrite_while(&mut self, w: &syn::ExprWhile) -> Option<Expr> {
        if !w.attrs.iter().any(|a| is_psync_attr(a, "independent")) {
            return None;
        }
        let cond = &w.cond;
        let head = quote!(while #cond);
        let label = format!("while {}", cond.to_token_stream())
            .chars()
            .take(60)
            .collect();
        let (line, end_line) = (
            line_of(w.while_token.span()),
            crate::classify::end_line_of(w.span()),
        );
        match self.fission_with(head, &w.label, &w.attrs, &[], &w.body) {
            Some((expr, prefetched)) => {
                let bound = self.options.bound;
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    prefetched,
                    bound,
                    changed: true,
                    reason: String::new(),
                    check: std::mem::take(&mut self.loop_check),
                    stream: std::mem::take(&mut self.loop_stream),
                    prefetched_lines: std::mem::take(&mut self.loop_lines),
                    prefetched_cols: std::mem::take(&mut self.loop_cols),
                    flattened: false,
                    relies: std::mem::take(&mut self.loop_relies),
                    plan: std::mem::take(&mut self.loop_plan),
                    guessed: std::mem::take(&mut self.loop_guessed),
                    cert: self.loop_cert.take(),
                });
                Some(expr)
            }
            None => {
                let reason = "no awaited work can run ahead after the statements before it".into();
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    reason,
                    ..Default::default()
                });
                None
            }
        }
    }

    /// Prefetch the loop's awaited prefix. Returns the replacement and the prefetched labels.
    fn prefetch(&mut self, f: &ExprForLoop) -> Result<(Expr, Vec<String>), String> {
        if pat_has_ref(&f.pat) {
            return Err("`ref` in the loop pattern".into());
        }
        let mut pattern = Vec::new();
        pat_idents(&f.pat, &mut pattern);
        let scope = LoopScope::new(self, &pattern, &f.body, &f.attrs);
        self.refusal = None;
        let (prefix, rest) = self.take_prefix(f.body.stmts.clone(), true, &scope);
        if prefix.is_empty() {
            return Err(self
                .refusal
                .take()
                .unwrap_or_else(|| "no awaited statement can run ahead".into()));
        }
        // `#[psync::par]` with `#[psync::stream]`: the ready rests run together on threads, so
        // two items' rests must not meet either (`rr`).
        let par_asked = f.attrs.iter().any(|a| is_psync_attr(a, "par"))
            && f.attrs.iter().any(|a| is_psync_attr(a, "stream"));
        let check = target_check(
            &crate::gates::Compare {
                krate: &self.options.krate,
                owned_files: self.options.owned_files,
            },
            f,
            &pattern,
            &prefix,
            &rest,
            &scope,
            &self.scope.effects,
            par_asked,
        );
        let loop_check = match &check {
            Ok(Some(_)) => "checked at run time".into(),
            Ok(None) => String::new(),
            Err(why) => format!("assumed distinct: {why}"),
        };
        // The prefix runs as one chain per item; its bindings flow into the rest of the body.
        let krate = self.options.krate.clone();
        let rest_mentions: Set = rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let members: Vec<&Node> = prefix.iter().collect();
        let k = self.next();
        // P5 for loops: each prefix statement is named (`prefix_at::<k, i>`), the rest's start is
        // named (`rest_at::<k, REST>`), and the plan is embedded as `__PSYNC_LOOP_<k>`.
        let loop_k = proc_macro2::Literal::usize_unsuffixed(k);
        // The loop's site: its plan, file and function, which the `trace` feature records runs by.
        let site = format_ident!("__PSYNC_LOOP_SITE_{}", k);
        let marks: Vec<TokenStream> = (0..members.len())
            .map(|i| {
                let i = proc_macro2::Literal::usize_unsuffixed(i);
                quote!(#krate::__private::prefix_at::<#loop_k, #i>(&#site);)
            })
            .collect();
        let code = crate::schedule::chain_code_with(
            &krate,
            &self.scope.fresh,
            &members,
            &rest_mentions,
            k,
            &pattern,
            None,
            Some(&marks),
        );
        let rest_count = proc_macro2::Literal::usize_unsuffixed(rest.len());
        // The prefix statements that can exit, each replayed before the item's rest.
        let exits: Vec<String> = code
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.idents().is_empty())
            .map(|(i, _)| i.to_string())
            .collect();
        // `#[psync::stream]`: each rest runs as soon as its prefix has finished. Only when a
        // prefix writes nothing (cancelling one that is still running, when a rest ends the
        // loop, undoes nothing sequential code did) and the rest does not await (while it runs,
        // the remaining prefixes are not polled).
        let stream_asked = f.attrs.iter().any(|a| is_psync_attr(a, "stream"));
        let stream_refused = if !stream_asked {
            None
        } else if let Some(w) = prefix
            .iter()
            .flat_map(|n| n.effects.iter())
            .find(|e| e.real_write())
        {
            Some(format!("its prefix would {}", w.describe()))
        } else if rest.iter().any(|s| has_await(s.to_token_stream())) {
            Some("its rest awaits".to_string())
        } else {
            None
        };
        let streamed = stream_asked && stream_refused.is_none();
        // Rests on threads: only a streamed loop whose prefix cannot exit, whose rest jumps
        // nowhere (it runs in a closure), and whose rests share nothing they write: no place
        // that outlives an item, no write with the same target for every item.
        let par_refused = if !par_asked {
            None
        } else if !streamed {
            Some("its rests are not streamed".to_string())
        } else if !exits.is_empty() {
            Some("its prefix may exit".to_string())
        } else if rest.iter().any(|s| has_jump(s.to_token_stream())) {
            Some("its rest may end the loop (`?`, `return`, `break` or `continue`)".to_string())
        } else if let Some(c) = scope.carried.iter().next() {
            Some(format!("its rest writes `{c}`, which outlives an item"))
        } else {
            scope
                .carried_effects
                .first()
                .map(|e| format!("its rest would {} for every item", e.describe()))
        };
        let par = par_asked && par_refused.is_none();
        let plan = format!(
            "loop prefix {} rest {} exits {}{}",
            members.len(),
            rest.len(),
            if exits.is_empty() {
                "none".to_string()
            } else {
                exits.join(",")
            },
            if par {
                " streamed par"
            } else if streamed {
                " streamed"
            } else {
                ""
            }
        );
        // A loop is certified only if no guess decided an effect, in its prefix or its rest.
        let loop_guessed: Vec<(usize, String)> = prefix
            .iter()
            .flat_map(|n| n.guessed.iter().map(move |g| (n.line, g.clone())))
            .chain(rest.iter().flat_map(|s| {
                let line = line_of(s.span());
                effects::of_stmt(s, &self.scope.effects)
                    .guessed
                    .into_iter()
                    .map(move |g| (line, g))
            }))
            .collect();
        let plan_name = format_ident!("__PSYNC_LOOP_{}", k);
        let mut rest_block = Block {
            brace_token: f.body.brace_token,
            stmts: rest,
        };
        let loop_cert = loop_cert(&prefix, &rest_block.stmts, &scope, &self.scope, &pattern);
        // Loops inside the rest report first: this loop's own report is set after them.
        self.visit_block_mut(&mut rest_block);
        self.loop_check = loop_check;
        self.loop_stream = match (&stream_refused, streamed, &par_refused) {
            (_, true, _) if par => "rests streamed, on threads".to_string(),
            (_, true, Some(why)) => format!("rests streamed, not on threads: {why}"),
            (_, true, None) => "rests streamed".to_string(),
            (Some(why), _, _) => format!("rests not streamed: {why}"),
            (None, false, _) => String::new(),
        };
        self.loop_plan = plan.clone();
        self.loop_guessed = loop_guessed;
        self.loop_cert = Some(loop_cert);

        let (pat, iter, bound) = (&f.pat, &f.expr, self.options.bound);
        let attrs = f.attrs.iter().filter(|a| {
            !is_psync_attr(a, "independent")
                && !is_psync_attr(a, "stream")
                && !is_psync_attr(a, "par")
        });
        let loop_label = &f.label;
        let (chain, slot_idents, bindings) =
            (&code.body, code.slot_idents(), code.binding_pattern());
        // Each slot's replay names itself (`exit_at::<k, slot>`), so the driver can check it runs
        // before the item's rest (P5).
        let reraise = code
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| s.reraise(&krate, Some((k, i))));
        let rest_stmts = &rest_block.stmts;
        let loop_id = proc_macro2::Literal::usize_unsuffixed(self.next());
        let (terminates, speculate, independent) =
            (scope.terminates, scope.speculate, scope.independent);
        let function = &self.function;
        // Prefixes first (every prefix joined, then the rests), or streamed: each item's outcome
        // as soon as it and the earlier ones have finished, while later prefixes keep running.
        let join_and_loop = if par {
            quote! {
                let mut __psync_join = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound);
                #(#attrs)* #loop_label while let ::core::option::Option::Some(__psync_batch) =
                    #krate::__private::next_ready_in_order(&mut __psync_join).await
            }
        } else if streamed {
            quote! {
                let mut __psync_join = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound);
                #(#attrs)* #loop_label while let ::core::option::Option::Some(__psync_item) =
                    #krate::__private::next_in_order(&mut __psync_join).await
            }
        } else {
            quote! {
                let __psync_items = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound).await;
                #(#attrs)* #loop_label for __psync_item in __psync_items
            }
        };
        let loop_body = if par {
            // Each batch of ready items: unpacked in item order on this thread (its trace marks
            // too), then its rests run together; a prefix's panic resumes after the rests before it.
            quote! {{
                let mut __psync_ready = #krate::__private::Vec::new();
                let mut __psync_panic = ::core::option::Option::None;
                for __psync_item in __psync_batch {
                    #krate::__private::item_at(&#site);
                    match __psync_item {
                        ::core::result::Result::Ok(v) => {
                            let (#(#slot_idents,)* __psync_out) = v;
                            #krate::__private::rest_at::<#loop_k, #rest_count>(&#site);
                            __psync_ready.push(__psync_out.unwrap());
                        }
                        #[allow(unreachable_patterns)]
                        ::core::result::Result::Err(p) => {
                            __psync_panic = ::core::option::Option::Some(p);
                            break;
                        }
                    }
                }
                #krate::__private::par_rests(__psync_ready, &|#bindings| { #(#rest_stmts)* });
                if let ::core::option::Option::Some(p) = __psync_panic {
                    #krate::__private::resume(p);
                }
            }}
        } else {
            quote! {{
                #krate::__private::item_at(&#site);
                // An item's prefix that panicked: resumed at its turn, after the items before it.
                let (#(#slot_idents,)* __psync_out) = match __psync_item {
                    ::core::result::Result::Ok(v) => v,
                    #[allow(unreachable_patterns)]
                    ::core::result::Result::Err(p) => #krate::__private::resume(p),
                };
                #(#reraise)*
                #[allow(unused_mut)] let #bindings = __psync_out.unwrap();
                #krate::__private::rest_at::<#loop_k, #rest_count>(&#site);
                #(#rest_stmts)*
            }}
        };
        let prefetched_tokens = quote! {{
            #[allow(dead_code, non_upper_case_globals)]
            const #plan_name: &str = #plan;
            #[allow(non_upper_case_globals)]
            static #site: #krate::__private::Site =
                #krate::__private::Site(#plan_name, ::core::file!(), ::core::line!(), #function);
            #krate::__private::loop_at(&#site);
            let __psync_each = #krate::__private::over_at::<#loop_id, #terminates, #speculate, #independent, _, _, _>(&__psync_iter, async |#pat| { #chain });
            // The futures are created here, not in a generic helper, and before the await: rustc
            // can then prove the state held across the await `Send` even when items carry
            // lifetimes (`Box<dyn Trait + Send>`), which it cannot for an iterator adapter or a
            // helper's future.
            let __psync_futures: #krate::__private::Vec<_> = ::core::iter::IntoIterator::into_iter(__psync_iter)
                .map(|__psync_item| __psync_each(__psync_item))
                .collect();
            #join_and_loop #loop_body
            #krate::__private::loop_end(&#site);
        }};
        let tokens = match check {
            // Two items share a file one of them writes: the loop as written.
            Ok(Some(distinct)) => {
                let mut original = f.clone();
                original.expr = syn::parse_quote!(__psync_iter);
                original.attrs.retain(|a| {
                    !is_psync_attr(a, "independent")
                        && !is_psync_attr(a, "stream")
                        && !is_psync_attr(a, "par")
                });
                quote! {{
                    let __psync_iter: #krate::__private::Vec<_> =
                        ::core::iter::IntoIterator::into_iter(#iter).collect();
                    let __psync_distinct: bool = #distinct;
                    if __psync_distinct #prefetched_tokens else { #original }
                }}
            }
            _ => quote! {{
                let __psync_iter = #iter;
                #prefetched_tokens
            }},
        };
        let prefetched = prefix.iter().map(|n| n.label.clone()).collect();
        // A hoisted guard runs ahead only its condition and awaited statements: those lines.
        let guard_of = |n: &Node| {
            n.defs.iter().find_map(|(d, _)| {
                d.to_string()
                    .strip_prefix("__psync_g")
                    .and_then(|k| k.parse::<usize>().ok())
                    .and_then(|k| self.guard_lines.get(&k).cloned())
            })
        };
        self.loop_cols = prefix
            .iter()
            .flat_map(|n| n.defs.iter())
            .filter_map(|(d, _)| self.hoisted_spans.get(&d.to_string()).copied())
            .collect();
        self.loop_lines = prefix
            .iter()
            .flat_map(|n| {
                // A condition built by an earlier hoist has no position of its own: its line is
                // then the `if`'s first.
                guard_of(n).map_or_else(
                    || vec![(n.line, n.end_line)],
                    |ls| {
                        ls.into_iter()
                            .map(|(a, b)| {
                                if n.line <= a && b <= n.end_line {
                                    (a, b)
                                } else {
                                    (n.line, n.line)
                                }
                            })
                            .collect()
                    },
                )
            })
            .collect();
        // Iterations' prefetched calls run at once with each other's.
        let effects: Vec<Effect> = prefix.iter().flat_map(|n| n.effects.clone()).collect();
        self.loop_relies.clear();
        effects::relies(&effects, &effects, &mut self.loop_relies);
        Ok((
            syn::parse2(tokens).expect("psync::graph generated an invalid loop"),
            prefetched,
        ))
    }

    /// Split off the leading non-awaiting statements into a first loop, then prefetch the rest.
    fn fission(&mut self, f: &ExprForLoop) -> Option<(Expr, Vec<String>)> {
        if pat_has_ref(&f.pat) {
            return None;
        }
        let (pat, iter) = (&f.pat, &f.expr);
        let mut pattern = Vec::new();
        pat_idents(&f.pat, &mut pattern);
        self.fission_with(
            quote!(for #pat in #iter),
            &f.label,
            &f.attrs,
            &pattern,
            &f.body,
        )
    }

    /// Fission for a loop with the given header (`for p in e` or `while c`).
    fn fission_with(
        &mut self,
        head: TokenStream,
        loop_label: &Option<syn::Label>,
        attrs: &[syn::Attribute],
        pattern: &[(Ident, bool)],
        body: &Block,
    ) -> Option<(Expr, Vec<String>)> {
        // The first loop takes every statement before the first await; a leading `if`/`match`
        // whose branches await contributes just its condition.
        let mut stmts = body.stmts.clone();
        let mut first = Vec::new();
        let mut at = 0;
        while at < stmts.len() {
            let x = Exits::of_stmt(&stmts[at]);
            if x.blocker.is_some() {
                return None;
            }
            if x.awaits {
                let n = self.next();
                if let Some((cond, rewritten)) = hoist::condition(&stmts[at], n) {
                    first.push(cond);
                    stmts[at] = rewritten;
                }
                break;
            }
            first.push(stmts[at].clone());
            at += 1;
        }
        let rest: Vec<Stmt> = stmts.split_off(at);
        if first.is_empty() || rest.is_empty() {
            return None;
        }
        // The first loop now runs before the rest of every iteration, so the two parts must not
        // touch the same carried state (per-iteration names flow from one to the other).
        let mut local: Set = pattern.iter().map(|(i, _)| i.to_string()).collect();
        local.extend(bindings_in(body));
        let access = |stmts: &[Stmt]| {
            let mut acc = Access::default();
            for s in stmts {
                scan(
                    s.to_token_stream(),
                    &self.scope.mutable,
                    &self.scope.handles,
                    &mut acc,
                );
            }
            acc.rpaths.retain(|p| !is_local(&local, p));
            acc.wpaths.retain(|p| !is_local(&local, p));
            acc
        };
        let (a, b) = (access(&first), access(&rest));
        let b_all: Set = b.rpaths.union(&b.wpaths).cloned().collect();
        let independent = attrs.iter().any(|a| is_psync_attr(a, "independent"));
        if !independent
            && (conflict(&a.wpaths, &b_all).is_some() || conflict(&b.wpaths, &a.rpaths).is_some())
        {
            return None;
        }
        // The first part runs for every item before the rest of any: its writes must not run for
        // items sequential code would not reach, nor touch what the rest touches on a shared target.
        let (fa, fb) = (
            body_effects(&first, &self.scope.effects),
            body_effects(&rest, &self.scope.effects),
        );
        let speculate =
            self.scope.effects.speculate || attrs.iter().any(|a| is_psync_attr(a, "speculate"));
        if !speculate && terminates(body) && fa.iter().any(|e| e.real_write()) {
            return None;
        }
        let shared = |es: &[Effect]| -> Vec<Effect> {
            es.iter()
                .filter(|e| !e.target.mentions_any(&local))
                .cloned()
                .collect()
        };
        if !independent
            && (crate::effects::conflicts(&shared(&fa), &fb).is_some()
                || crate::effects::conflicts(&fa, &shared(&fb)).is_some())
        {
            return None;
        }

        // Values the rest needs from each item: the pattern's bindings and the first part's.
        let mut defined: Vec<(Ident, bool)> = pattern.to_vec();
        for s in &first {
            if let Stmt::Local(l) = s {
                pat_idents(&l.pat, &mut defined);
            }
        }
        let needed: Set = rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let mut carry: Vec<(Ident, bool)> = Vec::new();
        for (id, m) in defined
            .into_iter()
            .filter(|(id, _)| needed.contains(&id.to_string()))
        {
            match carry.iter_mut().find(|(c, _)| *c == id) {
                Some(slot) => *slot = (id, m),
                None => carry.push((id, m)),
            }
        }

        // First loop: exits that end the whole loop stop it and are performed afterwards.
        let k = self.next();
        let pre_label = loop_label
            .as_ref()
            .map(|l| l.name.clone())
            .unwrap_or_else(|| {
                syn::Lifetime::new(&format!("'__psync_pre{k}"), proc_macro2::Span::call_site())
            });
        let krate = self.options.krate.clone();
        let first_written = first.clone();
        let mut rewriter = ExitRewriter::deferring(&pre_label, format!("p{k}"), &krate);
        for s in &mut first {
            rewriter.visit_stmt_mut(s);
        }
        let slots = rewriter.slots;
        let slot_idents = slots.idents();
        let names: Vec<&Ident> = carry.iter().map(|(i, _)| i).collect();
        let pats = carry
            .iter()
            .map(|(i, m)| if *m { quote!(mut #i) } else { quote!(#i) });
        let items = format_ident!("__psync_first{}", k);

        // Second loop: over the first loop's results; prefetch it like any `for` loop.
        let attrs: Vec<&syn::Attribute> = attrs.iter().collect();
        let second: ExprForLoop = syn::parse_quote! {
            #(#attrs)* #loop_label for (#(#pats,)*) in #items { #(#rest)* }
        };
        let (second, prefetched) = self.prefetch(&second).ok()?;
        // The certificate: the first loop is each item's carried part, run for every item first.
        if let Some(cert) = self.loop_cert.as_mut() {
            cert.carried = block_cert(&first_written, &local, &self.scope);
            cert.carried_exits = !slot_idents.is_empty();
            // The carried part's own bindings (`n/batch/$item`) are each item's own, as the
            // prefix's are.
            for w in &cert.carried.writes {
                if matches!(&w[..], [n, _, item] if n == "n" && item == "$item")
                    && !cert.own.contains(w)
                {
                    cert.own.push(w.clone());
                }
            }
            cert.dead = if slots.leaves_outward()
                || breaks_own_loop(&first_written, loop_label.as_ref().map(|l| &l.name))
            {
                Vec::new()
            } else {
                dead_places(&first_written, &cert.carried, &self.scope.owned)
            };
            cert.fission = true;
            cert.item_targets = item_targets(cert);
        }
        // Guesses in the carried part count as in the prefix and the rest.
        for st in &first_written {
            let line = line_of(st.span());
            let found = effects::of_stmt(st, &self.scope.effects).guessed;
            self.loop_guessed
                .extend(found.into_iter().map(|g| (line, g)));
        }
        let reraise = slots.reraise(&krate, None);
        let tokens = quote! {{
            #(let mut #slot_idents = ::core::option::Option::None;)*
            let #items = {
                let mut __psync_v = #krate::__private::Vec::new();
                #pre_label: #head {
                    #(#first)*
                    __psync_v.push((#(#names,)*));
                }
                __psync_v
            };
            #second
            #reraise
        }};
        Some((
            syn::parse2(tokens).expect("psync::graph generated an invalid loop fission"),
            prefetched,
        ))
    }

    /// Split a loop body (or a guarded branch) into the statements that may run ahead of earlier
    /// iterations and the rest.
    ///
    /// Bindings and awaits are taken from the front of the body. Further on, an awaited statement
    /// may still join if nothing left behind before it could exit the iteration or touches what it
    /// touches. Awaits inside a scrutinee, call arguments or an `if` branch are hoisted out first.
    fn take_prefix(
        &mut self,
        body: Vec<Stmt>,
        allow_guard: bool,
        scope: &LoopScope,
    ) -> (Vec<Node>, Vec<Stmt>) {
        let mut prefix: Vec<Node> = Vec::new();
        let mut rest: Vec<Stmt> = Vec::new();
        let mut behind = Vec::<Node>::new();
        let mut blocked = false;
        let mut body = body.into_iter();
        while let Some(stmt) = body.next() {
            // `if c { ..; continue; }` then awaited work: run that work ahead when `!c`.
            if !blocked
                && allow_guard
                && let Some(c) = exit_guard(&stmt)
                && behind.is_empty()
            {
                let after: Vec<Stmt> = body.by_ref().collect();
                match self.invert_guard(c, after.clone(), scope) {
                    Some((guard, unpack))
                        if scope
                            .refuses(&guard)
                            .map(|why| self.refusal.get_or_insert(why))
                            .is_none() =>
                    {
                        prefix.push(guard);
                        rest.push(stmt);
                        rest.extend(unpack);
                    }
                    _ => {
                        rest.push(stmt);
                        rest.extend(after);
                    }
                }
                break;
            }
            if !blocked
                && let Some((nodes, replacement)) = self.prefix_candidate(&stmt, allow_guard, scope)
                && nodes.iter().all(|n| match scope.refuses(n) {
                    Some(why) => {
                        self.refusal.get_or_insert(why);
                        false
                    }
                    None => true,
                })
                && nodes.iter().all(|n| {
                    behind
                        .iter()
                        .all(|b| crate::schedule::depends(b, n).is_none())
                })
                && (rest.is_empty() || nodes.iter().any(|n| n.awaits))
            {
                prefix.extend(nodes);
                rest.extend(replacement);
                continue;
            }
            match classify(&stmt, &self.scope, false) {
                Class::Node(n) => {
                    blocked |= n.exits;
                    behind.push(*n);
                }
                Class::Barrier(_) => blocked = true,
            }
            rest.push(stmt);
        }
        // Cheap leading bindings only belong in the prefix if an await there needs them.
        while prefix.last().is_some_and(|n| !n.awaits) {
            let n = prefix.pop().expect("non-empty");
            rest.insert(0, n.stmt);
        }
        (prefix, rest)
    }

    /// For an exit guard `if c { ..; continue; }` with pure `c`, take the awaited prefix of the
    /// statements after it, guarded by `!c`: returns the prefix node
    /// `let g = if c { None } else { Some(<prefix chain>) };` and the statements that replace
    /// `after` (unpacking `g`, which is `Some` once the guard has not exited).
    fn invert_guard(
        &mut self,
        cond: &Expr,
        after: Vec<Stmt>,
        scope: &LoopScope,
    ) -> Option<(Node, Vec<Stmt>)> {
        let (inner, inner_rest) = self.take_prefix(after, false, scope);
        if inner.is_empty() {
            return None;
        }
        let needed: Set = inner_rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let k = self.next();
        // What the guard runs ahead: its condition and the awaited statements it took; the
        // original `if c { ..; continue }` stays in the body.
        let mut lines = vec![(
            crate::classify::line_of(cond.span()),
            crate::classify::end_line_of(cond.span()),
        )];
        lines.extend(inner.iter().map(|n| (n.line, n.end_line)));
        self.guard_lines.insert(k, lines);
        let krate = self.options.krate.clone();
        let members: Vec<&Node> = inner.iter().collect();
        let code = chain_code(&krate, &self.scope.fresh, &members, &needed, k, &[]);
        let (g, gout) = (
            format_ident!("__psync_g{}", k),
            format_ident!("__psync_gout{}", k),
        );
        let body = &code.body;
        let guard: Stmt = syn::parse_quote_spanned! {cond.span()=>
            let #g = if #cond { ::core::option::Option::None } else { ::core::option::Option::Some({ #body }) };
        };
        let mut node = match classify(&guard, &self.scope, true) {
            Class::Node(n) if !n.effect && n.awaits => *n,
            _ => return None,
        };
        // The node stands for the guard and the statements it took, so it spans them all.
        node.end_line = inner
            .iter()
            .map(|n| n.end_line)
            .fold(node.end_line, usize::max);
        let slot_idents = code.slot_idents();
        let reraise = code.slots.iter().map(|s| s.reraise(&krate, None));
        let bindings = code.binding_pattern();
        let mut unpack: Vec<Stmt> = syn::parse_quote! {
            let ::core::option::Option::Some((#(#slot_idents,)* #gout)) = #g else {
                unreachable!("the guard did not exit, so its condition was false")
            };
            #(#reraise)*
            #[allow(unused_mut)] let #bindings = #gout.unwrap();
        };
        unpack.extend(inner_rest);
        Some((node, unpack))
    }

    /// The prefix nodes a statement contributes, and what stays in the body in its place.
    fn prefix_candidate(
        &mut self,
        stmt: &Stmt,
        allow_guard: bool,
        scope: &LoopScope,
    ) -> Option<(Vec<Node>, Option<Stmt>)> {
        let movable = |class: Class| match class {
            Class::Node(n) if !n.effect => Some(*n),
            _ => None,
        };
        if let Some(n) = movable(classify(stmt, &self.scope, true)) {
            return Some((vec![n], None));
        }
        let n = self.next();
        if let Some((value, rewritten)) = hoist::scrutinee(stmt, n) {
            let node = movable(classify(&value, &self.scope, true)).filter(|n| n.awaits)?;
            return Some((vec![node], Some(rewritten)));
        }
        if let Some((values, rewritten)) = hoist::operands(stmt, &mut self.fresh) {
            for v in &values {
                if let Stmt::Local(l) = v
                    && let syn::Pat::Ident(p) = &l.pat
                    && let Some(init) = &l.init
                {
                    self.hoisted_spans.insert(
                        p.ident.to_string(),
                        crate::classify::span_of(init.expr.span()),
                    );
                }
            }
            let nodes: Option<Vec<Node>> = values
                .iter()
                .map(|v| movable(classify(v, &self.scope, true)))
                .collect();
            return nodes
                .filter(|ns| ns.iter().any(|n| n.awaits))
                .map(|ns| (ns, Some(rewritten)));
        }
        if allow_guard && let Some((guard, rewritten)) = self.hoist_guard(stmt, scope) {
            let node = movable(classify(&guard, &self.scope, true)).filter(|n| n.awaits)?;
            return Some((vec![node], Some(rewritten)));
        }
        None
    }

    /// `if c { <awaited prefix>; rest } else { .. }` becomes a prefix binding
    /// `let g = if c { Some(<prefix chain>) } else { None };` and the statement
    /// `if let Some(..) = g { <re-raise exits>; rest } else { .. }`.
    /// Outside loops: split `if c { let x = f.await?; rest }` into a guarded statement running the
    /// branch's leading awaited work (`let g = if c { Some(..) } else { None };`) and the branch's
    /// remainder, so that work can overlap with the statements before the `if`.
    pub(crate) fn hoist_branch(&mut self, stmt: &Stmt) -> Option<(Stmt, Stmt)> {
        self.hoist_guard(stmt, &LoopScope::straight())
    }

    fn hoist_guard(&mut self, stmt: &Stmt, scope: &LoopScope) -> Option<(Stmt, Stmt)> {
        let Stmt::Expr(Expr::If(i), semi) = stmt else {
            return None;
        };
        // `#[cfg(x)] if c { .. }`: a guard run ahead of the `if` would not carry the attribute.
        if hoist::has_foreign_attrs(stmt) {
            return None;
        }
        let cond = Exits::of(&i.cond);
        if cond.awaits || cond.exits || cond.blocker.is_some() || yields_value(&i.then_branch) {
            return None;
        }
        let (inner, inner_rest) = self.take_prefix(i.then_branch.stmts.clone(), false, scope);
        if inner.is_empty() {
            return None;
        }
        // The guard runs the prefix ahead of the statement, so a value it may move on a path that
        // leaves (`return retain(x).await`) is moved on a path rustc cannot see always leaves: a
        // later use of `x` fails to compile (E0382). Such a branch stays whole. A move on a path
        // that does not leave is of a `Copy` value if `x` is used after it (`Ok(d)`, then `d`), or
        // the code would not compile as written either.
        let own: Set = inner
            .iter()
            .flat_map(|n| n.defs.iter().map(|(d, _)| d.to_string()))
            .collect();
        let leaves =
            |n: &Node| mentions_keyword(n.stmt.to_token_stream(), &["return", "break", "continue"]);
        if inner
            .iter()
            .any(|n| leaves(n) && n.acc.moves().any(|x| !own.contains(x)))
        {
            return None;
        }
        let mut bound_by_cond = Vec::new();
        if let Expr::Let(l) = &*i.cond {
            pat_idents(&l.pat, &mut bound_by_cond);
        }
        let needed: Set = inner_rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let k = self.next();
        let mut lines = vec![(
            crate::classify::line_of(i.cond.span()),
            crate::classify::end_line_of(i.cond.span()),
        )];
        lines.extend(inner.iter().map(|n| (n.line, n.end_line)));
        self.guard_lines.insert(k, lines);
        let krate = self.options.krate.clone();
        let members: Vec<&Node> = inner.iter().collect();
        let code = chain_code(
            &krate,
            &self.scope.fresh,
            &members,
            &needed,
            k,
            &bound_by_cond,
        );
        let (g, gout) = (
            format_ident!("__psync_g{}", k),
            format_ident!("__psync_gout{}", k),
        );
        let (cond, body) = (&i.cond, &code.body);
        let guard: Stmt = syn::parse_quote_spanned! {stmt.span()=>
            let #g = if #cond { ::core::option::Option::Some({ #body }) } else { ::core::option::Option::None };
        };
        let slot_idents = code.slot_idents();
        let reraise = code.slots.iter().map(|s| s.reraise(&krate, None));
        let bindings = code.binding_pattern();
        let else_branch = i.else_branch.as_ref().map(|(_, e)| quote!(else #e));
        let rewritten: Expr = syn::parse_quote! {
            if let ::core::option::Option::Some((#(#slot_idents,)* #gout)) = #g {
                #(#reraise)*
                #[allow(unused_mut)] let #bindings = #gout.unwrap();
                #(#inner_rest)*
            } #else_branch
        };
        Some((guard, Stmt::Expr(rewritten, *semi)))
    }
}
