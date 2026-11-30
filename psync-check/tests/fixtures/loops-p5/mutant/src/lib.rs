//! The code `#[graph]` generates for a prefetched loop, written out by hand with one change: a
//! statement of the rest runs inside the prefix (`looper::plan_kept` is the same loop, unchanged).

async fn get_touched(name: &str) -> std::io::Result<usize> {
    std::fs::write(name, b"")?;
    Ok(0)
}

/// Mutant of `looper::plan_kept`: the plan says the prefix is one statement and the rest two, but the
/// code runs the rest's first statement (`s + 1`) inside the prefix, ahead of earlier items' rests.
/// `cargo psync check` must not validate it.
pub async fn plan_moved(names: Vec<String>) -> usize {
    #[allow(dead_code, non_upper_case_globals)]
    const __PSYNC_LOOP_901: &str = "loop prefix 1 rest 2 exits none";
    static __PSYNC_LOOP_SITE_901: psync::__private::Site =
        psync::__private::Site(__PSYNC_LOOP_901, file!(), line!(), "hand-written");
    let mut total = 0;
    let __psync_iter = names;
    let each = psync::__private::over_at::<901, false, false, false, _, _, _>(
        &__psync_iter,
        async |n: String| {
            psync::__private::prefix_at::<901, 0>(&__PSYNC_LOOP_SITE_901);
            let s = get_touched(&n).await.unwrap_or(0);
            psync::__private::prefix_at::<901, 1>(&__PSYNC_LOOP_SITE_901);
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
        psync::__private::rest_at::<901, 2>(&__PSYNC_LOOP_SITE_901);
        total += t;
    }
    total
}
