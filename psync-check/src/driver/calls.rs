//! What a call does, by its resolved path: std's and the runtimes' I/O (`io_effect`, `IO_CRATES`),
//! transports, HTTP, logging, panics and the registry of library effects.

use super::*;

/// Crates whose functions are never followed: their I/O is recognized by path instead.
pub(crate) const OPAQUE_STD: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];

/// Functions whose only call through a function pointer is known to have no effect beyond the
/// value's own memory. `Bytes::is_unique` calls its vtable's `is_unique`. `Vtable` is private to
/// `bytes`, so every vtable is its own: static, owned, promotable (even and odd), shared, and
/// `BytesMut`'s shared one. Each `is_unique` of these returns `false` or loads a reference count
/// (read in `bytes` 1.12.2).
pub(crate) const PURE_FN_POINTERS: &[&str] = &["bytes::Bytes::is_unique"];

/// A send on a channel to another task, or a spawn: an ordered write of the channel (or task)
/// domain. The task that receives runs out of sight, so its effects are not known here.
pub(crate) fn transport_effect(krate: &str, path: &str, name: &str) -> Option<(Domain, Access)> {
    let channel = |kind: &str| Some((Domain::Service(format!("channel {kind}")), Access::Ordered));
    match krate {
        "tokio" => {
            if path.contains("sync::mpsc")
                && (matches!(name, "send" | "try_send" | "send_timeout" | "blocking_send")
                    || path.contains("Permit"))
            {
                return channel("tokio::sync::mpsc");
            }
            if path.contains("sync::oneshot::Sender") && name == "send" {
                return channel("tokio::sync::oneshot");
            }
            if path.contains("sync::watch::Sender") && name.starts_with("send") {
                return channel("tokio::sync::watch");
            }
            if path.contains("sync::broadcast::Sender") && name == "send" {
                return channel("tokio::sync::broadcast");
            }
            if name.starts_with("spawn") && (path.contains("task") || path.contains("runtime")) {
                return Some((Domain::Service("task".into()), Access::Ordered));
            }
            None
        }
        "futures_channel" => {
            let sends = matches!(
                name,
                "send" | "try_send" | "start_send" | "unbounded_send" | "do_send_b" | "do_send_nb"
            );
            (sends && (path.contains("mpsc") || path.contains("oneshot")))
                .then(|| channel("futures_channel"))
                .flatten()
        }
        "std" => {
            if (path.contains("sync::mpsc") || path.contains("sync::mpmc"))
                && matches!(name, "send" | "try_send" | "send_timeout")
            {
                return channel("std::sync::mpsc");
            }
            if path.contains("thread") && name == "spawn" {
                return Some((Domain::Service("task".into()), Access::Ordered));
            }
            None
        }
        _ => None,
    }
}

/// An HTTP request built with the `http` crate (RFC 9110). Only the literal safe-method
/// constructors (`Request::get`, `head`, `options`, `trace`) read; every other constructor
/// (`post`, `put`, `delete`, `patch`, `connect`, `new`, `builder`, `from_parts`) and every way of
/// setting the method (`Builder::method`, `method_mut`) is an ordered write: the method is not
/// known here, and a request that may change the server keeps its place.
pub(crate) fn http_effect(krate: &str, path: &str, name: &str) -> Option<Access> {
    if krate != "http" {
        return None;
    }
    if path.contains("Builder") {
        return (name == "method").then_some(Access::Ordered);
    }
    if !path.contains("Request") {
        return None;
    }
    match name {
        "get" | "head" | "options" | "trace" => Some(Access::Read),
        "post" | "put" | "delete" | "patch" | "connect" | "new" | "builder" | "from_parts"
        | "method_mut" => Some(Access::Ordered),
        _ => None,
    }
}

/// The `log` facade's `Log` trait, which the program implements and sets: `enabled` reads the
/// logger's settings, `log` and `flush` write the log in order.
pub(crate) fn log_effect(
    trait_crate: &str,
    name: Option<rustc_span::Symbol>,
) -> Option<(Domain, Access)> {
    if trait_crate != "log" {
        return None;
    }
    match name?.as_str() {
        "enabled" => Some((Domain::Service("log".into()), Access::Read)),
        "log" | "flush" => Some((Domain::Output, Access::Ordered)),
        _ => None,
    }
}
/// Async runtimes and file helpers whose I/O is recognized by path, like std's.
pub(crate) const IO_CRATES: &[&str] = &[
    "tokio",
    "async_std",
    "smol",
    "async_fs",
    "async_process",
    "fs_err",
];

/// `/abs/path/file.rs:line:column` of a span's start (column counted in characters, from 1), the
/// key the macro computes from its tokens' spans.
pub(crate) fn site_key(tcx: TyCtxt<'_>, span: Span) -> Option<String> {
    let loc = tcx.sess.source_map().lookup_char_pos(span.lo());
    let rustc_span::FileName::Real(real) = &loc.file.name else {
        return None;
    };
    let path = real.local_path()?;
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some(format!("{}:{}:{}", path.display(), loc.line, loc.col.0 + 1))
}

/// Calls that panic on purpose: `panic!`, `assert!`, `unreachable!`, `todo!`, `unwrap`, `expect`.
pub(crate) fn panicking(krate: &str, path: &str, name: &str) -> bool {
    if !OPAQUE_STD.contains(&krate) {
        return false;
    }
    path.contains("::panicking::")
        || matches!(
            name,
            "begin_panic" | "panic_fmt" | "panic_display" | "assert_failed"
        )
        || ((path.contains("Option") || path.contains("Result"))
            && matches!(name, "unwrap" | "expect" | "unwrap_err" | "expect_err"))
}

/// Whether calling `def_id` returns a future: an `async fn`, or a function or method returning
/// `impl Future`, `Pin<Box<dyn Future>>` or a named future type. Like the macro, the driver reads
/// verbs only on awaited calls: `HashMap::insert` and `Serializer::append_pair` are not I/O.
pub(crate) fn returns_future(tcx: TyCtxt<'_>, def_id: DefId) -> bool {
    if !matches!(tcx.def_kind(def_id), DefKind::Fn | DefKind::AssocFn) {
        return false;
    }
    if tcx.asyncness(def_id).is_async() {
        return true;
    }
    let output = tcx.fn_sig(def_id).skip_binder().output().skip_binder();
    let shown = format!("{output:?}");
    shown.contains("Future") || shown.contains("Fut") || {
        // `impl Future` and named futures: ask whether the type implements `Future`.
        let future = tcx.lang_items().future_trait();
        future.is_some_and(|trait_id| {
            tcx.explicit_item_bounds(match output.kind() {
                ty::Alias(_, alias) => match alias.kind {
                    ty::AliasTyKind::Opaque { def_id } => def_id,
                    _ => return false,
                },
                _ => return false,
            })
            .skip_binder()
            .iter()
            .any(|(clause, _)| {
                clause
                    .as_trait_clause()
                    .is_some_and(|t| t.def_id() == trait_id)
            })
        })
    }
}

/// Whether `def_id` is defined in a published library (a crates.io or git package) rather than
/// in the user's code (the workspace and path dependencies).
///
/// Reading the user's code as a library is the unsafe direction: a library's summaries keep no
/// hidden state, no `dyn` calls of other crates' traits, no panics and no verbs, so effects would
/// be dropped. Reading a library as the user's code only costs time and memory. So a crate is a
/// library only when cargo marks it so ([`is_library_session`]), which each crate's driver run
/// records next to its summaries; a crate summarized without that mark is the user's. A crate
/// with no summary (a driver run outside cargo) falls back to where its source is.
pub(crate) fn is_registry(tcx: TyCtxt<'_>, def_id: DefId) -> bool {
    if def_id.is_local() {
        return *LOCAL_LIBRARY.get_or_init(|| {
            let file = tcx.sess.source_map().span_to_filename(tcx.def_span(def_id));
            is_library_session(tcx.sess, &format!("{file:?}"))
        });
    }
    if let Some(dir) = std::env::var_os(env::SUMMARIES).map(PathBuf::from) {
        let name = summary_name(tcx, def_id.krate);
        if dir.join(format!("{name}.json")).is_file() {
            return dir.join(format!("{name}.library")).is_file();
        }
    }
    let file = tcx.sess.source_map().span_to_filename(tcx.def_span(def_id));
    registry_path(&format!("{file:?}"))
}

/// The service a call into a library reads, by crate (`library:object_store`): its opacity, a
/// premise of what rests on it (psync-graph's `cert`).
pub(crate) const LIBRARY_SERVICE: &str = "library:";

/// The service that what runs after a send or spawn may reach, when its code is not seen
/// (`downstream of channel tokio::sync::mpsc`): of the external class, so it may be any database
/// or server the program uses.
pub(crate) const DOWNSTREAM: &str = "downstream of ";

/// The crate being compiled is a library: set once per driver run.
pub(crate) static LOCAL_LIBRARY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Whether the crate this session compiles is a published library. Only a crate cargo marks as
/// external three ways is one: the user did not select it (no `CARGO_PRIMARY_PACKAGE`), cargo
/// capped its lints (`--cap-lints allow`, which cargo passes to registry and git packages and
/// never to path ones), and cargo unpacked it (its `.cargo-ok`, in the package's directory or the
/// git checkout's). Any doubt leaves it the user's. Outside cargo, `source`'s path decides.
pub(crate) fn is_library_session(sess: &rustc_session::Session, source: &str) -> bool {
    if std::env::var_os("CARGO_PRIMARY_PACKAGE").is_some() {
        return false;
    }
    let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return registry_path(source);
    };
    let capped = sess.opts.lint_cap.is_some_and(|l| l.as_str() == "allow");
    capped
        && std::path::Path::new(&dir)
            .ancestors()
            .any(|a| a.join(".cargo-ok").is_file())
}

/// The fallback without cargo: cargo's default home's registry and git checkouts.
pub(crate) fn registry_path(name: &str) -> bool {
    name.contains("/.cargo/registry/") || name.contains("/.cargo/git/")
}

/// A crate's summaries file name, without its extension.
pub(crate) fn summary_name(tcx: TyCtxt<'_>, krate: rustc_hir::def_id::CrateNum) -> String {
    format!("{}-{:?}", tcx.crate_name(krate), tcx.stable_crate_id(krate))
}

/// Glue that is neither I/O nor an API call: conversions, builders, iterators, formatting.
pub(crate) fn is_plumbing(name: &str) -> bool {
    matches!(
        name,
        "new"
            | "from"
            | "into"
            | "default"
            | "clone"
            | "build"
            | "with"
            | "map"
            | "and_then"
            | "unwrap"
            | "expect"
            | "as_ref"
            | "as_mut"
            | "deref"
            | "deref_mut"
            | "drop"
            | "fmt"
            | "eq"
            | "ne"
            | "cmp"
            | "partial_cmp"
            | "hash"
            | "poll"
            | "into_future"
            | "call"
            | "call_mut"
            | "call_once"
            | "branch"
            | "from_residual"
            | "next"
            | "into_iter"
    ) || name.starts_with("with_")
        || name.starts_with("to_")
        || name.starts_with("as_")
        || name.starts_with("into_")
        || name.starts_with("from_")
}

/// Methods of the I/O traits (`AsyncWrite`/`AsyncWriteExt`, `io::Write`, `AsyncRead`, `io::Read`)
/// on a writer or reader that is not an in-memory buffer: a write or read of that object, named
/// by its type. Files are classified by [`io_effect`].
pub(crate) fn io_trait_effect(
    path: &str,
    name: &str,
    self_ty: Option<&str>,
) -> Option<(Domain, Access)> {
    let ty = self_ty?;
    let in_memory = [
        "Vec<",
        "Cursor<",
        "String",
        "Sink",
        "Empty",
        "&mut [u8]",
        "[u8]",
        "Repeat",
    ]
    .iter()
    .any(|m| ty.contains(m));
    if in_memory || ty.contains("fs::File") {
        return None;
    }
    let writes = (path.contains("AsyncWrite") || path.contains("io::Write"))
        && [
            "write",
            "flush",
            "shutdown",
            "poll_write",
            "poll_flush",
            "poll_shutdown",
        ]
        .iter()
        .any(|p| name.starts_with(p));
    let reads =
        (path.contains("AsyncRead") || path.contains("io::Read") || path.contains("BufRead"))
            && (name.starts_with("read")
                || name.starts_with("poll_read")
                || name.starts_with("fill_buf"));
    let domain = || Domain::Service(format!("io {ty}"));
    match (writes, reads) {
        (true, _) => Some((domain(), Access::Write)),
        (false, true) => Some((domain(), Access::Read)),
        _ => None,
    }
}

/// File operations on two paths, which write the second: the access to the first.
pub(crate) fn two_path_fs(name: &str) -> Option<Access> {
    match name {
        "copy" => Some(Access::Read),
        "rename" | "hard_link" | "symlink" | "soft_link" | "symlink_file" | "symlink_dir" => {
            Some(Access::Write)
        }
        _ => None,
    }
}

/// File, socket, process, environment and output operations of std and the async runtimes,
/// recognized by path: `(domain, access, whether the first argument is the target)`.
pub(crate) fn io_effect(path: &str, name: &str) -> Option<(Domain, Access, bool)> {
    // File operations: free functions of an `fs` module, and methods of open files, directory
    // builders and directory listings. `Metadata`, `Permissions` and `FileType` are plain values.
    let segments: Vec<&str> = path.split("::").collect();
    let free_fs_fn = segments.len() >= 2 && segments[segments.len() - 2] == "fs";
    let handle = ["File", "OpenOptions", "DirBuilder", "ReadDir", "DirEntry"]
        .iter()
        .any(|t| path.contains(&format!("fs::{t}")));
    if free_fs_fn || handle {
        if matches!(
            name,
            "new"
                | "options"
                | "file_name"
                | "path"
                | "file_type"
                | "try_clone"
                | "lock"
                | "unlock"
                | "try_lock"
        ) {
            return None;
        }
        // Moving the cursor changes no file content.
        if name.starts_with("seek") || matches!(name, "rewind" | "stream_position") {
            return Some((Domain::Fs, Access::Read, false));
        }
        let reads = psync_graph::fs_reads(name)
            || name.starts_with("read")
            || name.starts_with("metadata")
            || name == "exists"
            || name == "try_exists"
            || name == "next"
            || name == "next_entry";
        let access = if path.contains("OpenOptions") && name == "open" {
            // Unknown flags: may create or truncate.
            Access::Write
        } else if reads {
            Access::Read
        } else {
            Access::Write
        };
        // Free functions and constructors name the file in their first argument; methods of an
        // open file act on that file, whatever their argument.
        let named = free_fs_fn || matches!(name, "open" | "create" | "create_new");
        return Some((Domain::Fs, access, named));
    }
    // `Path`'s own queries of the file system (`p.exists()`, `p.metadata()`): reads of the file
    // the path names, which is the receiver.
    if (path.contains("path::Path") || path.contains("path::PathBuf"))
        && matches!(
            name,
            "exists"
                | "try_exists"
                | "is_file"
                | "is_dir"
                | "is_symlink"
                | "metadata"
                | "symlink_metadata"
                | "canonicalize"
                | "read_dir"
                | "read_link"
        )
    {
        return Some((Domain::Fs, Access::Read, true));
    }
    if path.contains("::net::") {
        let writes = name.starts_with("send") || name.starts_with("write") || name == "shutdown";
        let reads = name.starts_with("recv")
            || name.starts_with("read")
            || name.starts_with("peek")
            || name.starts_with("connect")
            || name.starts_with("accept")
            || name == "bind";
        return match (writes, reads) {
            (true, _) => Some((Domain::Net, Access::Write, false)),
            (false, true) => Some((Domain::Net, Access::Read, false)),
            _ => None,
        };
    }
    if path.contains("process::Command") || path.contains("process::Child") {
        return matches!(name, "output" | "status" | "spawn" | "kill" | "wait").then_some((
            Domain::Process,
            Access::Write,
            false,
        ));
    }
    if path.contains("process::exit") || path.contains("process::abort") {
        return Some((Domain::Process, Access::Write, false));
    }
    if path.contains("::env::") {
        return match name {
            "set_var" | "remove_var" | "set_current_dir" => {
                Some((Domain::Env, Access::Write, true))
            }
            "var" | "var_os" | "vars" | "vars_os" | "current_dir" => {
                Some((Domain::Env, Access::Read, true))
            }
            _ => None,
        };
    }
    if path.ends_with("io::_print") || path.ends_with("io::_eprint") {
        return Some((Domain::Output, Access::Ordered, false));
    }
    None
}
