//! Where a chain first exits (P5). `cargo psync check` derives each chain's EXITS and EXIT_AT from
//! where the compiled code replays its exits. Elsewhere in the fixture, a chain that exits almost
//! always exits at its first statement. Here the first exit is the chain's *second* statement on
//! purpose, so that a marker claiming the first statement is caught.
//!
//! This file is certified last, so its certificates do not renumber the others.

fn peek(path: &str) -> std::io::Result<()> {
    std::fs::read_to_string(path).map(drop)
}

/// Safe: two reads, each followed by its own `?`. The chain `r1 = ...; r1?` first exits at its
/// second statement.
#[psync::graph(calls = read)]
pub fn peek_both() -> std::io::Result<()> {
    #[psync::par]
    let r1 = peek("c.json");
    r1?;
    #[psync::par]
    let r2 = peek("d.json");
    r2?;
    Ok(())
}
