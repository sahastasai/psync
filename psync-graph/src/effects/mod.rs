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

mod finder;
mod names;
pub(crate) use finder::*;
pub use names::*;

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

    #[test]
    fn a_declared_verb_says_where_it_came_from() {
        let config = Config {
            reads: vec!["post_search".into()],
            writes: vec!["stamp".into()],
            ..Default::default()
        };
        let s: syn::Stmt = parse_quote!(let x = es.post_search(a).await?;);
        let shown = of_stmt(&s, &config).effects[0].describe();
        assert!(
            shown.contains("spec: `effects(..)` in the attribute"),
            "{shown}"
        );
        let s: syn::Stmt = parse_quote!(helpers::stamp(me).await?;);
        let found = of_stmt(&s, &config);
        assert!(found.effects[0].writes() && found.guessed.is_empty());
        assert!(
            found.effects[0]
                .describe()
                .contains("`effects(..)` in the attribute")
        );
        // A verb psync guesses from the name is not declared.
        let s: syn::Stmt = parse_quote!(let y = es.get_doc(a).await?;);
        assert!(of_stmt(&s, &config).effects[0].origin.is_none());
    }
}
