//! The macro's schedule borrow-checks when one statement borrows a value that a later one moves.
//! Found in iggy's connectors runtime: `println!("..{config_path}..")`, then
//! `config_provider(config_path)`. A move counted as a read, the two statements overlapped, and
//! rustc rejected the generated code (E0505). That this file compiles is the test; the run checks
//! the result is the sequential one.

use std::future::Future;
use std::task::{Context, Poll, Waker};

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

struct Provider(String);

impl Provider {
    fn config_provider(path: String) -> Self {
        Provider(path)
    }
    async fn load_config(self) -> usize {
        self.0.len()
    }
}

async fn get_s(n: u32) -> u32 {
    n
}

#[psync::graph(effects(read(get_s, load_config)))]
async fn run() -> (usize, u32) {
    let config_path =
        std::env::var("PSYNC_TEST_NO_SUCH_VAR").unwrap_or_else(|_| String::from("cfg.toml"));
    println!("loading configuration from: {config_path}...");
    let config = Provider::config_provider(config_path).load_config().await;
    let s = get_s(1).await;
    (config, s)
}

/// mise's ruby plugin: a move on a path that returns, then a move after it. Sequentially both
/// compile; overlapped, rustc rejects the second (E0382).
#[psync::graph(effects(read(get_s, retain)))]
async fn versions(precompiled_only: bool) -> Result<Vec<u32>, u32> {
    let version_infos: Vec<u32> = vec![get_s(1).await, 2, 3];
    let n = get_s(4).await;
    if precompiled_only {
        return retain(version_infos).await;
    }
    let tag = get_s(n).await;
    println!("{tag}");
    Ok(version_infos)
}

async fn retain(v: Vec<u32>) -> Result<Vec<u32>, u32> {
    Ok(v.into_iter().filter(|x| x % 2 == 1).collect())
}

#[test]
fn a_borrow_then_a_move_compiles_and_runs_in_order() {
    assert_eq!(block_on(run()), (8, 1));
}

#[test]
fn two_moves_on_separate_paths_compile_and_run_in_order() {
    assert_eq!(block_on(versions(true)), Ok(vec![1, 3]));
    assert_eq!(block_on(versions(false)), Ok(vec![1, 2, 3]));
}
