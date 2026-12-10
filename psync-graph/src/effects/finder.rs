//! Finding a statement's effects in its syntax: the calls it makes, their receivers and
//! targets, and what their names, the specs and the compiler's facts say they do.

use super::*;

pub(super) fn target_of(arg: Option<&Expr>) -> Target {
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
pub(super) fn plain_place(e: &Expr) -> Option<String> {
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

/// Where the report says an effect's kind came from when the function's own `effects(read(..),
/// write(..), ordered(..))` lists gave it.
const DECLARED: &str = "`effects(..)` in the attribute";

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
pub(super) fn receiver_path(e: &Expr) -> Option<String> {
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
pub(super) fn root_binding(e: &Expr) -> Option<String> {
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
    /// A callee reaches a `thread_local!`, the compiler says (a `thread:` fact): on another
    /// thread it would see another copy.
    pub thread: bool,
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

pub(super) struct Finder<'a> {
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
        self.found.thread |= fact.thread;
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

    /// Push the effect the function's own `effects(..)` lists give a call, saying so in the
    /// report.
    fn push_declared(
        &mut self,
        domain: Domain,
        (kind, ordered): (Kind, bool),
        target: Target,
        op: String,
    ) {
        self.push(domain, kind, target, op, ordered);
        if let Some(e) = self.found.effects.last_mut() {
            e.origin = Some(DECLARED.into());
        }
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
            if let Some(verb) = self.config.user_verb(&last) {
                self.push_declared(Domain::Service(None), verb, target_of(arg0), op);
                return true;
            }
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
            if let Some(verb) = self.config.user_verb(&name) {
                self.push_declared(domain, verb, target_of(m.args.first()), name);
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
pub(super) fn constructor(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// A call psync's own rewrite may have written (`::core::option::Option::Some(..)`,
/// `psync::__private::Rethrow::rethrow(..)`): an absolute path, or one through `__private`. A
/// guess from syntax a user can write too, so it only silences the "unproven call" note; it never
/// removes an effect (for that, see [`Config::is_join`]).
pub(super) fn generated(c: &syn::ExprCall) -> bool {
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
pub(super) const REWRITE_METHODS: &[(&str, &[&str])] = &[
    ("iter", &["iter", "into_iter"]),
    ("futures", &["into_iter"]),
    ("mine", &["iter"]),
    ("seen", &["iter", "extend"]),
    ("v", &["push"]),
    ("out", &["unwrap"]),
    ("gout", &["unwrap"]),
    ("r", &["unwrap"]),
    (
        "f",
        &["take", "take_caught", "take_caught_or", "poll_step", "cut"],
    ),
    ("at", &["load", "store"]),
    ("panic", &["take"]),
    ("gate", &["wait", "opener"]),
    ("snapshot", &["commit"]),
];

/// Iterator adapters the rewrite chains on what it built (`into_iter(__psync_iter).map(..)`).
pub(super) const REWRITE_ADAPTERS: &[&str] = &["iter", "into_iter", "map", "collect", "all"];

/// `__psync_gout3` -> `gout`.
pub(super) fn rewrite_binding(e: &Expr) -> Option<String> {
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
pub(super) fn of_rewrite(receiver: &Expr, method: &str) -> bool {
    if let Some(base) = rewrite_binding(receiver) {
        return REWRITE_METHODS
            .iter()
            .any(|(b, ms)| *b == base && ms.contains(&method));
    }
    REWRITE_ADAPTERS.contains(&method) && built_by_rewrite(receiver)
}

/// A value the rewrite built from its own bindings.
pub(super) fn built_by_rewrite(e: &Expr) -> bool {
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
pub(super) const PANICKING_METHODS: &[&str] = &["unwrap", "expect", "unwrap_err", "expect_err"];

/// Macros that panic on purpose.
/// Macros whose arguments are expressions, evaluated where the macro is: format strings and
/// their arguments, values, conditions. Log's and tracing's (`info!(target: "t", key = %v, ..)`)
/// once their keys and sigils are stripped.
pub(super) const EXPR_MACROS: &[&str] = &[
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
pub(super) const COMPILE_TIME_MACROS: &[&str] = &[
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
pub(super) fn macro_args(tokens: TokenStream) -> Option<Vec<Expr>> {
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
pub(super) fn matches_args(tokens: TokenStream) -> Option<Vec<Expr>> {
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

pub(super) const PANICKING_MACROS: &[&str] = &[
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

/// The HTTP method a chain names, if any, with the URL it goes to: `request(Method::PUT, url)`
/// (`reqwest`, `http`, `hyper`, any path ending in `Method::X`), or a builder's
/// `.method(Method::PUT)` / `.method("PUT")` with the URL from `.uri(..)` or `.url(..)`.
/// The last element is the URL's expression, when the target was taken from it (a gate may
/// compare it at run time).
pub(super) fn http_of_chain<'a>(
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
pub(super) fn sql_of_chain(root: &Expr, calls: &[&syn::ExprMethodCall]) -> Option<(Kind, String)> {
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

pub(super) fn contains_await(ts: TokenStream) -> bool {
    ts.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "await",
        proc_macro2::TokenTree::Group(g) => contains_await(g.stream()),
        _ => false,
    })
}
