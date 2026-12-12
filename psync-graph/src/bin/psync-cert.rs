//! `psync-cert --validated RECORD... [--facts FACTS]... [--expect-unsafe PREFIX]... [--index FILE]
//! [--table FILE] FILE... > Certs.lean`: certificates for every `#[psync::graph]` function in the given files, as a Lean
//! module that `verify/Cert.lean`'s checker verifies.
//!
//! Only for regions `cargo psync check` validated (P5): whose compiled code, recovered from MIR,
//! runs the plan the macro embedded, as `validated.tsv` records it (`scripts/cert-facts.sh` writes
//! `verify/validated.tsv`). A region with no record of its plan, from the tokens alone, gets no
//! certificate, and psync-cert exits with status 1.
//!
//! The schedule is the one the macro builds from the function's tokens, as `cargo build` does.
//! The places are those tokens' places *and* what the compiler found the calls really do
//! (`--facts`, written by `cargo psync`; see `scripts/cert-facts.sh`): file and service effects of
//! callees, hidden state (`h/<static path>` for a `static` or `thread_local!`, `n/<x>/$state` for
//! a cell or lock behind the reference `x`, `h` for any), and panics. A certificate therefore
//! lists every place its statements touch that the compiler could see, and Lean decides whether
//! psync's schedule is still safe with them.
//!
//! State measured on purpose (`#[psync::observed]`, `observe(..)`) is listed and then hidden
//! (`Cert.hiding`): the theorem is that the schedule is equivalent on everything else, and a
//! second theorem shows whether it differs with the observed state counted. A schedule that is
//! unsafe with its places exits with status 1, unless its file starts with an `--expect-unsafe`
//! prefix (the driver fixture plants such schedules on purpose): then the module proves
//! `check cN = false`.
//!
//! It also lists each rewritten region and prefetched loop as certified (P1) or not, and why
//! (`--table FILE`, one tab-separated row each; see `psync_graph::cert`).
//!
//! For each region psync makes concurrent, it writes the certificate (each statement's places, and
//! the levels of chains psync chose) and a theorem `check cert = true`, proved by `decide`. If
//! Lean accepts the module, `check_sound` applies to every one of those schedules: each concurrent
//! execution equals the statements run in program order, given that the places describe the
//! statements. Place segments are interned to numbers in order of appearance.
use psync_graph::cert::{Input, PLAN_RUN_REPO, Verdict, certify};

fn main() {
    let mut input = Input {
        plan_run: PLAN_RUN_REPO.into(),
        ..Input::default()
    };
    // `--index FILE`: each certificate's function and its statements' source lines (for a loop,
    // the lines and hoisted spans it runs ahead), so that other tools can find the statements in
    // compiled code (`scripts/charon/fixture2lean.py`, `scripts/charon/suite2lean.py`).
    let mut index_path: Option<String> = None;
    // `--table FILE`: one row per rewritten region and prefetched loop, certified or why not.
    let mut table_path: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--facts" => {
                let f = args.next().expect("--facts FILE");
                input.facts += &std::fs::read_to_string(&f).expect("read facts");
            }
            "--validated" => {
                let f = args.next().expect("--validated RECORD");
                input.validated += &std::fs::read_to_string(&f).expect("read validation record");
            }
            "--expect-unsafe" => input
                .expect_unsafe
                .push(args.next().expect("--expect-unsafe PREFIX")),
            "--index" => index_path = Some(args.next().expect("--index FILE")),
            "--table" => table_path = Some(args.next().expect("--table FILE")),
            _ => input.files.push(a),
        }
    }
    if input.files.is_empty() {
        eprintln!(
            "usage: psync-cert --validated RECORD... [--facts FACTS]... [--expect-unsafe PREFIX]... [--index FILE] [--table FILE] FILE... > Certs.lean"
        );
        std::process::exit(2);
    }
    let out = certify(&input);
    print!("{}", out.lean);
    if let Some(path) = index_path {
        let json = serde_json::to_string_pretty(&out.index).expect("index as JSON");
        std::fs::write(&path, json + "\n").expect("write the index");
    }
    if let Some(path) = table_path {
        let mut text = String::new();
        for row in &out.rows {
            let verdict = match &row.verdict {
                Verdict::Safe => "certified: safe".to_string(),
                Verdict::SafeButObserved => "certified: safe but for observed state".to_string(),
                Verdict::Unsafe => "unsafe: check = false".to_string(),
                Verdict::NotCertified(why) => format!("not certified: {why}"),
            };
            text += &format!(
                "{}\t{}\t{}\t{}\t{verdict}\n",
                row.file,
                row.function,
                row.what,
                row.id.as_deref().unwrap_or("-")
            );
        }
        std::fs::write(&path, text).expect("write the table");
    }
    eprintln!("{}", out.summary);
    if out.failed {
        std::process::exit(1);
    }
}
