//! The macro's schedule compiles when one binding borrows another made just before it. Found in
//! mise's native cargo-binstall backend: `let request_options = tv.request.options();` then
//! `let opts = CargoOptions::new(&request_options);`. Fused into one chain in a join, both were
//! handed back from the chain's block together, the borrow with the value (E0515). That this file
//! compiles is the test; the run checks the result is the sequential one.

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

struct Request {
    opts: String,
}

impl Request {
    fn options(&self) -> String {
        self.opts.clone()
    }
}

struct ToolVersion {
    version: String,
    request: Request,
}

struct CargoOptions<'a>(&'a str);

impl<'a> CargoOptions<'a> {
    fn new(o: &'a str) -> Self {
        CargoOptions(o)
    }
    fn crate_arg(&self) -> Option<String> {
        (!self.0.is_empty()).then(|| self.0.to_string())
    }
    fn bin(&self) -> &'a str {
        self.0
    }
}

async fn fetch(name: &str, version: &str) -> Result<usize, String> {
    Ok(name.len() + version.len())
}

#[psync::graph(effects(read(fetch)))]
async fn install(tv: &ToolVersion, tool_name: &str) -> Result<usize, String> {
    let request_options = tv.request.options();
    let opts = CargoOptions::new(&request_options);
    let version = tv.version.as_str();
    let crate_name = opts.crate_arg().unwrap_or_else(|| tool_name.to_string());
    let package = fetch(&crate_name, version).await?;
    let manifest = fetch(tool_name, version).await?;
    Ok(package + manifest + opts.bin().len())
}

#[test]
fn a_borrowed_binding_compiles_and_runs_in_order() {
    let tv = ToolVersion {
        version: "14".into(),
        request: Request {
            opts: "ripgrep".into(),
        },
    };
    assert_eq!(block_on(install(&tv, "rg")), Ok(7 + 2 + 2 + 2 + 7));
}
