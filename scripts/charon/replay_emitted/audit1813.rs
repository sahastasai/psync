//! Independently checks retained observations, including rejection of corrupt receipts.
use std::{env, fs, path::Path};

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap()
}
fn verdict(log: &str, code: i32, diagnostic: &str) -> bool {
    !log.contains("[Prusti: internal error]")
        && !log.contains("[Prusti: invalid specification]")
        && if diagnostic.is_empty() {
            code == 0 && !log.contains("[Prusti: verification error]")
        } else {
            code == 101 && log.contains("[Prusti: verification error]") && log.contains(diagnostic)
        }
}
fn main() {
    let args: Vec<_> = env::args().collect();
    assert_eq!(args.len(), 2, "usage: audit1813 EVIDENCE_RUN");
    let root = Path::new(&args[1]);
    let cases = [
        ("identity", 0, "", "    let _ = value;", true),
        (
            "identity_negation",
            101,
            "the asserted expression might not hold",
            "    prusti_assert!(out.len() < entry);",
            true,
        ),
        (
            "push_return",
            101,
            "postcondition might not hold",
            "    out.push(value);",
            true,
        ),
        (
            "push_bound",
            101,
            "postcondition might not hold",
            "#[requires(out.len() < usize::MAX)]",
            true,
        ),
        (
            "push_snapshot",
            101,
            "the asserted expression might not hold",
            "    prusti_assert!(out.len() >= entry);",
            false,
        ),
        (
            "identity_snapshot",
            0,
            "",
            "    prusti_assert!(out.len() >= entry);",
            false,
        ),
        (
            "reset",
            101,
            "postcondition might not hold",
            "    out = Vec::new();",
            true,
        ),
    ];
    let summary = read(root, "summary.tsv");
    assert_eq!(summary.lines().count(), 8);
    let mut mutations = 0;
    for (name, expected, diagnostic, source_marker, post) in cases {
        let code: i32 = read(root, &format!("{name}.prusti.exit"))
            .trim()
            .parse()
            .unwrap();
        assert_eq!(code, expected, "{name}");
        let log = read(root, &format!("{name}.prusti.log"));
        assert!(log.contains(&format!("Checking vec1813_{name}")));
        assert!(verdict(&log, code, diagnostic), "{name}");
        for bad in [
            format!("{log}\n[Prusti: internal error]"),
            format!("{log}\n[Prusti: invalid specification]"),
        ] {
            assert!(!verdict(&bad, code, diagnostic));
            mutations += 1;
        }
        assert!(!verdict(&log, if code == 0 { 101 } else { 0 }, diagnostic));
        mutations += 1;
        if !diagnostic.is_empty() {
            assert!(!verdict(
                &log.replace(diagnostic, "wrong obligation"),
                code,
                diagnostic
            ));
            mutations += 1;
        }
        let native: i32 = read(root, &format!("{name}.native.exit"))
            .trim()
            .parse()
            .unwrap();
        let nlog = read(root, &format!("{name}.native.log"));
        assert_eq!(native, if name == "reset" { 101 } else { 0 });
        assert!(nlog.contains(if name == "reset" {
            "length decreased"
        } else {
            "test result: ok. 1 passed"
        }));
        let source = read(root, &format!("fixtures/{name}/src/lib.rs"));
        let function = source.split("#[cfg(test)]").next().unwrap();
        assert!(function.contains(source_marker));
        assert!(function.contains("pub fn f(mut out: Vec<u32>, value: u32) -> Vec<u32>"));
        assert_eq!(
            function.contains("#[ensures(result.len() >= old(out.len()))]"),
            post
        );
        assert!(!function.contains("#[trusted]") && !function.contains("prusti_assume!"));
        assert!(source.contains("for initial in [vec![44], vec![], vec![44, 45, 46]]"));
        assert!(source.contains("for value in [0, 1, u32::MAX]"));
        assert!(source.contains("assert_eq!(out, expected)"));
        let row = summary
            .lines()
            .find(|s| s.starts_with(&format!("{name}\t")))
            .unwrap();
        assert!(row.starts_with(&format!("{name}\t{native}\t{code}\t")));
        println!("AUDIT {name}: source/native/exact formal obligation OK");
    }
    let program = read(root, "push_return-viper/viper_program/program-check.vpr");
    let method = "m_alloc$col$$col$vec$col$$col$Vec$col$$col$$lt$T$com$$sp$A$gt$$col$$col$push";
    assert!(
        program.contains(&format!("  {method}(")),
        "actual call absent"
    );
    let contract = program
        .split(&format!("method {method}("))
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    assert_eq!(contract.matches("  ensures ").count(), 2);
    assert!(contract.contains("acc(p_0_Tuple") && contract.contains("acc(p_Param(old("));
    assert!(
        !contract.contains("$len(")
            && !contract.contains("mir_binop_Ge")
            && !contract.contains("{")
    );
    println!(
        "AUDIT actual push call: bodyless permission/inhabitedness contract, no length relation"
    );
    println!("AUDIT seven fixtures and {mutations} corrupted receipt controls pass");
}
