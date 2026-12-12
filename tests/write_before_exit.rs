//! A write to memory the caller can see does not run ahead of an earlier statement that may exit.
//! `audit.push(id)` writes the caller's vector; if `order` fails first, sequential code returns
//! without pushing, and so must the schedule.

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

async fn order(id: u64) -> Result<u64, String> {
    if id == 0 {
        Err("no such order".into())
    } else {
        Ok(id * 10)
    }
}

async fn rates(order: u64) -> Result<u64, String> {
    Ok(order + 1)
}

async fn stock(order: u64) -> Result<u64, String> {
    Ok(order + 2)
}

#[psync::graph(effects(read(order, rates, stock)))]
async fn quote(audit: &mut Vec<u64>, id: u64) -> Result<u64, String> {
    let order = order(id).await?;
    let rates = rates(order).await?;
    let stock = stock(order).await?;
    audit.push(id);
    Ok(rates + stock)
}

#[test]
fn a_failed_order_leaves_the_audit_untouched() {
    let mut audit = Vec::new();
    assert_eq!(block_on(quote(&mut audit, 0)), Err("no such order".into()));
    assert_eq!(audit, Vec::<u64>::new());
    assert_eq!(block_on(quote(&mut audit, 2)), Ok(43));
    assert_eq!(audit, vec![2]);
}
