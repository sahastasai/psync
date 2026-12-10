//! The names psync knows: verbs, Redis commands, file and network calls, SQL keywords, and
//! what each says about an operation.

use super::*;

// ANCHOR: read-verbs
/// First words of names that read.
pub(super) const READ_VERBS: &[&str] = &[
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
pub(super) const WRITE_VERBS: &[&str] = &[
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
pub(super) const ORDERED_VERBS: &[&str] = &[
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
pub(super) const FS_READS: &[&str] = &[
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
pub(super) const PATH_FS_READS: &[&str] = &[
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
pub(super) const NET_WRITES: &[&str] = &["send_to", "send", "write", "write_all"];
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
pub(super) const REDIS_READS: &[&str] = &[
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
pub(super) const REDIS_WRITES: &[&str] = &[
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
pub(super) const REDIS_ORDERED: &[&str] = &[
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
    /// Looks without changing anything.
    Read,
    /// Changes something.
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

pub(super) fn first_word(name: &str) -> &str {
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
    pub(super) fn user_verb(&self, name: &str) -> Option<(Kind, bool)> {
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
    pub(super) fn by_name(&self, name: &str) -> bool {
        let word = first_word(name);
        let is = |list: &[&str]| list.contains(&name) || list.contains(&word);
        self.user_verb(name).is_none()
            && !is(REDIS_ORDERED)
            && !is(REDIS_WRITES)
            && !is(REDIS_READS)
    }

    /// How a call named `name` acts on a service, if its name says.
    pub(super) fn verb(&self, name: &str) -> Option<(Kind, bool)> {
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

// ANCHOR: sql-reads
/// Statements that only read, by their first word. `EXPLAIN` without `ANALYZE` only plans.
pub(super) const SQL_READS: &[&str] = &[
    "SELECT", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "VALUES", "TABLE", "PRAGMA",
];
// ANCHOR_END: sql-reads

// ANCHOR: sql-writes
/// Statements that change the database or the session, by their first word.
pub(super) const SQL_WRITES: &[&str] = &[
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
pub(super) const SQL_WRITE_WORDS: &[&str] = &[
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
