//! A path dependency outside the workspace: the user's code, not a library.

pub fn wrap(s: &str) -> String {
    format!("[{s}]")
}
