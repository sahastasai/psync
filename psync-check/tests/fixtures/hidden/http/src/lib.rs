//! A stand-in for `http`'s `Request`: as in `http`, `Request::get(uri)` is
//! `Request::builder().method(Method::GET).uri(uri)`.

/// An HTTP method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Method(&'static str);

impl Method {
    pub const GET: Method = Method("GET");
    pub const POST: Method = Method("POST");
    pub fn as_str(&self) -> &'static str {
        self.0
    }
}

/// A request: its method, its URI and its body.
pub struct Request<T> {
    method: Method,
    uri: String,
    body: T,
}

impl Request<()> {
    pub fn builder() -> request::Builder {
        request::Builder::new()
    }
    pub fn get(uri: &str) -> request::Builder {
        request::Builder::new().method(Method::GET).uri(uri)
    }
    pub fn post(uri: &str) -> request::Builder {
        request::Builder::new().method(Method::POST).uri(uri)
    }
}

impl<T> Request<T> {
    pub fn method(&self) -> &Method {
        &self.method
    }
    pub fn uri(&self) -> &str {
        &self.uri
    }
    pub fn body(&self) -> &T {
        &self.body
    }
}

pub mod request {
    use super::{Method, Request};

    /// Builds a request.
    pub struct Builder {
        method: Method,
        uri: String,
    }

    impl Builder {
        #[allow(clippy::new_without_default)]
        pub fn new() -> Self {
            Builder {
                method: Method::GET,
                uri: String::new(),
            }
        }
        pub fn method(mut self, method: Method) -> Self {
            self.method = method;
            self
        }
        pub fn uri(mut self, uri: &str) -> Self {
            self.uri = uri.to_string();
            self
        }
        pub fn body<T>(self, body: T) -> Request<T> {
            Request {
                method: self.method,
                uri: self.uri,
                body,
            }
        }
    }
}
