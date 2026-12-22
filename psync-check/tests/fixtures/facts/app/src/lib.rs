//! Exercises 1 and 2 of `book/src/safety/facts.md`: names that sound like writes, bodies that read.

use psync::graph;
use std::io;

pub struct Db;

impl Db {
    pub async fn create_view(&self, name: &str) -> io::Result<String> {
        std::fs::read_to_string(format!("{name}.sql"))
    }
    pub async fn get_totals(&self, name: &str) -> io::Result<String> {
        std::fs::read_to_string(format!("{name}.csv"))
    }
}

#[graph(explain)]
pub async fn report(db: &Db) -> io::Result<(String, String)> {
    let view = db.create_view("sales").await?;
    let totals = db.get_totals("sales").await?;
    Ok((view, totals))
}
