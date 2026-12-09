//! A finite emitter/runtime correspondence witness, not a proof of loop gen_ok.
use psync::{Executor, graph};
use std::{cell::RefCell, future::poll_fn, rc::Rc, task::Poll};

thread_local! {
    #[psync::observed]
    static COMPLETED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

// Only the completion trace is observed instrumentation. The returned value is
// item-local; a shorter delay deliberately reverses completion order.
async fn read_item(item: u32, mut delay: u32) -> Result<u32, u32> {
    poll_fn(move |cx| {
        if delay == 0 {
            COMPLETED.with(|log| log.borrow_mut().push(item));
            Poll::Ready(if item >= 90 { Err(item) } else { Ok(item * 2) })
        } else {
            delay -= 1;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await
}

#[graph(effects(read(read_item)), bound = 2)]
async fn emitted(items: Vec<(u32, u32)>) -> Result<Vec<u32>, u32> {
    let mut out = Vec::new();
    for (item, delay) in items {
        let value = read_item(item, delay).await?;
        out.push(value);
    }
    Ok(out)
}

async fn sequential(items: Vec<(u32, u32)>) -> Result<Vec<u32>, u32> {
    let mut out = Vec::new();
    for (item, delay) in items {
        let value = read_item(item, delay).await?;
        out.push(value);
    }
    Ok(out)
}

fn run(future: impl Future<Output = Result<Vec<u32>, u32>> + 'static) -> Result<Vec<u32>, u32> {
    COMPLETED.with(|log| log.borrow_mut().clear());
    let result = Rc::new(RefCell::new(None));
    let slot = result.clone();
    let executor = Executor::default();
    executor.spawn(1, async move { *slot.borrow_mut() = Some(future.await) });
    executor.run_until_stalled();
    let result = result.borrow_mut().take().expect("future finished");
    result
}

#[test]
fn emitted_loop_replays_input_order_after_out_of_order_prefixes() {
    for items in [
        vec![],
        vec![(4, 0)],
        vec![(4, 8), (4, 0)],
        vec![(4, 8), (1, 0), (3, 0)],
    ] {
        let expected = run(sequential(items.clone()));
        assert_eq!(run(emitted(items)), expected);
    }
    // Prove this witness actually overlaps prefixes rather than silently falling
    // back to the source loop. Three items also exercise slot refill at bound 2.
    assert_eq!(COMPLETED.with(|log| log.borrow().clone()), [1, 3, 4]);
}

#[test]
fn emitted_loop_rethrows_first_input_error_not_first_completed_error() {
    let items = vec![(7, 8), (91, 4), (92, 0)];
    assert_eq!(run(sequential(items.clone())), Err(91));
    assert_eq!(run(emitted(items)), Err(91));
    assert_eq!(COMPLETED.with(|log| log.borrow().clone()), [91, 92, 7]);
}
