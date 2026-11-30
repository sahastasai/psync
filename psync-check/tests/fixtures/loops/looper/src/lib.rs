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
