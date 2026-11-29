//! A stand-in for actix-web's `Resource`: the same path and shape, no server. It holds data, as
//! actix-web's does, so its value flows through locals in MIR.

pub struct Resource(String, String);

impl Resource {
    pub fn new(path: &str) -> Self {
        Resource(path.to_string(), String::new())
    }
    pub fn name(mut self, name: &str) -> Self {
        self.1 = name.to_string();
        self
    }
    pub fn to<H>(self, _handler: H) -> Self {
        self
    }
}
