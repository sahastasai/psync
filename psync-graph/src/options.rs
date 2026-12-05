//! `#[psync::graph(..)]`'s options: what each means, and parsing them.

use super::*;

/// Options from `#[psync::graph(bound = N, explain, off, crate = path)]`.
#[derive(Clone, Debug)]
pub struct Options {
    /// Compile the function as written (hints are only removed), for comparisons.
    pub off: bool,
    /// Maximum loop iterations running ahead at once (default 16).
    pub bound: usize,
    /// Print the dependency graph to stderr at expansion time.
    pub explain: bool,
    /// Path to the psync crate in generated code (default `::psync`).
    pub krate: TokenStream,
    /// `strict`, `speculate` and `effects(read(..), write(..), ordered(..))`.
    pub effects: EffectConfig,
    /// `yield_every = N`: every loop of async code yields to the executor every `N` iterations.
    pub yield_every: Option<u32>,
    /// Compile the function as written, timing every statement that awaits (`psync::profile`).
    pub profile: bool,
    /// Files are compared by what they are (device and inode, resolved path) at run time, not by
    /// how their paths are spelled. On by default; `path_text` turns it off.
    pub owned_files: bool,
    /// `baseline = resync`: schedule the way an earlier tool would, for comparisons only.
    pub baseline: Option<Baseline>,
    /// `snapshot(kv)`: run the body against a `psync::snapshot::Snapshot` of `kv`, commit at the
    /// end if nothing it read has changed, and run it again in program order if something has.
    pub snapshot: Option<syn::Ident>,
}

/// Earlier tools' rules, applied to the same code so their speedups can be measured against
/// psync's (book: *What is new, and what is not*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Baseline {
    /// ReSynchronizer (Arteca, Tip and Schäfer, ECOOP 2021): awaits are started early and awaited
    /// late within one block, never across a loop or a branch; effects are one per environment
    /// (all files, all network), so any write orders every access to its environment; no
    /// run-time checks and no hints.
    Resync,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            off: false,
            bound: 16,
            explain: false,
            krate: quote!(::psync),
            effects: EffectConfig::default(),
            yield_every: None,
            profile: false,
            owned_files: true,
            baseline: None,
            snapshot: None,
        }
    }
}

/// The three forms an option takes: `name`, `name(..)`, `name = value`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Form {
    Flag,
    List,
    Value,
}

/// Every option `#[psync::graph(..)]` accepts: its name, its form, how the error message shows
/// it, and an example that parses. [`Options::parse`] accepts an option only if it is listed
/// here, and builds its error message from this table; the test `every_listed_option_parses`
/// parses each example, so a listed option the parser does not handle fails it. The two cannot
/// drift apart.
pub(crate) const OPTIONS: &[(&str, Form, &str, &str)] = &[
    ("bound", Form::Value, "bound = N", "bound = 4"),
    ("explain", Form::Flag, "explain", "explain"),
    ("off", Form::Flag, "off", "off"),
    ("strict", Form::Flag, "strict", "strict"),
    ("guess", Form::Flag, "guess", "guess"),
    (
        "guess",
        Form::Value,
        "guess = none | verbs | all",
        "guess = verbs",
    ),
    (
        "calls",
        Form::Value,
        "calls = read | write | write_independent | independent",
        "calls = read",
    ),
    ("speculate", Form::Flag, "speculate", "speculate"),
    (
        "effects",
        Form::List,
        "effects(read(..), write(..), ordered(..))",
        "effects(read(a), write(b), ordered(c))",
    ),
    ("observe", Form::List, "observe(x, ..)", "observe(log)"),
    (
        "consistency",
        Form::Value,
        "consistency = strict | assumed",
        "consistency = strict",
    ),
    ("snapshot", Form::List, "snapshot(kv)", "snapshot(kv)"),
    (
        "baseline",
        Form::Value,
        "baseline = resync",
        "baseline = resync",
    ),
    (
        "yield_every",
        Form::Value,
        "yield_every = N",
        "yield_every = 8",
    ),
    ("profile", Form::Flag, "profile", "profile"),
    ("owned_files", Form::Flag, "owned_files", "owned_files"),
    ("path_text", Form::Flag, "path_text", "path_text"),
    ("crate", Form::Value, "crate = path", "crate = ::psync"),
];

/// An option's name and form, as written.
pub(crate) fn shape(meta: &syn::Meta) -> (String, Form) {
    let (path, form) = match meta {
        syn::Meta::Path(p) => (p, Form::Flag),
        syn::Meta::List(l) => (&l.path, Form::List),
        syn::Meta::NameValue(nv) => (&nv.path, Form::Value),
    };
    (path.to_token_stream().to_string(), form)
}

/// "expected `bound = N`, `explain`, .. or `crate = path`", from [`OPTIONS`].
pub(crate) fn expected_options() -> String {
    let shown: Vec<String> = OPTIONS
        .iter()
        .map(|(_, _, s, _)| format!("`{s}`"))
        .collect();
    let (last, rest) = shown.split_last().expect("options");
    format!("expected {} or {last}", rest.join(", "))
}

impl Options {
    /// Parse the attribute's arguments.
    pub fn parse(attr: TokenStream) -> syn::Result<Self> {
        let mut options = Options::default();
        if let Some(level) = effects::Guess::from_env() {
            options.effects.guess = level;
        }
        let metas = Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated.parse2(attr)?;
        for meta in metas {
            let (name, form) = shape(&meta);
            if !OPTIONS.iter().any(|(n, f, ..)| *n == name && *f == form) {
                return Err(syn::Error::new_spanned(meta, expected_options()));
            }
            match &meta {
                syn::Meta::Path(p) if p.is_ident("explain") => options.explain = true,
                syn::Meta::List(l) if l.path.is_ident("snapshot") => {
                    let kv: syn::Ident = l.parse_args()?;
                    options.effects.snapshot = Some(kv.to_string());
                    options.snapshot = Some(kv);
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("consistency") => match &nv.value {
                    Expr::Path(p) if p.path.is_ident("strict") => {
                        options.effects.consistency_strict = true
                    }
                    Expr::Path(p) if p.path.is_ident("assumed") => {}
                    v => {
                        return Err(syn::Error::new_spanned(
                            v,
                            "expected `consistency = strict` or `consistency = assumed`",
                        ));
                    }
                },
                syn::Meta::Path(p) if p.is_ident("off") => options.off = true,
                syn::Meta::Path(p) if p.is_ident("profile") => options.profile = true,
                syn::Meta::Path(p) if p.is_ident("owned_files") => options.owned_files = true,
                syn::Meta::Path(p) if p.is_ident("path_text") => options.owned_files = false,
                syn::Meta::Path(p) if p.is_ident("strict") => options.effects.strict = true,
                syn::Meta::Path(p) if p.is_ident("guess") => {
                    options.effects.guess = effects::Guess::All;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("guess") => {
                    use effects::Guess;
                    let name = match &nv.value {
                        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                        _ => None,
                    };
                    options.effects.guess = match name.as_deref() {
                        Some("none") => Guess::None,
                        Some("verbs") => Guess::Verbs,
                        Some("all") => Guess::All,
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "expected `guess`, `guess = verbs`, `guess = all` or `guess = none`",
                            ));
                        }
                    };
                }
                syn::Meta::Path(p) if p.is_ident("speculate") => options.effects.speculate = true,
                syn::Meta::List(list) if list.path.is_ident("effects") => {
                    list.parse_nested_meta(|kind| {
                        let target = if kind.path.is_ident("read") {
                            &mut options.effects.reads
                        } else if kind.path.is_ident("write") {
                            &mut options.effects.writes
                        } else if kind.path.is_ident("ordered") {
                            &mut options.effects.ordered
                        } else {
                            return Err(
                                kind.error("expected `read(..)`, `write(..)` or `ordered(..)`")
                            );
                        };
                        kind.parse_nested_meta(|verb| {
                            let name = verb
                                .path
                                .get_ident()
                                .ok_or_else(|| verb.error("expected a method or function name"))?;
                            target.push(name.to_string());
                            Ok(())
                        })
                    })?;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("calls") => {
                    use crate::effects::Calls;
                    let name = match &nv.value {
                        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                        _ => None,
                    };
                    options.effects.calls = Some(match name.as_deref() {
                        Some("read") => Calls::Read,
                        Some("write") => Calls::Write,
                        Some("write_independent") => Calls::WriteIndependent,
                        Some("independent") => Calls::Independent,
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "expected `calls = read`, `write`, `write_independent` or \
                                 `independent`",
                            ));
                        }
                    });
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("baseline") => match &nv.value {
                    Expr::Path(p) if p.path.is_ident("resync") => {
                        options.baseline = Some(Baseline::Resync);
                    }
                    _ => {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "expected `baseline = resync`",
                        ));
                    }
                },
                // `observe(log, PEAK)`: hidden state measured on purpose.
                syn::Meta::List(list) if list.path.is_ident("observe") => {
                    list.parse_nested_meta(|name| {
                        let id = name
                            .path
                            .get_ident()
                            .ok_or_else(|| name.error("expected a binding or static name"))?;
                        options.effects.observe.push(id.to_string());
                        Ok(())
                    })?;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("bound") => {
                    let Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(n),
                        ..
                    }) = &nv.value
                    else {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "bound must be an integer",
                        ));
                    };
                    options.bound = n.base10_parse()?;
                    if options.bound == 0 {
                        return Err(syn::Error::new_spanned(n, "bound must be at least 1"));
                    }
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("yield_every") => {
                    let Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(n),
                        ..
                    }) = &nv.value
                    else {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "yield_every must be an integer",
                        ));
                    };
                    let n: u32 = n.base10_parse()?;
                    if n == 0 {
                        return Err(syn::Error::new_spanned(
                            nv,
                            "yield_every must be at least 1",
                        ));
                    }
                    options.yield_every = Some(n);
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("crate") => {
                    options.krate = nv.value.to_token_stream();
                    options.effects.krate =
                        Some(options.krate.to_string().split_whitespace().collect());
                }
                // Listed in `OPTIONS` but not parsed: `every_listed_option_parses` fails.
                _ => {
                    return Err(syn::Error::new_spanned(
                        meta,
                        format!("psync: option `{name}` is listed but not parsed"),
                    ));
                }
            }
        }
        Ok(options)
    }
}
