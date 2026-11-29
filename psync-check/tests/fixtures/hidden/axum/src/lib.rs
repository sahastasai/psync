//! A stand-in for axum's `Router` and `routing`: the same paths and shapes, no server. The types
//! hold data, as axum's do, so their values flow through locals in MIR.

pub struct Router(Vec<String>);
pub struct MethodRouter(Vec<&'static str>);

impl Router {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Router(Vec::new())
    }
    pub fn route(mut self, path: &str, _method_router: MethodRouter) -> Self {
        self.0.push(path.to_string());
        self
    }
}

impl MethodRouter {
    pub fn post<H>(mut self, _handler: H) -> Self {
        self.0.push("POST");
        self
    }
}

pub mod routing {
    use super::MethodRouter;

    pub fn get<H>(_handler: H) -> MethodRouter {
        MethodRouter(vec!["GET"])
    }
}
