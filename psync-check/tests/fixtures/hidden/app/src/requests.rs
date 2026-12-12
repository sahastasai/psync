//! HTTP requests built with `http`, as a client crate (kube's) builds them. The compiler's facts
//! decide each call by how its request is made (RFC 9110):
//! - `two_gets`: a literal `Request::get` is safe, a read of `HTTP`: the two requests overlap,
//!   and the certificate prints the RFC 9110 premise;
//! - `posted`: a POST set through the builder's `.method(..)` is an ordered write, whatever the
//!   caller's name says (`fetch_posted` reads, by its verb): kept in order;
//! - `chosen`: a method from a variable is not known to be safe: an ordered write, kept in order;
//! - `queued`: a GET handed to another task over a channel: what that task does is out of sight,
//!   so the send is an ordered write that may reach any external service: kept in order.

use http::{Method, Request};

/// A client that sends its requests itself.
pub struct Api;

impl Api {
    pub async fn get(&self, uri: &str) -> usize {
        let request = Request::get(uri).body(());
        request.uri().len()
    }
    pub async fn fetch_posted(&self, uri: &str) -> usize {
        let request = Request::builder().method(Method::POST).uri(uri).body(());
        request.uri().len()
    }
    pub async fn fetch_with(&self, method: Method, uri: &str) -> usize {
        let request = Request::builder().method(method).uri(uri).body(());
        request.method().as_str().len()
    }
}

/// A client that hands its requests to a task that sends them.
pub struct Queue(pub tokio::sync::mpsc::Sender<Request<()>>);

impl Queue {
    pub async fn fetch(&self, uri: &str) -> usize {
        let request = Request::get(uri).body(());
        let n = request.uri().len();
        let _ = self.0.send(request).await;
        n
    }
}

#[psync::graph]
pub async fn two_gets(api: &Api) -> usize {
    let a = api.get("/apis").await;
    let b = api.get("/api").await;
    a + b
}

#[psync::graph]
pub async fn posted(api: &Api) -> usize {
    let a = api.fetch_posted("/a").await;
    let b = api.fetch_posted("/b").await;
    a + b
}

#[psync::graph]
pub async fn chosen(api: &Api, first: Method, second: Method) -> usize {
    let a = api.fetch_with(first, "/a").await;
    let b = api.fetch_with(second, "/b").await;
    a + b
}

#[psync::graph]
pub async fn queued(queue: &Queue) -> usize {
    let a = queue.fetch("/apis").await;
    let b = queue.fetch("/api").await;
    a + b
}
