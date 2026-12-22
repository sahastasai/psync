//! The walkthrough of `book/src/safety/check.md`: `refresh` writes the file `load` reads.

use psync::graph;
use std::io;

async fn refresh() -> io::Result<()> { std::fs::write("cache.json", b"{}") }
async fn load() -> io::Result<String> { std::fs::read_to_string("cache.json") }
async fn motd() -> io::Result<String> { std::fs::read_to_string("motd.txt") }

#[graph(calls = read, explain)]
pub async fn start() -> io::Result<(String, String)> {
    refresh().await?;
    let cache = load().await?;
    let banner = motd().await?;
    Ok((cache, banner))
}
