use super::*;
use crate::{CertNode, LoopCertNodes, LoopReport};

fn place(p: &str) -> Vec<String> {
    p.split('/').map(str::to_string).collect()
}

fn node(reads: &[&str], writes: &[&str]) -> CertNode {
    CertNode {
        reads: reads.iter().map(|p| place(p)).collect(),
        writes: writes.iter().map(|p| place(p)).collect(),
        observed: Vec::new(),
    }
}

/// `fan_out`'s shape (`verify/LoopRegion.lean`, `fanOut`): each item's prefix reads its item
/// and writes its own output and exit slot; the rest pushes to `out`.
fn fan_out() -> LoopCertNodes {
    LoopCertNodes {
        pre: node(&["n/item/$item", "w/io"], &["n/doubled/$item", "x/$item"]),
        rest: node(&["n/doubled/$item", "x/$item", "p/out"], &["p/out"]),
        exits: true,
        own: vec![place("n/doubled/$item"), place("x/$item")],
        ..Default::default()
    }
}

fn verdict(cert: &LoopCertNodes) -> (Verdict, String) {
    verdict_of(cert, "loop prefix 1 rest 1 exits 0")
}

fn verdict_of(cert: &LoopCertNodes, plan: &str) -> (Verdict, String) {
    let mut out = String::new();
    let mut interner = Interner(HashMap::new(), Default::default());
    let l = LoopReport {
        plan: plan.into(),
        ..Default::default()
    };
    let v = emit_loop(&mut out, &mut interner, "l1", "t", &l, cert, "", false);
    (v, out)
}

/// The guard of GOALS §2(s), as in loco's `doctor::run_all`: the tokens overlap two calls
/// (here reads of two different files, so that their guesses touch no service), and the
/// compiler finds that both write a database, one through sea_orm and one through sqlx. Two
/// API types may reach one server, so the schedule is unsafe. Against standard output (a
/// resource of the process, apart from every external one) it is certified. Mutant: an
/// external service's place per type (`w/svc/ext/<type>`) certifies the first.
#[test]
fn two_writes_through_two_api_types_of_one_backend_are_not_certified() {
    let dir = std::env::temp_dir().join(format!("psync-cert-services-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doctor.rs");
    let src = "#[psync::graph]\npub async fn run_all() -> Result<(), E> {\n    \
               let a = tokio::fs::read_to_string(\"a.txt\").await;\n    \
               let b = tokio::fs::read_to_string(\"b.txt\").await;\n    Ok(())\n}\n";
    std::fs::write(&path, src).unwrap();
    let file = std::fs::canonicalize(&path).unwrap().display().to_string();
    let function: syn::ItemFn = syn::parse_str(src).unwrap();
    let report = crate::transform_fn(&mut function.clone(), &crate::Options::default());
    let region = report.regions.first().expect("a region");
    assert!(
        region.changed,
        "the tokens overlap the reads: {}",
        region.plan
    );
    let verdict = |second: &str| {
        let db = "svc:<sea_orm::DatabaseConnection as ConnectionTrait>\x1fw\x1f";
        let out = certify(&Input {
            files: vec![file.clone()],
            facts: format!(
                "{file}:3:13\tread_to_string\t0\t0\t{db}\n\
                 {file}:4:13\tread_to_string\t0\t0\t{second}\n"
            ),
            validated: format!("{file}\trun_all\t{}\ttokens\n", region.plan),
            ..Input::default()
        });
        out.rows
            .into_iter()
            .find(|r| r.what == "region 0")
            .map(|r| r.verdict)
    };
    let sqlx = verdict("svc:sqlx::query::Query::<'q, DB, A>\x1fw\x1f");
    let stdout = verdict("output\x1fw\x1f");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(sqlx, Some(Verdict::Unsafe));
    assert_eq!(stdout, Some(Verdict::Safe));
}

#[test]
fn a_loop_whose_items_are_independent_is_certified() {
    let (v, lean) = verdict(&fan_out());
    assert_eq!(v, Verdict::Safe, "{lean}");
    assert!(
        lean.contains("theorem l1_ok : PsyncLoop.checkLoop l1 = true"),
        "{lean}"
    );
}

/// Mutant (`rp`): the prefix reads `out`, which earlier items' rests write.
#[test]
fn a_prefix_that_reads_what_the_rest_writes_is_rejected() {
    let mut c = fan_out();
    c.pre.reads.push(place("p/out"));
    let (v, lean) = verdict(&c);
    assert_eq!(
        v,
        Verdict::NotCertified("a prefetched loop whose certificate is rejected: rp (P3)".into()),
        "{lean}"
    );
    assert!(lean.contains("theorem l1_rejected"), "{lean}");
}

/// Mutant (`pp`, P3a): the prefix's output is not per item, so the items' prefixes collide.
#[test]
fn a_prefix_writing_one_object_for_every_item_is_rejected() {
    let mut c = fan_out();
    c.pre.writes = vec![place("w/fs/log"), place("x/$item")];
    c.speculate = true;
    let (v, _) = verdict(&c);
    assert_eq!(
        v,
        Verdict::NotCertified("a prefetched loop whose certificate is rejected: pp (P3)".into())
    );
    // The same write to the item's own file: distinct items (P3a) keep them apart.
    c.pre.writes = vec![place("w/fs/log/$item"), place("x/$item")];
    assert_eq!(verdict(&c).0, Verdict::Safe);
}

/// Mutant (`deadOK`): the prefix may exit and writes the world, so later items' prefixes
/// would write past an exit; `speculate` says that is harmless.
#[test]
fn a_prefix_that_exits_and_writes_needs_speculate() {
    let mut c = fan_out();
    c.pre.writes.push(place("w/fs/out/$item"));
    assert_eq!(
        verdict(&c).0,
        Verdict::NotCertified(
            "a prefetched loop whose certificate is rejected: deadOK (P3)".into()
        )
    );
    c.speculate = true;
    assert_eq!(verdict(&c).0, Verdict::Safe);
}

/// Mutant (`rc`, fission): the carried part reads what earlier items' rests write.
#[test]
fn a_carried_part_that_reads_the_rest_is_rejected() {
    let mut c = fan_out();
    c.carried = node(&["p/out"], &["n/batch/$item"]);
    assert_eq!(
        verdict(&c).0,
        Verdict::NotCertified("a prefetched loop whose certificate is rejected: rc (P3)".into())
    );
}

/// Observed state is hidden, and the verdict says so.
#[test]
fn observed_state_is_hidden() {
    let mut c = fan_out();
    c.pre.writes.push(place("h/ACTIVE"));
    c.pre.observed.push(place("h/ACTIVE"));
    c.speculate = true;
    let (v, lean) = verdict(&c);
    assert_eq!(v, Verdict::SafeButObserved, "{lean}");
    assert!(lean.contains("`h/ACTIVE`"), "{lean}");
}

/// The generator marks the item's own places: the loop's bindings, the prefix's output and
/// exit slot, and the effect whose target is computed from the item.
/// `dead` after fission: the places of a parameter the function owns, which die when the
/// function exits. `$k` is the parameter's type, `$exit` the carried part's way out.
fn dead_of(f: syn::ItemFn) -> Vec<Vec<String>> {
    let mut f = f;
    let r = crate::transform_fn(&mut f, &crate::Options::default());
    let l = r
        .loops
        .iter()
        .find(|l| l.changed)
        .expect("the loop is prefetched");
    let c = l.cert.as_ref().expect("a loop certificate");
    assert!(c.fission, "not split: {}", quote::quote!(#f));
    c.dead.clone()
}

/// A guess inside a prefetched loop, in a region around it, is reported at the loop's line in
/// the source, not at the macro's call site (line 1): kube-client's `Discovery::run` listed
/// `query_apis (line 1)`.
#[test]
fn a_guess_in_a_rewritten_loop_has_its_source_line() {
    let mut f: syn::ItemFn = syn::parse_str(
        "async fn f(c: &C, xs: Vec<u32>) -> Result<u32, E> {
            let a = c.fetch_first().await?;
            let mut out = Vec::new();
            for x in xs {
                let r = c.fetch_one(x).await?;
                out.push(r);
            }
            let b = c.fetch_last().await?;
            Ok(a + b + out.len() as u32)
        }",
    )
    .unwrap();
    let r = crate::transform_fn(&mut f, &crate::Options::default());
    let guessed: Vec<&(usize, String)> = r.regions.iter().flat_map(|g| &g.guessed).collect();
    assert!(
        guessed.iter().any(|(_, g)| g.starts_with("fetch_one")),
        "{guessed:?}"
    );
    assert!(guessed.iter().all(|(l, _)| *l > 1), "{guessed:?}");
}

/// What a function declares is printed as a premise: nothing checks it.
#[test]
fn declared_effects_are_a_printed_premise() {
    let mut c = crate::effects::Config::default();
    assert_eq!(declared_premise(&c), None);
    c.reads = vec!["list_api_groups".into(), "query_apis".into()];
    c.calls = Some(crate::effects::Calls::Read);
    let p = declared_premise(&c).expect("a premise");
    assert!(
        p.contains("`effects(read(list_api_groups, query_apis))` and `calls = read`"),
        "{p}"
    );
    assert!(p.contains("trusted and not checked"), "{p}");
}

#[test]
fn an_owned_parameter_dies_with_the_function() {
    let dead = dead_of(syn::parse_quote! {
        async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
            let mut written = 0;
            for table in tables {
                let Some(path) = pending.remove(&table) else { continue; };
                if path.is_empty() { return Err(E); }
                written += tokio::fs::read(&path).await?.len();
            }
            Ok(written)
        }
    });
    assert!(
        dead.iter()
            .any(|p| p.get(1).is_some_and(|n| n == "pending")),
        "{dead:?}"
    );
}

/// Mutants, one per rule: each leaves `dead` empty.
#[test]
fn a_borrowed_moved_shadowed_or_broken_out_parameter_is_not_dead() {
    // Borrowed from the caller: it outlives the exit.
    let borrowed = dead_of(syn::parse_quote! {
        async fn f(pending: &mut BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
            let mut written = 0;
            for table in tables {
                let Some(path) = pending.remove(&table) else { continue; };
                if path.is_empty() { return Err(E); }
                written += tokio::fs::read(&path).await?.len();
            }
            Ok(written)
        }
    });
    assert_eq!(borrowed, Vec::<Vec<String>>::new());
    // A `break`: the function goes on, and so does `pending`.
    let broken = dead_of(syn::parse_quote! {
        async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
            let mut written = 0;
            for table in tables {
                let Some(path) = pending.remove(&table) else { continue; };
                if path.is_empty() { break; }
                written += tokio::fs::read(&path).await?.len();
            }
            Ok(written + pending.len())
        }
    });
    assert_eq!(broken, Vec::<Vec<String>>::new());
    // Moved into the returned value.
    let moved = dead_of(syn::parse_quote! {
        async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
            let mut written = 0;
            for table in tables {
                let Some(path) = pending.remove(&table) else { continue; };
                if path.is_empty() { return Err(E::Left(pending)); }
                written += tokio::fs::read(&path).await?.len();
            }
            Ok(written)
        }
    });
    assert_eq!(moved, Vec::<Vec<String>>::new());
    // A handle, not an owning type: its value is shared, and outlives the function.
    for (ty, owning) in [
        (syn::parse_quote!(BTreeMap<u32, String>), true),
        (syn::parse_quote!(Vec<Option<u64>>), true),
        (syn::parse_quote!(Arc<Mutex<BTreeMap<u32, String>>>), false),
        (syn::parse_quote!(Vec<Rc<RefCell<u32>>>), false),
        (syn::parse_quote!(&mut Vec<u32>), false),
        (syn::parse_quote!(File), false),
    ] {
        let t: syn::Type = ty;
        assert_eq!(crate::owning(&t), owning, "{}", quote::quote!(#t));
    }
}

#[test]
fn the_generator_marks_each_items_own_places() {
    let mut f: syn::ItemFn = syn::parse_quote! {
        async fn f(names: Vec<String>) -> Result<Vec<u64>, E> {
            let mut out = Vec::new();
            for name in names {
                let size = tokio::fs::read(&name).await?.len();
                out.push(size);
            }
            Ok(out)
        }
    };
    let r = crate::transform_fn(&mut f, &crate::Options::default());
    let l = r
        .loops
        .iter()
        .find(|l| l.changed)
        .expect("the loop is prefetched");
    assert_eq!(l.plan, "loop prefix 1 rest 1 exits 0");
    let c = l.cert.as_ref().expect("a loop certificate");
    let has = |ps: &[Vec<String>], p: &str| ps.contains(&place(p));
    assert!(has(&c.pre.writes, "n/size/$item"), "{c:#?}");
    assert!(has(&c.pre.writes, "x/$item"), "{c:#?}");
    assert!(has(&c.pre.reads, "n/name/$item"), "{c:#?}");
    assert!(
        c.pre
            .reads
            .iter()
            .any(|p| p[0] == "w" && p.last().unwrap() == "$item"),
        "the read of the item's file is the item's own: {c:#?}"
    );
    assert!(
        has(&c.rest.writes, "p/out") && has(&c.rest.reads, "x/$item"),
        "{c:#?}"
    );
    assert_eq!(c.own, vec![place("n/size/$item"), place("x/$item")]);
    assert!(c.exits && c.item_targets);
}

/// The qualifications before the certificate: validated, then no guessed call.
#[test]
fn a_loop_needs_validation_and_no_guess() {
    let l = LoopReport {
        plan: "loop prefix 1 rest 1 exits none".into(),
        ..Default::default()
    };
    assert!(loop_unqualified(&l, &[], false).contains("not validated"));
    let guessed = [(3, "fetch (no complete fact)".to_string())];
    assert_eq!(
        loop_unqualified(&l, &guessed, true),
        "a prefetched loop, guessed: fetch (no complete fact) (line 3)"
    );
}

/// Rests on threads (`… streamed par`): `checkParRests` adds `rr`. `fan_out`'s rests all
/// push to `out`, so they fail it; rests that write only their item's place pass.
#[test]
fn rests_on_threads_need_rr() {
    let (v, lean) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed par");
    assert!(
        matches!(&v, Verdict::NotCertified(why) if why.contains("rr")),
        "{v:?}\n{lean}"
    );
    assert!(
        lean.contains("theorem l1_rejected : PsyncLoop.checkParRests l1 = false"),
        "{lean}"
    );
    let own = LoopCertNodes {
        rest: node(&["n/doubled/$item"], &["n/file/$item"]),
        ..fan_out()
    };
    let (v, lean) = verdict_of(&own, "loop prefix 1 rest 1 exits 0 streamed par");
    assert_eq!(v, Verdict::Safe, "{lean}");
    assert!(
        lean.contains("theorem l1_ok : PsyncLoop.checkParRests l1 = true")
            && lean.contains("ParLoopRegion.agree_par"),
        "{lean}"
    );
    // Streamed but on one thread, the same rests need no `rr`.
    let (v, _) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed");
    assert_eq!(v, Verdict::Safe);
}

/// A loop with streamed rests is certified by the same check, and its Lean says which
/// theorem gives the certificate its meaning for that order.
#[test]
fn a_streamed_loop_is_certified_by_the_same_check() {
    let (v, lean) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed");
    assert_eq!(v, Verdict::Safe, "{lean}");
    assert!(lean.contains("LoopRegion.agree_streamed"), "{lean}");
    let (_, plain) = verdict(&fan_out());
    assert!(!plain.contains("agree_streamed"), "{plain}");
    // Mutant (`rp`) streamed: still rejected.
    let mut c = fan_out();
    c.pre.reads.push(place("p/out"));
    let (v, lean) = verdict_of(&c, "loop prefix 1 rest 1 exits 0 streamed");
    assert_ne!(v, Verdict::Safe, "{lean}");
}
