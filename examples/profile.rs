//! The guide's running example: `profile_page` from [Project: concurrency by hand], grown one
//! chapter at a time. Each guide chapter opens by running its part:
//!
//! ```sh
//! cargo run --example profile --no-default-features            # every chapter
//! cargo run --example profile --no-default-features -- loops   # one chapter
//! ```
//!
//! Every function exists twice: as written (`#[psync::graph(off)]`), and with `#[psync::graph]`.
//! The program runs both, prints how long each took and how many API calls it made, and checks
//! that they return the same value. The API is simulated: every call takes 100 ms.
//!
//! The runtime (`block_on`, `sleep_ms`) is the one from `examples/by_hand.rs`, plain `std`.
//!
//! [Project: concurrency by hand]: https://psync.sahasta.com/by-hand.html
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------
// The runtime, from `examples/by_hand.rs`.
// ---------------------------------------------------------------------------------------------

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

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
// The API: chapter 2's, plus a counter of calls, a missing user, a visit log and a search.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub struct User {
    pub name: String,
    pub avatar_url: String,
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub user: User,
    pub posts: Vec<String>,
    pub avatar: Vec<u8>,
    pub friends: Vec<u64>,
}

pub type Error = String;

/// A remote API. Every call takes 100 ms and is counted.
#[derive(Default)]
pub struct Api {
    calls: AtomicUsize,
    /// Another service, which records page visits.
    pub visits: Visits,
}

/// A visit log: another remote service. Its calls are counted with the API's.
#[derive(Default)]
pub struct Visits {
    calls: AtomicUsize,
}

impl Visits {
    /// Records that someone looked at `id`'s page: a write.
    pub async fn write_visit(&self, id: u64) -> Result<(), Error> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        sleep_ms(100).await;
        let _ = id;
        Ok(())
    }
}

impl Api {
    async fn call(&self) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        sleep_ms(100).await;
    }
    /// User 0 does not exist.
    pub async fn user(&self, id: u64) -> Result<User, Error> {
        self.call().await;
        if id == 0 {
            return Err("no user 0".into());
        }
        Ok(User {
            name: format!("user{id}"),
            avatar_url: format!("/avatars/{id}.png"),
        })
    }
    pub async fn posts(&self, id: u64) -> Result<Vec<String>, Error> {
        self.call().await;
        Ok(vec![format!("post by {id}")])
    }
    pub async fn avatar(&self, url: &str) -> Result<Vec<u8>, Error> {
        self.call().await;
        Ok(url.as_bytes().to_vec())
    }
    pub async fn friends(&self, id: u64) -> Result<Vec<u64>, Error> {
        self.call().await;
        Ok(vec![id + 1, id + 2, id + 3, id + 4])
    }
    /// A search, sent as an HTTP `POST` because the query is large. It only reads.
    pub async fn post_search(&self, query: &str) -> Result<Vec<String>, Error> {
        self.call().await;
        Ok(vec![format!("a post about {query}")])
    }
}

// ---------------------------------------------------------------------------------------------
// Basic concepts, Early exits, Comparing builds: chapter 2's function.
// ---------------------------------------------------------------------------------------------

#[psync::graph(off)]
pub async fn profile_page_as_written(api: &Api, user_id: u64) -> Result<Page, Error> {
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

// ---------------------------------------------------------------------------------------------
// Loops: a name for every friend.
// ---------------------------------------------------------------------------------------------

#[psync::graph(off)]
pub async fn friend_names_as_written(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let friends = api.friends(user_id).await?;
    let mut names = Vec::new();
    for id in friends {
        let friend = api.user(id).await?;
        names.push(friend.name);
    }
    Ok(names)
}

#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn friend_names(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let friends = api.friends(user_id).await?;
    let mut names = Vec::new();
    for id in friends {
        let friend = api.user(id).await?;
        names.push(friend.name);
    }
    Ok(names)
}

// ---------------------------------------------------------------------------------------------
// Hints: record the visit, in another service. It is a write after a `?`, so it waits for the
// `?`, unless you say it may run anyway.
// ---------------------------------------------------------------------------------------------

#[psync::graph(off)]
pub async fn visit_as_written(
    api: &Api,
    visits: &Visits,
    user_id: u64,
) -> Result<Vec<String>, Error> {
    let user = api.user(user_id).await?;
    visits.write_visit(user_id).await?;
    let posts = api.posts(user_id).await?;
    Ok(posts
        .into_iter()
        .map(|p| format!("{}: {p}", user.name))
        .collect())
}

#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn visit(api: &Api, visits: &Visits, user_id: u64) -> Result<Vec<String>, Error> {
    let user = api.user(user_id).await?;
    visits.write_visit(user_id).await?;
    let posts = api.posts(user_id).await?;
    Ok(posts
        .into_iter()
        .map(|p| format!("{}: {p}", user.name))
        .collect())
}

#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn visit_speculated(
    api: &Api,
    visits: &Visits,
    user_id: u64,
) -> Result<Vec<String>, Error> {
    let user = api.user(user_id).await?;
    #[psync::speculate]
    visits.write_visit(user_id).await?;
    let posts = api.posts(user_id).await?;
    Ok(posts
        .into_iter()
        .map(|p| format!("{}: {p}", user.name))
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Resource specs: a search sent as a POST only reads.
// ---------------------------------------------------------------------------------------------

#[psync::graph(off)]
pub async fn related_as_written(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let posts = api.posts(user_id).await?;
    let related = api.post_search("rust").await?;
    Ok(posts.into_iter().chain(related).collect())
}

#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn related_guessed(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let posts = api.posts(user_id).await?;
    let related = api.post_search("rust").await?;
    Ok(posts.into_iter().chain(related).collect())
}

#[psync::graph(effects(read(user, posts, avatar, friends)))]
pub async fn related(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let posts = api.posts(user_id).await?;
    #[psync::spec(read)]
    let related = api.post_search("rust").await?;
    Ok(posts.into_iter().chain(related).collect())
}

// ---------------------------------------------------------------------------------------------
// The runner.
// ---------------------------------------------------------------------------------------------

/// Runs `future` on a fresh API, and prints its time and number of calls.
fn run<T>(name: &str, make: impl AsyncFnOnce(&Api) -> T) -> T {
    let api = Api::default();
    let start = Instant::now();
    let value = block_on(make(&api));
    let ms = start.elapsed().as_millis();
    let calls = api.calls.load(Ordering::Relaxed) + api.visits.calls.load(Ordering::Relaxed);
    println!("  {name:<26} {ms:>4} ms  {calls} calls");
    value
}

fn same<T: PartialEq + std::fmt::Debug>(a: T, b: T) {
    assert_eq!(a, b, "the two builds must return the same value");
}

fn main() {
    let chapter = std::env::args().nth(1);
    let wants = |name: &str| chapter.as_deref().is_none_or(|c| c == name);
    if wants("concepts") {
        println!("concepts: profile_page(7)");
        let a = run("as written", async |api| {
            profile_page_as_written(api, 7).await
        });
        let b = run("psync", async |api| profile_page(api, 7).await);
        same(a, b);
    }
    if wants("exits") {
        println!("exits: profile_page(0), a user that does not exist");
        let a = run("as written", async |api| {
            profile_page_as_written(api, 0).await
        });
        let b = run("psync", async |api| profile_page(api, 0).await);
        println!("  both return {b:?}");
        same(a, b);
    }
    if wants("loops") {
        println!("loops: friend_names(7), four friends");
        let a = run("as written", async |api| {
            friend_names_as_written(api, 7).await
        });
        let b = run("psync", async |api| friend_names(api, 7).await);
        same(a, b);
    }
    if wants("hints") {
        println!("hints: visit(7), a write after a `?`");
        let a = run("as written", async |api| {
            visit_as_written(api, &api.visits, 7).await
        });
        let b = run("psync", async |api| visit(api, &api.visits, 7).await);
        let c = run("psync, #[psync::speculate]", async |api| {
            visit_speculated(api, &api.visits, 7).await
        });
        same(&a, &b);
        same(a, c);
    }
    if wants("specs") {
        println!("specs: related(7), a search sent as a POST");
        let a = run("as written", async |api| related_as_written(api, 7).await);
        let b = run("psync, name guessed", async |api| {
            related_guessed(api, 7).await
        });
        let c = run("psync, #[psync::spec(read)]", async |api| {
            related(api, 7).await
        });
        same(&a, &b);
        same(a, c);
    }
    println!("as written and psync return the same values");
}
