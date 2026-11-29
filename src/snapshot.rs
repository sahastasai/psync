//! A region of calls on a versioned store, run against one snapshot and committed at one moment.
//!
//! Reads are served at the snapshot's revision; the region's writes are buffered, and its later
//! reads see them (read your own writes). [`Snapshot::commit`] then writes the buffer only if
//! every key read still has the revision it was read at, atomically with the check (a multi-key
//! condition, such as an etcd `Txn`). If the check fails nothing was written, and the caller
//! runs the region again in program order.
//!
//! This is what `verify/Snapshot.lean` proves correct (`guarded_refines`): a committed region
//! returns the reads, and leaves the store, of the region run atomically at the moment, so it is
//! one interleaving of the sequential program with every other client. `unguarded_loses_update`
//! shows why the check is needed.
use alloc::vec::Vec;

/// A store whose keys carry a revision that changes on every write to them.
#[allow(async_fn_in_trait)]
pub trait Versioned {
    type Key: PartialEq + Clone;
    type Value: Clone;
    type Error;
    /// The value at `rev` (the latest if `None`), the key's revision (`mod_revision`), and the
    /// store's revision, which pins the snapshot.
    async fn read(
        &self,
        key: &Self::Key,
        rev: Option<u64>,
    ) -> Result<(Option<Self::Value>, u64, u64), Self::Error>;
    /// Atomically: if every `(key, revision)` still holds, apply `writes` in order and return
    /// true; otherwise change nothing and return false.
    async fn commit_if(
        &self,
        unchanged: &[(Self::Key, u64)],
        writes: &[(Self::Key, Self::Value)],
    ) -> Result<bool, Self::Error>;
}

/// One region's view of a [`Versioned`] store.
pub struct Snapshot<'a, S: Versioned> {
    store: &'a S,
    at: Option<u64>,
    read: Vec<(S::Key, u64)>,
    buffer: Vec<(S::Key, S::Value)>,
}

impl<'a, S: Versioned> Snapshot<'a, S> {
    pub fn new(store: &'a S) -> Self {
        Self {
            store,
            at: None,
            read: Vec::new(),
            buffer: Vec::new(),
        }
    }

    /// The region's own latest write to `key`, else the value at the snapshot.
    pub async fn get(&mut self, key: &S::Key) -> Result<Option<S::Value>, S::Error> {
        if let Some((_, v)) = self.buffer.iter().rev().find(|(k, _)| k == key) {
            return Ok(Some(v.clone()));
        }
        let (value, key_rev, store_rev) = self.store.read(key, self.at).await?;
        self.at.get_or_insert(store_rev);
        self.read.push((key.clone(), key_rev));
        Ok(value)
    }

    /// Buffered until [`Snapshot::commit`].
    pub fn put(&mut self, key: S::Key, value: S::Value) {
        self.buffer.push((key, value));
    }

    /// The moment: write the buffer if nothing the region read has changed.
    pub async fn commit(self) -> Result<bool, S::Error> {
        self.store.commit_if(&self.read, &self.buffer).await
    }
}
