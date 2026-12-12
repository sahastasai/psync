//! A region of calls on a versioned store, run against one snapshot and committed at one moment.
//!
//! Each read records its key's revision; the region's writes are buffered, and its later reads
//! see them (read your own writes). [`Snapshot::commit`] then writes the buffer only if every key
//! read still has the revision it was read at, atomically with the check (a multi-key
//! condition, such as an etcd `Txn`). If the check fails nothing was written, and the caller
//! runs the region again in program order.
//!
//! This is what `verify/Snapshot.lean` proves correct (`guarded_refines`): a committed region
//! returns the reads, and leaves the store, of the region run atomically at the moment, so it is
//! one interleaving of the sequential program with every other client. `unguarded_loses_update`
//! shows why the check is needed.
use alloc::vec::Vec;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

/// A store whose keys carry a revision that changes on every write to them.
#[allow(async_fn_in_trait)]
pub trait Versioned {
    /// A key of the store.
    type Key: PartialEq + Clone;
    /// A value stored under a key.
    type Value: Clone;
    /// What a failed call returns.
    type Error;
    /// The value and the key's revision (`mod_revision`; 0 for a missing key).
    async fn read(&self, key: &Self::Key) -> Result<(Option<Self::Value>, u64), Self::Error>;
    /// Atomically: if every `(key, revision)` still holds, apply `writes` in order and return
    /// true; otherwise change nothing and return false.
    async fn commit_if(
        &self,
        unchanged: &[(Self::Key, u64)],
        writes: &[(Self::Key, Self::Value)],
    ) -> Result<bool, Self::Error>;
}

/// The calls a region makes. A [`Versioned`] store answers them directly; a [`Snapshot`] of it
/// answers them for `#[psync::graph(snapshot(..))]`, so the same body runs against either.
#[allow(async_fn_in_trait)]
pub trait Kv {
    /// A key of the store.
    type Key;
    /// A value stored under a key.
    type Value;
    /// What a failed call returns.
    type Error;
    /// The value under `key`, or `None` for a missing key.
    async fn get(&self, key: &Self::Key) -> Result<Option<Self::Value>, Self::Error>;
    /// Store `value` under `key`.
    async fn put(&self, key: Self::Key, value: Self::Value) -> Result<(), Self::Error>;
}

impl<S: Versioned> Kv for S {
    type Key = S::Key;
    type Value = S::Value;
    type Error = S::Error;
    async fn get(&self, key: &S::Key) -> Result<Option<S::Value>, S::Error> {
        Ok(self.read(key).await?.0)
    }
    async fn put(&self, key: S::Key, value: S::Value) -> Result<(), S::Error> {
        self.commit_if(&[], &[(key, value)]).await.map(drop)
    }
}

/// What a region read (key and revision) and what it wrote, in order.
type Log<S> = (
    Vec<(<S as Versioned>::Key, u64)>,
    Vec<(<S as Versioned>::Key, <S as Versioned>::Value)>,
);

/// One region's view of a [`Versioned`] store. Its chains share it, so it takes `&self`; the
/// lock is never held across an await.
pub struct Snapshot<'a, S: Versioned> {
    store: &'a S,
    lock: AtomicBool,
    log: UnsafeCell<Log<S>>,
}

// SAFETY: `log` is only touched while `lock` is held.
unsafe impl<S: Versioned + Sync> Sync for Snapshot<'_, S>
where
    S::Key: Send,
    S::Value: Send,
{
}

impl<'a, S: Versioned> Snapshot<'a, S> {
    /// A snapshot of `store` that has read and written nothing yet.
    pub fn new(store: &'a S) -> Self {
        Self {
            store,
            lock: AtomicBool::new(false),
            log: UnsafeCell::new((Vec::new(), Vec::new())),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Log<S>) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        // SAFETY: the lock is held.
        let r = f(unsafe { &mut *self.log.get() });
        self.lock.store(false, Ordering::Release);
        r
    }

    /// The region's own latest write to `key`, else the store's value (its revision is checked
    /// at the moment).
    pub async fn get(&self, key: &S::Key) -> Result<Option<S::Value>, S::Error> {
        let own = self.with(|(_, w)| {
            w.iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        });
        if own.is_some() {
            return Ok(own);
        }
        let (value, rev) = self.store.read(key).await?;
        self.with(|(r, _)| r.push((key.clone(), rev)));
        Ok(value)
    }

    /// Buffered until [`Snapshot::commit`].
    pub async fn put(&self, key: S::Key, value: S::Value) -> Result<(), S::Error> {
        self.with(|(_, w)| w.push((key, value)));
        Ok(())
    }

    /// The moment: write the buffer if no key the region read has changed since it was read.
    /// Also with no writes: a read-only region is validated too, or overlapped reads could see
    /// one key new and another old (`read_only_region_is_validated`).
    pub async fn commit(self) -> Result<bool, S::Error> {
        let (read, writes) = self.log.into_inner();
        self.store.commit_if(&read, &writes).await
    }
}
