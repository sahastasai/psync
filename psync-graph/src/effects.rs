//! Effects on the world outside the function: files, the network, other services, processes and
//! the environment.
//!
//! The access analysis ([`crate::access`]) sees the function's own variables and fields. It cannot
//! see that `api.delete(name).await` and `api.create(obj).await` touch the same object on a
//! server, or that `fs::write("a", ..)` and `fs::read("a")` touch the same file: neither statement
//! writes a variable the other reads. This module gives every statement a list of [`Effect`]s,
//! each one an operation of some [`Kind`] on a target in a [`Domain`], recognized from the call:
//!
//! - **Files**: path-qualified calls into a file-system module (`std::fs::write`,
//!   `tokio::fs::read_to_string`, `fs::remove_file`), `File::create`/`File::open`, `OpenOptions`.
//!   The target is the path argument.
//! - **Network**: `TcpStream::connect`, `UdpSocket::bind`, `send_to`, ... on the `net` types.
//! - **Processes**: `Command::new`, `process::exit`, `kill`. A child process may touch anything,
//!   so a process effect conflicts with every other domain.
//! - **Environment**: `env::set_var`, `env::remove_var`, `set_current_dir` write it; `env::var`
//!   reads it.
//! - **Services**: any other awaited call, classified by the verb its name starts with
//!   (`delete_object`, `create`, `post`, `put`, `upload`, `send` write; `get`, `list`, `head`,
//!   `fetch` read). The target domain is the receiver (`self.s3`, `api`), and the target is the
//!   verb's first argument. An awaited free function (`delete_user(id).await`) reaches an unknown
//!   service, which may be any receiver.
//!
//! Two effects **conflict** when one writes, their domains may be the same resource, and their
//! targets may be the same: two distinct string literals (`"a.toml"`, `"b.toml"`) are known to
//! differ, and in a loop two targets computed from the loop item are assumed to differ between
//! iterations (each item names its own object); anything else may be the same. Conflicting
//! statements keep their order.
//!
//! A write is also **irreversible**: psync does not run it ahead of an earlier statement that may
//! leave the function or loop (`?`, `return`, `break`), because sequential code would then not
//! have performed it. `#[psync::speculate]` on the statement (or loop, or `speculate` on the
//! whole function) asserts that running it anyway is harmless, for idempotent operations.
//!
//! An awaited call that no spec, shipped rule, compiler fact or verb describes is *unclassified*.
//! It is an ordered write to an unknown resource: it conflicts with every effect and never runs
//! speculatively. A name's verb (`get_user` reads) still decides by default (`guess = verbs`);
//! `guess = none`, the planned default, makes the verb only a suggestion in the report, so that
//! only declared specs remove order. `#[psync::graph(guess)]`, for experiments, also lets a
//! verb-less name read, with a compile-time warning: a name can lie, and
//! `verify/Conflict.lean`'s first fact (reads change nothing) then rests on it.

use crate::access::{Set, mentions, overlaps};
use proc_macro2::TokenStream;
use quote::ToTokens;
use syn::{Expr, spanned::Spanned, visit::Visit};

/// Where an effect lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Domain {
    Fs,
    Net,
    Env,
    /// A child process, which may touch any other domain.
    Process,
    /// A service reached through a receiver path (`self.client`, `api`); `None` is a service
    /// reached by a free function, which may be behind any receiver.
    Service(Option<String>),
    /// An unclassified call under `strict`: anything.
    Unknown,
    /// Hidden state in the program's memory: a `static`, a `thread_local!`, or a cell, lock or
    /// atomic behind a reference. Only the compiler's facts name it ([`crate::facts`]).
    State(State),
}

/// Hidden state, as the compiler's facts name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub at: StateAt,
    /// Measured on purpose (`#[psync::observed]` on the static, or `observe(..)`): listed in
    /// certificates, never a conflict.
    pub observed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StateAt {
    /// A `static` or `thread_local!`, by path (`graph::PEAK`).
    Static(String),
    /// The state behind a reference held by this binding of the function (`log` in
    /// `slow(log, ..)`).
    Var(String),
    /// Behind a reference psync cannot name: any state.
    Any,
}

impl Domain {
    fn may_alias(&self, other: &Domain) -> bool {
        use Domain::*;
        match (self, other) {
            (State(a), State(b)) => {
                !a.observed
                    && !b.observed
                    && match (&a.at, &b.at) {
                        (StateAt::Any, _) | (_, StateAt::Any) => true,
                        (x, y) => x == y,
                    }
            }
            // An unknown call may touch anything; a child process cannot touch this memory.
            (State(s), Unknown) | (Unknown, State(s)) => !s.observed,
            (State(_), _) | (_, State(_)) => false,
            (Process | Unknown, _) | (_, Process | Unknown) => true,
            (Service(a), Service(b)) => {
                use Typed::*;
                match (a.as_deref().and_then(typed), b.as_deref().and_then(typed)) {
                    // A library's opacity, a premise marker: a read of its own, which nothing
                    // else touches.
                    (Some(Library(x)), Some(Library(y))) => x == y,
                    (Some(Library(_)), _) | (_, Some(Library(_))) => false,
                    // An API type is not a resource: two types (sea_orm over sqlx, two clients of
                    // one HTTP server) may reach one backend.
                    (Some(External), Some(External)) => true,
                    (Some(InProcess(x)), Some(InProcess(y))) => overlaps(x, y),
                    (Some(_), Some(_)) => false,
                    // A typed service may be behind any receiver variable.
                    (Some(_), None) | (None, Some(_)) => true,
                    (None, None) => match (a, b) {
                        (Some(a), Some(b)) => overlaps(a, b),
                        _ => true,
                    },
                }
            }
            (a, b) => a == b,
        }
    }

    pub(crate) fn name(&self) -> String {
        match self {
            Domain::Fs => "file".into(),
            Domain::Net => "network".into(),
            Domain::Env => "environment".into(),
            Domain::Process => "process".into(),
            Domain::Service(Some(r)) => format!("`{r}`"),
            Domain::Service(None) => "service".into(),
            Domain::Unknown => "unknown".into(),
            Domain::State(s) => {
                let what = match &s.at {
                    StateAt::Static(p) => format!("state `{p}`"),
                    StateAt::Var(x) => format!("state behind `{x}`"),
                    StateAt::Any => "hidden state".into(),
                };
                if s.observed {
                    format!("observed {what}")
                } else {
                    what
                }
            }
        }
    }
}

/// What a service the compiler named by its type (`type:X`, from a fact) is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Typed<'a> {
    /// `library:<crate>`: the premise that a library's summary leaves nothing out, read by the
    /// calls that rest on it. Not a resource.
    Library(&'a str),
    /// A resource of this process, different from every other class and from every external
    /// resource: standard output, the `log` facade's settings, the task spawner, a channel
    /// kind. Named as the driver names them (`analysis.rs`).
    InProcess(&'a str),
    /// Anything else, reached through an API type: a database, an HTTP server, a file or
    /// socket (`io <type>`). Two of them may be one resource. So is what runs after a send or a
    /// spawn whose code is not seen (`downstream of channel tokio::sync::mpsc`, `downstream of
    /// task`): it may reach any of them.
    External,
}

/// The class of a typed service; `None` for a service named by its receiver, or by nothing.
pub(crate) fn typed(service: &str) -> Option<Typed<'_>> {
    let t = service.strip_prefix("type:")?;
    Some(if let Some(krate) = t.strip_prefix("library:") {
        Typed::Library(krate)
    } else if matches!(t, "stdout" | "log" | "task") || t.starts_with("channel ") {
        Typed::InProcess(service)
    } else {
        Typed::External
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Read,
    Write,
}

/// What an effect acts on inside its domain.
#[derive(Clone, Debug)]
pub(crate) enum Target {
    /// A string literal (a file path, a key).
    Literal(String),
    /// `format!("prefix{x}..")`: a computed string that starts with known text.
    Prefixed(String, Set),
    /// `format!("{dir}/cache.json")`: text with holes, each a plain expression (a name or a
    /// field), and the names it mentions. Within one region an expression has one value, so two
    /// templates that agree piece by piece and then differ in their text name different strings.
    Template(Vec<Piece>, Set),
    /// A computed value: its tokens and the names it mentions.
    Expr(String, Set),
    /// Unknown: the whole domain.
    Any,
}

/// One piece of a [`Target::Template`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Char(char),
    /// A placeholder: the expression and its format spec (`dir:?`).
    Hole(String),
}

/// A template's pieces, ended as a place ends: a file path with `/` (a directory overlaps the
/// files in it), any other string with an end marker (it overlaps only itself).
fn ended(pieces: &[Piece], fs: bool) -> Vec<Option<Piece>> {
    let mut v: Vec<Option<Piece>> = pieces.iter().cloned().map(Some).collect();
    if fs {
        while matches!(v.last(), Some(Some(Piece::Char('/')))) {
            v.pop();
        }
        v.push(Some(Piece::Char('/')));
    } else {
        v.push(None);
    }
    v
}

/// Two ended templates may name the same string: they agree until one runs out (one is a prefix
/// of the other), or they first differ where either has a hole (a hole may be any text).
fn templates_alias(a: &[Option<Piece>], b: &[Option<Piece>]) -> bool {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return matches!(x, Some(Piece::Hole(_))) || matches!(y, Some(Piece::Hole(_)));
        }
    }
    true
}

/// `format!("..", args..)` as a template, if every placeholder is a plain expression.
fn template(tokens: TokenStream) -> Option<Vec<Piece>> {
    use syn::punctuated::Punctuated;
    let args =
        syn::parse::Parser::parse2(Punctuated::<Expr, syn::Token![,]>::parse_terminated, tokens)
            .ok()?;
    let mut args = args.into_iter();
    let Some(Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(text),
        ..
    })) = args.next()
    else {
        return None;
    };
    /// A name or a field path, which has one value within a region.
    fn plain(e: &Expr) -> Option<String> {
        match e {
            Expr::Path(p) if p.qself.is_none() => Some(p.to_token_stream().to_string()),
            Expr::Field(f) => {
                plain(&f.base)?;
                Some(f.to_token_stream().to_string())
            }
            Expr::Reference(r) => plain(&r.expr),
            Expr::Paren(p) => plain(&p.expr),
            _ => None,
        }
    }
    let (mut positional, mut named) = (Vec::new(), std::collections::HashMap::new());
    for a in args {
        match a {
            Expr::Assign(x) => {
                let Expr::Path(name) = &*x.left else {
                    return None;
                };
                named.insert(name.to_token_stream().to_string(), plain(&x.right)?);
            }
            e => positional.push(plain(&e)?),
        }
    }
    let (mut pieces, mut next) = (Vec::new(), 0usize);
    let mut chars = text
        .value()
        .chars()
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' if chars.peek() == Some(&c) => {
                chars.next();
                pieces.push(Piece::Char(c));
            }
            '{' => {
                let inner: String = chars.by_ref().take_while(|&c| c != '}').collect();
                let (arg, spec) = inner.split_once(':').unwrap_or((&inner, ""));
                // Widths and precisions taken from arguments are not followed.
                if spec.contains('$') || spec.contains('*') {
                    return None;
                }
                let expr = if arg.is_empty() {
                    next += 1;
                    positional.get(next - 1)?.clone()
                } else if let Ok(n) = arg.parse::<usize>() {
                    positional.get(n)?.clone()
                } else if let Some(e) = named.get(arg) {
                    e.clone()
                } else if arg.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    arg.to_string()
                } else {
                    return None;
                };
                pieces.push(Piece::Hole(format!("{expr}:{spec}")));
            }
            '}' => return None,
            c => pieces.push(Piece::Char(c)),
        }
    }
    Some(pieces)
}

impl Target {
    /// A template as the coarser target it refines: the text before its first hole.
    fn coarse(&self) -> Target {
        match self {
            Target::Template(pieces, names) => {
                let prefix: String = pieces
                    .iter()
                    .map_while(|p| match p {
                        Piece::Char(c) => Some(*c),
                        Piece::Hole(_) => None,
                    })
                    .collect();
                if prefix.is_empty() {
                    Target::Expr(String::new(), names.clone())
                } else {
                    Target::Prefixed(prefix, names.clone())
                }
            }
            t => t.clone(),
        }
    }

    fn may_alias(&self, other: &Target, fs: bool) -> bool {
        match (self, other) {
            (Target::Template(a, _), Target::Template(b, _)) => {
                return templates_alias(&ended(a, fs), &ended(b, fs));
            }
            (Target::Template(..), _) | (_, Target::Template(..)) => {
                return self.coarse().may_alias(&other.coarse(), fs);
            }
            _ => {}
        }
        match (self, other) {
            // Known text that cannot start the same way names different strings.
            (Target::Prefixed(p, _), Target::Literal(l))
            | (Target::Literal(l), Target::Prefixed(p, _)) => l.starts_with(p.as_str()),
            (Target::Prefixed(a, _), Target::Prefixed(b, _)) => {
                a.starts_with(b.as_str()) || b.starts_with(a.as_str())
            }
            (Target::Literal(a), Target::Literal(b)) => {
                if fs {
                    let (a, b) = (a.trim_end_matches('/'), b.trim_end_matches('/'));
                    a == b
                        || b.starts_with(a) && b[a.len()..].starts_with('/')
                        || a.starts_with(b) && a[b.len()..].starts_with('/')
                } else {
                    a == b
                }
            }
            _ => true,
        }
    }

    /// The target as reports show it: `"cfg.toml"`, `` `path` ``, `"out/"…`; empty for any.
    pub fn shown(&self) -> String {
        match self {
            Target::Literal(l) => format!("{l:?}"),
            Target::Expr(e, _) => format!("`{}`", short(e)),
            Target::Prefixed(p, _) => format!("{p:?}…"),
            Target::Template(pieces, _) => {
                let text: String = pieces
                    .iter()
                    .map(|p| match p {
                        Piece::Char(c) => c.to_string(),
                        Piece::Hole(h) => format!("{{{}}}", h.trim_end_matches(':')),
                    })
                    .collect();
                format!("{text:?}")
            }
            Target::Any => String::new(),
        }
    }

    /// The target is computed from one of `names` (per-iteration bindings).
    pub fn mentions_any(&self, names: &Set) -> bool {
        matches!(self, Target::Expr(_, m) | Target::Prefixed(_, m) | Target::Template(_, m) if m.iter().any(|n| names.contains(n)))
    }
}

thread_local! {
    /// The tokens kept by this macro invocation, and how many earlier invocations kept, so an
    /// index is never reused: a stale one (an effect kept in a static) finds nothing.
    static KEPT: std::cell::RefCell<(usize, Vec<proc_macro2::TokenStream>)> =
        const { std::cell::RefCell::new((0, Vec::new())) };
}

/// Keeps tokens for [`Effect::source_tokens`], by index.
pub(crate) fn keep_tokens(tokens: proc_macro2::TokenStream) -> usize {
    KEPT.with(|k| {
        let (base, kept) = &mut *k.borrow_mut();
        kept.push(tokens);
        *base + kept.len() - 1
    })
}

/// The tokens kept at `i` by [`keep_tokens`] in this invocation.
pub(crate) fn kept_tokens(i: usize) -> Option<proc_macro2::TokenStream> {
    KEPT.with(|k| {
        let (base, kept) = &*k.borrow();
        kept.get(i.checked_sub(*base)?).cloned()
    })
}

/// Drops the kept tokens when the macro invocation that created it ends.
///
/// Inside a procedural macro, tokens are handles into the compiler and can be dropped only during
/// the invocation that made them: dropped later (by the thread-local's destructor when the
/// compiler's macro thread exits), each drop panics, and the panic drops them again, in a loop that
/// never ends.
pub(crate) struct KeptScope;

impl Drop for KeptScope {
    fn drop(&mut self) {
        // `try_with`: nothing to drop if the thread is already tearing down its locals.
        let _ = KEPT.try_with(|k| {
            let (base, kept) = &mut *k.borrow_mut();
            *base += kept.len();
            kept.clear();
        });
    }
}

/// One operation on the outside world.
#[derive(Clone, Debug)]
pub(crate) struct Effect {
    pub domain: Domain,
    pub kind: Kind,
    pub target: Target,
    /// The call, for reports (`fs::write`, `delete`).
    pub op: String,
    /// The order of these operations is observable even on different targets (`send`, `append`,
    /// `publish`): two of them on one domain never reorder.
    pub ordered: bool,
    /// The target's expression as written in the call (a file path), when there is one: the
    /// runtime check of a loop's targets evaluates it for each item.
    pub source: Option<String>,
    /// The same expression as tokens, with the spans they have in the user's source: a run-time
    /// gate compares this expression, and `cargo psync check` recognizes it as the job's target by
    /// its span (P5).
    /// (An index into [`kept_tokens`]: tokens are not `Sync`, and effects are kept in statics.)
    pub source_tokens: Option<usize>,
    /// Where a declared spec for the call came from (`psync.toml:3`, `psync redis`), for reports;
    /// `None` when the access was guessed from the name or found by the compiler.
    pub origin: Option<String>,
    /// Two calls of the same method with this flag commute (`write(commutes)` in a spec).
    pub commutes: bool,
    /// Whether another client could see this call's order relative to the function's others.
    pub shared: Shared,
}

/// How psync treats other clients of an effect's resource (`verify/Shared.lean`: they can see the
/// order of calls on different keys, even of two reads).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shared {
    /// No other client depends on the order (premise P11a): overlapped, and reported.
    #[default]
    Assumed,
    /// Checked at the moment by `snapshot(..)` (`verify/Snapshot.lean`).
    Checked,
    /// `consistency = strict`: kept in order with every other strict effect.
    Strict,
}

impl Effect {
    /// The target's tokens as written, with their spans, if this macro invocation kept them;
    /// else parsed from the text (no spans).
    pub(crate) fn tokens(&self) -> Option<proc_macro2::TokenStream> {
        match self.source_tokens.and_then(kept_tokens) {
            Some(t) => Some(t),
            None => self.source.as_ref()?.parse().ok(),
        }
    }

    pub fn writes(&self) -> bool {
        self.kind == Kind::Write
    }

    /// State measured on purpose: never a conflict, and not a write that must wait for an exit.
    pub fn observed(&self) -> bool {
        matches!(&self.domain, Domain::State(s) if s.observed)
    }

    /// A write that sequential code would not have done after an earlier exit.
    pub fn real_write(&self) -> bool {
        self.writes() && !self.observed()
    }

    /// More places a certificate lists for this effect: the state behind a binding may also be
    /// what a reference psync cannot name points to (`h/$ref`, read, overlaps `h`).
    pub fn extra_reads(&self) -> Vec<Vec<String>> {
        match &self.domain {
            Domain::State(State {
                at: StateAt::Var(_),
                ..
            }) => vec![vec!["h".into(), "$ref".into()]],
            _ => Vec::new(),
        }
    }

    /// The place this effect touches, for certificates: `w/<domain>/<target..>`. Places overlap
    /// by prefix, so where `conflict` is finer than a prefix (string-prefix and computed targets,
    /// services named by type, ordered writes that conflict on any target), the place is cut
    /// short, which only adds conflicts. Places first differing at a `$hole:` segment overlap.
    pub fn place(&self) -> Vec<String> {
        let mut place = vec!["w".to_string()];
        match &self.domain {
            // Hidden state: `h/<static path>`, `n/<binding>/$state` (overlapping every use of the
            // binding), or `h` (any).
            Domain::State(s) => {
                return match &s.at {
                    StateAt::Static(p) => std::iter::once("h".to_string())
                        .chain(p.split("::").map(str::to_string))
                        .collect(),
                    StateAt::Var(x) => vec!["n".into(), x.clone(), "$state".into()],
                    StateAt::Any => vec!["h".into()],
                };
            }
            Domain::Process | Domain::Unknown => return place,
            Domain::Fs => place.push("fs".into()),
            Domain::Net => place.push("net".into()),
            Domain::Env => place.push("env".into()),
            // A service reached by a free function (`redis::cmd(..)`) may be behind any
            // receiver: a hole where the receiver goes, which overlaps every receiver, and then
            // its target as usual, so two different keys still differ.
            Domain::Service(None) => {
                place.push("svc".into());
                place.push("$hole:receiver".into());
            }
            // Typed services, by class (see `Domain::may_alias`), cut at the class: every
            // external one overlaps every other (`w/svc/ext`), in-process ones only their own
            // (`w/svc/proc/<class>`), and a library marker nothing but itself and unknown calls
            // (`w/lib/<crate>`, outside `w/svc`).
            Domain::Service(Some(r)) => match typed(r) {
                Some(Typed::Library(krate)) => {
                    place.extend(["lib".to_string(), krate.to_string()]);
                    return place;
                }
                Some(Typed::InProcess(class)) => {
                    place.extend(["svc".to_string(), "proc".to_string()]);
                    place.extend(class.split('.').map(str::to_string));
                    return place;
                }
                Some(Typed::External) => {
                    place.extend(["svc".to_string(), "ext".to_string()]);
                    return place;
                }
                // A service is its receiver, after a hole that overlaps every typed class (a
                // typed service may be behind any receiver). Receivers share the hole, so two
                // of them still compare segment by segment.
                None => {
                    place.extend(["svc".to_string(), "$hole:named".to_string()]);
                    place.extend(r.split('.').map(str::to_string));
                }
            },
        }
        if self.ordered {
            return place;
        }
        // Targets as characters, so that a prefix of the place is a prefix of the string: a
        // literal ends with a marker (two different literals never overlap), a `format!` prefix
        // has none (it overlaps every string that starts with it), and a file path ends with `/`
        // (a directory overlaps the files in it).
        let chars = |t: &str| t.chars().map(String::from).collect::<Vec<_>>();
        match &self.target {
            Target::Literal(l) if self.domain == Domain::Fs => {
                place.push("t".into());
                place.extend(chars(&format!("{}/", l.trim_end_matches('/'))));
            }
            Target::Literal(l) => {
                place.push("t".into());
                place.extend(chars(l));
                place.push("$end".into());
            }
            Target::Prefixed(p, _) => {
                place.push("t".into());
                place.extend(chars(p));
            }
            // Holes are marked, for the checker: places that first differ at a hole overlap.
            Target::Template(pieces, _) => {
                place.push("t".into());
                for p in ended(pieces, self.domain == Domain::Fs) {
                    place.push(match p {
                        Some(Piece::Char(c)) => c.to_string(),
                        Some(Piece::Hole(h)) => format!("$hole:{h}"),
                        None => "$end".into(),
                    });
                }
            }
            Target::Expr(..) | Target::Any => {}
        }
        place
    }

    /// For reports: `write file "cfg.toml" (fs::write)`.
    pub fn describe(&self) -> String {
        let kind = match self.kind {
            Kind::Read => "read",
            Kind::Write => "write",
        };
        let target = match self.target.shown() {
            t if t.is_empty() => t,
            t => format!(" {t}"),
        };
        match &self.origin {
            Some(origin) => format!(
                "{kind} {}{target} ({}; spec: {origin})",
                self.domain.name(),
                self.op
            ),
            None => format!("{kind} {}{target} ({})", self.domain.name(), self.op),
        }
    }
}

fn short(s: &str) -> String {
    match s.char_indices().nth(30) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s.to_string(),
    }
}

/// Why two effects conflict, if they do.
pub(crate) fn conflict(a: &Effect, b: &Effect) -> Option<String> {
    if a.shared == Shared::Strict && b.shared == Shared::Strict {
        return Some(format!(
            "{} vs {}: another client may see their order (consistency = strict)",
            a.describe(),
            b.describe()
        ));
    }
    if !(a.writes() || b.writes()) || !a.domain.may_alias(&b.domain) {
        return None;
    }
    // Two calls of one method that a spec declares commuting (`write(commutes)`).
    if a.commutes && b.commutes && a.op == b.op {
        return None;
    }
    // File paths, and URLs of HTTP requests (`world.md`'s HTTP specification: paths commute
    // only when neither is a prefix of the other), compare as paths.
    let http = |e: &Effect| e.op.starts_with("HTTP ");
    let fs = (a.domain == Domain::Fs && b.domain == Domain::Fs) || http(a) || http(b);
    // A process or unknown call may touch any target; ordered operations conflict on any target.
    let anything = |d: &Domain| matches!(d, Domain::Process | Domain::Unknown | Domain::State(_));
    let ordered = a.ordered && b.ordered;
    if !ordered
        && !anything(&a.domain)
        && !anything(&b.domain)
        && !a.target.may_alias(&b.target, fs)
    {
        return None;
    }
    let (w, o) = if a.writes() { (a, b) } else { (b, a) };
    Some(format!("{} vs {}", w.describe(), o.describe()))
}

/// Other clients of a service or server can see the order of calls on it, even of two reads on
/// different keys (`verify/Shared.lean`). Overlapping such calls with no check relies on premise
/// P11a: no other client depends on that order.
pub(crate) fn observable(e: &Effect) -> bool {
    e.shared == Shared::Assumed && matches!(e.domain, Domain::Service(_) | Domain::Net)
}

/// Add to `out` the services on which calls in `a` and `b`, run at once, rely on P11a: a named
/// service once, and an unnamed one (`Service(None)`, a free function) once per pair.
pub(crate) fn relies(a: &[Effect], b: &[Effect], out: &mut Vec<String>) {
    for x in a.iter().filter(|e| observable(e)) {
        for y in b.iter().filter(|e| observable(e)) {
            let name = x.domain.name();
            let unnamed = matches!(x.domain, Domain::Service(None))
                || matches!(y.domain, Domain::Service(None));
            if x.domain.may_alias(&y.domain) && (unnamed || !out.contains(&name)) {
                out.push(if unnamed { UNNAMED.into() } else { name });
            }
        }
    }
}

/// What [`relies`] records for a pair of calls on unnamed services.
pub(crate) const UNNAMED: &str = "service";

/// `relies` for reports: named services, then unnamed ones counted by pairs.
pub(crate) fn relies_summary<'a>(relies: impl IntoIterator<Item = &'a String>) -> String {
    let (mut named, mut pairs) = (Vec::<&str>::new(), 0);
    for r in relies {
        match r.as_str() {
            UNNAMED => pairs += 1,
            n if !named.contains(&n) => named.push(n),
            _ => {}
        }
    }
    named.sort();
    let mut parts: Vec<String> = named.into_iter().map(String::from).collect();
    if pairs > 0 {
        parts.push(format!("unnamed services ({pairs} pair(s))"));
    }
    parts.join(", ")
}

/// The first conflict between two effect lists.
pub(crate) fn conflicts(a: &[Effect], b: &[Effect]) -> Option<String> {
    a.iter().find_map(|x| b.iter().find_map(|y| conflict(x, y)))
}

impl Config {
    /// How other clients of `domain` are treated (see [`Shared`]).
    pub(crate) fn shared(&self, domain: &Domain) -> Shared {
        match domain {
            Domain::Service(Some(d)) if self.snapshot.as_ref() == Some(d) => Shared::Checked,
            Domain::Service(_) | Domain::Net if self.consistency_strict => Shared::Strict,
            _ => Shared::Assumed,
        }
    }
}

/// Function-wide settings from `#[psync::graph(..)]`.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// Unclassified awaited calls are writes to an unknown resource.
    pub strict: bool,
    /// `consistency = strict`: effects other clients could observe keep their order.
    pub consistency_strict: bool,
    /// `snapshot(kv)`: `kv`'s calls are checked at the moment.
    pub snapshot: Option<String>,
    /// Writes may run ahead of earlier exits everywhere in the function.
    pub speculate: bool,
    /// Extra verbs (whole names or first words) that read, from `effects(read(..))`.
    pub reads: Vec<String>,
    /// Extra verbs that write, from `effects(write(..))`.
    pub writes: Vec<String>,
    /// Extra verbs whose order is observable, from `effects(ordered(..))`.
    pub ordered: Vec<String>,
    /// How far names are taken as facts (`guess`). The default takes none.
    pub guess: Guess,
    /// `calls = ..`: how the function's calls are taken, overriding `strict`.
    pub calls: Option<Calls>,
    /// Declared resource specs: the project's `psync.toml` and the function's first-use hints.
    pub specs: crate::specs::Specs,
    /// `observe(log, PEAK)`: hidden state behind these bindings, or in statics of these names,
    /// is measured on purpose. Certificates list it; it orders nothing.
    pub observe: Vec<String>,
    /// The path of the psync crate (`crate = ..`), without spaces; `None` is `::psync`.
    pub krate: Option<String>,
}

/// `#[psync::graph(calls = ..)]`: a function-wide mark for the calls psync cannot classify, and
/// whether the function's statements commute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calls {
    /// `calls = read`: unclassified calls read, even with `strict`.
    Read,
    /// `calls = write`: unclassified calls write (what `strict` does).
    Write,
    /// `calls = write_independent`: unclassified calls write, so they never run ahead of an
    /// earlier exit; but every statement's effects commute with the others'.
    WriteIndependent,
    /// `calls = independent`: unclassified calls read, and every statement's effects commute.
    Independent,
}

impl Config {
    /// Unclassified awaited calls are writes to an unknown resource.
    pub fn unclassified_writes(&self) -> bool {
        if self.calls.is_none() && !self.strict && self.guess == Guess::All {
            return false;
        }
        match self.calls {
            Some(Calls::Write | Calls::WriteIndependent) => true,
            Some(Calls::Read | Calls::Independent) => false,
            None => true,
        }
    }
    /// Every statement is `#[psync::independent]`.
    pub fn independent(&self) -> bool {
        matches!(
            self.calls,
            Some(Calls::Independent | Calls::WriteIndependent)
        )
    }
}

// ANCHOR: read-verbs
/// First words of names that read.
const READ_VERBS: &[&str] = &[
    "get",
    "head",
    "list",
    "fetch",
    "read",
    "load",
    "query",
    "select",
    "find",
    "lookup",
    "describe",
    "stat",
    "exists",
    "search",
    "resolve",
    "download",
    "retrieve",
    "watch",
    "scan",
    "count",
    "check",
    "peek",
    "options",
    "metadata",
    "open",
    "inspect",
    "show",
    "info",
    "status",
    "health",
    "ping",
    "poll",
    "receive",
    "batch_get",
    "is",
    "has",
    "try_exists",
    "canonicalize",
    "verify",
    "validate",
    "probe",
    "discover",
];
// ANCHOR_END: read-verbs

// ANCHOR: write-verbs
/// First words of names that write.
const WRITE_VERBS: &[&str] = &[
    "connect",
    "create",
    "insert",
    "put",
    "post",
    "patch",
    "delete",
    "del",
    "remove",
    "rm",
    "update",
    "replace",
    "upsert",
    "set",
    "write",
    "rename",
    "copy",
    "upload",
    "execute",
    "exec",
    "commit",
    "rollback",
    "spawn",
    "kill",
    "apply",
    "merge",
    "truncate",
    "drop",
    "evict",
    "invalidate",
    "purge",
    "register",
    "unregister",
    "grant",
    "revoke",
    "restart",
    "scale",
    "cancel",
    "transfer",
    "incr",
    "increment",
    "decr",
    "decrement",
    "save",
    "store",
    "persist",
    "flush",
    "sync",
    "mark",
    "reset",
    "clear",
    "add",
    "modify",
    "edit",
    "approve",
    "reject",
    "submit",
    "deploy",
    "install",
    "uninstall",
    "mkdir",
    "rmdir",
    "unlink",
    "chmod",
    "chown",
    "touch",
    "link",
    "symlink",
    "compact",
    "migrate",
    "seed",
    "move",
    "mv",
    "claim",
    "release",
    "renew",
    "expire",
    "lease",
    "start",
    "stop",
    "terminate",
    "shutdown",
    "close",
    "run",
    "invoke",
    "call",
    "trigger",
    "charge",
    "refund",
    "pay",
    "mint",
    "burn",
    "sign",
    "issue",
    "reserve",
    "allocate",
    "free",
    "destroy",
    "provision",
    "attach",
    "detach",
    "mount",
    "unmount",
    "bind",
    "unbind",
];
// ANCHOR_END: write-verbs

// ANCHOR: ordered-verbs
/// First words of names whose relative order is observable on one domain.
const ORDERED_VERBS: &[&str] = &[
    "send",
    "append",
    "push",
    "publish",
    "enqueue",
    "emit",
    "notify",
    "ack",
    "nack",
    "pop",
    "dequeue",
    "broadcast",
    "log",
    "produce",
    "write_all",
    "feed",
];
// ANCHOR_END: ordered-verbs

// ANCHOR: fs-reads
/// File-system functions (last path segment) that only read.
const FS_READS: &[&str] = &[
    "read",
    "read_to_string",
    "read_dir",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "read_link",
    "try_exists",
    "exists",
    "open",
];
// ANCHOR_END: fs-reads

// ANCHOR: path-fs-reads
/// Methods of `std::path::Path` without arguments that read the file system at the path.
const PATH_FS_READS: &[&str] = &[
    "exists",
    "try_exists",
    "is_file",
    "is_dir",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "read_dir",
    "read_link",
    "canonicalize",
];
// ANCHOR_END: path-fs-reads

// ANCHOR: net-writes
/// Network functions that write (send data); the rest of `net` only connects or reads.
const NET_WRITES: &[&str] = &["send_to", "send", "write", "write_all"];
// ANCHOR_END: net-writes

// ANCHOR: redis
/// Redis commands, as the `redis` crate names its methods (`con.hget(k, f)`, `con.get_del(k)`)
/// and as `redis::cmd("HGET")` names them. Matched by the whole name or its first word, before
/// the verbs: `get_del` deletes, though its first word reads.
///
/// Checked against the server's own command flags (`COMMAND`, Redis 8.8) by
/// `scripts/check-redis-table.py`: every command we list as a read is `readonly` there, and every
/// command Redis flags `write` is listed here or starts with a write verb. `GEORADIUS` is a write
/// because of its `STORE` option; `GEORADIUS_RO` is the read.
const REDIS_READS: &[&str] = &[
    "hget",
    "hgetall",
    "hmget",
    "hkeys",
    "hvals",
    "hlen",
    "hexists",
    "hstrlen",
    "mget",
    "lrange",
    "llen",
    "lindex",
    "lpos",
    "smembers",
    "sismember",
    "smismember",
    "scard",
    "srandmember",
    "sdiff",
    "sinter",
    "sunion",
    "zrange",
    "zrevrange",
    "zrangebyscore",
    "zrevrangebyscore",
    "zscore",
    "zmscore",
    "zcard",
    "zrank",
    "zrevrank",
    "zcount",
    "zlexcount",
    "ttl",
    "pttl",
    "strlen",
    "getrange",
    "keys",
    "xrange",
    "xrevrange",
    "xlen",
    "xread",
    "pfcount",
    "bitcount",
    "getbit",
    "geopos",
    "geodist",
    "georadius_ro",
    "georadiusbymember_ro",
    "geosearch",
    "geohash",
    "dbsize",
    "randomkey",
];
const REDIS_WRITES: &[&str] = &[
    "hset",
    "hsetnx",
    "hmset",
    "hdel",
    "hincr",
    "hincrby",
    "mset",
    "msetnx",
    "setex",
    "setnx",
    "psetex",
    "getset",
    "getdel",
    "get_del",
    "getex",
    "get_ex",
    "setrange",
    "setbit",
    "sadd",
    "srem",
    "spop",
    "smove",
    "sdiffstore",
    "sinterstore",
    "sunionstore",
    "zadd",
    "zrem",
    "zincr",
    "zincrby",
    "zpopmin",
    "zpopmax",
    "zremrangebyscore",
    "zremrangebyrank",
    "lset",
    "ltrim",
    "linsert",
    "lrem",
    "pexpire",
    "expireat",
    "pexpireat",
    "pfadd",
    "pfmerge",
    "geoadd",
    "xtrim",
    "xdel",
    "xgroup",
    "flushdb",
    "flushall",
    "renamenx",
    "georadius",
    "georadiusbymember",
    "geosearchstore",
    "decrby",
    "incrby",
    "incrbyfloat",
    "hincrbyfloat",
    "hgetdel",
    "hgetex",
    "hsetex",
    "msetex",
    "hexpire",
    "hexpireat",
    "hpexpire",
    "hpexpireat",
    "hpersist",
    "bitfield",
    "bitop",
    "sort",
    "restore",
    "swapdb",
    "zdiffstore",
    "zinterstore",
    "zunionstore",
    "zrangestore",
    "zremrangebylex",
    "zmpop",
    "bzmpop",
    "bzpopmin",
    "bzpopmax",
    "xautoclaim",
    "xclaim",
    "xsetid",
    "xackdel",
    "xdelex",
    "delex",
    "increx",
    "vadd",
    "vrem",
    "vsetattr",
    "ardel",
    "ardelrange",
    "arinsert",
    "armset",
    "arring",
    "arseek",
    "arset",
    "pfdebug",
    "trimslots",
    "xcfgset",
    "xidmprecord",
    "xnack",
];
/// Commands whose order on one key is visible: list pushes and pops, stream appends.
const REDIS_ORDERED: &[&str] = &[
    "lpush",
    "rpush",
    "lpushx",
    "rpushx",
    "lpop",
    "rpop",
    "blpop",
    "brpop",
    "rpoplpush",
    "brpoplpush",
    "lmove",
    "blmove",
    "lmpop",
    "blmpop",
    "xadd",
    "xack",
    "xreadgroup",
];
// ANCHOR_END: redis

/// What a function or method name says about the operation, for tools outside the macro
/// (`cargo psync check` classifies calls into other crates with the same lists).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Read,
    Write,
    /// A write whose order relative to others on the same resource is observable.
    Ordered,
}

/// How far `#[psync::graph]` takes a call's name as a fact about its effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guess {
    /// `guess = none`: names decide nothing; a call no spec, shipped rule or fact describes is an
    /// ordered write to anything. Its name's verb is shown in the report as a suggestion. The
    /// planned default, once specs cover the benchmarks.
    None,
    /// The default: a name's verb decides (`get_*` reads, `delete_*` writes); a call with no
    /// known verb is an ordered write to anything.
    #[default]
    Verbs,
    /// `guess`: as `Verbs`, and a call with no known verb reads (psync before 2026-11-28).
    All,
}

impl Guess {
    /// `PSYNC_GUESS=none|verbs|all` in the compiler's environment, for experiments that compare
    /// the levels over a whole crate. Cargo does not track it: build each level in its own
    /// target directory.
    pub fn from_env() -> Option<Guess> {
        match std::env::var("PSYNC_GUESS").ok()?.as_str() {
            "none" => Some(Guess::None),
            "verbs" => Some(Guess::Verbs),
            "all" => Some(Guess::All),
            _ => None,
        }
    }
}

impl Config {
    /// Whether `c` calls psync's own join, `<krate>::__private::join_all_bounded_caught`, by
    /// exactly that path. Any other absolute path, any other `__private` path and any function of
    /// the same name elsewhere is not trusted.
    pub(crate) fn is_join(&self, c: &syn::ExprCall) -> bool {
        let Expr::Path(p) = &*c.func else {
            return false;
        };
        if p.qself.is_some() {
            return false;
        }
        let written: String = p
            .path
            .to_token_stream()
            .to_string()
            .split_whitespace()
            .collect();
        let krate = self.krate.as_deref().unwrap_or("::psync");
        written == format!("{krate}::__private::join_all_bounded_caught")
    }
}

/// The verb a name starts with, if psync knows it.
pub fn verb_of(name: &str) -> Option<Verb> {
    Config {
        guess: Guess::All,
        ..Config::default()
    }
    .verb(name)
    .map(|(kind, ordered)| match (kind, ordered) {
        (Kind::Read, _) => Verb::Read,
        (Kind::Write, true) => Verb::Ordered,
        (Kind::Write, false) => Verb::Write,
    })
}

/// True for file-system functions that only read (`read_to_string`, `metadata`, `open`, ...).
pub fn fs_reads(name: &str) -> bool {
    FS_READS.contains(&name)
}

fn first_word(name: &str) -> &str {
    let name = name.trim_start_matches("try_").trim_start_matches("async_");
    name.split('_').next().unwrap_or(name)
}

/// The Redis command lists, as `(names, kind, ordered)`, most cautious first: the shipped
/// `redis` specs are built from them.
pub(crate) fn redis_tables() -> [(&'static [&'static str], Kind, bool); 3] {
    [
        (REDIS_ORDERED, Kind::Write, true),
        (REDIS_WRITES, Kind::Write, false),
        (REDIS_READS, Kind::Read, false),
    ]
}

impl Config {
    /// How the function's `effects(..)` lists classify `name`, if they do.
    fn user_verb(&self, name: &str) -> Option<(Kind, bool)> {
        let word = first_word(name);
        let user = |list: &[String]| list.iter().any(|v| v == name || v == word);
        if user(&self.ordered) {
            Some((Kind::Write, true))
        } else if user(&self.writes) {
            Some((Kind::Write, false))
        } else if user(&self.reads) {
            Some((Kind::Read, false))
        } else {
            None
        }
    }

    /// The verb [`Self::verb`] finds for `name` is only its name's: not the function's own
    /// `effects(..)` lists, and not the shipped Redis tables.
    fn by_name(&self, name: &str) -> bool {
        let word = first_word(name);
        let is = |list: &[&str]| list.contains(&name) || list.contains(&word);
        self.user_verb(name).is_none()
            && !is(REDIS_ORDERED)
            && !is(REDIS_WRITES)
            && !is(REDIS_READS)
    }

    /// How a call named `name` acts on a service, if its name says.
    fn verb(&self, name: &str) -> Option<(Kind, bool)> {
        let word = first_word(name);
        let is = |list: &[&str]| list.contains(&name) || list.contains(&word);
        let user = |list: &[String]| list.iter().any(|v| v == name || v == word);
        if user(&self.ordered) {
            Some((Kind::Write, true))
        } else if user(&self.writes) {
            Some((Kind::Write, false))
        } else if user(&self.reads) {
            Some((Kind::Read, false))
        } else if is(REDIS_ORDERED) {
            Some((Kind::Write, true))
        } else if is(REDIS_WRITES) {
            Some((Kind::Write, false))
        } else if is(REDIS_READS) {
            Some((Kind::Read, false))
        } else if self.guess == Guess::None {
            None
        } else if is(ORDERED_VERBS) {
            Some((Kind::Write, true))
        } else if is(WRITE_VERBS) {
            Some((Kind::Write, false))
        } else if is(READ_VERBS) {
            Some((Kind::Read, false))
        } else {
            None
        }
    }
}

fn target_of(arg: Option<&Expr>) -> Target {
    match arg {
        Some(Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        })) => Target::Literal(s.value()),
        Some(Expr::Reference(r)) => target_of(Some(&r.expr)),
        Some(Expr::Paren(p)) => target_of(Some(&p.expr)),
        // `Path::new(&format!(..))`, `PathBuf::from("a")`: the same text as a path.
        Some(Expr::Call(c))
            if c.args.len() == 1
                && matches!(&*c.func, Expr::Path(p) if {
                    let s: Vec<String> =
                        p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    matches!(
                        s.iter().map(String::as_str).collect::<Vec<_>>()[..],
                        [.., "Path" | "OsStr", "new"] | [.., "PathBuf" | "OsString" | "String", "from"]
                    )
                }) =>
        {
            target_of(c.args.first())
        }
        // `&format!("key.{id}")`: keep the literal text before the first placeholder.
        Some(Expr::Macro(m)) if m.mac.path.is_ident("format") => {
            let tokens = m.mac.tokens.clone();
            if let Some(pieces) = template(tokens.clone()) {
                return if pieces.iter().any(|p| matches!(p, Piece::Hole(_))) {
                    Target::Template(pieces, mentions(tokens))
                } else {
                    Target::Literal(
                        pieces
                            .iter()
                            .map(|p| match p {
                                Piece::Char(c) => *c,
                                Piece::Hole(_) => unreachable!(),
                            })
                            .collect(),
                    )
                };
            }
            let first = syn::parse2::<syn::LitStr>(tokens.clone().into_iter().take(1).collect());
            let names = mentions(tokens.clone());
            match first {
                Ok(lit) => {
                    let text = lit.value();
                    let prefix: String = text.split('{').next().unwrap_or_default().into();
                    if prefix.is_empty() {
                        Target::Expr(tokens.to_string(), names)
                    } else {
                        Target::Prefixed(prefix, names)
                    }
                }
                Err(_) => Target::Expr(tokens.to_string(), names),
            }
        }
        Some(e) => {
            let tokens = e.to_token_stream();
            Target::Expr(tokens.to_string(), mentions(tokens))
        }
        None => Target::Any,
    }
}

/// The target named by the value of a binding's initializer: `target_of`, and also
/// `base.join(name)` with `base` a name or field and `name` a string literal or `format!` whose
/// text starts with a character that cannot make it absolute: the path `base/name`, as a
/// template whose first hole is `base`. (`Path::join` with an absolute `name` replaces `base`;
/// `/`, `\` and a drive letter `C:` are refused.)
pub(crate) fn value_target(e: &Expr) -> Target {
    if let Expr::MethodCall(m) = e
        && m.method == "join"
        && m.args.len() == 1
        && let Some(base) = plain_place(&m.receiver)
    {
        let rest = match target_of(m.args.first()) {
            Target::Literal(l) => Some(l.chars().map(Piece::Char).collect::<Vec<_>>()),
            Target::Template(p, _) => Some(p),
            _ => None,
        };
        if let Some(rest) = rest
            && let Some(Piece::Char(c)) = rest.first()
            && !matches!(c, '/' | '\\')
            && rest.get(1) != Some(&Piece::Char(':'))
        {
            let mut pieces = vec![Piece::Hole(format!("{base}:")), Piece::Char('/')];
            pieces.extend(rest);
            let names = mentions(e.to_token_stream());
            return Target::Template(pieces, names);
        }
        return target_of(Some(e));
    }
    target_of(Some(e))
}

/// A name or a field path (`dir`, `self.root`), as tokens.
fn plain_place(e: &Expr) -> Option<String> {
    match e {
        Expr::Path(p) if p.qself.is_none() && p.path.segments.len() == 1 => {
            Some(p.to_token_stream().to_string())
        }
        Expr::Field(f) => {
            plain_place(&f.base)?;
            Some(f.to_token_stream().to_string())
        }
        Expr::Reference(r) if r.mutability.is_none() => plain_place(&r.expr),
        Expr::Paren(p) => plain_place(&p.expr),
        _ => None,
    }
}

impl Target {
    /// The binding a computed target is, when it is just a name (`path`, `&path`).
    pub fn single_name(&self) -> Option<&str> {
        match self {
            Target::Expr(tokens, names) if names.len() == 1 => {
                let name = names.iter().next()?;
                let t = tokens.replace(' ', "");
                (t == *name || t == format!("&{name}")).then_some(name.as_str())
            }
            _ => None,
        }
    }

    /// Says more than "anything": a literal, a known prefix or a template.
    pub fn informative(&self) -> bool {
        matches!(
            self,
            Target::Literal(_) | Target::Prefixed(..) | Target::Template(..)
        )
    }

    /// The names its value depends on.
    pub fn names(&self) -> Option<&Set> {
        match self {
            Target::Prefixed(_, n) | Target::Template(_, n) | Target::Expr(_, n) => Some(n),
            _ => None,
        }
    }
}

/// The dotted path of a receiver (`self.client`), or `None` when it is computed.
fn receiver_path(e: &Expr) -> Option<String> {
    match e {
        Expr::Path(p) if p.path.segments.len() == 1 => Some(p.path.segments[0].ident.to_string()),
        Expr::Field(f) => {
            let base = receiver_path(&f.base)?;
            match &f.member {
                syn::Member::Named(n) => Some(format!("{base}.{n}")),
                syn::Member::Unnamed(i) => Some(format!("{base}.{}", i.index)),
            }
        }
        Expr::Reference(r) => receiver_path(&r.expr),
        Expr::Paren(p) => receiver_path(&p.expr),
        Expr::Unary(u) => receiver_path(&u.expr),
        // `self.client()`, `api.clone()`: a handle derived from the receiver.
        Expr::MethodCall(m) if m.args.is_empty() => receiver_path(&m.receiver),
        _ => None,
    }
}

/// The binding an argument's reference comes from: `log` in `log`, `&log`, `&*log`, `log.clone()`,
/// `self` in `&self.inner`.
fn root_binding(e: &Expr) -> Option<String> {
    match e {
        Expr::Path(p) if p.qself.is_none() && p.path.segments.len() == 1 => {
            Some(p.path.segments[0].ident.to_string())
        }
        Expr::Reference(r) => root_binding(&r.expr),
        Expr::Paren(p) => root_binding(&p.expr),
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => root_binding(&u.expr),
        Expr::Field(f) => root_binding(&f.base),
        Expr::MethodCall(m) if m.args.is_empty() => root_binding(&m.receiver),
        _ => None,
    }
}

/// The effects of a statement or expression, and the awaited calls psync could not classify.
#[derive(Default)]
pub(crate) struct Found {
    pub effects: Vec<Effect>,
    pub unclassified: Vec<String>,
    /// Calls whose effect a guess decided: a name's verb (not a fact, a declared spec or a shipped
    /// rule), an unclassified call taken as a read, or, with the compiler's facts in use, a call
    /// they do not describe completely (taken as having no effect). `cargo psync cert` certifies
    /// no region with one (P1).
    pub guessed: Vec<String>,
    /// It may panic on purpose: an explicit `unwrap`, `expect`, `panic!`, `assert!`, ... in the
    /// statement, or a callee the compiler says panics (with facts, see [`crate::facts`]).
    /// Implicit panics (indexing, overflow, a callee's own `unwrap` without facts) are not seen.
    pub panics: bool,
}

/// Find the effects in `node` (a statement's tokens, parsed by the caller).
pub(crate) fn of_stmt(stmt: &syn::Stmt, config: &Config) -> Found {
    of_stmt_in(stmt, config, false)
}

/// [`of_stmt`], in synchronous code when `sync` is set (Phase II): there a call blocks instead of
/// being awaited, so every method chain and free function is classified by its verb as an awaited
/// one is. A call without a known verb has no effect, and is not reported: in synchronous code
/// most calls are computations (`len`, `Vec::new`).
pub(crate) fn of_stmt_in(stmt: &syn::Stmt, config: &Config, sync: bool) -> Found {
    let mut v = Finder {
        config,
        found: Found::default(),
        awaited: 0,
        sync,
        quiet: false,
        chained: Default::default(),
    };
    v.visit_stmt(stmt);
    for e in &mut v.found.effects {
        e.shared = config.shared(&e.domain);
    }
    v.found
}

struct Finder<'a> {
    config: &'a Config,
    found: Found,
    /// Depth of `.await` bases being visited: method chains count as service calls only there.
    awaited: usize,
    /// Synchronous code: method chains and free functions count as service calls everywhere.
    sync: bool,
    /// Classifying a synchronous call: a call without a verb is no effect and no report.
    quiet: bool,
    /// Method calls already classified as part of a longer chain (by address).
    chained: std::collections::HashSet<usize>,
}

impl Finder<'_> {
    /// Use the compiler's facts for the call of `ident` at `span`, if there are any. Returns
    /// true when they are complete (the compiler saw through every callee), so the name's guess
    /// is not needed.
    /// `args` are the call's arguments as written, a method's receiver first: an effect the
    /// compiler found on the callee's parameter `j` acts on what `args[j]` names.
    fn fact(&mut self, span: proc_macro2::Span, ident: &str, args: &[&Expr]) -> bool {
        let Some(fact) = crate::facts::at(span, ident) else {
            return false;
        };
        for (e, arg) in fact.effects.iter().zip(&fact.on_arg) {
            let mut e = e.clone();
            if let Domain::State(st) = &mut e.domain {
                // The state behind argument `j`: behind the binding it is read from.
                if let (StateAt::Any, Some(j)) = (&st.at, arg)
                    && let Some(x) = args.get(*j).and_then(|a| root_binding(a))
                {
                    st.at = StateAt::Var(x);
                }
                let name = match &st.at {
                    StateAt::Static(p) => p.rsplit("::").next().unwrap_or(p).to_string(),
                    StateAt::Var(x) => x.clone(),
                    StateAt::Any => String::new(),
                };
                st.observed |= !name.is_empty() && self.config.observe.contains(&name);
                self.found.effects.push(e);
                continue;
            }
            if let Some(j) = arg {
                e.target = args.get(*j).map_or(Target::Any, |a| target_of(Some(a)));
                e.source = args.get(*j).map(|a| a.to_token_stream().to_string());
                e.source_tokens = args.get(*j).map(|a| keep_tokens(a.to_token_stream()));
            }
            self.found.effects.push(e);
        }
        self.found.panics |= fact.panics;
        !fact.opaque
    }

    /// A macro psync does not know, given only literals, with the compiler's fact for its
    /// invocation (`cargo psync`): what its expansion's calls do, when the compiler saw all of it.
    /// The fact exists only for a `macro_rules!` macro defined outside the function, whose
    /// expansion hygiene keeps from the caller's locals except through its tokens; literals pass
    /// none, and the names a format string captures are reads (`access`). An expansion that may
    /// return, wait, or write through a pointer has an opaque fact: the macro stays unknown.
    fn macro_fact(&mut self, m: &syn::Macro, name: &str) -> bool {
        use syn::parse::Parser;
        let Ok(args) = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
            .parse2(m.tokens.clone())
        else {
            return false;
        };
        if !args.iter().all(|a| matches!(a, Expr::Lit(_))) {
            return false;
        }
        let span = match (&m.path.leading_colon, m.path.segments.first()) {
            (Some(c), _) => c.spans[0],
            (None, Some(s)) => s.ident.span(),
            (None, None) => return false,
        };
        self.fact_full(span, &format!("{name}!"), &[]) == Some(true)
    }

    /// Like [`Self::fact`], but distinguishes "no fact" (`None`) from "opaque fact"
    /// (`Some(false)`).
    fn fact_full(&mut self, span: proc_macro2::Span, ident: &str, args: &[&Expr]) -> Option<bool> {
        crate::facts::at(span, ident)?;
        Some(self.fact(span, ident, args))
    }

    /// The last identifier of a called path (`stamp` in `helpers::stamp(..)`).
    fn callee_name(c: &syn::ExprCall) -> Option<String> {
        match &*c.func {
            Expr::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        }
    }

    fn push(&mut self, domain: Domain, kind: Kind, target: Target, op: String, ordered: bool) {
        self.found.effects.push(Effect {
            domain,
            kind,
            target,
            op,
            ordered,
            source: None,
            source_tokens: None,
            origin: None,
            commutes: false,
            shared: Shared::default(),
        });
    }

    /// Push the effect a spec declares for a call of `name` whose arguments are `args`.
    fn push_spec(
        &mut self,
        domain: Domain,
        spec: &crate::specs::Spec,
        name: String,
        args: &[Expr],
        origin: String,
    ) {
        let a = spec.access;
        let arg = a.target.and_then(|t| args.get(t));
        self.found.effects.push(Effect {
            domain,
            kind: a.kind,
            target: match a.target {
                Some(_) => target_of(arg),
                None => Target::Any,
            },
            op: name,
            ordered: a.ordered,
            source: None,
            source_tokens: None,
            origin: Some(origin),
            commutes: a.commutes,
            shared: Shared::default(),
        });
        self.sourced(arg);
    }

    /// A declared spec (from `psync.toml` or a first-use hint) for a call in the chain. It comes
    /// before the compiler's facts and every guess: it is the programmer's statement of what the
    /// method does. Returns true when it decided the chain.
    fn declared_chain(&mut self, root: &Expr, calls: &[&syn::ExprMethodCall]) -> bool {
        for m in calls {
            let name = m.method.to_string();
            let at = crate::specs::pos(m.method.span());
            let Some(applied) = self.config.specs.declared_for(&m.receiver, &name, at) else {
                continue;
            };
            let spec = applied.spec.clone();
            let mut origin = spec.origin.shown();
            if applied.remembered {
                origin = format!("remembered from {origin}");
            }
            if !applied.certain {
                // The receiver's type is not written, so the spec may be for another type.
                // Use it only where it orders more than the name's guess.
                // With no verb, the call would be unclassified: an ordered write (rank 3), or
                // nothing under `guess` (rank 0).
                let fallback = if self.config.unclassified_writes() {
                    3
                } else {
                    0
                };
                let guess = self.config.verb(&name).map_or(fallback, |(kind, ordered)| {
                    crate::specs::Access {
                        kind,
                        ordered,
                        target: None,
                        commutes: false,
                    }
                    .rank()
                });
                if spec.access.rank() <= guess {
                    continue;
                }
                origin = format!("{origin}, kept: receiver type unknown, spec is more cautious");
            }
            let args: Vec<Expr> = m.args.iter().cloned().collect();
            self.push_spec(
                Domain::Service(receiver_path(root)),
                &spec,
                name,
                &args,
                origin,
            );
            return true;
        }
        false
    }

    /// Record the expression the last effect's target was taken from.
    fn sourced(&mut self, arg: Option<&Expr>) {
        if let (Some(e), Some(a)) = (self.found.effects.last_mut(), arg) {
            e.source = Some(a.to_token_stream().to_string());
            e.source_tokens = Some(keep_tokens(a.to_token_stream()));
        }
    }

    /// `std::fs::write(p, ..)`, `File::create(p)`, `env::set_var(..)`, `Command::new(..)`, and
    /// awaited free functions named by a verb.
    fn path_call(&mut self, c: &syn::ExprCall) -> bool {
        let Expr::Path(p) = &*c.func else {
            return false;
        };
        if let Some(name) = Self::callee_name(c)
            && self.fact(c.func.span(), &name, &c.args.iter().collect::<Vec<_>>())
        {
            return true;
        }
        let segs: Vec<String> = p
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        let Some(last) = segs.last().cloned() else {
            return false;
        };
        let has = |s: &str| segs[..segs.len() - 1].iter().any(|x| x == s);
        let op = segs[segs.len().saturating_sub(2)..].join("::");
        let arg0 = c.args.first();
        if has("fs") || has("File") || has("OpenOptions") || has("DirBuilder") {
            let kind = if FS_READS.contains(&last.as_str()) && !has("OpenOptions") {
                Kind::Read
            } else {
                Kind::Write
            };
            self.push(Domain::Fs, kind, target_of(arg0), op.clone(), false);
            self.sourced(arg0);
            // `rename(from, to)`, `copy(from, to)`, `hard_link(src, dst)` also touch the second.
            if kind == Kind::Write
                && c.args.len() >= 2
                && matches!(
                    last.as_str(),
                    "rename" | "copy" | "hard_link" | "symlink" | "soft_link"
                )
            {
                self.push(
                    Domain::Fs,
                    Kind::Write,
                    target_of(c.args.iter().nth(1)),
                    op,
                    false,
                );
                self.sourced(c.args.iter().nth(1));
            }
            return true;
        }
        if has("env") {
            let kind = if last.starts_with("set") || last.starts_with("remove") {
                Kind::Write
            } else {
                Kind::Read
            };
            self.push(Domain::Env, kind, target_of(arg0), op, false);
            return true;
        }
        if has("Command") || has("process") {
            self.push(Domain::Process, Kind::Write, target_of(arg0), op, true);
            return true;
        }
        if has("TcpStream")
            || has("UdpSocket")
            || has("TcpListener")
            || has("UnixStream")
            || has("net")
        {
            let kind = if NET_WRITES.contains(&last.as_str()) {
                Kind::Write
            } else {
                Kind::Read
            };
            self.push(Domain::Net, kind, target_of(arg0), op, false);
            return true;
        }
        if has("set_current_dir") || last == "set_current_dir" {
            self.push(Domain::Env, Kind::Write, Target::Any, op, false);
            return true;
        }
        if self.awaited > 0 {
            // An awaited free function or associated function: a service behind any receiver.
            match self.config.verb(&last) {
                Some((kind, ordered)) => {
                    self.guess_by(&last);
                    self.push(Domain::Service(None), kind, target_of(arg0), op, ordered)
                }
                // psync's join (a prefetched loop's `join_all_bounded_caught`) runs only the futures
                // it is handed, whose effects are taken from the arguments as they are visited.
                // Unclassified, it was an ordered write to anything, and every await after a
                // rewritten loop waited for the whole loop. Only that exact function is trusted:
                // whoever writes the call, it does nothing but run its arguments.
                None if self.config.is_join(c) => {}
                None => self.unclassified(op),
            }
            return true;
        }
        false
    }

    fn unclassified(&mut self, op: String) {
        if self.quiet {
            // Synchronous code: a call without a verb is taken as having no effect.
            if !constructor(&op) {
                self.found.guessed.push(op);
            }
            return;
        }
        if self.config.unclassified_writes() {
            self.push(Domain::Unknown, Kind::Write, Target::Any, op.clone(), true);
        } else {
            self.found.guessed.push(op.clone());
        }
        self.found.unclassified.push(op);
    }

    /// The call named `name` was decided by its name's verb.
    fn guess_by(&mut self, name: &str) {
        if self.config.by_name(name) {
            self.found.guessed.push(name.to_string());
        }
    }

    /// With the compiler's facts in use, the call of `ident` at `span` has none, or an opaque
    /// one: what it does is not known from the compiled code.
    fn unproven(&mut self, span: proc_macro2::Span, ident: &str) {
        if !constructor(ident)
            && crate::facts::active()
            && crate::facts::at(span, ident).is_none_or(|f| f.opaque)
        {
            self.found
                .guessed
                .push(format!("{ident} (no complete fact)"));
        }
    }

    /// An awaited method chain `recv.a(..).b(..).c(..)`: the first method with a known verb
    /// decides, so `client.get(url).send()` reads and `s3.put_object().key(k).send()` writes.
    fn awaited_chain(&mut self, base: &Expr) {
        let mut calls = Vec::new();
        let mut e = base;
        loop {
            match e {
                Expr::MethodCall(m) => {
                    calls.push(m);
                    e = &m.receiver;
                }
                Expr::Try(t) => e = &t.expr,
                Expr::Paren(p) => e = &p.expr,
                _ => break,
            }
        }
        if self.declared_chain(e, &calls) {
            return;
        }
        // Facts from the compiler for any call of the chain replace the names' guesses.
        // A chain counts as known when at least one call has a fact and none is opaque.
        let mut any = false;
        let mut complete = true;
        let mut note = |found: Option<bool>| {
            if let Some(full) = found {
                any = true;
                complete &= full;
            }
        };
        for m in &calls {
            let args: Vec<&Expr> = std::iter::once(&*m.receiver).chain(&m.args).collect();
            note(self.fact_full(m.method.span(), &m.method.to_string(), &args));
        }
        if let Expr::Call(c) = e
            && let Some(name) = Self::callee_name(c)
        {
            note(self.fact_full(c.func.span(), &name, &c.args.iter().collect::<Vec<_>>()));
        }
        if any && complete {
            return;
        }
        // A Redis command named by a literal decides: `redis::cmd("HGET").arg(k)` reads `k`.
        if let Some((kind, ordered, what, target, key)) = self.redis_of_chain(e, &calls) {
            match what.strip_prefix("redis ") {
                Some(command) => self.guess_by(&command.to_ascii_lowercase()),
                None => self.found.guessed.push(what.clone()),
            }
            self.push(Domain::Service(None), kind, target, what, ordered);
            self.sourced(key);
            return;
        }
        // An HTTP method decides by RFC 9110, not the names around it:
        // `client.request(Method::GET, url).send()` reads, although `send` is an ordered verb.
        if let Some((kind, what, target, url)) = http_of_chain(&calls) {
            self.push(Domain::Service(receiver_path(e)), kind, target, what, false);
            if let Some(last) = self.found.effects.last_mut() {
                last.origin = Some("psync http".into());
            }
            self.sourced(url);
            return;
        }
        // SQL decides by its statement, not by the method's name: `query("DELETE ..")` writes.
        if let Some((kind, what)) = sql_of_chain(e, &calls) {
            self.push(Domain::Service(None), kind, Target::Any, what, false);
            return;
        }
        // `e` is the chain's root; a root that is itself a call (`Command::new(..)`,
        // `File::open(..)`, `fetch(x)`) is classified by `visit_expr_call`.
        if let Expr::Call(c) = e
            && matches!(&*c.func, Expr::Path(_))
        {
            let before = self.found.effects.len() + self.found.unclassified.len();
            self.path_call(c);
            let classified = self.found.effects.len() + self.found.unclassified.len() > before;
            if classified {
                return;
            }
        }
        calls.reverse();
        if calls.is_empty() {
            return;
        }
        // `path.exists()`, `dir.join("a").is_file()`: methods of `std::path::Path` that read the
        // file system at the receiver. Another type may have a method of that name, so the
        // service read below is kept as well: both are reads, and an extra one only adds
        // conflicts.
        for m in &calls {
            if m.args.is_empty() && PATH_FS_READS.contains(&m.method.to_string().as_str()) {
                let target = target_of(Some(&m.receiver));
                self.push(Domain::Fs, Kind::Read, target, m.method.to_string(), false);
                self.sourced(Some(&m.receiver));
            }
        }
        let domain = Domain::Service(receiver_path(e));
        for m in &calls {
            let name = m.method.to_string();
            // The function's own `effects(..)` lists first, then psync's shipped specs for open
            // standards, then the verb the name starts with.
            if let Some((kind, ordered)) = self.config.user_verb(&name) {
                self.push(domain, kind, target_of(m.args.first()), name, ordered);
                return;
            }
            if let Some(spec) = crate::specs::shipped_for(&name, first_word(&name)) {
                let args: Vec<Expr> = m.args.iter().cloned().collect();
                let origin = spec.origin.shown();
                self.push_spec(domain, spec, name, &args, origin);
                return;
            }
            if let Some((kind, ordered)) = self.config.verb(&name) {
                self.guess_by(&name);
                self.push(domain, kind, target_of(m.args.first()), name, ordered);
                return;
            }
        }
        let names: Vec<String> = calls.iter().map(|m| m.method.to_string()).collect();
        self.unclassified(names.join("."));
    }
}

/// A tuple struct or enum variant (`Ok(v)`, `Some(x)`, `Error(e)`): an aggregate in the compiled
/// code, not a call, so the compiler records no fact for it. Premise: a capitalized callee is a
/// constructor (rustc warns `non_snake_case` on a function named so).
fn constructor(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// A call psync's own rewrite may have written (`::core::option::Option::Some(..)`,
/// `psync::__private::Rethrow::rethrow(..)`): an absolute path, or one through `__private`. A
/// guess from syntax a user can write too, so it only silences the "unproven call" note; it never
/// removes an effect (for that, see [`Config::is_join`]).
fn generated(c: &syn::ExprCall) -> bool {
    match &*c.func {
        Expr::Path(p) => {
            p.path.leading_colon.is_some()
                || p.path.segments.iter().any(|s| s.ident == "__private")
                // The prefetched loop's per-item closure (`over_at`'s).
                || p.path.get_ident().is_some_and(|i| i == "__psync_each")
        }
        _ => false,
    }
}

/// The methods the rewrite calls on its own bindings, by binding (`__psync_<name><n>`). Only
/// bindings that hold the rewrite's own structure are listed: never one that carries a user's
/// value into user code (`__psync_h`, `_s`, `_c`, `_g`, `_e`, `_t`), on which a user's method
/// must still be decided.
const REWRITE_METHODS: &[(&str, &[&str])] = &[
    ("iter", &["iter", "into_iter"]),
    ("futures", &["into_iter"]),
    ("mine", &["iter"]),
    ("seen", &["iter", "extend"]),
    ("v", &["push"]),
    ("out", &["unwrap"]),
    ("gout", &["unwrap"]),
    ("r", &["unwrap"]),
    ("f", &["take", "take_caught", "poll_step"]),
    ("at", &["load", "store"]),
    ("panic", &["take"]),
    ("gate", &["wait", "opener"]),
    ("snapshot", &["commit"]),
];

/// Iterator adapters the rewrite chains on what it built (`into_iter(__psync_iter).map(..)`).
const REWRITE_ADAPTERS: &[&str] = &["iter", "into_iter", "map", "collect", "all"];

/// `__psync_gout3` -> `gout`.
fn rewrite_binding(e: &Expr) -> Option<String> {
    let Expr::Path(p) = e else { return None };
    let name = p.path.get_ident()?.to_string();
    let base = name.strip_prefix("__psync_")?;
    Some(
        base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')
            .to_string(),
    )
}

/// `receiver.method(..)` is the rewrite's own call: the method is one the rewrite calls on the
/// binding the receiver is, or an adapter on a value the rewrite built from such a binding,
/// through its own adapters and `::`-path calls only. A value a user's function or method built
/// is the user's, whatever it was built from.
fn of_rewrite(receiver: &Expr, method: &str) -> bool {
    if let Some(base) = rewrite_binding(receiver) {
        return REWRITE_METHODS
            .iter()
            .any(|(b, ms)| *b == base && ms.contains(&method));
    }
    REWRITE_ADAPTERS.contains(&method) && built_by_rewrite(receiver)
}

/// A value the rewrite built from its own bindings.
fn built_by_rewrite(e: &Expr) -> bool {
    match e {
        Expr::Paren(p) => built_by_rewrite(&p.expr),
        Expr::MethodCall(m) => of_rewrite(&m.receiver, &m.method.to_string()),
        Expr::Call(c) => {
            matches!(&*c.func, Expr::Path(p) if p.path.leading_colon.is_some())
                && c.args.first().is_some_and(|a| {
                    rewrite_binding(a).is_some_and(|b| REWRITE_METHODS.iter().any(|(r, _)| *r == b))
                        || built_by_rewrite(a)
                })
        }
        _ => false,
    }
}

/// Methods that panic on purpose when their value is missing. A statement calling one may panic,
/// and sequential code performs no later write after a panic ("ends first").
const PANICKING_METHODS: &[&str] = &["unwrap", "expect", "unwrap_err", "expect_err"];

/// Macros that panic on purpose.
/// Macros whose arguments are expressions, evaluated where the macro is: format strings and
/// their arguments, values, conditions. Log's and tracing's (`info!(target: "t", key = %v, ..)`)
/// once their keys and sigils are stripped.
const EXPR_MACROS: &[&str] = &[
    "format",
    "format_args",
    "print",
    "println",
    "eprint",
    "eprintln",
    "write",
    "writeln",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "unreachable",
    "todo",
    "unimplemented",
    "vec",
    "dbg",
    "trace",
    "debug",
    "info",
    "warn",
    "error",
    "log",
    "event",
    // sqlx: the statement's text decides its effect (`query!("INSERT ..", a)`); the rest are
    // parameters.
    "query",
    "query_as",
    "query_scalar",
    "query_unchecked",
    "query_as_unchecked",
    "query_scalar_unchecked",
];

/// Macros the compiler evaluates: nothing of theirs runs.
const COMPILE_TIME_MACROS: &[&str] = &[
    "concat",
    "stringify",
    "include_str",
    "include_bytes",
    "env",
    "option_env",
    "line",
    "column",
    "file",
    "module_path",
    "cfg",
    "compile_error",
];

/// A macro's arguments, split at top-level `,` and `;` (`vec![x; n]`), each an expression once a
/// leading key (`target:`, `name =`, `a.b =`) and a tracing sigil (`%`, `?`) are stripped. `None`
/// if one does not parse.
fn macro_args(tokens: TokenStream) -> Option<Vec<Expr>> {
    use proc_macro2::{Spacing, TokenTree};
    let mut segments: Vec<Vec<TokenTree>> = vec![Vec::new()];
    for tt in tokens {
        match &tt {
            TokenTree::Punct(p) if matches!(p.as_char(), ',' | ';') => segments.push(Vec::new()),
            _ => segments.last_mut().expect("one").push(tt),
        }
    }
    let mut out = Vec::new();
    for mut seg in segments {
        if seg.is_empty() {
            continue;
        }
        // `key: value` (not `a::b`).
        if let [TokenTree::Ident(_), TokenTree::Punct(p), ..] = seg.as_slice()
            && p.as_char() == ':'
            && p.spacing() == Spacing::Alone
        {
            seg.drain(..2);
        }
        // `key = value`, `a.b = value` (not `a == b`, `a <= b`).
        let eq = seg.iter().position(|t| {
            matches!(t, TokenTree::Punct(p) if p.as_char() == '=' && p.spacing() == Spacing::Alone)
        });
        if let Some(k) = eq
            && k > 0
            && seg[..k].iter().enumerate().all(|(j, t)| match t {
                TokenTree::Ident(_) => j % 2 == 0,
                TokenTree::Punct(p) => p.as_char() == '.' && j % 2 == 1,
                _ => false,
            })
            && k % 2 == 1
        {
            seg.drain(..=k);
        }
        if let Some(TokenTree::Punct(p)) = seg.first()
            && matches!(p.as_char(), '%' | '?')
        {
            seg.remove(0);
        }
        out.push(syn::parse2::<Expr>(seg.into_iter().collect()).ok()?);
    }
    Some(out)
}

/// `matches!(scrutinee, pattern if guard)`: the scrutinee and the guard (a pattern runs nothing).
fn matches_args(tokens: TokenStream) -> Option<Vec<Expr>> {
    use proc_macro2::TokenTree;
    let tts: Vec<TokenTree> = tokens.into_iter().collect();
    let comma = tts
        .iter()
        .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','))?;
    let mut out = vec![syn::parse2::<Expr>(tts[..comma].iter().cloned().collect()).ok()?];
    if let Some(k) = tts[comma..]
        .iter()
        .position(|t| matches!(t, TokenTree::Ident(i) if i == "if"))
    {
        out.push(syn::parse2::<Expr>(tts[comma + k + 1..].iter().cloned().collect()).ok()?);
    }
    Some(out)
}

const PANICKING_MACROS: &[&str] = &[
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "unreachable",
    "todo",
    "unimplemented",
];

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_expr_await(&mut self, e: &'ast syn::ExprAwait) {
        self.awaited += 1;
        self.awaited_chain(&e.base);
        // Calls nested in the chain's arguments are visited for their own effects.
        match &*e.base {
            Expr::MethodCall(_) | Expr::Try(_) | Expr::Paren(_) => {
                let mut x = &*e.base;
                loop {
                    match x {
                        Expr::MethodCall(m) => {
                            for a in &m.args {
                                self.visit_expr(a);
                            }
                            x = &m.receiver;
                        }
                        Expr::Try(t) => x = &t.expr,
                        Expr::Paren(p) => x = &p.expr,
                        Expr::Call(c) => {
                            for a in &c.args {
                                self.visit_expr(a);
                            }
                            break;
                        }
                        other => {
                            self.visit_expr(other);
                            break;
                        }
                    }
                }
            }
            Expr::Call(c) => {
                for a in &c.args {
                    self.visit_expr(a);
                }
            }
            other => self.visit_expr(other),
        }
        self.awaited -= 1;
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        if PANICKING_METHODS.contains(&m.method.to_string().as_str()) {
            self.found.panics = true;
        }
        if self.sync && self.awaited == 0 {
            // The outermost call of a chain classifies the whole chain, as an await would.
            if self.chained.insert(m as *const _ as usize) {
                let mut r = &*m.receiver;
                loop {
                    match r {
                        Expr::MethodCall(inner) => {
                            self.chained.insert(inner as *const _ as usize);
                            r = &inner.receiver;
                        }
                        Expr::Try(t) => r = &t.expr,
                        Expr::Paren(p) => r = &p.expr,
                        _ => break,
                    }
                }
                let quiet = std::mem::replace(&mut self.quiet, true);
                self.awaited += 1;
                self.awaited_chain(&Expr::MethodCall(m.clone()));
                self.awaited -= 1;
                self.quiet = quiet;
            }
        } else {
            // Synchronous method calls in async code only have effects psync knows of through
            // the compiler.
            let args: Vec<&Expr> = std::iter::once(&*m.receiver).chain(&m.args).collect();
            // The rewrite's own calls (`__psync_gout0.unwrap()`, `into_iter(__psync_iter).map(..)`)
            // are not the user's; a user's method on any value stays to be decided.
            let own = of_rewrite(&m.receiver, &m.method.to_string());
            if !self.fact(m.method.span(), &m.method.to_string(), &args)
                && self.awaited == 0
                && !own
            {
                self.unproven(m.method.span(), &m.method.to_string());
            }
        }
        syn::visit::visit_expr_method_call(self, m);
    }

    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        // Awaited free functions are handled by `awaited_chain`; plain calls only count when they
        // reach a known domain (`std::fs::write`), so `HashMap::new()` stays effect-free. In
        // synchronous code a free function named by a verb is a service call too.
        if self.sync && self.awaited == 0 {
            let quiet = std::mem::replace(&mut self.quiet, true);
            self.awaited = 1;
            self.path_call(c);
            self.awaited = 0;
            self.quiet = quiet;
        } else {
            let saved = std::mem::replace(&mut self.awaited, 0);
            let before = self.found.effects.len();
            if !self.path_call(c)
                && self.found.effects.len() == before
                && !generated(c)
                && let Some(name) = Self::callee_name(c)
            {
                self.unproven(c.func.span(), &name);
            }
            self.awaited = saved;
        }
        syn::visit::visit_expr_call(self, c);
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        let name = crate::classify::macro_name(m);
        if PANICKING_MACROS.contains(&name.as_str()) {
            self.found.panics = true;
        }
        // `select!`, `join!`: the futures they await are hidden in the tokens, so their effects
        // may be anything.
        if crate::classify::AWAITING_MACROS.contains(&name.as_str()) {
            let op = format!("{name}!");
            if !self.quiet {
                self.push(Domain::Unknown, Kind::Write, Target::Any, op.clone(), true);
                self.found.unclassified.push(op);
            }
            return;
        }
        // Macro bodies are not parsed; an await inside one is unclassified.
        if contains_await(m.tokens.clone())
            && !matches!(
                name.as_str(),
                "format"
                    | "vec"
                    | "println"
                    | "eprintln"
                    | "debug"
                    | "info"
                    | "warn"
                    | "error"
                    | "trace"
            )
        {
            self.unclassified(format!("{name}!"));
        }
        // What runs inside the macro is what its arguments do: parse them and look. A macro
        // psync does not know, or whose arguments do not parse, may do anything: it keeps its
        // order (never "no effect").
        if COMPILE_TIME_MACROS.contains(&name.as_str()) {
            return;
        }
        let args = match name.as_str() {
            "matches" => matches_args(m.tokens.clone()),
            n if EXPR_MACROS.contains(&n) => macro_args(m.tokens.clone()),
            _ => None,
        };
        let Some(args) = args else {
            if self.macro_fact(m, &name) {
                return;
            }
            let op = format!("{name}!: its arguments are not seen");
            self.push(Domain::Unknown, Kind::Write, Target::Any, op.clone(), true);
            self.found.unclassified.push(op);
            return;
        };
        // `write!(w, ..)`: `w` may be a file, a socket or a string; what writing to it does is
        // not known from the tokens.
        if matches!(name.as_str(), "write" | "writeln") {
            let op = format!("{name}!: writes to its first argument");
            self.push(Domain::Unknown, Kind::Write, Target::Any, op, true);
        }
        for e in &args {
            self.visit_expr(e);
        }
    }

    // Items inside the statement are separate code.
    fn visit_item(&mut self, _: &'ast syn::Item) {}
}

// ANCHOR: sql-reads
/// Statements that only read, by their first word. `EXPLAIN` without `ANALYZE` only plans.
const SQL_READS: &[&str] = &[
    "SELECT", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "VALUES", "TABLE", "PRAGMA",
];
// ANCHOR_END: sql-reads

// ANCHOR: sql-writes
/// Statements that change the database or the session, by their first word.
const SQL_WRITES: &[&str] = &[
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "UPSERT",
    "REPLACE",
    "CREATE",
    "DROP",
    "ALTER",
    "TRUNCATE",
    "GRANT",
    "REVOKE",
    "COPY",
    "CALL",
    "EXEC",
    "EXECUTE",
    "DO",
    "LOCK",
    "BEGIN",
    "START",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
    "SET",
    "RESET",
    "VACUUM",
    "ANALYZE",
    "REINDEX",
    "CLUSTER",
    "REFRESH",
    "COMMENT",
    "DISCARD",
    "LISTEN",
    "NOTIFY",
    "UNLISTEN",
    "PREPARE",
    "DEALLOCATE",
    "ATTACH",
    "DETACH",
    "LOAD",
    "IMPORT",
];
// ANCHOR_END: sql-writes

// ANCHOR: sql-write-words
/// Words that make a reading statement write or lock: `SELECT .. FOR UPDATE`, `SELECT .. INTO`,
/// `nextval(..)`, a data-modifying `WITH`, `EXPLAIN ANALYZE` (which runs the statement).
const SQL_WRITE_WORDS: &[&str] = &[
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "INTO",
    "NEXTVAL",
    "SETVAL",
    "LOCK",
    "ANALYZE",
    "PG_ADVISORY_LOCK",
    "PG_ADVISORY_XACT_LOCK",
    "GET_LOCK",
];
// ANCHOR_END: sql-write-words

/// Read or write, if `text` is an SQL statement: its first word is a statement keyword and
/// more follows. `None` for any other string.
pub(crate) fn sql_kind(text: &str) -> Option<Kind> {
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let first = words.first()?;
    if words.len() < 2 {
        return None;
    }
    let writes_inside = || {
        words[1..]
            .iter()
            .any(|w| SQL_WRITE_WORDS.contains(&w.as_str()))
    };
    if first == "WITH" {
        // A common table expression reads unless it modifies data.
        return Some(if writes_inside() {
            Kind::Write
        } else {
            Kind::Read
        });
    }
    if SQL_READS.contains(&first.as_str()) {
        return Some(if writes_inside() {
            Kind::Write
        } else {
            Kind::Read
        });
    }
    SQL_WRITES.contains(&first.as_str()).then_some(Kind::Write)
}

/// RFC 9110: GET, HEAD, OPTIONS and TRACE are *safe* (they behave as reads); every other method
/// may change the server.
pub(crate) fn http_kind(method: &str) -> Kind {
    match method.to_ascii_uppercase().as_str() {
        "GET" | "HEAD" | "OPTIONS" | "TRACE" => Kind::Read,
        _ => Kind::Write,
    }
}

/// The HTTP method a chain names, if any, with the URL it goes to: `request(Method::PUT, url)`
/// (`reqwest`, `http`, `hyper`, any path ending in `Method::X`), or a builder's
/// `.method(Method::PUT)` / `.method("PUT")` with the URL from `.uri(..)` or `.url(..)`.
/// The last element is the URL's expression, when the target was taken from it (a gate may
/// compare it at run time).
fn http_of_chain<'a>(
    calls: &[&'a syn::ExprMethodCall],
) -> Option<(Kind, String, Target, Option<&'a Expr>)> {
    let method = |e: &Expr| match e {
        Expr::Path(p)
            if p.path.segments.len() >= 2
                && p.path.segments[p.path.segments.len() - 2].ident == "Method" =>
        {
            p.path.segments.last().map(|s| s.ident.to_string())
        }
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) => Some(s.value()),
        _ => None,
    };
    for m in calls {
        let name = m.method.to_string();
        let found = match (name.as_str(), m.args.first()) {
            // A literal counts only as the argument of `.method(..)`; in `request(..)` the
            // method must be a `Method::X` path.
            ("method", Some(a)) => method(a),
            (_, Some(a @ Expr::Path(_))) => method(a),
            _ => None,
        };
        let Some(verb) = found else { continue };
        let url = if name == "method" {
            calls
                .iter()
                .find(|c| c.method == "uri" || c.method == "url")
                .and_then(|c| c.args.first())
        } else {
            m.args.iter().nth(1)
        };
        let verb = verb.to_ascii_uppercase();
        // GET, HEAD, OPTIONS and TRACE read their URL; PUT, DELETE and PATCH change it. A POST
        // (or a method psync does not know) does whatever the server does with it: anything.
        let (target, url) = match verb.as_str() {
            "GET" | "HEAD" | "OPTIONS" | "TRACE" | "PUT" | "DELETE" | "PATCH" => {
                (target_of(url), url)
            }
            _ => (Target::Any, None),
        };
        return Some((http_kind(&verb), format!("HTTP {verb}"), target, url));
    }
    None
}

impl Finder<'_> {
    /// `redis::cmd("HGET").arg(key)..`: the command's kind, whether its order is visible, and the
    /// first `.arg(..)` as the target, with its expression. An unknown command may do anything,
    /// so it writes.
    fn redis_of_chain<'a>(
        &self,
        root: &Expr,
        calls: &[&'a syn::ExprMethodCall],
    ) -> Option<(Kind, bool, String, Target, Option<&'a Expr>)> {
        let Expr::Call(c) = root else { return None };
        let Expr::Path(p) = &*c.func else { return None };
        let segs: Vec<String> = p
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if !(segs.len() >= 2 && segs[segs.len() - 2] == "redis" && segs[segs.len() - 1] == "cmd") {
            return None;
        }
        let command = match c.args.first() {
            Some(Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            })) => s.value(),
            _ => {
                return Some((
                    Kind::Write,
                    false,
                    "redis::cmd: command not known".into(),
                    Target::Any,
                    None,
                ));
            }
        };
        let name = command.to_ascii_lowercase();
        let (kind, ordered) = self.config.verb(&name).unwrap_or((Kind::Write, false));
        // `.arg(k)` in program order: the outermost call is first in `calls`.
        let key = calls
            .iter()
            .rev()
            .find(|m| m.method == "arg")
            .and_then(|m| m.args.first());
        Some((
            kind,
            ordered,
            format!("redis {command}"),
            target_of(key),
            key,
        ))
    }
}

/// The SQL statement in an awaited chain, if any: a string literal argument of its root call
/// (`sqlx::query("..")`), its root macro (`sqlx::query!("..")`) or one of its methods
/// (`client.execute("..", &[])`). A statement psync cannot read in a call it knows is SQL
/// (`sqlx::query(&sql)`, `diesel::sql_query(s)`) may be anything, so it writes.
fn sql_of_chain(root: &Expr, calls: &[&syn::ExprMethodCall]) -> Option<(Kind, String)> {
    let literal = |e: &Expr| match e {
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) => Some(s.value()),
        _ => None,
    };
    let found = |text: String, op: &str| {
        let kind = sql_kind(&text)?;
        let first = text
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        Some((kind, format!("{op}: {first}")))
    };
    match root {
        Expr::Call(c) => {
            if let Expr::Path(p) = &*c.func {
                let segs: Vec<String> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                let op = segs[segs.len().saturating_sub(2)..].join("::");
                if let Some(r) = c
                    .args
                    .iter()
                    .find_map(|a| literal(a).and_then(|t| found(t, &op)))
                {
                    return Some(r);
                }
                let sql_fn = (segs.iter().any(|s| s == "sqlx")
                    && segs.last().is_some_and(|l| l.starts_with("query")))
                    || segs.last().is_some_and(|l| l == "sql_query");
                if sql_fn && c.args.first().is_some_and(|a| literal(a).is_none()) {
                    return Some((Kind::Write, format!("{op}: statement not known")));
                }
            }
        }
        Expr::Macro(m) => {
            let name = m.mac.path.segments.last().map(|s| s.ident.to_string())?;
            let first = m.mac.tokens.clone().into_iter().find_map(|t| match t {
                proc_macro2::TokenTree::Literal(l) => syn::parse_str::<syn::LitStr>(&l.to_string())
                    .ok()
                    .map(|s| s.value()),
                _ => None,
            });
            if let Some(r) = first.and_then(|t| found(t, &format!("{name}!"))) {
                return Some(r);
            }
        }
        _ => {}
    }
    calls.iter().find_map(|m| {
        m.args
            .iter()
            .find_map(|a| literal(a).and_then(|t| found(t, &m.method.to_string())))
    })
}

fn contains_await(ts: TokenStream) -> bool {
    ts.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "await",
        proc_macro2::TokenTree::Group(g) => contains_await(g.stream()),
        _ => false,
    })
}

/// `baseline = resync`: effects as ReSynchronizer (ECOOP 2021, §4.4) models them, one
/// pseudo-variable per environment. Every file effect acts on "the file system" and every network
/// or service effect on "the network", whatever its target, so a write orders every other access
/// to its environment.
pub(crate) fn per_environment(nodes: &mut [crate::classify::Node]) {
    for effect in nodes.iter_mut().flat_map(|n| n.effects.iter_mut()) {
        if matches!(effect.domain, Domain::Service(_)) {
            effect.domain = Domain::Net;
        }
        effect.target = Target::Any;
        effect.source = None;
        effect.source_tokens = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    /// With the compiler's facts in use (an empty table), the calls a guess would decide.
    #[cfg(feature = "cli")]
    fn guessed(stmt: syn::Stmt) -> Vec<String> {
        crate::facts::use_facts(Some((crate::facts::FactTable::parse(""), "t.rs".into())));
        let g = of_stmt(&stmt, &Config::default()).guessed;
        crate::facts::use_facts(None);
        g
    }

    /// The rewrite's own calls on its own bindings are not the user's, and are not guessed.
    #[cfg(feature = "cli")]
    #[test]
    fn the_rewrites_own_calls_are_not_guessed() {
        for stmt in [
            parse_quote!(let __psync_v: Vec<_> = ::core::iter::IntoIterator::into_iter(__psync_iter)
                .map(|__psync_item| __psync_each(__psync_item))
                .collect();),
            parse_quote!(let (a,) = __psync_gout3.unwrap();),
            parse_quote!(__psync_snapshot.commit();),
            parse_quote!(let r = __psync_r0.unwrap();),
        ] {
            let g = guessed(stmt);
            assert!(g.is_empty(), "{g:?}");
        }
    }

    /// A user's method stays the user's, even on a value built from one of psync's bindings, and
    /// even on a binding that carries a user's value (`__psync_h1`, a hoisted result). Mutant: the
    /// rule "any `__psync` in the receiver" took all three as psync's and dropped them.
    #[cfg(feature = "cli")]
    #[test]
    fn a_users_method_on_a_value_built_from_psyncs_binding_is_guessed() {
        let g = guessed(parse_quote!(let x = make(__psync_h1).commit();));
        assert!(g.iter().any(|c| c.starts_with("commit")), "{g:?}");
        let g = guessed(parse_quote!(db.open(__psync_iter).write();));
        assert!(g.iter().any(|c| c.starts_with("write")), "{g:?}");
        let g = guessed(parse_quote!(__psync_h1.commit();));
        assert!(g.iter().any(|c| c.starts_with("commit")), "{g:?}");
        // An adapter is the rewrite's only on what the rewrite built.
        let g = guessed(parse_quote!(let n: Vec<_> = load(__psync_iter).map(f).collect();));
        assert!(g.iter().any(|c| c.starts_with("map")), "{g:?}");
    }

    fn effects(stmt: syn::Stmt) -> Vec<Effect> {
        of_stmt(&stmt, &Config::default()).effects
    }

    /// Services the compiler named by type: two external ones may be one resource (loco's
    /// `check_db` through sea_orm and `check_queue` through sqlx reach one Postgres), in-process
    /// classes are apart from them, and a library marker touches nothing but unknown calls. For
    /// every pair, a conflict is an overlap of their places too: the certificate never has fewer
    /// conflicts. Mutants: `External` vs `External` by type equality (as before) loses the
    /// sea_orm/sqlx conflict; an external place per type (`w/svc/ext/<type>`) certifies it.
    #[cfg(feature = "cli")]
    #[test]
    fn typed_services_conflict_by_class_and_their_places_agree() {
        let svc = |s: &str| Domain::Service(Some(s.to_string()));
        let domains = [
            svc("type:<sea_orm::DatabaseConnection as ConnectionTrait>"),
            svc("type:sqlx::query::Query::<'q, DB, A>"),
            svc("type:HTTP"),
            svc("type:io tokio::net::TcpStream"),
            svc("type:stdout"),
            svc("type:log"),
            svc("type:task"),
            svc("type:channel tokio::sync::mpsc"),
            svc("type:channel std::sync::mpsc"),
            svc("type:library:futures_util"),
            svc("type:library:tokio"),
            svc("self.factory"),
            svc("self.factory.inner"),
            svc("api"),
            svc("stdout"),
            Domain::Service(None),
            Domain::Fs,
            Domain::Unknown,
            Domain::Process,
        ];
        let write = |domain: &Domain| Effect {
            domain: domain.clone(),
            kind: Kind::Write,
            target: Target::Any,
            op: "op".into(),
            ordered: false,
            source: None,
            source_tokens: None,
            origin: None,
            commutes: false,
            shared: Shared::default(),
        };
        let conflicts = |a: &Domain, b: &Domain| conflict(&write(a), &write(b)).is_some();
        let overlap = |a: &Domain, b: &Domain| {
            crate::cert::places_overlap(&write(a).place(), &write(b).place())
        };
        for a in &domains {
            for b in &domains {
                if conflicts(a, b) {
                    assert!(
                        overlap(a, b),
                        "{a:?} and {b:?} conflict, but their places {:?} and {:?} do not overlap",
                        write(a).place(),
                        write(b).place()
                    );
                }
            }
        }
        let [
            db,
            queue,
            http,
            io,
            stdout,
            log,
            task,
            mpsc,
            std_mpsc,
            futures,
            tokio,
            factory,
            ..,
        ] = &domains;
        // External resources: each may be any other.
        for (a, b) in [(db, queue), (db, http), (queue, io), (http, io)] {
            assert!(conflicts(a, b), "{a:?} vs {b:?}");
        }
        // In-process classes: apart from external ones and from each other.
        for a in [stdout, log, task, mpsc] {
            for b in [db, queue, http, io] {
                assert!(!conflicts(a, b) && !overlap(a, b), "{a:?} vs {b:?}");
            }
        }
        assert!(!conflicts(stdout, task) && !overlap(stdout, task));
        assert!(!conflicts(mpsc, std_mpsc) && !overlap(mpsc, std_mpsc));
        assert!(conflicts(mpsc, mpsc));
        // A library marker: only itself and what may do anything.
        for b in [factory, db, stdout, tokio, &Domain::Service(None)] {
            assert!(!conflicts(futures, b) && !overlap(futures, b), "{b:?}");
        }
        assert!(conflicts(futures, &Domain::Unknown));
        // A typed service may be behind any receiver.
        for a in [db, stdout, mpsc] {
            assert!(conflicts(a, factory) && conflicts(a, &Domain::Service(None)));
        }
        // What runs after a send or spawn whose code is not seen may reach any external
        // resource, and nothing in-process.
        let downstream = svc("type:downstream of channel tokio::sync::mpsc");
        for b in [db, queue, http, io] {
            assert!(
                conflicts(&downstream, b) && overlap(&downstream, b),
                "{b:?}"
            );
        }
        for b in [stdout, log, task, mpsc] {
            assert!(
                !conflicts(&downstream, b) && !overlap(&downstream, b),
                "{b:?}"
            );
        }
    }

    /// Two expansions on one thread: the first's tokens are dropped when it ends (later, outside
    /// the macro, their drop would panic in a loop), and its index, read in the second, finds
    /// nothing, so the target falls back to its text.
    #[test]
    fn kept_tokens_end_with_their_expansion() {
        let kept = || KEPT.with(|k| k.borrow().1.len());
        let effect = |source_tokens| Effect {
            domain: Domain::Fs,
            kind: Kind::Read,
            target: Target::Any,
            op: "read".into(),
            ordered: false,
            source: Some("first_path".into()),
            source_tokens,
            origin: None,
            commutes: false,
            shared: Shared::default(),
        };
        let first = {
            let _scope = KeptScope;
            let i = keep_tokens(quote::quote!(first_path));
            assert_eq!(effect(Some(i)).tokens().unwrap().to_string(), "first_path");
            i
        };
        assert_eq!(kept(), 0, "the first expansion's tokens outlive it");
        let _scope = KeptScope;
        let second = keep_tokens(quote::quote!(second_path));
        assert_ne!(first, second);
        assert_eq!(kept_tokens(first).map(|t| t.to_string()), None);
        assert_eq!(
            effect(Some(first)).tokens().unwrap().to_string(),
            "first_path"
        );
        assert_eq!(kept_tokens(second).unwrap().to_string(), "second_path");
    }

    #[test]
    fn http_methods_decide_by_rfc_9110() {
        let one = |stmt: syn::Stmt| {
            let e = effects(stmt);
            assert_eq!(e.len(), 1, "{e:?}");
            e[0].clone()
        };
        // `send` is an ordered verb; the method decides instead.
        let get = one(parse_quote!(let r = client.request(Method::GET, url).send().await?;));
        assert!(get.kind == Kind::Read && !get.ordered, "{get:?}");
        let head = one(parse_quote!(let r = c.request(reqwest::Method::HEAD, url).send().await?;));
        assert_eq!(head.kind, Kind::Read);
        let put = one(parse_quote!(client.request(http::Method::PUT, url).send().await?;));
        assert!(put.kind == Kind::Write && !put.ordered);
        // A builder's `.method(..)`, with a path or a literal; the URL from `.uri(..)`.
        let b = one(parse_quote!(api.builder().method("DELETE").uri("https://h/a").send().await?;));
        assert_eq!(b.kind, Kind::Write);
        let opts = one(parse_quote!(api.builder().method(Method::OPTIONS).send().await?;));
        assert_eq!(opts.kind, Kind::Read);
        // Targets: the URL. Two GETs never conflict; a GET and a PUT of one URL do, of two
        // literal URLs do not.
        let g = effects(parse_quote!(let r = c.request(Method::GET, "https://h/a").send().await?;));
        let p = effects(parse_quote!(c.request(Method::PUT, "https://h/a").send().await?;));
        let q = effects(parse_quote!(c.request(Method::PUT, "https://h/b").send().await?;));
        assert!(conflicts(&g, &g).is_none());
        assert!(conflicts(&g, &p).is_some());
        assert!(conflicts(&g, &q).is_none());
        // URLs compare as paths: a DELETE of a collection conflicts with a GET inside it.
        let d = effects(parse_quote!(c.request(Method::DELETE, "https://h/a").send().await?;));
        let inside =
            effects(parse_quote!(let r = c.request(Method::GET, "https://h/a/x").send().await?;));
        assert!(conflicts(&d, &inside).is_some());
        // A POST may do anything to the service, whatever its URL.
        let post = effects(parse_quote!(c.request(Method::POST, "https://h/b").send().await?;));
        assert!(conflicts(&post, &g).is_some());
        // A string literal as the first argument of anything but `.method` is no method.
        let e = one(parse_quote!(let r = client.get("POST").send().await?;));
        assert_eq!(e.kind, Kind::Read);
    }

    #[test]
    fn redis_commands_classify() {
        let one = |stmt: syn::Stmt| {
            let e = effects(stmt);
            assert_eq!(e.len(), 1, "{e:?}");
            (e[0].kind, e[0].ordered)
        };
        assert_eq!(
            one(parse_quote!(let v: String = con.hget("k", "f").await?;)),
            (Kind::Read, false)
        );
        assert_eq!(
            one(parse_quote!(con.hset("k", "f", 1).await?;)),
            (Kind::Write, false)
        );
        // `get_del` deletes, though its first word reads.
        assert_eq!(
            one(parse_quote!(let v: String = con.get_del("k").await?;)),
            (Kind::Write, false)
        );
        assert_eq!(
            one(parse_quote!(con.lpush("q", 1).await?;)),
            (Kind::Write, true)
        );
        assert_eq!(
            one(parse_quote!(let n: u64 = con.zcard("z").await?;)),
            (Kind::Read, false)
        );
        // `redis::cmd("..")`: the command decides, and the first `.arg(..)` is the target.
        let get = effects(
            parse_quote!(let v: String = redis::cmd("GET").arg("a").query_async(&mut con).await?;),
        );
        assert_eq!((get[0].kind, get.len()), (Kind::Read, 1));
        let set_a =
            effects(parse_quote!(redis::cmd("SET").arg("a").arg(1).query_async(&mut con).await?;));
        let set_b =
            effects(parse_quote!(redis::cmd("SET").arg("b").arg(1).query_async(&mut con).await?;));
        assert_eq!(set_a[0].kind, Kind::Write);
        assert!(conflicts(&get, &set_a).is_some());
        assert!(conflicts(&get, &set_b).is_none());
        // A command psync cannot read may be anything.
        let any = effects(parse_quote!(redis::cmd(name).arg("a").query_async(&mut con).await?;));
        assert_eq!(any[0].kind, Kind::Write);
        // A command no table names is a write, also a module's (`scripts/check-redis-table.py`
        // relies on this fallback), even when it only reads, as `TS.GET` does.
        for c in ["TS.ADD", "BF.ADD", "JSON.SET", "FT.CREATE", "TS.GET"] {
            let e = effects(parse_quote!(redis::cmd(#c).arg("a").query_async(&mut con).await?;));
            assert_eq!(e[0].kind, Kind::Write, "{c}");
        }
        assert!(conflicts(&any, &get).is_some());
    }

    #[test]
    fn sql_statements_decide_read_or_write() {
        let kind = |stmt: syn::Stmt| {
            let e = effects(stmt);
            assert_eq!(e.len(), 1, "{e:?}");
            e[0].kind
        };
        // `query` is a read verb, but the statement decides.
        assert_eq!(
            kind(parse_quote!(let r = sqlx::query("SELECT * FROM t").fetch_all(db).await?;)),
            Kind::Read
        );
        assert_eq!(
            kind(parse_quote!(sqlx::query("DELETE FROM t").execute(db).await?;)),
            Kind::Write
        );
        assert_eq!(
            kind(
                parse_quote!(let r = sqlx::query!("insert into t values ($1)", x).execute(db).await?;)
            ),
            Kind::Write
        );
        assert_eq!(
            kind(parse_quote!(let r = client.query("SELECT 1", &[]).await?;)),
            Kind::Read
        );
        assert_eq!(
            kind(parse_quote!(client.execute("UPDATE t SET a = 1", &[]).await?;)),
            Kind::Write
        );
        // Reading statements that write or lock.
        assert_eq!(
            kind(parse_quote!(let r = client.query("SELECT * FROM t FOR UPDATE", &[]).await?;)),
            Kind::Write
        );
        assert_eq!(
            kind(parse_quote!(let r = client.query("SELECT nextval('s')", &[]).await?;)),
            Kind::Write
        );
        assert_eq!(
            kind(
                parse_quote!(let r = client.query("WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d", &[]).await?;)
            ),
            Kind::Write
        );
        assert_eq!(
            kind(
                parse_quote!(let r = client.query("WITH x AS (SELECT 1) SELECT * FROM x", &[]).await?;)
            ),
            Kind::Read
        );
        // A statement psync cannot read, in a call it knows runs SQL.
        assert_eq!(
            kind(parse_quote!(sqlx::query(&sql).execute(db).await?;)),
            Kind::Write
        );
        // Ordinary strings are not SQL.
        assert_eq!(sql_kind("select"), None);
        assert_eq!(sql_kind("https://example.com/select"), None);
        // Two reads overlap; a read and a write keep their order.
        let clash = |a: syn::Stmt, b: syn::Stmt| conflicts(&effects(a), &effects(b)).is_some();
        assert!(!clash(
            parse_quote!(let a = sqlx::query("SELECT a FROM t").fetch_one(db).await?;),
            parse_quote!(let b = sqlx::query("SELECT b FROM u").fetch_one(db).await?;),
        ));
        assert!(clash(
            parse_quote!(let a = sqlx::query("SELECT a FROM t").fetch_one(db).await?;),
            parse_quote!(sqlx::query("DELETE FROM t").execute(db).await?;),
        ));
    }

    #[test]
    fn format_templates_with_the_same_holes() {
        let clash = |a: syn::Stmt, b: syn::Stmt| conflicts(&effects(a), &effects(b)).is_some();
        // Same placeholders, then different text: different files.
        assert!(!clash(
            parse_quote!(std::fs::write(format!("{dir}/AppRun"), a)?;),
            parse_quote!(std::fs::write(format!("{dir}/linuxdeploy"), b)?;),
        ));
        // Positional and named arguments name the same placeholder.
        assert!(!clash(
            parse_quote!(std::fs::write(format!("{}/a", self.dir), a)?;),
            parse_quote!(std::fs::write(format!("{d}/b", d = self.dir), b)?;),
        ));
        // Keys of a service: different fields of one user.
        assert!(!clash(
            parse_quote!(kv.set(&format!("user.{id}.name"), n).await?;),
            parse_quote!(kv.set(&format!("user.{id}.email"), e).await?;),
        ));
        // Still conflicts: a different placeholder may hold the same text,
        assert!(clash(
            parse_quote!(std::fs::write(format!("{dir}/a"), a)?;),
            parse_quote!(std::fs::write(format!("{other}/a"), b)?;),
        ));
        // a directory and a file in it,
        assert!(clash(
            parse_quote!(std::fs::remove_dir_all(format!("{dir}/a"))?;),
            parse_quote!(std::fs::write(format!("{dir}/a/b"), b)?;),
        ));
        // the same template,
        assert!(clash(
            parse_quote!(std::fs::write(format!("{dir}/a"), a)?;),
            parse_quote!(std::fs::write(format!("{dir}/a"), b)?;),
        ));
        // a different format spec (`{dir:?}` is not `{dir}`),
        assert!(clash(
            parse_quote!(std::fs::write(format!("{dir:?}/a"), a)?;),
            parse_quote!(std::fs::write(format!("{dir}/b"), b)?;),
        ));
        // a computed placeholder, which may differ between calls,
        assert!(clash(
            parse_quote!(std::fs::write(format!("{}/a", self.base()), a)?;),
            parse_quote!(std::fs::write(format!("{}/b", self.base()), b)?;),
        ));
        // and a placeholder against text it may contain.
        assert!(clash(
            parse_quote!(std::fs::write(format!("{dir}/a"), a)?;),
            parse_quote!(std::fs::write("out/a", b)?;),
        ));
    }

    #[test]
    fn service_verbs_on_receivers() {
        let d = effects(parse_quote!(api.delete(name).await?;));
        assert_eq!(d.len(), 1);
        assert!(d[0].writes() && d[0].domain == Domain::Service(Some("api".into())));
        let c = effects(parse_quote!(api.create(&obj).await?;));
        assert!(conflicts(&d, &c).is_some());
        // Reads commute.
        let g1 = effects(parse_quote!(let a = api.get("a").await?;));
        let g2 = effects(parse_quote!(let b = api.list().await?;));
        assert!(!g1[0].writes() && conflicts(&g1, &g2).is_none());
        // Different receivers are different services.
        let other = effects(parse_quote!(cache.put(k, v).await;));
        assert!(conflicts(&g1, &other).is_none());
    }

    #[test]
    fn first_verb_in_a_chain_decides() {
        let get = effects(parse_quote!(let r = client.get(url).header(a, b).send().await?;));
        assert_eq!(get[0].kind, Kind::Read);
        let put = effects(parse_quote!(s3.put_object().bucket(b).key(k).send().await?;));
        assert_eq!(put[0].kind, Kind::Write);
        let tx = effects(parse_quote!(tx.send(v).await?;));
        assert!(tx[0].writes() && tx[0].ordered);
    }

    #[test]
    fn files_by_path() {
        let w = effects(parse_quote!(tokio::fs::write("cfg.toml", b"x").await?;));
        let r = effects(parse_quote!(let s = tokio::fs::read_to_string("cfg.toml").await?;));
        let other = effects(parse_quote!(let s = tokio::fs::read_to_string("other.toml").await?;));
        let inside = effects(parse_quote!(let s = std::fs::read("out/a.txt")?;));
        let dir = effects(parse_quote!(std::fs::remove_dir_all("out")?;));
        assert!(w[0].domain == Domain::Fs && w[0].writes());
        assert!(conflicts(&w, &r).is_some());
        assert!(conflicts(&w, &other).is_none());
        assert!(conflicts(&dir, &inside).is_some());
        let unknown = effects(parse_quote!(let s = fs::read(&path).await?;));
        assert!(conflicts(&w, &unknown).is_some());
    }

    #[test]
    fn processes_touch_everything() {
        let p = effects(parse_quote!(let out = Command::new("git").arg("pull").output().await?;));
        let r = effects(parse_quote!(let s = tokio::fs::read_to_string("x").await?;));
        assert!(p[0].domain == Domain::Process, "{p:?}");
        assert!(conflicts(&p, &r).is_some());
    }

    #[test]
    fn unclassified_calls() {
        let s: syn::Stmt = parse_quote!(let r = client.request(req).await?;);
        // By default: an ordered write to anything, and reported.
        let plain = of_stmt(&s, &Config::default());
        assert!(plain.effects[0].domain == Domain::Unknown && plain.effects[0].ordered);
        assert_eq!(plain.unclassified, ["request"]);
        // `guess` (an experiment): assumed to read, so no effect.
        let lax = of_stmt(
            &s,
            &Config {
                guess: Guess::All,
                ..Default::default()
            },
        );
        assert!(lax.effects.is_empty() && lax.unclassified == ["request"]);
        // `guess = none`: a verb is only a suggestion, so `get_user` is unclassified too.
        let get: syn::Stmt = parse_quote!(let u = api.get_user(id).await?;);
        let none = of_stmt(
            &get,
            &Config {
                guess: Guess::None,
                ..Default::default()
            },
        );
        assert!(none.effects[0].domain == Domain::Unknown && none.unclassified == ["get_user"]);
        assert!(of_stmt(&get, &Config::default()).unclassified.is_empty());
        // Plain constructors are not effects at all.
        assert!(effects(parse_quote!(let m = HashMap::new();)).is_empty());
    }

    #[test]
    fn format_prefixes_separate_keys() {
        let a = effects(parse_quote!(client.set_account_data("m.megolm_backup.v1", "{}").await?;));
        let b = effects(
            parse_quote!(client.set_account_data(&format!("m.secret_storage.key.{id}"), "{}").await?;),
        );
        let c =
            effects(parse_quote!(client.set_account_data("m.secret_storage.key.k1", "{}").await?;));
        assert!(conflicts(&a, &b).is_none());
        assert!(conflicts(&b, &c).is_some());
    }

    #[test]
    fn user_verbs() {
        let config = Config {
            writes: vec!["bump".into()],
            ..Default::default()
        };
        let s: syn::Stmt = parse_quote!(counter.bump_hits(1).await;);
        assert!(of_stmt(&s, &config).effects[0].writes());
    }
}
