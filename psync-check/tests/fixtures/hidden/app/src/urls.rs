//! A gate on two URLs (P5): `cargo psync check` must find the comparison the macro makes of the
//! two requests' URLs, so that `urls_overlap` gates are exercised, not only covered by the rule.
//!
//! This file is certified last, so its certificates do not renumber the others.

/// An HTTP method, named as `reqwest` and `http` name it.
#[allow(clippy::upper_case_acronyms)]
pub enum Method {
    GET,
    PUT,
}

/// A client whose requests only wait, then answer with their URL.
pub struct Client;

/// A request to one URL.
pub struct Request<'a>(&'a str);

impl Client {
    pub fn request<'a>(&self, _method: Method, url: &'a str) -> Request<'a> {
        Request(url)
    }
}

impl Request<'_> {
    pub async fn send(self) -> Result<String, ()> {
        super::ready().await;
        Ok(self.0.to_string())
    }
}

/// Safe if `a` and `b` are different resources: the PUT runs early only when the two URLs do
/// not overlap, which the gate compares at run time.
#[psync::graph(calls = read)]
pub async fn get_then_put(client: &Client, a: &str, b: &str) -> Result<String, ()> {
    let old = client.request(Method::GET, a).send().await?;
    #[psync::speculate]
    client.request(Method::PUT, b).send().await?;
    Ok(old)
}
