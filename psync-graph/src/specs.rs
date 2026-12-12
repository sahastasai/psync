//! Resource specs: what a method of a resource type does, declared instead of guessed.
//!
//! One form, `Type::method = access`, with four carriers:
//!
//! - **shipped** by psync for open standards (the tables in [`SHIPPED`]);
//! - **per project**, in the `[spec]` table of the crate's `psync.toml`;
//! - **at first use**, `#[psync::spec(read)]` on a statement, remembered for later uses of the
//!   same method in the same function;
//! - **exported by a crate** on its method definitions (later; read by the driver).
//!
//! An access is `read`, `write` or `ordered`, optionally with arguments:
//! `write(target = 0)` (argument 0 names the target), `write(commutes)` (two calls of this
//! method commute with each other: counters, set-adds). `Type` is the receiver's type as
//! written (its last path segment), or `*` for any receiver.
//!
//! The macro sees tokens only. It knows a receiver's type when the receiver is a parameter or a
//! `let` with a written type. A typed spec whose receiver type is not known is applied only
//! where it is more cautious than the name's guess, which only adds order.

use crate::effects::Kind;
use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use syn::Expr;
use syn::visit::Visit;

/// What a spec says a call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Access {
    pub kind: Kind,
    /// The order of two such calls is observable even on different targets (`send`, `append`).
    pub ordered: bool,
    /// The argument that names the target (0 is the first argument after the receiver).
    pub target: Option<usize>,
    /// Two calls of this method commute with each other.
    pub commutes: bool,
}

impl Access {
    /// How cautious an access is: an ordered write orders the most, a read the least.
    pub fn rank(&self) -> u8 {
        match (self.kind, self.ordered) {
            (Kind::Read, _) => 1,
            (Kind::Write, false) => 2,
            (Kind::Write, true) => 3,
        }
    }

    /// As written in a spec.
    pub fn shown(&self) -> String {
        let base = match (self.kind, self.ordered) {
            (Kind::Read, _) => "read",
            (Kind::Write, false) => "write",
            (Kind::Write, true) => "ordered",
        };
        let mut args = Vec::new();
        if let Some(t) = self.target {
            args.push(format!("target = {t}"));
        }
        if self.commutes {
            args.push("commutes".into());
        }
        if args.is_empty() {
            base.into()
        } else {
            format!("{base}({})", args.join(", "))
        }
    }
}

/// Which receivers a spec covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Receiver {
    /// `*::method`: any receiver.
    Any,
    /// `Type::method`: receivers of this type (last path segment).
    Type(String),
    /// A first-use spec on a receiver whose type is not written: this receiver expression only.
    Path(String),
}

/// `(line, column)` of a span's start: from proc-macro2's own locations (the `cli` tools and
/// tests), or from the compiler inside the macro. `(0, 0)` when neither knows.
pub(crate) fn pos(span: Span) -> (usize, usize) {
    #[cfg(feature = "cli")]
    {
        let s = span.start();
        if s.line > 0 {
            return (s.line, s.column);
        }
    }
    if proc_macro::is_available() {
        let s = span.unwrap();
        return (s.line(), s.column());
    }
    let _ = span;
    (0, 0)
}

/// Where a spec was declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// psync's own table for an open standard (`redis`, `s3`).
    Shipped(&'static str),
    /// `psync.toml`, at a line.
    Toml(usize),
    /// `#[psync::spec(..)]` at a `(line, column)`.
    FirstUse((usize, usize)),
}

impl Origin {
    /// For reports and errors.
    pub fn shown(&self) -> String {
        match self {
            Origin::Shipped(table) => format!("psync {table}"),
            Origin::Toml(line) => format!("psync.toml:{line}"),
            Origin::FirstUse((line, _)) => format!("first use, line {line}"),
        }
    }
}

/// One declared spec.
#[derive(Clone, Debug)]
pub(crate) struct Spec {
    pub receiver: Receiver,
    pub method: String,
    pub access: Access,
    pub origin: Origin,
    /// For a first-use spec, the `(line, column)` of the call it is written on.
    pub site: Option<(usize, usize)>,
}

impl Spec {
    fn key(&self) -> String {
        let r = match &self.receiver {
            Receiver::Any => "*".to_string(),
            Receiver::Type(t) => t.clone(),
            Receiver::Path(p) => format!("`{p}`"),
        };
        format!("{r}::{}", self.method)
    }
}

/// Parse an access: `read`, `write(target = 0)`, `ordered`, `write(commutes)`.
pub(crate) fn parse_access(tokens: TokenStream) -> syn::Result<Access> {
    let meta: syn::Meta = syn::parse2(tokens)?;
    let word = meta
        .path()
        .get_ident()
        .map(|i| i.to_string())
        .unwrap_or_default();
    let (kind, ordered) = match word.as_str() {
        "read" => (Kind::Read, false),
        "write" => (Kind::Write, false),
        "ordered" => (Kind::Write, true),
        _ => {
            return Err(syn::Error::new_spanned(
                meta.path(),
                "expected `read`, `write` or `ordered`",
            ));
        }
    };
    let mut access = Access {
        kind,
        ordered,
        target: None,
        commutes: false,
    };
    match &meta {
        syn::Meta::Path(_) => {}
        syn::Meta::List(list) => list.parse_nested_meta(|m| {
            if m.path.is_ident("commutes") {
                access.commutes = true;
                Ok(())
            } else if m.path.is_ident("target") {
                let n: syn::LitInt = m.value()?.parse()?;
                access.target = Some(n.base10_parse()?);
                Ok(())
            } else {
                Err(m.error("expected `target = N` or `commutes`"))
            }
        })?,
        syn::Meta::NameValue(nv) => {
            return Err(syn::Error::new_spanned(
                nv,
                "expected `read`, `write(..)` or `ordered`",
            ));
        }
    }
    Ok(access)
}

/// Parse `Type::method = access` (a line of a table, or a `psync.toml` entry joined back up).
fn parse_line(text: &str, origin: Origin) -> Result<Spec, String> {
    let (key, value) = text
        .split_once('=')
        .ok_or_else(|| format!("expected `Type::method = access`, found `{text}`"))?;
    let (ty, method) = key
        .trim()
        .rsplit_once("::")
        .ok_or_else(|| format!("expected `Type::method`, found `{}`", key.trim()))?;
    let ty = ty.trim();
    let receiver = if ty == "*" {
        Receiver::Any
    } else {
        Receiver::Type(ty.rsplit("::").next().unwrap_or(ty).to_string())
    };
    let tokens: TokenStream = value.trim().parse().map_err(|e| format!("{e}"))?;
    let access = parse_access(tokens).map_err(|e| e.to_string())?;
    Ok(Spec {
        receiver,
        method: method.trim().to_string(),
        access,
        origin,
        site: None,
    })
}

// ANCHOR: shipped
/// psync's own specs for open standards, in the spec form. Redis commands by their method names
/// in the `redis` crate; Amazon S3 operations by their names in `aws-sdk-s3`.
pub(crate) const SHIPPED: &[(&str, &str)] = &[
    ("s3", "*::get_object = read(target = 0)"),
    ("s3", "*::head_object = read(target = 0)"),
    ("s3", "*::list_objects_v2 = read(target = 0)"),
    ("s3", "*::list_objects = read(target = 0)"),
    ("s3", "*::get_object_attributes = read(target = 0)"),
    ("s3", "*::put_object = write(target = 0)"),
    ("s3", "*::copy_object = write(target = 0)"),
    ("s3", "*::delete_object = write(target = 0)"),
    ("s3", "*::delete_objects = write(target = 0)"),
    ("s3", "*::create_multipart_upload = write(target = 0)"),
    ("s3", "*::upload_part = write(target = 0)"),
    ("s3", "*::complete_multipart_upload = write(target = 0)"),
    ("s3", "*::abort_multipart_upload = write(target = 0)"),
];
// ANCHOR_END: shipped

/// The shipped specs, parsed once. Redis comes from the command lists in `effects/names.rs`, so the
/// lists stay the one source the driver also uses.
pub(crate) fn shipped() -> &'static [Spec] {
    static SPECS: std::sync::OnceLock<Vec<Spec>> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| {
        let mut specs: Vec<Spec> = SHIPPED
            .iter()
            .map(|(table, line)| {
                parse_line(line, Origin::Shipped(table)).expect("shipped specs parse")
            })
            .collect();
        for (names, kind, ordered) in crate::effects::redis_tables() {
            for name in names {
                specs.push(Spec {
                    receiver: Receiver::Any,
                    method: (*name).to_string(),
                    access: Access {
                        kind,
                        ordered,
                        target: Some(0),
                        commutes: false,
                    },
                    origin: Origin::Shipped("redis"),
                    site: None,
                });
            }
        }
        specs
    })
}

/// Read the `[spec]` table of a `psync.toml`: `"Type::method" = "access"` per line.
pub(crate) fn parse_toml(text: &str) -> Result<Vec<Spec>, String> {
    let mut specs = Vec::new();
    let mut in_spec = false;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_spec = line == "[spec]";
            continue;
        }
        if !in_spec {
            continue;
        }
        let unquote = |s: &str| s.trim().trim_matches('"').to_string();
        let (k, v) = line.split_once('=').ok_or_else(|| {
            format!(
                "psync.toml:{}: expected `\"Type::method\" = \"access\"`",
                i + 1
            )
        })?;
        let spec = parse_line(
            &format!("{} = {}", unquote(k), unquote(v)),
            Origin::Toml(i + 1),
        )
        .map_err(|e| format!("psync.toml:{}: {e}", i + 1))?;
        specs.push(spec);
    }
    Ok(specs)
}

/// The project's specs: `psync.toml` beside the crate's `Cargo.toml` (in `dir`, or else the
/// directory cargo names in `CARGO_MANIFEST_DIR`), if there is one.
fn project(dir: Option<&std::path::Path>) -> Result<(Vec<Spec>, Option<String>), String> {
    let env = std::env::var_os("CARGO_MANIFEST_DIR");
    let Some(dir) = dir.or(env.as_deref().map(std::path::Path::new)) else {
        return Ok((Vec::new(), None));
    };
    let path = dir.join("psync.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok((
            parse_toml(&text)?,
            Some(path.to_string_lossy().into_owned()),
        )),
        Err(_) => Ok((Vec::new(), None)),
    }
}

/// The last path segment of a written type, through references and smart pointers:
/// `&mut Search`, `Arc<es::Search>`, `&Box<Search>` all give `Search`.
pub(crate) fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(r) => type_name(&r.elem),
        syn::Type::Paren(p) => type_name(&p.elem),
        syn::Type::Path(p) => {
            let last = p.path.segments.last()?;
            let wrapper = matches!(
                last.ident.to_string().as_str(),
                "Arc" | "Rc" | "Box" | "Mutex" | "RwLock"
            );
            if wrapper
                && let syn::PathArguments::AngleBracketed(a) = &last.arguments
                && let Some(syn::GenericArgument::Type(inner)) = a.args.first()
            {
                return type_name(inner);
            }
            Some(last.ident.to_string())
        }
        _ => None,
    }
}

/// The specs one function is scheduled with: the project's, its first-use hints, and the
/// written types of its parameters and typed `let`s.
#[derive(Clone, Debug, Default)]
pub struct Specs {
    pub(crate) declared: Vec<Spec>,
    /// Receiver name -> type name, for names with a written type.
    pub(crate) types: std::collections::HashMap<String, String>,
    /// `psync.toml`'s path, so the generated code can make cargo rebuild when it changes.
    pub(crate) toml: Option<String>,
}

/// Collect the specs for `function`, and check that no two declared specs disagree.
pub(crate) fn prepare(function: &syn::ItemFn, dir: Option<&std::path::Path>) -> syn::Result<Specs> {
    let (mut declared, toml) = project(dir).map_err(|e| syn::Error::new(Span::call_site(), e))?;
    let mut types = std::collections::HashMap::new();
    for input in &function.sig.inputs {
        if let syn::FnArg::Typed(t) = input
            && let syn::Pat::Ident(p) = &*t.pat
            && let Some(name) = type_name(&t.ty)
        {
            types.insert(p.ident.to_string(), name);
        }
    }
    struct Walk<'a> {
        types: &'a mut std::collections::HashMap<String, String>,
        found: Vec<syn::Result<Spec>>,
    }
    impl<'ast> Visit<'ast> for Walk<'_> {
        fn visit_local(&mut self, l: &'ast syn::Local) {
            if let syn::Pat::Type(pt) = &l.pat
                && let syn::Pat::Ident(p) = &*pt.pat
                && let Some(name) = type_name(&pt.ty)
            {
                self.types.insert(p.ident.to_string(), name);
            }
            if let Some(init) = &l.init {
                self.hints(&l.attrs, &init.expr);
            }
            syn::visit::visit_local(self, l);
        }
        fn visit_stmt(&mut self, s: &'ast syn::Stmt) {
            if let syn::Stmt::Expr(e, _) = s {
                self.hints(crate::classify::expr_attrs(e), e);
            }
            syn::visit::visit_stmt(self, s);
        }
    }
    impl Walk<'_> {
        fn hints(&mut self, attrs: &[syn::Attribute], e: &Expr) {
            for a in attrs
                .iter()
                .filter(|a| crate::classify::is_psync_attr(a, "spec"))
            {
                self.found.push(first_use(a, e, self.types));
            }
        }
    }
    let mut walk = Walk {
        types: &mut types,
        found: Vec::new(),
    };
    walk.visit_block(&function.block);
    for spec in walk.found {
        declared.push(spec?);
    }
    // Two declared specs for the same method on the same receivers must agree.
    for (i, a) in declared.iter().enumerate() {
        for b in &declared[..i] {
            if a.method == b.method && a.receiver == b.receiver && a.access != b.access {
                let span = match a.origin {
                    Origin::FirstUse(_) => first_use_span(function, a),
                    _ => Span::call_site(),
                };
                return Err(syn::Error::new(
                    span,
                    format!(
                        "conflicting specs for `{}`: `{}` ({}) and `{}` ({})",
                        a.key(),
                        b.access.shown(),
                        b.origin.shown(),
                        a.access.shown(),
                        a.origin.shown(),
                    ),
                ));
            }
        }
    }
    Ok(Specs {
        declared,
        types,
        toml,
    })
}

/// The span of the `#[psync::spec]` attribute behind a first-use spec, for errors.
fn first_use_span(function: &syn::ItemFn, spec: &Spec) -> Span {
    let Origin::FirstUse(at) = spec.origin else {
        return Span::call_site();
    };
    struct Find((usize, usize), Option<Span>);
    impl<'ast> Visit<'ast> for Find {
        fn visit_attribute(&mut self, a: &'ast syn::Attribute) {
            if self.1.is_none()
                && crate::classify::is_psync_attr(a, "spec")
                && pos(syn::spanned::Spanned::span(a)) == self.0
            {
                self.1 = Some(syn::spanned::Spanned::span(a));
            }
        }
    }
    let mut f = Find(at, None);
    f.visit_block(&function.block);
    f.1.unwrap_or_else(Span::call_site)
}

/// `#[psync::spec(read)]` or `#[psync::spec(method = read)]` on a statement whose value is `e`.
fn first_use(
    attr: &syn::Attribute,
    e: &Expr,
    types: &std::collections::HashMap<String, String>,
) -> syn::Result<Spec> {
    let at = pos(syn::spanned::Spanned::span(attr));
    let calls = method_calls(e);
    let tokens = match &attr.meta {
        syn::Meta::List(l) => l.tokens.clone(),
        _ => {
            return Err(syn::Error::new_spanned(
                attr,
                "expected `#[psync::spec(read)]` or `#[psync::spec(method = read)]`",
            ));
        }
    };
    // `method = access`, or a bare access when the statement calls exactly one method.
    let named: Option<(syn::Ident, TokenStream)> = {
        let mut it = tokens.clone().into_iter();
        match (it.next(), it.next()) {
            (Some(proc_macro2::TokenTree::Ident(i)), Some(proc_macro2::TokenTree::Punct(p)))
                if p.as_char() == '=' =>
            {
                Some((i, it.collect()))
            }
            _ => None,
        }
    };
    let (call, access) = match named {
        Some((method, rest)) => {
            let call = calls.iter().find(|m| m.method == method).ok_or_else(|| {
                syn::Error::new_spanned(&method, format!("this statement does not call `{method}`"))
            })?;
            (*call, parse_access(rest)?)
        }
        None => {
            let [call] = calls.as_slice() else {
                return Err(syn::Error::new_spanned(
                    attr,
                    "this statement calls several methods: name one, as in \
                     `#[psync::spec(post_search = read)]`",
                ));
            };
            (*call, parse_access(tokens)?)
        }
    };
    let root = root_of(&call.receiver);
    let receiver = match root.as_deref().and_then(|r| types.get(r)) {
        Some(t) => Receiver::Type(t.clone()),
        None => Receiver::Path(call.receiver.to_token_stream().to_string()),
    };
    Ok(Spec {
        receiver,
        method: call.method.to_string(),
        access,
        origin: Origin::FirstUse(at),
        site: Some(pos(call.method.span())),
    })
}

/// The method calls of an expression's call chains, outermost first.
fn method_calls(e: &Expr) -> Vec<&syn::ExprMethodCall> {
    struct V<'a>(Vec<&'a syn::ExprMethodCall>);
    impl<'a> Visit<'a> for V<'a> {
        fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
            self.0.push(m);
            syn::visit::visit_expr_method_call(self, m);
        }
        fn visit_expr_closure(&mut self, _: &'a syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'a syn::ExprAsync) {}
    }
    let mut v = V(Vec::new());
    v.visit_expr(e);
    v.0
}

/// The variable a receiver expression starts from: `es` in `es.inner.search(..)`.
fn root_of(e: &Expr) -> Option<String> {
    match e {
        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
        Expr::Field(f) => root_of(&f.base),
        Expr::Reference(r) => root_of(&r.expr),
        Expr::Paren(p) => root_of(&p.expr),
        _ => None,
    }
}

/// The spec a declared or shipped table gives a call, and whether it is certain.
pub(crate) struct Applied<'a> {
    pub spec: &'a Spec,
    /// Whether the call is known to be on the spec's receivers. An uncertain spec is used only
    /// where it is more cautious than the name's guess.
    pub certain: bool,
    pub remembered: bool,
}

impl Specs {
    /// The declared spec for a call of `method` on `receiver`, at `line`.
    /// `at` is the call's `(line, column)`: a first-use spec covers calls from its own statement on.
    pub(crate) fn declared_for(
        &self,
        receiver: &Expr,
        method: &str,
        at: (usize, usize),
    ) -> Option<Applied<'_>> {
        let text = receiver.to_token_stream().to_string();
        let ty = root_of(receiver).and_then(|r| self.types.get(&r).cloned());
        let mut best: Option<Applied<'_>> = None;
        for spec in self.declared.iter().filter(|s| s.method == method) {
            if let Origin::FirstUse(first) = spec.origin
                && at < first
            {
                continue; // remembered from its first use on, not before
            }
            let certain = match (&spec.receiver, &ty) {
                (Receiver::Any, _) => Some(true),
                (Receiver::Type(t), Some(known)) => (t == known).then_some(true),
                (Receiver::Type(_), None) => Some(false),
                (Receiver::Path(p), _) => (*p == text).then_some(true),
            };
            let Some(certain) = certain else { continue };
            // Remembered: a call other than the one the hint is written on.
            let remembered = spec.site.is_some_and(|site| site != at);
            let better = best.as_ref().is_none_or(|b| certain && !b.certain);
            if better {
                best = Some(Applied {
                    spec,
                    certain,
                    remembered,
                });
            }
        }
        best
    }
}

/// The shipped spec for a method name, matched as psync's tables always were: the whole name,
/// or its first word (`xadd` for `xadd_maxlen`).
pub(crate) fn shipped_for(method: &str, word: &str) -> Option<&'static Spec> {
    let all = shipped();
    all.iter().find(|s| s.method == method).or_else(|| {
        all.iter()
            .find(|s| s.origin == Origin::Shipped("redis") && s.method == word)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accesses_parse_and_show() {
        for text in [
            "read",
            "write",
            "ordered",
            "write(target = 1)",
            "write(commutes)",
            "write(target = 0, commutes)",
        ] {
            let a = parse_access(text.parse().unwrap()).unwrap();
            assert_eq!(a.shown(), text);
        }
        assert!(parse_access("delete".parse().unwrap()).is_err());
        assert!(parse_access("read(fast)".parse().unwrap()).is_err());
    }

    #[test]
    fn toml_spec_table() {
        let text = "[package]\nname = \"x\"\n\n[spec]\n# searches are sent as POST\n\"es::Search::post_search\" = \"read\"\n\"*::incr_counter\" = \"write(commutes)\"\n";
        let specs = parse_toml(text).unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].receiver, Receiver::Type("Search".into()));
        assert_eq!(specs[0].origin, Origin::Toml(6));
        assert!(specs[1].access.commutes);
        assert!(
            parse_toml("[spec]\n\"Search::x\" = \"maybe\"\n")
                .unwrap_err()
                .contains("psync.toml:2")
        );
    }

    #[test]
    fn shipped_tables_parse() {
        assert!(
            shipped()
                .iter()
                .any(|s| s.method == "put_object" && s.access.kind == Kind::Write)
        );
        assert!(
            shipped()
                .iter()
                .any(|s| s.origin == Origin::Shipped("redis"))
        );
    }

    /// Schedule `f` with the specs of a `psync.toml` holding `toml`, as the macro would.
    fn run(f: syn::ItemFn, toml: &str) -> syn::Result<crate::Report> {
        // One directory per call: tests run in parallel, and several name their function `f`.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("psync-specs-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("psync.toml"), toml).unwrap();
        let mut options = crate::Options::default();
        crate::prepare_specs_in(&f, &mut options, Some(&dir))?;
        let mut f = f;
        Ok(crate::transform_fn(&mut f, &options))
    }

    fn effects(r: &crate::Report) -> Vec<String> {
        r.regions[0]
            .nodes
            .iter()
            .flat_map(|n| n.effects.clone())
            .collect()
    }

    #[test]
    fn toml_spec_on_a_written_type_lets_two_searches_overlap() {
        let f: syn::ItemFn = syn::parse_quote! {
            async fn search(es: &Search, a: &str, b: &str) -> Result<u32, E> {
                let x = es.post_search(a).await?;
                let y = es.post_search(b).await?;
                Ok(x + y)
            }
        };
        let toml = "[spec]\n\"es::Search::post_search\" = \"read\"\n";
        let r = run(f.clone(), toml).unwrap();
        assert!(r.regions[0].changed);
        assert!(effects(&r).iter().all(|e| e.contains("spec: psync.toml:2")));
        // Without the spec the name says `post`: a write, and the searches stay in order.
        assert!(!run(f, "").unwrap().regions[0].changed);
    }

    #[test]
    fn typed_spec_on_an_unknown_receiver_only_adds_caution() {
        // `self.api`'s type is not written. A `write` spec is more cautious than the name's
        // guess (`get` reads), so it is kept; a `read` spec for `post_search` is not, so the
        // name's guess (a write) stands.
        let f: syn::ItemFn = syn::parse_quote! {
            async fn f(&self, k: &str, j: &str) -> Result<u32, E> {
                let a = self.api.get_or_create(k).await?;
                let b = self.api.post_search(j).await?;
                Ok(a + b)
            }
        };
        let toml = "[spec]\n\"Api::get_or_create\" = \"write\"\n\"Api::post_search\" = \"read\"\n";
        let e = effects(&run(f, toml).unwrap());
        assert!(
            e[0].starts_with("write") && e[0].contains("receiver type unknown"),
            "{e:?}"
        );
        assert!(e[1].starts_with("write") && !e[1].contains("spec"), "{e:?}");
    }

    #[test]
    fn commuting_writes_overlap() {
        let f: syn::ItemFn = syn::parse_quote! {
            async fn f(stats: &Stats) -> Result<(), E> {
                stats.bump("a").await?;
                #[psync::speculate]
                stats.bump("b").await?;
                Ok(())
            }
        };
        assert!(
            run(f.clone(), "[spec]\n\"Stats::bump\" = \"write(commutes)\"\n")
                .unwrap()
                .regions[0]
                .changed
        );
        assert!(
            !run(f, "[spec]\n\"Stats::bump\" = \"write\"\n")
                .unwrap()
                .regions[0]
                .changed
        );
    }

    #[test]
    fn conflicting_declared_specs_name_both_sources() {
        let f: syn::ItemFn = syn::parse_quote! {
            async fn f(stats: &Stats) -> Result<(), E> {
                #[psync::spec(read)]
                stats.bump("a").await?;
                Ok(())
            }
        };
        let err = run(f, "[spec]\n\"Stats::bump\" = \"write(commutes)\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("psync.toml:2") && err.contains("first use"),
            "{err}"
        );
    }

    #[test]
    fn first_use_needs_a_method_name_when_a_statement_calls_several() {
        let f: syn::ItemFn = syn::parse_quote! {
            async fn f(http: &Client, u: &str) -> Result<(), E> {
                #[psync::spec(read)]
                http.post(u).json(&q).send().await?;
                Ok(())
            }
        };
        assert!(run(f, "").unwrap_err().to_string().contains("name one"));
    }

    /// Positions are known to proc-macro2 only with `span-locations` (the `cli` feature).
    #[cfg(feature = "cli")]
    #[test]
    fn first_use_is_remembered_for_later_calls_only() {
        let f: syn::ItemFn = syn::parse_str(
            "async fn f(es: &Search, a: &str, b: &str, c: &str) -> Result<u32, E> {
                let early = es.post_search(c).await?;
                #[psync::spec(read)]
                let x = es.post_search(a).await?;
                let y = es.post_search(b).await?;
                Ok(early + x + y)
            }",
        )
        .unwrap();
        let e = effects(&run(f, "").unwrap());
        assert!(e[0].starts_with("write") && !e[0].contains("spec"), "{e:?}");
        assert!(e[1].contains("spec: first use, line 3"), "{e:?}");
        assert!(
            e[2].contains("spec: remembered from first use, line 3"),
            "{e:?}"
        );
    }

    #[test]
    fn written_types_through_pointers() {
        let t: syn::Type = syn::parse_quote!(&std::sync::Arc<es::Search>);
        assert_eq!(type_name(&t).as_deref(), Some("Search"));
    }
}
