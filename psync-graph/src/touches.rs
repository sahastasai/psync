//! Effects verified at run time: what a statement really did, against what psync says it may do.
//!
//! psync schedules a statement by its effect list: the files, services and processes it may read or
//! write ([`crate::explain`] prints it). A test can check that list against reality. Its stand-ins
//! for the outside world log every access they make as a [`Touch`], with the source line of the
//! call (`#[track_caller]`), and [`uncovered`] reports each touch that no effect of the statement
//! at that line allows. An empty answer means the run's footprint is a subset of the effect list,
//! which is what the conflict rule assumes (`verify/Conflict.lean`).

use crate::Options;
use crate::effects::{self, Domain, Effect, Kind, Piece, Target};
use syn::{ItemFn, Stmt, spanned::Spanned, visit::Visit};

/// Where a [`Touch`] happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchDomain {
    /// A file, by path.
    File,
    /// A service call: a client method or function, by name (`query_apis`, `put_object`).
    Service,
    /// An HTTP request, by URL.
    Network,
    /// An environment variable, by name.
    Environment,
    /// A child process.
    Process,
}

/// One access a statement made at run time, as an instrumented stand-in logs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touch {
    /// The source line of the call that made it.
    pub line: usize,
    /// What kind of thing it touched.
    pub domain: TouchDomain,
    /// It changed something (a write), rather than only looked (a read).
    pub write: bool,
    /// The call's name as the code spells it, for a service (`query_apis`); otherwise empty.
    pub op: String,
    /// What it acted on: a path, a URL, a key or a variable name; empty when the call names none.
    pub target: String,
}

impl Touch {
    fn describe(&self) -> String {
        let kind = if self.write { "write" } else { "read" };
        let mut out = format!("{kind} {:?}", self.domain).to_lowercase();
        if !self.op.is_empty() {
            out += &format!(" `{}`", self.op);
        }
        if !self.target.is_empty() {
            out += &format!(" {:?}", self.target);
        }
        out
    }
}

/// A statement of the function, with the effects psync gives it.
pub struct Statement {
    /// Its first source line.
    pub line: usize,
    /// Its last source line.
    pub end_line: usize,
    effects: Vec<Effect>,
}

impl Statement {
    /// The effects, as [`crate::explain`] prints them.
    pub fn effects(&self) -> Vec<String> {
        self.effects.iter().map(Effect::describe).collect()
    }
}

/// Every statement of `function`, nested ones included (loop bodies, branches, blocks), each with
/// the effects psync finds in it under `options`. Lines need span locations (the `cli` feature);
/// without them every line is 0.
pub fn statements(function: &ItemFn, options: &Options) -> Vec<Statement> {
    struct All<'a> {
        options: &'a Options,
        sync: bool,
        out: Vec<Statement>,
    }
    impl<'ast> Visit<'ast> for All<'_> {
        fn visit_stmt(&mut self, s: &'ast Stmt) {
            let span = s.span();
            self.out.push(Statement {
                line: crate::classify::line_of(span),
                end_line: crate::classify::end_line_of(span),
                effects: effects::of_stmt_in(s, &self.options.effects, self.sync).effects,
            });
            syn::visit::visit_stmt(self, s);
        }
    }
    let mut all = All {
        options,
        sync: function.sig.asyncness.is_none(),
        out: Vec::new(),
    };
    all.visit_block(&function.block);
    all.out
}

/// The touches of a run that the effect list of their statement does not allow, each with the
/// reason. A touch is checked against the innermost statement containing its line.
pub fn uncovered(statements: &[Statement], touches: &[Touch]) -> Vec<String> {
    touches
        .iter()
        .filter_map(|t| {
            let at = statements
                .iter()
                .filter(|s| s.line <= t.line && t.line <= s.end_line)
                .min_by_key(|s| s.end_line - s.line);
            match at {
                None => Some(format!(
                    "line {}: {}, but no statement of the function is on that line",
                    t.line,
                    t.describe()
                )),
                Some(s) if s.effects.iter().any(|e| covers(e, t)) => None,
                Some(s) => Some(format!(
                    "line {}: {}, but psync lists {}",
                    t.line,
                    t.describe(),
                    if s.effects.is_empty() {
                        "no effect".to_string()
                    } else {
                        s.effects().join(", ")
                    }
                )),
            }
        })
        .collect()
}

/// Whether effect `e` allows touch `t`.
fn covers(e: &Effect, t: &Touch) -> bool {
    if t.write && e.kind != Kind::Write {
        return false;
    }
    match (&e.domain, t.domain) {
        // A process, or an unclassified call under `strict`, may do anything.
        (Domain::Process | Domain::Unknown, _) => true,
        (Domain::Fs, TouchDomain::File) => target_covers(&e.target, &t.target, true),
        (Domain::Env, TouchDomain::Environment) => target_covers(&e.target, &t.target, false),
        (Domain::Net | Domain::Service(None), TouchDomain::Network) => {
            target_covers(&e.target, &t.target, false)
        }
        // A service call: the effect psync found for a call of that name.
        (Domain::Service(_) | Domain::Net, TouchDomain::Service) => {
            let name = e.op.rsplit("::").next().unwrap_or(&e.op);
            name == t.op && target_covers(&e.target, &t.target, false)
        }
        _ => false,
    }
}

/// Whether an effect's target includes the string a run touched. A computed target (an
/// expression, or none) includes everything; a template's holes match any text. A file path also
/// includes the files under it. A touch that names no target (`""`) is checked by domain, call and
/// kind alone.
fn target_covers(target: &Target, touched: &str, fs: bool) -> bool {
    if touched.is_empty() {
        return true;
    }
    let under = |p: &str| touched == p || (fs && touched.starts_with(&format!("{p}/")));
    match target {
        Target::Any | Target::Expr(..) => true,
        Target::Literal(l) => under(l),
        Target::Prefixed(p, _) => touched.starts_with(p.as_str()),
        Target::Template(pieces, _) => {
            template_matches(pieces, touched)
                || (fs
                    && (0..touched.len()).any(|i| {
                        touched.is_char_boundary(i)
                            && touched[i..].starts_with('/')
                            && template_matches(pieces, &touched[..i])
                    }))
        }
    }
}

/// Whether `text` is `pieces` with each hole replaced by some text.
fn template_matches(pieces: &[Piece], text: &str) -> bool {
    match pieces.split_first() {
        None => text.is_empty(),
        Some((Piece::Char(c), rest)) => text
            .strip_prefix(*c)
            .is_some_and(|t| template_matches(rest, t)),
        Some((Piece::Hole(_), rest)) => (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .any(|i| template_matches(rest, &text[i..])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "cli")]
    fn check(source: &str, touches: &[Touch]) -> Vec<String> {
        let file = syn::parse_file(source).unwrap();
        let function = crate::cli::function_at(&file, 2).unwrap();
        let mut options = crate::cli::options_of(&function).unwrap();
        crate::prepare_specs_in(&function, &mut options, None).unwrap();
        uncovered(&statements(&function, &options), touches)
    }

    #[cfg(feature = "cli")]
    fn touch(line: usize, domain: TouchDomain, write: bool, op: &str, target: &str) -> Touch {
        Touch {
            line,
            domain,
            write,
            op: op.into(),
            target: target.into(),
        }
    }

    #[cfg(feature = "cli")]
    const FILES: &str = r#"
#[psync::graph]
async fn files(dir: &str, id: u64) -> std::io::Result<()> {
    let a = tokio::fs::read_to_string("config.toml").await?;
    let b = tokio::fs::read_to_string(format!("{dir}/b.txt")).await?;
    tokio::fs::write("out", &a).await?;
    Ok(())
}
"#;

    #[cfg(feature = "cli")]
    #[test]
    fn file_touches_within_the_targets_are_covered() {
        let ok = [
            touch(4, TouchDomain::File, false, "", "config.toml"),
            touch(5, TouchDomain::File, false, "", "data/b.txt"),
            // A directory's target includes the files under it.
            touch(6, TouchDomain::File, true, "", "out/part-0"),
        ];
        assert_eq!(check(FILES, &ok), Vec::<String>::new());
    }

    #[cfg(feature = "cli")]
    #[test]
    fn a_write_where_psync_saw_a_read_is_reported() {
        let wrong = [
            touch(4, TouchDomain::File, true, "", "config.toml"),
            touch(5, TouchDomain::File, false, "", "data/c.txt"),
            touch(4, TouchDomain::Network, false, "", "https://example.org"),
        ];
        let found = check(FILES, &wrong);
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(
            found[0].contains("but psync lists read file"),
            "{}",
            found[0]
        );
    }

    #[cfg(feature = "cli")]
    const SERVICE: &str = r#"
#[psync::graph(effects(read(user)))]
async fn page(api: &Api, id: u64) -> Result<(), Error> {
    let user = api.user(id).await?;
    api.delete_user(id).await?;
    for p in user.posts {
        api.fetch_post(p).await?;
    }
    Ok(())
}
"#;

    #[cfg(feature = "cli")]
    #[test]
    fn service_touches_match_the_call_and_its_kind() {
        let ok = [
            touch(4, TouchDomain::Service, false, "user", ""),
            touch(5, TouchDomain::Service, true, "delete_user", ""),
            // Inside a loop: checked against the innermost statement.
            touch(7, TouchDomain::Service, false, "fetch_post", ""),
        ];
        assert_eq!(check(SERVICE, &ok), Vec::<String>::new());
        let wrong = [
            // `user` was declared a read; this run wrote.
            touch(4, TouchDomain::Service, true, "user", ""),
            // A call the statement does not make.
            touch(7, TouchDomain::Service, false, "user", ""),
        ];
        assert_eq!(check(SERVICE, &wrong).len(), 2);
    }

    #[test]
    fn templates_match_hole_by_hole() {
        let pieces: Vec<Piece> = "a/"
            .chars()
            .map(Piece::Char)
            .chain([Piece::Hole("x".into())])
            .chain(".json".chars().map(Piece::Char))
            .collect();
        assert!(template_matches(&pieces, "a/7.json"));
        assert!(template_matches(&pieces, "a/.json"));
        assert!(!template_matches(&pieces, "b/7.json"));
        assert!(!template_matches(&pieces, "a/7.json.bak"));
    }
}
