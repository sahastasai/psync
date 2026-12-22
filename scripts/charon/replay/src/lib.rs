//! The synchronous replay after `JoinAllBounded::poll` (src/graph_rt.rs): each slot holds a
//! prefix's result, in input order; run the rests in order, rethrowing the first error.
//! A probe of the Charon path for `LoopReplay.replay_eq` (gen_ok/P5 open item 2, #1274).

/// The rest of iteration `i` on state `s`, given prefix value `v` (a placeholder body).
pub fn rest(s: &mut u32, v: u32) {
    *s = s.wrapping_add(v);
}

/// Replay slots `0..n` in index order: `ok[i] = 0` is an error carrying `val[i]`.
pub fn replay(ok: &[u32; 3], val: &[u32; 3], s: &mut u32, err: &mut u32) -> u32 {
    let mut i = 0;
    while i < 3 {
        if ok[i] == 0 {
            *err = val[i];
            return 1;
        }
        rest(s, val[i]);
        i += 1;
    }
    0
}
