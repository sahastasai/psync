//! Prefetched loops whose prefixes write through callees. No item can end these loops, so the
//! prefixes are not speculative. What matters is whether two items' prefixes, which run at once,
//! write the same object (`verify/Loops.lean`, `prefetch_needs_distinct`).
use psync::graph;

/// Its name reads, but every call writes the same file.
async fn get_size(name: &str) -> std::io::Result<usize> {
    let n = std::fs::read(name)?.len();
    std::fs::write("sizes.log", format!("{name} {n}"))?;
    Ok(n)
}

/// Every item's prefix writes `sizes.log`: the last line need not be the last item's.
#[graph]
pub async fn total_sizes(names: Vec<String>) -> usize {
    let mut total = 0;
    for n in names {
        let s = get_size(&n).await.unwrap_or(0);
        total += s;
    }
    total
}

/// Its name reads; it writes the file it is given, so each item writes its own.
async fn get_touched(name: &str) -> std::io::Result<usize> {
    std::fs::write(name, b"")?;
    Ok(0)
}

/// Each prefix writes its own item's file: distinct items are assumed, as the macro assumes.
#[graph]
pub async fn touch_all(names: Vec<String>) -> usize {
    let mut total = 0;
    for n in names {
        let s = get_touched(&n).await.unwrap_or(0);
        total += s;
    }
    total
}

/// Its name reads, but it appends to a log every item shares.
async fn get_logged(log: &std::cell::RefCell<Vec<String>>, name: &str) -> usize {
    log.borrow_mut().push(name.to_string());
    name.len()
}

/// Every item's prefix pushes onto the same `RefCell`: the log's order is the join's, not the
/// items'.
#[graph]
pub async fn lengths(log: &std::cell::RefCell<Vec<String>>, names: Vec<String>) -> usize {
    let mut total = 0;
    for n in names {
        let s = get_logged(log, &n).await;
        total += s;
    }
    total
}

/// The code `#[graph]` generates for a prefetched loop over `names`, written out by hand: each
/// item's prefix reads its file and adds one, and the rest sums. Its plan matches its code, so
/// `cargo psync check` validates it (P5 for loops).
pub async fn plan_kept(names: Vec<String>) -> usize {
    #[allow(dead_code, non_upper_case_globals)]
    const __PSYNC_LOOP_900: &str = "loop prefix 2 rest 1 exits none";
    static __PSYNC_LOOP_SITE_900: psync::__private::Site =
        psync::__private::Site(__PSYNC_LOOP_900, file!(), line!(), "hand-written");
    let mut total = 0;
    let __psync_iter = names;
    let each = psync::__private::over_at::<900, false, false, false, _, _, _>(
        &__psync_iter,
        async |n: String| {
            psync::__private::prefix_at::<900, 0>(&__PSYNC_LOOP_SITE_900);
            let s = get_touched(&n).await.unwrap_or(0);
            psync::__private::prefix_at::<900, 1>(&__PSYNC_LOOP_SITE_900);
            s + 1
        },
    );
    let futures: Vec<_> = __psync_iter.into_iter().map(|n| each(n)).collect();
    let items = psync::__private::join_all_bounded_caught(futures.into_iter(), 4).await;
    for item in items {
        let t = match item {
            Ok(v) => v,
            Err(p) => psync::__private::resume(p),
        };
        psync::__private::rest_at::<900, 1>(&__PSYNC_LOOP_SITE_900);
        total += t;
    }
    total
}

/// Reads its file's length: no write, so a streamed loop may cancel it when a rest ends the loop.
async fn read_len(name: &str) -> usize {
    std::fs::read(name).map_or(0, |b| b.len())
}

/// `#[psync::stream]`: each item's rest runs as soon as its prefix has finished. The plan says
/// `streamed`, and the compiled code still runs it (P5 for loops).
#[graph]
pub async fn streamed_lengths(names: Vec<String>) -> usize {
    let mut total = 0;
    #[psync::stream]
    for n in names {
        let len = read_len(&n).await;
        total += len;
    }
    total
}
