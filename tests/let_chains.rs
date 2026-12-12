//! The macro's output compiles for an `if` whose condition is a let chain with an await in it.
//! Found in opendal's route layer (`if let Some(d) = .. && let Err(err) = d.close().await`): psync
//! hoisted the whole chain into `let __psync_s5 = let Some(..) && ..;`, which does not parse. That
//! this file compiles is the test; the run checks the result is the sequential one.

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

struct Deleter(Result<(), u32>);

impl Deleter {
    async fn close(&mut self) -> Result<(), u32> {
        self.0
    }
}

struct Route {
    default: Option<Deleter>,
    targets: Vec<Option<Deleter>>,
}

impl Route {
    #[psync::graph(effects(write(close)))]
    async fn close(&mut self) -> Result<(), u32> {
        let mut first_err = None;
        if let Some(deleter) = self.default.as_mut()
            && let Err(err) = deleter.close().await
        {
            first_err = Some(err);
        }
        for deleter in self.targets.iter_mut().flatten() {
            if let Err(err) = deleter.close().await
                && first_err.is_none()
            {
                first_err = Some(err);
            }
        }
        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

#[psync::graph(effects(read(get)))]
async fn chained(x: Option<u32>) -> u32 {
    let a = get(1).await;
    let b = if let Some(v) = x
        && get(v).await > 2
    {
        v
    } else {
        0
    };
    let c = get(3).await;
    a + b + c
}

async fn get(n: u32) -> u32 {
    n
}

#[test]
fn let_chains_with_awaits_compile_and_run_in_order() {
    let mut r = Route {
        default: Some(Deleter(Ok(()))),
        targets: vec![Some(Deleter(Err(7))), None, Some(Deleter(Err(9)))],
    };
    assert_eq!(block_on(r.close()), Err(7));
    let mut r = Route {
        default: Some(Deleter(Err(1))),
        targets: vec![Some(Deleter(Err(7)))],
    };
    assert_eq!(block_on(r.close()), Err(1));
    assert_eq!(block_on(chained(Some(5))), 1 + 5 + 3);
    assert_eq!(block_on(chained(Some(2))), 1 + 3);
    assert_eq!(block_on(chained(None)), 1 + 3);
}
