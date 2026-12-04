//! The book's chapter 2 project, "Concurrency by hand": one function made concurrent three ways.
//!
//! 1. As written: four awaits, one after another (about 400 ms).
//! 2. By hand: the awaits grouped into chains, the chains joined with a `poll_fn` (about 200 ms).
//! 3. With `#[psync::graph]`, which writes step 2 for you (about 200 ms).
//!
//! Everything here is plain `std`: a timer, an executor (`block_on`) and a join, each a few lines,
//! so you can see every moving part. Run it with
//! `cargo run --example by_hand --no-default-features --features std`.
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------
// Part 1: a tiny runtime. A future is a value you `poll`; `Pending` means "not yet, I will call
// the waker when it is worth polling me again".
// ---------------------------------------------------------------------------------------------

/// A waker that unparks the thread running `block_on`.
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs one future to completion on this thread: poll it, and sleep until a waker fires.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        thread::park();
    }
}

/// Simulated I/O: ready `ms` milliseconds after it is first polled. A helper thread sleeps and
/// then calls the waker, as a network driver would when the reply arrives.
async fn sleep_ms(ms: u64) {
    let mut deadline = None;
    poll_fn(|cx| {
        let at = *deadline.get_or_insert_with(|| {
            let waker = cx.waker().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(ms));
                waker.wake();
            });
            Instant::now() + Duration::from_millis(ms)
        });
        if Instant::now() >= at {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// Part 2: the program. A client for a remote API, each call taking 100 ms.
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
pub struct User {
    pub name: String,
    pub avatar_url: String,
}

#[derive(Debug)]
pub struct Page {
    pub user: User,
    pub posts: Vec<String>,
    pub avatar: Vec<u8>,
    pub friends: Vec<u64>,
}

pub type Error = String;

pub struct Api;

impl Api {
    pub async fn user(&self, id: u64) -> Result<User, Error> {
        sleep_ms(100).await;
        Ok(User {
            name: format!("user{id}"),
            avatar_url: format!("/avatars/{id}.png"),
        })
    }
    pub async fn posts(&self, id: u64) -> Result<Vec<String>, Error> {
        sleep_ms(100).await;
        Ok(vec![format!("post by {id}")])
    }
    pub async fn avatar(&self, url: &str) -> Result<Vec<u8>, Error> {
        sleep_ms(100).await;
        Ok(url.as_bytes().to_vec())
    }
    pub async fn friends(&self, id: u64) -> Result<Vec<u64>, Error> {
        sleep_ms(100).await;
        Ok(vec![id + 1, id + 2])
    }
}

/// Step 1: as written. Each await finishes before the next one starts.
#[psync::graph(off)]
pub async fn profile_page_sequential(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page {
        user,
        posts,
        avatar,
        friends,
    })
}

/// Step 2: by hand. `avatar` needs `user`, so they form one chain; `posts` and `friends` need
/// nothing, so each is a chain of its own. The join polls every unfinished chain until all three
/// are done, then the errors are raised in source order, as the sequential version would.
pub async fn profile_page_by_hand(api: &Api, user_id: u64) -> Result<Page, Error> {
    // The chains. An `async` block does nothing until it is polled.
    let chain0 = async {
        let user = api.user(user_id).await?;
        let avatar = api.avatar(&user.avatar_url).await?;
        Ok::<_, Error>((user, avatar))
    };
    let chain1 = async { api.posts(user_id).await };
    let chain2 = async { api.friends(user_id).await };

    // The join: poll each chain that has not finished, and keep its output when it does.
    let (mut f0, mut f1, mut f2) = (pin!(chain0), pin!(chain1), pin!(chain2));
    let (mut out0, mut out1, mut out2) = (None, None, None);
    poll_fn(|cx| {
        if out0.is_none()
            && let Poll::Ready(v) = f0.as_mut().poll(cx)
        {
            out0 = Some(v);
        }
        if out1.is_none()
            && let Poll::Ready(v) = f1.as_mut().poll(cx)
        {
            out1 = Some(v);
        }
        if out2.is_none()
            && let Poll::Ready(v) = f2.as_mut().poll(cx)
        {
            out2 = Some(v);
        }
        if out0.is_some() && out1.is_some() && out2.is_some() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;

    // Re-raise. `user`'s error is on the first line, so it wins over `posts`'s on the second.
    let (user, avatar) = out0.expect("joined")?;
    let posts = out1.expect("joined")?;
    let friends = out2.expect("joined")?;
    Ok(Page {
        user,
        posts,
        avatar,
        friends,
    })
}

/// Step 3: the same function as step 1, with the attribute. It generates step 2.
///
/// psync cannot know what our own `Api` methods do, and a call it cannot classify is an ordered
/// write to anything: without `effects(..)` the four calls would keep their order. Declaring
/// them reads is the same knowledge step 2 used when it grouped them by hand.
#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page {
        user,
        posts,
        avatar,
        friends,
    })
}

fn timed<T>(name: &str, future: impl Future<Output = T>) -> (T, u128) {
    let start = Instant::now();
    let value = block_on(future);
    let ms = start.elapsed().as_millis();
    println!("{name:<12} {ms:>4} ms");
    (value, ms)
}

fn main() {
    let api = Api;
    let (a, sequential) = timed("sequential", profile_page_sequential(&api, 7));
    let (b, _) = timed("by hand", profile_page_by_hand(&api, 7));
    let (c, psync) = timed("psync", profile_page(&api, 7));
    let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
    // Two round trips instead of four: well under three quarters of the sequential time.
    assert!(
        psync * 4 < sequential * 3,
        "psync took {psync} ms, sequential {sequential} ms"
    );
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    assert_eq!(format!("{a:?}"), format!("{c:?}"));
    println!("all three pages are equal");
}
