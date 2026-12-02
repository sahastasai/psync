//! Call chains that share their tails.
//!
//! A function's effect reaches it through a chain of calls (`helper -> std::fs::write`). Its
//! caller's effect is the same chain with one more hop in front, and so on up the program: a
//! crate's summaries hold the same tails many times over (mise: 9.3M hops in 529k chains, 176k
//! distinct tails). [`Via`] is a list whose tail is shared, so a caller's chain is one node.
//!
//! In memory and in most files a chain is the list of its hops, outermost first, as before. A
//! crate's summary file, which holds most of them, writes each distinct tail once: a table of
//! hops and nodes (`{"hops": [..], "nodes": [[hop, rest], ..]}`), with each chain written as the
//! number of its first node (0: no hop). See [`CrateSummaries::to_json`](crate::CrateSummaries).

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// The call chain from a summarized function to the operation, outermost first.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Via(Option<Arc<Node>>);

/// Compared field by field, hop first: chains compare as their lists of hops do.
#[derive(PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Node {
    hop: Arc<str>,
    rest: Via,
}

impl Via {
    /// A chain of one hop.
    pub fn one(hop: impl Into<Arc<str>>) -> Self {
        let mut v = Via::default();
        v.push_front(hop);
        v
    }

    /// Put `hop` in front, as the new outermost call; the rest is shared, not copied.
    pub fn push_front(&mut self, hop: impl Into<Arc<str>>) {
        let rest = std::mem::take(self);
        *self = Via(Some(Arc::new(Node {
            hop: hop.into(),
            rest,
        })));
    }

    pub fn first(&self) -> Option<&str> {
        self.0.as_ref().map(|n| &*n.hop)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        let mut at = self.0.as_deref();
        std::iter::from_fn(move || {
            let n = at?;
            at = n.rest.0.as_deref();
            Some(&*n.hop)
        })
    }

    pub fn len(&self) -> usize {
        self.iter().count()
    }

    /// `helper -> std::fs::write`.
    pub fn join(&self, sep: &str) -> String {
        self.iter().collect::<Vec<_>>().join(sep)
    }
}

impl fmt::Debug for Via {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<S: Into<Arc<str>>> FromIterator<S> for Via {
    /// The chain of these hops, outermost first.
    fn from_iter<I: IntoIterator<Item = S>>(hops: I) -> Self {
        let hops: Vec<Arc<str>> = hops.into_iter().map(Into::into).collect();
        let mut v = Via::default();
        for h in hops.into_iter().rev() {
            v.push_front(h);
        }
        v
    }
}

/// The table a summary file writes its chains into: each distinct hop and tail once.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Table {
    hops: Vec<String>,
    /// Node `i + 1`: (hop index, number of the rest's node, 0 for none). A node's rest comes
    /// before it.
    nodes: Vec<(u32, u32)>,
}

/// While a summary file is written: the number of each node already in the table.
#[derive(Default)]
pub(crate) struct Writer {
    table: Table,
    hop_ids: HashMap<Arc<str>, u32>,
    node_ids: HashMap<*const Node, u32>,
}

impl Writer {
    /// Add `via` and its tails to the table; its number.
    pub(crate) fn add(&mut self, via: &Via) -> u32 {
        let Some(node) = &via.0 else {
            return 0;
        };
        if let Some(&id) = self.node_ids.get(&Arc::as_ptr(node)) {
            return id;
        }
        let rest = self.add(&node.rest);
        let next = self.table.hops.len() as u32;
        let hop = *self.hop_ids.entry(node.hop.clone()).or_insert_with(|| {
            self.table.hops.push(node.hop.to_string());
            next
        });
        self.table.nodes.push((hop, rest));
        let id = self.table.nodes.len() as u32;
        self.node_ids.insert(Arc::as_ptr(node), id);
        id
    }

    pub(crate) fn table(&self) -> &Table {
        &self.table
    }
}

enum Mode {
    /// Chains are lists of hops.
    Plain,
    /// Writing a summary file: chains are node numbers in this writer's table.
    Write(Writer),
    /// Reading one: node numbers refer to these chains (index = number - 1).
    Read(Vec<Via>),
}

thread_local! {
    static MODE: RefCell<Mode> = const { RefCell::new(Mode::Plain) };
}

/// Write chains as node numbers of `writer`'s table while `f` runs; the writer back.
pub(crate) fn writing<T>(writer: Writer, f: impl FnOnce() -> T) -> (T, Writer) {
    MODE.with(|m| *m.borrow_mut() = Mode::Write(writer));
    let out = f();
    let mode = MODE.with(|m| std::mem::replace(&mut *m.borrow_mut(), Mode::Plain));
    let Mode::Write(writer) = mode else {
        unreachable!("the mode is set above")
    };
    (out, writer)
}

/// Read chains given as node numbers while `f` runs; the table comes from the file, before
/// them ([`read_table`]).
pub(crate) fn reading<T>(f: impl FnOnce() -> T) -> T {
    MODE.with(|m| *m.borrow_mut() = Mode::Read(Vec::new()));
    let out = f();
    MODE.with(|m| *m.borrow_mut() = Mode::Plain);
    out
}

/// A summary file's table: builds its chains for the node numbers that
/// follow it in the file.
pub(crate) fn read_table<'de, D: Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    let table = Table::deserialize(d)?;
    let hops: Vec<Arc<str>> = table.hops.iter().map(|h| Arc::from(h.as_str())).collect();
    let mut chains: Vec<Via> = Vec::with_capacity(table.nodes.len());
    for &(hop, rest) in &table.nodes {
        let hop = hops
            .get(hop as usize)
            .ok_or_else(|| de::Error::custom("chain table: no such hop"))?
            .clone();
        let rest = match rest {
            0 => Via::default(),
            r => chains
                .get(r as usize - 1)
                .ok_or_else(|| de::Error::custom("chain table: a rest after its node"))?
                .clone(),
        };
        chains.push(Via(Some(Arc::new(Node { hop, rest }))));
    }
    MODE.with(|m| {
        if let Mode::Read(c) = &mut *m.borrow_mut() {
            *c = chains;
        }
    });
    Ok(())
}

/// Where a summary file's chain table goes: the first field of
/// [`CrateSummaries`](crate::CrateSummaries). Written only by `to_json`, read by any reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct TableMark;

impl TableMark {
    /// Not writing a summary file: no table.
    pub fn plain(&self) -> bool {
        MODE.with(|m| !matches!(*m.borrow(), Mode::Write(_)))
    }
}

impl Serialize for TableMark {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        MODE.with(|m| match &*m.borrow() {
            Mode::Write(w) => w.table().serialize(s),
            _ => s.serialize_unit(),
        })
    }
}

impl<'de> Deserialize<'de> for TableMark {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        read_table(d).map(|()| TableMark)
    }
}

impl Serialize for Via {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let id = MODE.with(|m| match &mut *m.borrow_mut() {
            Mode::Write(w) => Some(w.add(self)),
            _ => None,
        });
        match id {
            Some(id) => s.serialize_u32(id),
            None => s.collect_seq(self.iter()),
        }
    }
}

impl<'de> Deserialize<'de> for Via {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Via;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of calls, or a node of the file's chain table")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Via, A::Error> {
                let mut hops: Vec<String> = Vec::new();
                while let Some(h) = seq.next_element::<String>()? {
                    hops.push(h);
                }
                Ok(hops.into_iter().collect())
            }
            fn visit_u64<E: de::Error>(self, id: u64) -> Result<Via, E> {
                if id == 0 {
                    return Ok(Via::default());
                }
                MODE.with(|m| match &*m.borrow() {
                    Mode::Read(chains) => chains
                        .get(id as usize - 1)
                        .cloned()
                        .ok_or_else(|| E::custom("no such node in the chain table")),
                    _ => Err(E::custom("a chain node outside a summary file")),
                })
            }
        }
        d.deserialize_any(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(hops: &[&str]) -> Via {
        hops.iter().copied().collect()
    }

    #[test]
    fn chains_behave_as_lists() {
        let mut a = Via::one("std::fs::write");
        a.push_front("helper");
        assert_eq!(a.join(" -> "), "helper -> std::fs::write");
        assert_eq!(a.first(), Some("helper"));
        assert_eq!(a.len(), 2);
        assert_eq!(a, chain(&["helper", "std::fs::write"]));
        // Ordered as lists of hops: a prefix first, then hop by hop.
        assert!(chain(&["a"]) < chain(&["a", "b"]));
        assert!(chain(&["a", "z"]) < chain(&["b"]));
        assert!(Via::default() < chain(&["a"]));
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, r#"["helper","std::fs::write"]"#);
        assert_eq!(serde_json::from_str::<Via>(&json).unwrap(), a);
    }
}
