//! Source binding for #1737's replay experiment. AST equality is a freshness check, not refinement.
use std::{fs, path::Path};
use syn::visit::{self, Visit};

fn expanded() -> syn::ItemFn {
    let source = syn::parse_file(include_str!("loop_correspondence.rs")).unwrap();
    let mut f = source
        .items
        .into_iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == "emitted" => Some(f),
            _ => None,
        })
        .unwrap();
    let options = psync_graph::cli::options_of(&f).unwrap();
    let report = psync_graph::transform_fn(&mut f, &options);
    assert_eq!(report.loops.len(), 1);
    assert!(report.loops[0].changed);
    // Compare the same serialized syntax psync-expand publishes, then parse both sides alike.
    let text = prettyplease::unparse(&syn::File {
        shebang: None,
        attrs: Vec::new(),
        items: vec![syn::Item::Fn(f)],
    });
    syn::parse_str(&text).unwrap()
}

#[derive(Default)]
struct Parts {
    prefix: Vec<syn::ExprClosure>,
    replay: Vec<syn::ExprForLoop>,
}
impl<'ast> Visit<'ast> for Parts {
    fn visit_expr_closure(&mut self, e: &'ast syn::ExprClosure) {
        if e.asyncness.is_some() {
            self.prefix.push(e.clone());
        }
        visit::visit_expr_closure(self, e);
    }
    fn visit_expr_for_loop(&mut self, e: &'ast syn::ExprForLoop) {
        self.replay.push(e.clone());
        visit::visit_expr_for_loop(self, e);
    }
}

// The standalone experiment copies these methods with rt:: paths. Compare after just that rewrite.
fn normalize(s: &str) -> syn::Expr {
    syn::parse_str(&s.replace("::psync::__private::", "rt::")).unwrap()
}

#[test]
fn captured_expansion_matches_fresh_emitter() {
    let capture: serde_json::Value =
        serde_json::from_str(include_str!("../docs/evidence/1737/expand.json")).unwrap();
    let old: syn::ItemFn = syn::parse_str(capture["expanded"].as_str().unwrap()).unwrap();
    assert_eq!(old, expanded());
}

#[test]
fn prefix_and_replay_ast_match_the_fresh_emitter() {
    let f = expanded();
    let mut parts = Parts::default();
    parts.visit_item_fn(&f);
    let [prefix] = parts.prefix.as_slice() else {
        panic!("expected one prefix");
    };
    let [replay] = parts.replay.as_slice() else {
        panic!("expected one replay");
    };
    let capture: serde_json::Value =
        serde_json::from_str(include_str!("../docs/evidence/1737/expand.json")).unwrap();
    let mut old = Parts::default();
    old.visit_item_fn(&syn::parse_str(capture["expanded"].as_str().unwrap()).unwrap());
    assert_eq!(prefix, &old.prefix[0]);
    assert_eq!(replay, &old.replay[0]);
    // Check the exact saved slices rather than another handwritten decoder.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = root.join("scripts/charon/replay_emitted/src");
    let original = capture["expanded"].as_str().unwrap();
    let start = original.find("async |(item, delay)| {").unwrap();
    let end = original[start..].find("\n                },").unwrap() + start;
    assert_eq!(
        normalize(&format!("{}}}", &original[start..end])),
        normalize(&fs::read_to_string(p.join("prefix_closure.rs")).unwrap())
    );
    let start = original
        .find("for __psync_item in __psync_items {")
        .unwrap();
    let end = original[start..].find("\n            }").unwrap() + start;
    assert_eq!(
        normalize(&format!("{}}}", &original[start..end])),
        normalize(&fs::read_to_string(p.join("replay_block.rs")).unwrap())
    );
}

#[test]
fn branch_and_rethrow_are_exact_runtime_images() {
    let runtime = syn::parse_file(include_str!("../src/graph_rt.rs")).unwrap();
    let probe =
        syn::parse_file(include_str!("../scripts/charon/replay_emitted/src/lib.rs")).unwrap();
    let copied = probe
        .items
        .into_iter()
        .find_map(|i| match i {
            syn::Item::Mod(m) if m.ident == "rt" => Some(m.content.unwrap().1),
            _ => None,
        })
        .unwrap();
    let select = |items: Vec<syn::Item>| -> Vec<syn::Item> {
        items
            .into_iter()
            .filter(|i| match i {
                syn::Item::Trait(t) => t.ident == "Branch" || t.ident == "Rethrow",
                syn::Item::Struct(s) => s.ident == "ResultResidual",
                syn::Item::Impl(i) => {
                    let trait_name = i
                        .trait_
                        .as_ref()
                        .map(|(_, p, _)| p.segments.last().unwrap().ident.to_string());
                    let ty = match &*i.self_ty {
                        syn::Type::Path(p) => p.path.segments.last().unwrap().ident.to_string(),
                        _ => String::new(),
                    };
                    matches!(
                        (trait_name.as_deref(), ty.as_str()),
                        (Some("Branch"), "Result") | (Some("Rethrow"), "ResultResidual")
                    )
                }
                _ => false,
            })
            .collect()
    };
    let render = |mut items: Vec<syn::Item>| {
        // Definitions may appear in different order; compare each item's serialized syntax.
        for i in &mut items {
            match i {
                syn::Item::Trait(i) => i.attrs.clear(),
                syn::Item::Struct(i) => i.attrs.clear(),
                syn::Item::Impl(i) => i.attrs.clear(),
                _ => unreachable!(),
            }
        }
        let mut texts: Vec<_> = items
            .into_iter()
            .map(|i| {
                prettyplease::unparse(&syn::File {
                    shebang: None,
                    attrs: vec![],
                    items: vec![i],
                })
            })
            .collect();
        texts.sort();
        texts
    };
    let actual = render(select(runtime.items));
    let local = render(select(copied));
    assert_eq!(actual.len(), 5);
    assert_eq!(actual, local);
}
