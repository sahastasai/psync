//! Phase II in async code: chains whose CPU tails run on threads (`#[psync::par]` after the
//! last await).

/// The same file twice, written by the CPU tails of two async chains (`#[psync::par]` after each
/// chain's last await). A tail runs in a closure, not in its chain's future, and its effects are
/// still its chain's: this conflicts as `stash_same` does.
#[psync::graph(calls = read)]
pub async fn stash_same_tails() -> std::io::Result<()> {
    let x = number(1).await;
    #[psync::par]
    let r1 = super::stash("t.json", &x.to_string());
    let y = number(2).await;
    #[psync::par]
    let r2 = super::stash("t.json", &y.to_string());
    r1.and(r2)
}
async fn number(n: u32) -> u32 {
    super::ready().await;
    n
}

