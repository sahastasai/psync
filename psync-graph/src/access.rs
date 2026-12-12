//! Token-level read/write analysis.
//!
//! Without type information, the analysis approximates what a statement touches from its tokens:
//! every identifier it mentions, and every *access path* (`x`, `self.groups`, `conn.inner`) it
//! reads or writes. A path is written by assignment, `&mut path`, a mutating method call on a
//! `mut` binding or `&mut` handle, or an order-sensitive call (`send`, `write`, `recv`, ...) on any
//! receiver. Two statements conflict when one writes a path that overlaps a path the other touches.

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::collections::BTreeSet;

/// A set of identifier names or dotted access paths.
pub(crate) type Set = BTreeSet<String>;

/// What one statement touches.
#[derive(Default, Clone, Debug)]
pub(crate) struct Access {
    /// Every variable-like identifier mentioned (drives def-use edges).
    pub uses: Set,
    /// Root identifiers of written paths.
    pub writes: Set,
    /// Access paths read, such as `self.client`.
    pub rpaths: Set,
    /// Access paths written, such as `self.groups`.
    pub wpaths: Set,
    /// For each name, how often it is passed whole, by value, as a call's argument (`f(x)`), which
    /// may move it.
    pub moved: std::collections::BTreeMap<String, usize>,
    /// For each name, how often it is mentioned at all (format-string captures included).
    pub seen: std::collections::BTreeMap<String, usize>,
}

impl Access {
    /// Names this statement may move.
    pub(crate) fn moves(&self) -> impl Iterator<Item = &String> {
        self.moved.keys()
    }

    /// Whether this statement uses `name` other than by passing it whole to a call: a borrow, a
    /// field, a method call or a format-string capture.
    pub(crate) fn uses_otherwise(&self, name: &str) -> bool {
        self.seen.get(name).copied().unwrap_or(0) > self.moved.get(name).copied().unwrap_or(0)
    }
}

/// Keywords and names that never denote a variable.
const KEYWORDS: &[&str] = &[
    "let", "mut", "await", "match", "if", "else", "fn", "move", "async", "as", "in", "for",
    "while", "loop", "return", "break", "continue", "true", "false", "ref", "where", "impl", "dyn",
    "unsafe", "struct", "enum", "type", "use", "crate", "super", "Self",
];

// ANCHOR: pure-methods
/// Methods assumed not to mutate their receiver.
pub(crate) const PURE_METHODS: &[&str] = &[
    "clone",
    "to_string",
    "to_owned",
    "into",
    "as_ref",
    "as_str",
    "as_slice",
    "len",
    "is_empty",
    "unwrap_or",
    "unwrap_or_default",
    "as_deref",
    "iter",
    "to_vec",
    "copied",
    "cloned",
    "is_some",
    "is_none",
];
// ANCHOR_END: pure-methods

// ANCHOR: read-prefixes
/// Prefixes of further read-only method names (`is_*`, `get*`, `as_*`, ...).
const READ_PREFIXES: &[&str] = &[
    "is_",
    "has_",
    "get",
    "as_",
    "to_",
    "contains",
    "len",
    "iter",
    "keys",
    "values",
    "first",
    "last",
    "count",
    "unwrap",
    "expect",
    "starts_with",
    "ends_with",
    "clone",
    "map",
    "ok",
    "err",
    "list",
    "fetch",
    "find",
    "load",
    "query",
    "lookup",
    "describe",
    "stat",
    "head",
    "exists",
    "search",
    "resolve",
    "download",
    "retrieve",
];
// ANCHOR_END: read-prefixes

// ANCHOR: ordered-methods
/// Calls whose relative order is observable even through `&self`: channel, stream and I/O
/// operations on one receiver must stay in program order.
const ORDERED_METHODS: &[&str] = &[
    "send",
    "send_all",
    "try_send",
    "recv",
    "try_recv",
    "next",
    "try_next",
    "feed",
    "write",
    "write_all",
    "flush",
    "read_exact",
    "read_to_end",
    "read_to_string",
    "shutdown",
    "close",
    "execute",
    "commit",
    "rollback",
];
// ANCHOR_END: ordered-methods

/// True when `method` is assumed not to mutate its receiver.
fn reads_only(method: &str) -> bool {
    PURE_METHODS.contains(&method) || READ_PREFIXES.iter().any(|p| method.starts_with(p))
}

/// True when two access paths overlap: equal, or one is a field prefix of the other.
pub(crate) fn overlaps(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    long == short || long.starts_with(short) && long[short.len()..].starts_with('.')
}

/// The first path in `writes` that overlaps a path in `other`.
pub(crate) fn conflict(writes: &Set, other: &Set) -> Option<String> {
    writes
        .iter()
        .find(|w| other.iter().any(|o| overlaps(w, o)))
        .cloned()
}

/// The identifier a dotted path starts from.
pub(crate) fn root(path: &str) -> &str {
    path.split('.').next().unwrap_or_default()
}

fn is_punct(tt: Option<&TokenTree>, c: char) -> bool {
    matches!(tt, Some(TokenTree::Punct(p)) if p.as_char() == c)
}

/// The tokens without the headers of `const`/`static` items (`const NAME: Type =`): an item
/// declares a name and a type, it neither reads nor writes a variable. Its value is kept.
fn item_headers_dropped(tts: Vec<TokenTree>) -> Vec<TokenTree> {
    let mut out = Vec::with_capacity(tts.len());
    let mut i = 0;
    while i < tts.len() {
        let item = matches!(&tts[i], TokenTree::Ident(k) if k == "const" || k == "static")
            && matches!(tts.get(i + 1), Some(TokenTree::Ident(_)))
            && is_punct(tts.get(i + 2), ':')
            && !is_punct(tts.get(i + 3), ':');
        if item
            && let Some(eq) = (i + 3..tts.len()).find(|&j| {
                is_punct(tts.get(j), '=')
                    && matches!(&tts[j], TokenTree::Punct(p) if p.spacing() == Spacing::Alone)
            })
        {
            i = eq + 1;
            continue;
        }
        out.push(tts[i].clone());
        i += 1;
    }
    out
}

/// Record what `tokens` touch into `acc`.
///
/// `mutable` holds `mut` bindings and `handles` holds bindings to `&mut` values (including
/// `&mut self`): method calls on them are writes unless the method looks read-only, and a handle
/// passed along whole may be used for anything.
pub(crate) fn scan(tokens: TokenStream, mutable: &Set, handles: &Set, acc: &mut Access) {
    let tts = item_headers_dropped(tokens.into_iter().collect());
    for (i, tt) in tts.iter().enumerate() {
        match tt {
            // `#[attr(..)]` contents are not code.
            TokenTree::Group(g)
                if g.delimiter() == Delimiter::Bracket
                    && i > 0
                    && is_punct(tts.get(i - 1), '#') => {}
            TokenTree::Group(g) => {
                // A call's arguments: one that is a name alone is passed by value, which moves it
                // unless its type is `Copy` (tokens cannot tell, so it may).
                let call = g.delimiter() == Delimiter::Parenthesis
                    && i > 0
                    && match &tts[i - 1] {
                        TokenTree::Ident(f) => !KEYWORDS.contains(&f.to_string().as_str()),
                        TokenTree::Punct(p) => p.as_char() == '>',
                        _ => false,
                    };
                if call {
                    for name in whole_arguments(g.stream()) {
                        *acc.moved.entry(name).or_default() += 1;
                    }
                }
                // `write!(w, ..)` and `writeln!(w, ..)` write to `w`.
                if i >= 2
                    && is_punct(tts.get(i - 1), '!')
                    && matches!(&tts[i - 2], TokenTree::Ident(m) if m == "write" || m == "writeln")
                    && let Some(path) = writer_path(g.stream())
                {
                    acc.writes.insert(root(&path).to_string());
                    acc.wpaths.insert(path);
                }
                match narrowed(&tts, i) {
                    Some(ws) => scan_arguments(g.stream(), &ws, mutable, handles, acc),
                    None => scan(g.stream(), mutable, handles, acc),
                }
            }
            // `format!("{name}")`, `{v:w$}`, `{:.p$}`: names a format string reads.
            TokenTree::Literal(lit) => {
                for name in format_names(&lit.to_string()) {
                    acc.rpaths.insert(name.clone());
                    *acc.seen.entry(name.clone()).or_default() += 1;
                    acc.uses.insert(name);
                }
            }
            TokenTree::Ident(id) => {
                let name = id.to_string();
                // `.field` and `.method` are not variables; `..x` (range, struct update) is.
                let after_dot = i > 0
                    && is_punct(tts.get(i - 1), '.')
                    && !(i > 1 && is_punct(tts.get(i - 2), '.'));
                // `Type::item` and `module::item` name items, not variables.
                let path_prefix = is_punct(tts.get(i + 1), ':') && is_punct(tts.get(i + 2), ':');
                let lifetime = i > 0 && is_punct(tts.get(i - 1), '\'');
                if after_dot || path_prefix || lifetime || KEYWORDS.contains(&name.as_str()) {
                    continue;
                }
                acc.uses.insert(name.clone());
                *acc.seen.entry(name.clone()).or_default() += 1;

                // Follow `.field` and `[index]` to the place being accessed.
                let mut path = name.clone();
                let mut j = i + 1;
                loop {
                    match tts.get(j) {
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket => j += 1,
                        Some(TokenTree::Punct(p))
                            if p.as_char() == '.' && !is_punct(tts.get(j + 1), '.') =>
                        {
                            let Some(TokenTree::Ident(field)) = tts.get(j + 1) else {
                                break;
                            };
                            let call = matches!(tts.get(j + 2), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                                || is_punct(tts.get(j + 2), ':');
                            if call || field == "await" {
                                break;
                            }
                            path = format!("{path}.{field}");
                            j += 2;
                        }
                        _ => break,
                    }
                }
                let method = match (tts.get(j), tts.get(j + 1)) {
                    (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(m)))
                        if p.as_char() == '.' && m != "await" =>
                    {
                        Some(m.to_string())
                    }
                    _ => None,
                };

                // Write forms: `&mut path`, `path = ..` / `path += ..`, mutating method calls.
                let amp_mut = i >= 2
                    && matches!(&tts[i - 1], TokenTree::Ident(m) if m == "mut")
                    && is_punct(tts.get(i - 2), '&');
                let mut op = String::new();
                let mut k = j;
                while let Some(TokenTree::Punct(p)) = tts.get(k) {
                    op.push(p.as_char());
                    k += 1;
                    if p.spacing() == Spacing::Alone {
                        break;
                    }
                }
                // `let x = ..` and `let mut x = ..` introduce a binding; they do not write one.
                let binding = (i >= 1 && matches!(&tts[i - 1], TokenTree::Ident(k) if k == "let"))
                    || (i >= 2
                        && matches!(&tts[i - 1], TokenTree::Ident(m) if m == "mut")
                        && matches!(&tts[i - 2], TokenTree::Ident(k) if k == "let"));
                // `let x: u32 = ..`: the type of an annotation is not assigned.
                let annotation = i >= 1
                    && is_punct(tts.get(i - 1), ':')
                    && !(i >= 2 && is_punct(tts.get(i - 2), ':'));
                let assign = !binding
                    && !annotation
                    && method.is_none()
                    && op.ends_with('=')
                    && !matches!(op.as_str(), "==" | "<=" | ">=" | "!=" | "=>");
                let mut_root = mutable.contains(&name) || handles.contains(&name);
                let mutating_call = method
                    .as_deref()
                    .is_some_and(|m| ORDERED_METHODS.contains(&m) || (mut_root && !reads_only(m)));
                let handle_passed = handles.contains(&name) && path == name && method.is_none();

                // `&mut x.f()` borrows the call's result, not `x`.
                let amp_mut = amp_mut && method.is_none();
                acc.rpaths.insert(path.clone());
                if amp_mut || assign || mutating_call || handle_passed {
                    acc.wpaths.insert(path);
                    acc.writes.insert(name);
                }
            }
            _ => {}
        }
    }
}

/// The parameters the compiler found that `f` writes through, for a plain call `f(..)` at
/// `tts[i]` (not a method or a path: their argument positions or fact sites differ).
fn narrowed(tts: &[TokenTree], i: usize) -> Option<Vec<usize>> {
    let TokenTree::Group(g) = &tts[i] else {
        return None;
    };
    let (Some(TokenTree::Ident(f)), true) = (
        i.checked_sub(1).map(|j| &tts[j]),
        g.delimiter() == Delimiter::Parenthesis,
    ) else {
        return None;
    };
    if i >= 2 && (is_punct(tts.get(i - 2), '.') || is_punct(tts.get(i - 2), ':')) {
        return None;
    }
    crate::facts::at(f.span(), &f.to_string())
        .filter(|f| !f.opaque)?
        .writes_args
        .clone()
}

/// Scans a call's arguments, where the callee writes through parameters `ws` only: an argument
/// `k` outside `ws` that is `&mut place` is read as `&place`, and a handle passed whole is read.
/// Facts narrow writes this way; they never add one.
fn scan_arguments(args: TokenStream, ws: &[usize], mutable: &Set, handles: &Set, acc: &mut Access) {
    let mut segments = vec![Vec::new()];
    for tt in args {
        match &tt {
            TokenTree::Punct(p) if p.as_char() == ',' => segments.push(Vec::new()),
            _ => segments.last_mut().unwrap().push(tt),
        }
    }
    for (k, mut seg) in segments.into_iter().enumerate() {
        let mut own = handles.clone();
        if !ws.contains(&k) {
            if let [TokenTree::Punct(p), TokenTree::Ident(m), ..] = seg.as_slice()
                && p.as_char() == '&'
                && m == "mut"
            {
                seg.remove(1);
            } else if let [TokenTree::Ident(h)] = seg.as_slice() {
                own.remove(&h.to_string());
            }
        }
        scan(seg.into_iter().collect(), mutable, &own, acc);
    }
}

/// The top-level arguments of a call that are a single name: `f(x, &y, z.0, w)` gives `x`, `w`.
fn whole_arguments(args: TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    let mut segment: Vec<TokenTree> = Vec::new();
    let mut flush = |segment: &mut Vec<TokenTree>| {
        if let [TokenTree::Ident(id)] = segment.as_slice() {
            let name = id.to_string();
            // Constants, statics, variants and unit structs (`None`, `MAX`) are not bindings
            // that a call could move.
            if !KEYWORDS.contains(&name.as_str())
                && name != "self"
                && !name.starts_with(|c: char| c.is_uppercase())
            {
                out.push(name);
            }
        }
        segment.clear();
    };
    for tt in args {
        if matches!(&tt, TokenTree::Punct(p) if p.as_char() == ',') {
            flush(&mut segment);
        } else {
            segment.push(tt);
        }
    }
    flush(&mut segment);
    out
}

/// The place `write!`'s first argument names: `w`, `self.out`, `&mut buf` (as `buf`).
fn writer_path(args: TokenStream) -> Option<String> {
    let mut tts = args.into_iter().peekable();
    while matches!(tts.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '&' || p.as_char() == '*')
        || matches!(tts.peek(), Some(TokenTree::Ident(m)) if m == "mut")
    {
        tts.next();
    }
    let TokenTree::Ident(first) = tts.next()? else {
        return None;
    };
    let mut path = first.to_string();
    loop {
        match (tts.next(), tts.peek()) {
            (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(f))) if p.as_char() == '.' => {
                path = format!("{path}.{f}");
                tts.next();
            }
            _ => break,
        }
    }
    Some(path)
}

/// Names a string literal reads if it is a format string (`format!`, `println!`, `write!`,
/// `panic!`, `assert!`, log's and tracing's macros): implicit arguments (`{x}`, `{x:?}`), and
/// width and precision parameters (`{:w$}`, `{:.p$}`, `{v:>w$.p$}`).
///
/// The literal is unescaped first (`"\u{1F600}"` is one character, not a placeholder), then read
/// with std's format-spec grammar (`std::fmt`). A literal that is not a valid format string (it
/// may be any string) gives every name right after a `{` or right before a `$`: more reads than
/// there may be, never fewer.
fn format_names(literal: &str) -> Vec<String> {
    let Ok(lit) = syn::parse_str::<syn::LitStr>(literal) else {
        return Vec::new();
    };
    let text = lit.value();
    match format_spec_names(&text) {
        Ok(names) => names,
        Err(()) => loose_format_names(&text),
    }
}

/// `std::fmt`'s grammar:
///
/// ```text
/// format_string := text [ maybe_format text ] *
/// maybe_format := '{' '{' | '}' '}' | format
/// format := '{' [ argument ] [ ':' format_spec ] [ ws ] * '}'
/// argument := integer | identifier
/// format_spec := [[fill]align][sign]['#']['0'][width]['.' precision]type
/// width := count
/// precision := count | '*'
/// count := parameter | integer
/// parameter := argument '$'
/// type := '' | '?' | 'x?' | 'X?' | identifier
/// ```
fn format_spec_names(text: &str) -> Result<Vec<String>, ()> {
    let c: Vec<char> = text.chars().collect();
    let mut names = Vec::new();
    let mut i = 0;
    let ident_at = |i: usize| -> Option<usize> {
        // The end of an identifier starting at `i` (`_` alone is not one).
        let first = *c.get(i)?;
        if !(first.is_alphabetic() || first == '_') {
            return None;
        }
        let mut j = i + 1;
        while c
            .get(j)
            .is_some_and(|ch| ch.is_alphanumeric() || *ch == '_')
        {
            j += 1;
        }
        (j - i > 1 || first != '_').then_some(j)
    };
    let int_at = |i: usize| -> Option<usize> {
        let mut j = i;
        while c.get(j).is_some_and(char::is_ascii_digit) {
            j += 1;
        }
        (j > i).then_some(j)
    };
    // A count: an integer, or a parameter (`name$`, `0$`). Returns its end, or `None` if there is
    // none at `i`.
    let count = |i: usize, names: &mut Vec<String>| -> Option<usize> {
        if let Some(j) = int_at(i) {
            return Some(if c.get(j) == Some(&'$') { j + 1 } else { j });
        }
        let j = ident_at(i)?;
        if c.get(j) == Some(&'$') {
            names.push(c[i..j].iter().collect());
            return Some(j + 1);
        }
        None
    };
    while i < c.len() {
        match c[i] {
            '{' if c.get(i + 1) == Some(&'{') => i += 2,
            '}' if c.get(i + 1) == Some(&'}') => i += 2,
            '}' => return Err(()),
            '{' => {
                i += 1;
                // argument
                if let Some(j) = int_at(i) {
                    i = j;
                } else if let Some(j) = ident_at(i) {
                    names.push(c[i..j].iter().collect());
                    i = j;
                }
                if c.get(i) == Some(&':') {
                    i += 1;
                    // [[fill]align]
                    let align = |ch: Option<&char>| matches!(ch, Some('<' | '^' | '>'));
                    if c.get(i).is_some_and(|ch| *ch != '}') && align(c.get(i + 1)) {
                        i += 2;
                    } else if align(c.get(i)) {
                        i += 1;
                    }
                    if matches!(c.get(i), Some('+' | '-')) {
                        i += 1;
                    }
                    if c.get(i) == Some(&'#') {
                        i += 1;
                    }
                    // '0' is the zero flag unless it is a parameter (`0$`).
                    if c.get(i) == Some(&'0') && c.get(i + 1) != Some(&'$') {
                        i += 1;
                    }
                    // width
                    if let Some(j) = count(i, &mut names) {
                        i = j;
                    }
                    // precision
                    if c.get(i) == Some(&'.') {
                        i += 1;
                        if c.get(i) == Some(&'*') {
                            i += 1;
                        } else {
                            i = count(i, &mut names).ok_or(())?;
                        }
                    }
                    // type
                    if let Some(j) = ident_at(i) {
                        i = j;
                    }
                    if c.get(i) == Some(&'?') {
                        i += 1;
                    }
                }
                while c.get(i).is_some_and(|ch| ch.is_whitespace()) {
                    i += 1;
                }
                if c.get(i) != Some(&'}') {
                    return Err(());
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    Ok(names)
}

/// Every name right after a `{` (and a `{:`) or right before a `$`: for a string that is not a
/// valid format string.
fn loose_format_names(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let word = |i: usize, dir: i32| -> String {
        let mut j = i as i32;
        let mut out = Vec::new();
        while j >= 0
            && (j as usize) < c.len()
            && (c[j as usize].is_alphanumeric() || c[j as usize] == '_')
        {
            out.push(c[j as usize]);
            j += dir;
        }
        if dir < 0 {
            out.reverse();
        }
        out.into_iter().collect()
    };
    let mut names = Vec::new();
    for (i, ch) in c.iter().enumerate() {
        let w = match ch {
            '{' => word(i + 1, 1),
            '$' if i > 0 => word(i - 1, -1),
            _ => continue,
        };
        if w.starts_with(|ch: char| ch.is_alphabetic() || ch == '_') {
            names.push(w);
        }
    }
    names
}

/// Identifiers mentioned by `tokens`, ignoring mutability.
pub(crate) fn mentions(tokens: TokenStream) -> Set {
    let mut acc = Access::default();
    scan(tokens, &Set::new(), &Set::new(), &mut acc);
    acc.uses
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;

    fn access(tokens: TokenStream, mutable: &[&str]) -> Access {
        let mutable = mutable.iter().map(|s| s.to_string()).collect();
        let mut acc = Access::default();
        scan(tokens, &mutable, &Set::new(), &mut acc);
        acc
    }

    #[test]
    fn fields_are_tracked_separately() {
        let acc = access(
            quote!(self.groups.insert(k, query(&self.client, g).await)),
            &["self"],
        );
        assert!(acc.wpaths.contains("self.groups"));
        assert!(acc.rpaths.contains("self.client"));
        assert!(conflict(&acc.wpaths, &["self.client".to_string()].into()).is_none());
        assert!(overlaps("self", "self.groups") && !overlaps("self.group", "self.groups"));
    }

    /// Without facts, every `&mut` argument and every handle passed whole is written: tokens cannot
    /// tell which parameter the callee writes through (book: roadmap, per-argument writes). Facts
    /// may later narrow this set; they may never widen a shared borrow into a write.
    #[test]
    fn every_mut_argument_and_passed_handle_is_written() {
        let handles: Set = ["h".to_string()].into();
        let mut acc = Access::default();
        scan(
            quote!(fill(&mut a, &b, h, c.len())),
            &Set::new(),
            &handles,
            &mut acc,
        );
        assert_eq!(acc.writes, ["a", "h"].map(String::from).into());
        assert!(acc.rpaths.contains("b") && !acc.wpaths.contains("b"));
        assert!(!acc.wpaths.contains("c"));
    }

    /// With a fact that `fill` writes through its parameter 0 only, `&mut a` stays a write and
    /// `&mut d` and the handle `h` become reads; `&b` stays a read. Mutant: ignoring
    /// `writes_args` keeps `d` and `h` written.
    #[cfg(feature = "cli")]
    #[test]
    fn facts_narrow_mut_arguments_to_the_written_parameters() {
        let handles: Set = ["h".to_string()].into();
        let text = "t.rs:1:1\tfill\t0\t0\t\t0\n";
        crate::facts::use_facts(Some((crate::facts::FactTable::parse(text), "t.rs".into())));
        let mut acc = Access::default();
        scan(
            "fill(&mut a, &b, h, &mut d)".parse().unwrap(),
            &Set::new(),
            &handles,
            &mut acc,
        );
        crate::facts::use_facts(None);
        assert_eq!(acc.writes, ["a"].map(String::from).into());
        assert!(acc.rpaths.contains("d") && acc.rpaths.contains("h"));
    }

    #[test]
    fn format_strings_capture_names() {
        assert_eq!(format_names(r#""{a} {b:?} {{c}} {0} {}""#), ["a", "b"]);
        assert!(access(quote!(format!("{file}")), &[]).uses.contains("file"));
    }

    /// std's format-spec grammar: arguments, and width and precision parameters, are reads.
    /// Mutant: the old scan stopped at the argument, so `{v:w$}` read `v` and not `w`.
    #[test]
    fn width_and_precision_parameters_are_reads() {
        assert_eq!(format_names(r#""{v:w$}""#), ["v", "w"]);
        assert_eq!(format_names(r#""{:>width$.prec$}""#), ["width", "prec"]);
        assert_eq!(format_names(r#""{x:_^+#0w$.p$?}""#), ["x", "w", "p"]);
        assert_eq!(
            format_names(r#""{:.*} {:1$} {:0$} {:08.3}""#),
            Vec::<String>::new()
        );
        assert_eq!(format_names(r#""{n:x} {n:X?} {n:e}""#), ["n", "n", "n"]);
        assert_eq!(format_names(r#""{ a }""#), Vec::<String>::new());
        // Escapes are unescaped first: `\u{41}` is `A`, not a placeholder named `41`.
        assert_eq!(format_names(r#""\u{41}{b}""#), ["b"]);
        assert_eq!(format_names(r##"r#"{c}"#"##), ["c"]);
        // Not a format string: every name after `{` or before `$`, more than may be read.
        assert_eq!(format_names(r#""{a} } {b:w$""#), ["a", "b", "w"]);
        assert!(access(quote!(format!("{v:w$}")), &[]).uses.contains("w"));
    }

    /// A name passed whole to a call may be moved; a borrow, field or capture uses it otherwise.
    #[test]
    fn whole_arguments_may_move() {
        let a = access(quote!(Provider::load(config_path, &other, x.y, w)), &[]);
        assert_eq!(a.moves().cloned().collect::<Vec<_>>(), ["config_path", "w"]);
        assert!(!a.uses_otherwise("config_path") && a.uses_otherwise("other"));
        let b = access(quote!(println!("loading {config_path}")), &[]);
        assert!(b.uses_otherwise("config_path") && b.moves().next().is_none());
    }

    /// `write!(w, ..)` writes `w`.
    #[test]
    fn write_macros_write_their_writer() {
        let a = access(quote!(write!(self.out, "{x}")), &[]);
        assert!(a.wpaths.contains("self.out") && !a.wpaths.contains("x"));
        assert!(
            access(quote!(writeln!(&mut buf)), &[])
                .wpaths
                .contains("buf")
        );
    }

    #[test]
    fn assignment_and_ordered_calls_write() {
        let acc = access(
            quote!({
                total += x;
                tx.send(v).await;
            }),
            &[],
        );
        assert!(acc.wpaths.contains("total") && acc.wpaths.contains("tx"));
        assert!(!acc.wpaths.contains("x"));
        assert!(access(quote!(a == b), &[]).wpaths.is_empty());
    }
}
