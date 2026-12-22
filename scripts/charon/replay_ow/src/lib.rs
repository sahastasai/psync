//! `replay` with an overwriting rest: slot `k`'s value lands on its own place `s_k`, so the
//! iterations' write sets are disjoint. This is the `Overlay` form `LoopReplay.replay_eq` assumes
//! (#1274); `replay/` keeps the additive fold.

/// The rest of an iteration: overwrite its write set `{d}` with the slot value `v`.
pub fn put(d: &mut u32, v: u32) {
    *d = v;
}

/// Replay slots `0..3` in index order: `ok[i] = 0` is an error carrying `val[i]`.
pub fn replay(ok: &[u32; 3], val: &[u32; 3], s0: &mut u32, s1: &mut u32, s2: &mut u32, err: &mut u32) -> u32 {
    let mut i = 0;
    while i < 3 {
        if ok[i] == 0 {
            *err = val[i];
            return 1;
        }
        if i == 0 {
            put(s0, val[i]);
        } else if i == 1 {
            put(s1, val[i]);
        } else {
            put(s2, val[i]);
        }
        i += 1;
    }
    0
}
