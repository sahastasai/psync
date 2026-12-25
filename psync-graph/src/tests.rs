/// The dependence edges of the function's first region, as `(from, to, why)`.
fn edges_of(mut f: syn::ItemFn) -> Vec<(usize, usize, String)> {
    transform_fn(&mut f, &Options::default()).regions[0]
        .edges
        .clone()
}

fn edge(edges: &[(usize, usize, String)], from: usize, to: usize) -> Option<&str> {
    edges
        .iter()
        .find(|(a, b, _)| (*a, *b) == (from, to))
        .map(|(.., why)| why.as_str())
}

// ANCHOR: rename_exercise
#[test]
fn a_rename_orders_reads_of_both_paths() {
    let f: ItemFn = syn::parse_quote! {
        async fn publish() -> std::io::Result<String> {
            tokio::fs::rename("draft.html", "site.html").await?;
            let page = tokio::fs::read_to_string("site.html").await?;
            let draft = tokio::fs::read_to_string("draft.html").await?;
            let other = tokio::fs::read_to_string("about.html").await?;
            Ok(page + &draft + &other)
        }
    };
    for options in [
        Options::default(),
        Options::parse(quote!(path_text)).unwrap(),
    ] {
        let owned_files = options.owned_files;
        let r = report(options, f.clone());
        let e = &r.regions[0].edges;
        assert!(
            edge(e, 0, 1).is_some_and(|why| why.contains("site.html")),
            "{e:?}"
        );
        assert!(
            edge(e, 0, 2).is_some_and(|why| why.contains("draft.html")),
            "{e:?}"
        );
        assert_eq!(edge(e, 0, 3).is_some(), owned_files, "{e:?}");
    }
}
// ANCHOR_END: rename_exercise

/// A format string's implicit arguments are reads: `println!("{n}")` waits for `n += 1`.
#[test]
fn a_format_capture_waits_for_the_write() {
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let mut n: u32 = 0;
            let a = api.get_a().await?;
            n += 1;
            let b = api.get_b().await?;
            println!("{n}");
            Ok(())
        }
    });
    assert_eq!(edge(&e, 2, 4), Some("writes `n`"), "{e:?}");
}

/// Width and precision parameters are reads too, also where nothing else orders the two
/// statements (`format!` writes no output). Mutant: the old scan read `v` and not `w`, and the
/// two statements overlapped.
#[test]
fn a_width_parameter_waits_for_the_write() {
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api, v: u32) -> Result<(), E> {
            let mut w = 0usize;
            let a = api.get_a().await?;
            w = a.len();
            let b = api.get_b().await?;
            let s = format!("{v:w$}");
            Ok(())
        }
    });
    assert_eq!(edge(&e, 2, 4), Some("writes `w`"), "{e:?}");
}

/// A value passed whole to a call may be moved: a borrow of it elsewhere keeps its order
/// (iggy's connectors runtime). Mutant: a move counted as a read, the two overlapped, and the
/// borrow checker rejected the generated code.
#[test]
fn a_move_waits_for_a_borrow() {
    let e = edges_of(syn::parse_quote! {
        async fn run(api: &Api) -> Result<(), E> {
            let config_path = std::env::var("X").unwrap_or_else(|_| String::new());
            println!("loading configuration from: {config_path}...");
            let config = Provider::config_provider(config_path).load_config().await.expect("x");
            let s = api.get_s().await?;
            Ok(())
        }
    });
    assert_eq!(edge(&e, 1, 2), Some("moves `config_path`"), "{e:?}");
    // Two moves (or copies) of one value need no order between them.
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api, id: u64) -> Result<(), E> {
            let a = api.get_a(id).await?;
            let b = api.get_b(id).await?;
            Ok(())
        }
    });
    assert!(e.is_empty(), "{e:?}");
}

/// A call inside a macro's arguments has its effect: `format!` reading a file waits for the
/// write of that file, and so does a `vec!` element. Mutant: macro arguments were not looked
/// at, and both overlapped.
#[test]
fn calls_in_macro_arguments_have_their_effects() {
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let w = tokio::fs::write("a", "x").await?;
            let a = api.get_a().await?;
            let s = format!("{}", std::fs::read_to_string("a").unwrap());
            let b = api.get_b().await?;
            Ok(())
        }
    });
    assert!(
        edge(&e, 0, 2).is_some_and(|why| why.starts_with("write file")),
        "{e:?}"
    );
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let a = api.get_a(vec![std::fs::remove_file("a")]).await?;
            let b = api.get_b(std::fs::read("a")).await?;
            Ok(())
        }
    });
    assert!(
        edge(&e, 0, 1).is_some_and(|why| why.contains("remove_file")),
        "{e:?}"
    );
}

/// With the compiler's facts, two writes through two API types of external resources stay in
/// order (they may reach one server: loco's `check_db` through sea_orm and `check_queue`
/// through sqlx); a write of standard output does not order against them; and a library's
/// opacity marker orders nothing (DataFusion's `refresh`: `library:futures_util` against
/// `self.factory`). Mutant: the old rule, two typed services alias only if equal, overlaps
/// the two checks.
#[cfg(feature = "cli")]
#[test]
fn typed_services_with_facts_order_by_class() {
    let edges = |first: &str, first_fact: &str, second: &str, second_fact: &str| {
        let src = format!(
            "async fn f(db: &Db, q: &Queue) -> Result<(), E> {{\n    let a = {first};\n    \
                 let b = {second};\n    Ok(())\n}}"
        );
        let f: syn::ItemFn = syn::parse_str(&src).unwrap();
        let text =
            format!("t.rs:2:13\t{first_fact}\nt.rs:3:13\tcheck_queue\t0\t0\t{second_fact}\n");
        crate::facts::use_facts(Some((crate::facts::FactTable::parse(&text), "t.rs".into())));
        let e = edges_of(f);
        crate::facts::use_facts(None);
        e
    };
    let (db, queue) = ("check_db(db).await", "check_queue(q).await");
    let db_fact = "check_db\t0\t0\tsvc:<sea_orm::DatabaseConnection as ConnectionTrait>\x1fw\x1f";
    let e = edges(
        db,
        db_fact,
        queue,
        "svc:sqlx::query::Query::<'q, DB, A>\x1fw\x1f",
    );
    assert!(edge(&e, 0, 1).is_some_and(|w| w.contains("sqlx")), "{e:?}");
    let e = edges(db, db_fact, queue, "output\x1fw\x1f");
    assert!(edge(&e, 0, 1).is_none(), "{e:?}");
    // `load`'s fact is only the marker; `self.factory.create` writes by its verb.
    let marker = "load\t0\t0\tsvc:library:futures_util\x1fr\x1f";
    let factory = r#"self.factory.create("t").await"#;
    let e = edges("load(db).await", marker, factory, "");
    assert!(edge(&e, 0, 1).is_none(), "{e:?}");
}

/// An unknown macro given only literals takes the compiler's fact for its invocation (what
/// its expansion's calls do): `note!` writes `log.txt`, so it orders a read of `log.txt` and
/// not a read of a service. An opaque fact, or an argument that is not a literal, keeps it an
/// unknown write. Mutant: without the fact, every case is "its arguments are not seen".
#[cfg(feature = "cli")]
#[test]
fn an_unknown_macro_takes_the_compilers_fact() {
    // `note!` is at line 3, column 5.
    let edges_with = |second: &str, arg: &str, opaque: u8, panics: u8, effects: &str| {
        let src = format!(
            "async fn f(api: &Api) -> Result<(), E> {{\n    let a = api.get_a().await?;\n    \
                 note!({arg});\n    {second}\n    Ok(())\n}}"
        );
        let f: syn::ItemFn = syn::parse_str(&src).unwrap();
        let text = format!("t.rs:3:5\tnote!\t{panics}\t{opaque}\t{effects}\n");
        crate::facts::use_facts(Some((crate::facts::FactTable::parse(&text), "t.rs".into())));
        let e = edges_of(f);
        crate::facts::use_facts(None);
        e
    };
    let edges = |second: &str, arg: &str, opaque: u8| {
        edges_with(second, arg, opaque, 0, "fs\x1fw\x1flog.txt")
    };
    let service = "let b = api.get_b().await?;";
    let file = r#"let b = tokio::fs::read_to_string("log.txt").await?;"#;
    let unseen = |why: Option<&str>| why.is_some_and(|w| w.contains("its arguments are not seen"));
    let e = edges(service, r#""hello {a}""#, 0);
    assert!(edge(&e, 1, 2).is_none(), "{e:?}");
    let e = edges(file, r#""hello {a}""#, 0);
    assert!(
        edge(&e, 1, 2).is_some_and(|w| w.contains("log.txt")),
        "{e:?}"
    );
    // The format string reads `a`.
    assert!(edge(&e, 0, 1).is_some(), "{e:?}");
    assert!(unseen(edge(&edges(service, r#""hello""#, 1), 1, 2)));
    assert!(unseen(edge(&edges(service, "a", 0), 1, 2)));
    // An expansion that may panic is an exit: a write after it waits for it. Mutant: the
    // fact's panic dropped, and the write ran beside the macro.
    let write = r#"tokio::fs::write("out.txt", "x").await?;"#;
    let e = edges_with(write, r#""hello""#, 0, 0, "");
    assert!(edge(&e, 1, 2).is_none(), "{e:?}");
    let e = edges_with(write, r#""hello""#, 0, 1, "");
    assert!(edge(&e, 1, 2).is_some_and(|w| w.contains("exit")), "{e:?}");
}

/// A macro psync does not know may do anything: it keeps its order. Mutant: unknown macros
/// had no effect, and `my_effect!` overlapped the calls after it.
#[test]
fn an_unknown_macro_keeps_its_order() {
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let a = api.get_a().await?;
            my_effect!(a);
            let b = api.get_b().await?;
            Ok(())
        }
    });
    assert!(
        edge(&e, 1, 2).is_some_and(|why| why.contains("my_effect!: its arguments are not seen")),
        "{e:?}"
    );
    // A known macro whose arguments do not parse is the same.
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let a = api.get_a().await?;
            info!(a b c);
            let b = api.get_b().await?;
            Ok(())
        }
    });
    assert!(edge(&e, 1, 2).is_some(), "{e:?}");
    // Log's and tracing's keys and sigils are stripped, and the values read.
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let a = api.get_a().await?;
            tracing::info!(target: "t", user = %a.name, ?a, "got {}", a.id);
            let b = api.get_b().await?;
            Ok(())
        }
    });
    assert!(edge(&e, 1, 2).is_none(), "{e:?}");
}

/// The code carries the plan it was generated from, and names each statement of the region
/// where it runs, for `cargo psync check` to compare the two.
#[test]
fn generated_code_embeds_its_plan_and_names_its_statements() {
    let mut f: syn::ItemFn = syn::parse_quote! {
        async fn f(api: &Api) -> Result<(), E> {
            let x = api.get_a().await?;
            let y = api.get_b().await?;
            let z = api.get_c(&x).await?;
            Ok(())
        }
    };
    transform_fn(&mut f, &Options::default());
    let code = quote::ToTokens::to_token_stream(&f).to_string();
    // One level: `x` then `z` in one chain, `y` in another.
    assert!(
        code.contains(r#"const __PSYNC_PLAN_1 : & str = "0,2|1 gates " ;"#),
        "{code}"
    );
    // Each statement is named once, inside the job that runs it, in the chain's order.
    let marks: Vec<&str> = code
        .match_indices("stmt_at :: < 1 , ")
        .map(|(i, m)| &code[i + m.len()..i + m.len() + 1])
        .collect();
    assert_eq!(marks, ["0", "2", "1"], "{code}");
}
/// The certificate is never more lenient than psync: every edge psync draws is a conflict
/// between the two nodes' places, so `verify/Cert.lean` can only reject what psync accepted,
/// not accept what psync would not. Checked over every annotated function of the graph
/// tests, the driver fixture and `graph_suite`.
/// Synchronous code (Phase II): a blocking call is classified by its verb as an awaited one is,
/// so a delete and a get of one name keep their order; a receiver bound inside a statement is
/// that statement's own, so two downloads over their own sockets do not conflict.
#[test]
fn synchronous_calls_have_effects() {
    let r = report(
        Options::default(),
        syn::parse_quote! {
            fn recreate(client: &Client, name: &str) -> Result<u32, E> {
                #[psync::par]
                client.delete(name)?;
                #[psync::par]
                let v = client.get(name)?;
                Ok(v)
            }
        },
    );
    assert!(
        edges(&r).iter().any(|e| e.contains("delete")),
        "{:?}",
        edges(&r)
    );
    assert!(!r.regions[0].changed);
    let r = report(
        Options::default(),
        syn::parse_quote! {
            fn two(addr: Addr) -> std::io::Result<usize> {
                let a = { let mut s = TcpStream::connect(addr)?; s.read_to_end(&mut v1)? };
                let b = { let mut s = TcpStream::connect(addr)?; s.read_to_end(&mut v2)? };
                Ok(a + b)
            }
        },
    );
    assert!(edges(&r).is_empty(), "{:?}", edges(&r));
    assert!(r.regions[0].changed);
}

/// Every option in `OPTIONS` parses from its example, and an unknown one is refused with a
/// message that lists them all.
#[test]
fn every_listed_option_parses() {
    for (name, _, _, example) in super::OPTIONS {
        let attr: proc_macro2::TokenStream = example.parse().expect("tokens");
        if let Err(e) = Options::parse(attr) {
            panic!("`{name}` ({example}): {e}");
        }
    }
    let e = Options::parse(quote::quote!(nonsense)).expect_err("refused");
    for (_, _, shown, _) in super::OPTIONS {
        assert!(e.to_string().contains(&format!("`{shown}`")), "{e}");
    }
}

/// rustic's `diff`: `let path2 = path2.unwrap_or(path1);` sits between the two lookups and feeds
/// the second. `unwrap_or` was unclassified, so the statement was its own chain and delayed
/// the second lookup by a level; with pure arguments it is pure.
#[test]
fn cheap_statements_do_not_delay_waits() {
    let mut f: ItemFn = syn::parse_quote! {
        fn diff(repo: &Repo, path1: Option<&str>, path2: Option<&str>) -> Result<()> {
            let snaps = repo.get_snapshots(&[1, 2])?;
            let snap1 = &snaps[0];
            let snap2 = &snaps[1];
            let path1 = path1.unwrap_or("");
            let path2 = path2.unwrap_or(path1);
            info!("{path1} {path2}");
            #[psync::par]
            let node1 = repo.node(snap1, path1)?;
            #[psync::par]
            let node2 = repo.node(snap2, path2)?;
            show(node1, node2)
        }
    };
    // `repo.node` has no verb: the function says its calls read.
    let report = transform_fn(&mut f, &Options::parse(quote!(calls = read)).unwrap());
    let r = &report.regions[0];
    let level_of = |name: &str| {
        let n = r
            .nodes
            .iter()
            .position(|n| n.label.starts_with(name))
            .unwrap();
        let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
        r.levels.iter().position(|l| l.contains(&c)).unwrap()
    };
    assert_eq!(level_of("node1"), level_of("node2"), "{:?}", r.levels);
}

/// tauri-bundler's `prepare_tools`: three cached downloads, with path joins and a choice
/// between two string literals in between. Those bindings are pure, and a node whose edges all
/// come from one chain joins that chain, so the three downloads start together.
#[test]
fn path_joins_and_pure_ifs_do_not_delay_downloads() {
    let mut f: ItemFn = syn::parse_quote! {
        fn prepare_tools(tools_path: &Path, arch: &str) -> Result<PathBuf> {
            let apprun = tools_path.join(format!("AppRun-{arch}"));
            #[psync::par]
            #[psync::independent]
            if !apprun.exists() {
                let data = download("apprun")?;
                write_and_make_executable(&apprun, &data)?;
            }
            let linuxdeploy_arch = if arch == "i686" { "i386" } else { arch };
            let linuxdeploy = tools_path.join(format!("linuxdeploy-{linuxdeploy_arch}"));
            #[psync::par]
            #[psync::independent]
            #[psync::speculate]
            if !linuxdeploy.exists() {
                let data = download(&format!("linuxdeploy-{linuxdeploy_arch}"))?;
                write_and_make_executable(&linuxdeploy, &data)?;
            }
            Ok(linuxdeploy)
        }
    };
    let report = transform_fn(&mut f, &Options::default());
    let r = &report.regions[0];
    let downloads: Vec<usize> = (0..r.nodes.len())
        .filter(|&n| r.nodes[n].label.contains("psync :: par"))
        .map(|n| {
            let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
            r.levels.iter().position(|l| l.contains(&c)).unwrap()
        })
        .collect();
    assert_eq!(downloads, [0, 0], "{:?}", r.levels);
}

/// `p.exists()` reads the file system at `p`: in synchronous code it must not overlap a write
/// to `p` (it was a read of a service named `p`, which no file write conflicts with).
#[test]
fn path_exists_reads_the_file_system() {
    let mut f: ItemFn = syn::parse_quote! {
        fn f(p: &Path) -> std::io::Result<bool> {
            #[psync::par]
            let there = p.exists();
            #[psync::par]
            std::fs::write(p, "x")?;
            Ok(there)
        }
    };
    let report = transform_fn(&mut f, &Options::default());
    let r = &report.regions[0];
    assert!(
        r.edges.iter().any(|(a, b, _)| (*a, *b) == (0, 1)),
        "{:?}",
        r.levels
    );
}

/// `let a = dir.join("a.json")`: a write to `&a` is a write to the file `dir/a.json`, which a
/// write to `dir/b-{x}` does not touch. A name that may be absolute (`/a`, a hole first, `C:`)
/// or a base that may change (`mut`) leaves the target unknown.
#[test]
fn owned_files_compares_even_literal_paths_at_run_time() {
    // (chains, run-time checks) under the given options; two chains run side by side.
    let plan = |options: &Options| {
        let mut f: ItemFn = syn::parse_quote! {
            fn f() -> std::io::Result<()> {
                #[psync::par]
                let old = std::fs::read_to_string("current.json")?;
                #[psync::par]
                std::fs::write("data/v2.json", fetch()?)?;
                Ok(())
            }
        };
        let report = transform_fn(&mut f, options);
        let r = &report.regions[0];
        (r.chains.len(), r.runtime_checks)
    };
    // By text the two paths differ: side by side, nothing checked.
    let mut text = Options {
        owned_files: false,
        ..Options::default()
    };
    text.effects.speculate = true;
    assert_eq!(plan(&text), (2, 0));
    // `current.json` may be a symlink to `data/v2.json`: still side by side, but gated.
    let owned = Options {
        owned_files: true,
        ..text
    };
    assert_eq!(plan(&owned), (2, 1));
    // A directory and a file in it overlap by their text: an edge, not a gate that always
    // waits. Text that differs is compared by identity.
    let mut f: ItemFn = syn::parse_quote! {
        async fn f() -> std::io::Result<()> {
            tokio::fs::remove_dir_all("out").await?;
            let a = tokio::fs::read("out/a.txt").await?;
            let b = tokio::fs::read("cfg.toml").await?;
            Ok(())
        }
    };
    let report = transform_fn(&mut f, &owned);
    let r = &report.regions[0];
    assert!(
        r.edges.iter().any(|e| (e.0, e.1) == (0, 1)),
        "{:?}",
        r.edges
    );
    assert_eq!(r.runtime_checks, 1);
}

#[test]
fn joined_paths_name_their_files() {
    // The levels of the two `par` statements, and the region's run-time checks.
    fn levels(b: syn::Stmt, base_mut: bool) -> (Vec<usize>, usize) {
        let first: syn::Stmt = if base_mut {
            syn::parse_quote!(let mut dir = root.to_path_buf();)
        } else {
            syn::parse_quote!(let dir = root;)
        };
        let mut f: ItemFn = syn::parse_quote! {
            fn f(root: &Path, x: &str) -> std::io::Result<()> {
                #first
                let a = dir.join("a.json");
                #b
                #[psync::par]
                if !a.exists() {
                    std::fs::write(&a, fetch("a")?)?;
                }
                #[psync::par]
                #[psync::speculate]
                if !b.exists() {
                    std::fs::write(&b, fetch("b")?)?;
                }
                Ok(())
            }
        };
        let text = Options {
            owned_files: false,
            ..Options::default()
        };
        let report = transform_fn(&mut f, &text);
        let r = &report.regions[0];
        let levels = (0..r.nodes.len())
            .filter(|&n| r.nodes[n].label.contains("psync :: par"))
            .map(|n| {
                let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
                r.levels.iter().position(|l| l.contains(&c)).unwrap()
            })
            .collect();
        (levels, r.runtime_checks)
    }
    let apart: syn::Stmt = syn::parse_quote!(let b = dir.join(format!("b-{x}")););
    // Side by side with nothing to check at run time: the tokens show the files differ.
    let together = |(l, checks): (Vec<usize>, usize)| l[0] == l[1] && checks == 0;
    assert!(together(levels(apart.clone(), false)));
    assert!(!together(levels(apart, true)), "a `mut` base");
    for b in [
        syn::parse_quote!(let b = dir.join("a.json");),
        syn::parse_quote!(let b = dir.join(format!("{x}"));),
        syn::parse_quote!(let b = dir.join("/b");),
        syn::parse_quote!(let b = dir.join("C:b");),
        syn::parse_quote!(let mut b = dir.join("b");),
    ] {
        let shown = quote::quote!(#b).to_string();
        assert!(!together(levels(b, false)), "{shown}");
    }
    // `format!("{x}")` may be `a.json`: the two run side by side only behind a check of the
    // paths when the function runs.
    let (l, checks) = levels(syn::parse_quote!(let b = dir.join(format!("{x}"));), false);
    assert_eq!((l[0] == l[1], checks), (true, 1));
}

/// `handle.join()` waits for a thread: unlike `path.join(name)`, it is not a pure value.
#[test]
fn thread_join_is_not_pure() {
    let e: syn::Expr = syn::parse_quote!(handle.join());
    assert!(!classify::is_pure(&e));
    let e: syn::Expr = syn::parse_quote!(dir.join("a"));
    assert!(classify::is_pure(&e));
    let e: syn::Expr = syn::parse_quote!(if a == 1 { "x" } else { b });
    assert!(classify::is_pure(&e));
    let e: syn::Expr = syn::parse_quote!(if a == 1 { f() } else { b });
    assert!(!classify::is_pure(&e));
}

/// A loop body may end in an await without `;` (`api.put(x).await`, as in DataFusion's join
/// fuzz tests and greptimedb's `wait_datanodes_alive`): the generated code was invalid and the
/// macro panicked. Found by `psync-scan` over the audit corpus.
#[test]
fn loop_bodies_ending_in_an_await_without_semicolon() {
    for f in [
        syn::parse_quote! {
            async fn each(api: &Api, xs: Vec<u32>) {
                for x in xs {
                    api.put(x).await
                }
            }
        },
        syn::parse_quote! {
            async fn poll(api: &Api) {
                for _ in 0..100 {
                    let n = api.count().await.unwrap();
                    if n == 3 {
                        return;
                    }
                    tokio::time::sleep(D).await
                }
            }
        },
    ] {
        let mut f: ItemFn = f;
        transform_fn(&mut f, &Options::default());
    }
}

/// `let x: u32 = ..` inside a statement binds `x`; it does not write `u32` (a false edge
/// between every two statements with such an annotation).
#[test]
fn annotated_bindings_are_not_assignments() {
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn f(api: &Api) -> u32 {
                let a = { let x: u32 = api.get_one().await; x };
                let b = { let y: u32 = api.get_two().await; y };
                a + b
            }
        },
    );
    assert!(edges(&r).is_empty(), "{:?}", edges(&r));
    assert!(r.regions[0].changed);
}

#[test]
fn certificates_cover_every_edge() {
    use proc_macro2::TokenTree;
    // As `overlap` in `verify/Cert.lean`: agree until one ends, or first differ at a hole.
    let overlap = |p: &Vec<String>, q: &Vec<String>| {
        p.iter()
            .zip(q)
            .find(|(a, b)| a != b)
            .is_none_or(|(a, b)| a.starts_with("$hole:") || b.starts_with("$hole:"))
    };
    let touches = |ws: &[Vec<String>], others: &[Vec<String>]| {
        ws.iter().any(|w| others.iter().any(|o| overlap(w, o)))
    };
    let conflict = |a: &CertNode, b: &CertNode| {
        let b_all: Vec<Vec<String>> = b.reads.iter().chain(&b.writes).cloned().collect();
        touches(&a.writes, &b_all) || touches(&b.writes, &a.reads)
    };
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let mut files = vec![
        format!("{root}/tests/graph.rs"),
        format!("{root}/tests/sync.rs"),
        format!("{root}/psync-check/tests/fixtures/hidden/app/src/lib.rs"),
    ];
    for f in std::fs::read_dir(format!("{root}/examples/graph_suite")).unwrap() {
        files.push(f.unwrap().path().display().to_string());
    }
    let is_graph = |attrs: &[syn::Attribute]| {
        attrs
            .iter()
            .any(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
    };
    let (mut functions, mut checked) = (0, 0);
    for file in files {
        let parsed = syn::parse_file(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mut fns: Vec<(Options, ItemFn)> = Vec::new();
        let opts = |attrs: &[syn::Attribute]| match attrs
            .iter()
            .find(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
            .map(|a| &a.meta)
        {
            Some(syn::Meta::List(l)) => Options::parse(l.tokens.clone()).unwrap(),
            _ => Options::default(),
        };
        for item in &parsed.items {
            match item {
                syn::Item::Fn(f) if is_graph(&f.attrs) => fns.push((opts(&f.attrs), f.clone())),
                syn::Item::Macro(m) if m.mac.path.is_ident("example") => {
                    let tts: Vec<TokenTree> = m.mac.tokens.clone().into_iter().collect();
                    let at = tts.windows(2).position(|w| {
                            matches!((&w[0], &w[1]), (TokenTree::Ident(a), TokenTree::Ident(f)) if a == "async" && f == "fn")
                        });
                    let options = tts
                        .windows(3)
                        .find_map(|w| match (&w[0], &w[2]) {
                            (TokenTree::Ident(i), TokenTree::Group(g)) if i == "options" => {
                                Some(Options::parse(g.stream()).unwrap())
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                    if let Some(at) = at {
                        let body: TokenStream = tts[at..].iter().cloned().collect();
                        fns.push((options, syn::parse2(body).unwrap()));
                    }
                }
                _ => {}
            }
        }
        for (options, f) in fns {
            functions += 1;
            // Under its own options, and under the defaults (which keep more edges).
            let runs = [report(options, f.clone()), report(Options::default(), f)];
            for region in runs.iter().flat_map(|r| &r.regions) {
                for (i, j, why) in &region.edges {
                    checked += 1;
                    assert!(
                        conflict(&region.cert[*i], &region.cert[*j]),
                        "{file}: edge n{i} -> n{j} ({why}) has no conflict in the certificate"
                    );
                }
            }
        }
    }
    assert!(
        functions > 40 && checked > 120,
        "{functions} functions, {checked} edges"
    );
}

use super::*;

fn report(options: Options, f: ItemFn) -> Report {
    let mut f = f;
    transform_fn(&mut f, &options)
}

fn resync() -> Options {
    Options::parse(quote!(baseline = resync)).expect("baseline parses")
}

#[test]
fn baseline_option_parses_and_rejects_unknown_tools() {
    assert_eq!(resync().baseline, Some(Baseline::Resync));
    assert_eq!(Options::default().baseline, None);
    assert!(Options::parse(quote!(baseline = haxl)).is_err());
}

#[test]
fn baseline_keeps_loops_as_written() {
    let f: ItemFn = syn::parse_quote! {
        async fn sizes(client: &Client, keys: &[String]) -> Result<Vec<u64>, E> {
            let mut out = Vec::new();
            for key in keys {
                out.push(client.size(key).await?);
            }
            Ok(out)
        }
    };
    assert!(!report(Options::default(), f.clone()).loops.is_empty());
    assert!(report(resync(), f).loops.is_empty());
}

#[test]
fn baseline_orders_writes_per_environment() {
    let f: ItemFn = syn::parse_quote! {
        async fn save(a: &[u8]) -> std::io::Result<Vec<u8>> {
            tokio::fs::write("a.json", a).await?;
            let b = tokio::fs::read("b.json").await?;
            Ok(b)
        }
    };
    // A write and a read of different files overlap under psync (a read may run ahead of
    // the write's `?`); one "file system" orders them.
    assert!(
        report(Options::default(), f.clone())
            .regions
            .iter()
            .any(|r| r.changed)
    );
    assert!(!report(resync(), f).regions.iter().any(|r| r.changed));
}

#[test]
fn baseline_moves_nothing_across_a_loop() {
    // zed's `fetch_extensions_from_blob_store`: the database read needs nothing from the loop,
    // but starting it earlier means moving it above the loop.
    let f: ItemFn = syn::parse_quote! {
        async fn fetch(store: &Store, db: &Db) -> Result<Vec<String>, E> {
            let keys = store.list().await?;
            let mut manifests = Vec::new();
            for key in keys {
                manifests.push(store.get(&key).await?);
            }
            let known = db.known().await?;
            Ok(filter(manifests, known))
        }
    };
    // psync's default orders the read after the loop too (an unknown write against the
    // loop's reads of `store`). It used to join `Vec::new()` with `store.list()`, which gains
    // nothing: a chain that never waits runs to completion on its first poll.
    assert!(
        !report(Options::default(), f.clone())
            .regions
            .iter()
            .any(|r| r.changed)
    );
    assert!(!report(resync(), f).regions.iter().any(|r| r.changed));
}

/// A read after a rewritten loop overlaps it when the two are independent: the loop's join is
/// psync's own call, and only the user code inside it has effects. Mutant: the join was an
/// unclassified call, an ordered write to anything, and `posts` waited for every friend.
#[test]
fn a_read_after_a_rewritten_loop_overlaps_it() {
    let e = edges_of(syn::parse_quote! {
        async fn f(api: &Api, ids: Vec<u64>, me: u64) -> Result<(Vec<String>, Vec<String>), E> {
            let mut names = Vec::new();
            for id in ids {
                let friend = api.get_user(id).await?;
                names.push(friend);
            }
            let posts = api.get_posts(me).await?;
            Ok((names, posts))
        }
    });
    assert_eq!(edge(&e, 1, 2), None, "{e:?}");
}

/// A rewritten loop, then `call`: psync's own join is trusted, a call that only looks like
/// psync's code is not, so it keeps its effect and waits for the loop.
fn after_a_rewritten_loop(call: syn::Stmt) -> Vec<(usize, usize, String)> {
    let mut f: syn::ItemFn = syn::parse_quote! {
        async fn f(api: &Api, ids: Vec<u64>, me: u64) -> Result<Vec<String>, E> {
            let mut names = Vec::new();
            for id in ids {
                let friend = api.get_user(id).await?;
                names.push(friend);
            }
            Ok(names)
        }
    };
    f.block.stmts.insert(2, call);
    edges_of(f)
}

#[test]
fn an_absolute_path_after_a_rewritten_loop_keeps_its_effect() {
    let e = after_a_rewritten_loop(syn::parse_quote! { ::helpers::stamp(me).await?; });
    assert!(edge(&e, 1, 2).is_some(), "{e:?}");
}

#[test]
fn another_crates_private_call_stays_unknown() {
    let e = after_a_rewritten_loop(
        syn::parse_quote! { serde::__private::size_hint::cautious(me).await?; },
    );
    assert!(edge(&e, 1, 2).is_some(), "{e:?}");
}

#[test]
fn a_user_function_named_like_psyncs_closure_is_not_trusted() {
    let e = after_a_rewritten_loop(syn::parse_quote! { __psync_each(me).await?; });
    assert!(edge(&e, 1, 2).is_some(), "{e:?}");
}

#[test]
fn only_psyncs_exact_join_path_is_trusted() {
    let call = |c: syn::Expr| match c {
        syn::Expr::Call(c) => c,
        _ => unreachable!(),
    };
    let default = effects::Config::default();
    assert!(default.is_join(&call(syn::parse_quote! {
        ::psync::__private::join_all_bounded_caught(it, 4)
    })));
    for other in [
        syn::parse_quote! { psync::__private::join_all_bounded_caught(it, 4) },
        syn::parse_quote! { ::other::__private::join_all_bounded_caught(it, 4) },
        syn::parse_quote! { join_all_bounded_caught(it, 4) },
        syn::parse_quote! { ::psync::__private::join_all_bounded(it, 4) },
    ] {
        assert!(!default.is_join(&call(other)));
    }
    // `crate = crate`, as inside psync itself.
    let own = effects::Config {
        krate: Some("crate".into()),
        ..Default::default()
    };
    assert!(own.is_join(&call(syn::parse_quote! {
        crate::__private::join_all_bounded_caught(it, 4)
    })));
    assert!(!own.is_join(&call(syn::parse_quote! {
        ::psync::__private::join_all_bounded_caught(it, 4)
    })));
}

fn edges(r: &Report) -> Vec<String> {
    r.regions
        .iter()
        .flat_map(|g| g.edges.iter().map(|e| e.2.clone()))
        .collect()
}

#[test]
fn clock_and_tail_loop_barriers_report_their_lines() {
    // A clock read splits the awaits around it; it is reported although it does not await.
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn f(api: &Api) -> u64 {
                let a = api.get_a().await;
                let t = Instant::now();
                let b = api.get_b().await;
                a + b
            }
        },
    );
    assert!(
        r.barriers.iter().any(|b| b.contains("reads the clock")),
        "{:?}",
        r.barriers
    );
    // A prefetched loop that is the block's value is reported as a loop, not as a barrier
    // at a line its generated tokens do not have.
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn g(api: &Api, ids: &[u64], out: &mut Vec<u64>) {
                let first = api.get_first().await;
                out.push(first);
                for id in ids {
                    let v = api.fetch(*id).await;
                    out.push(v);
                }
            }
        },
    );
    assert!(
        r.loops[0].changed && r.barriers.is_empty(),
        "{:?}",
        r.barriers
    );
}

#[test]
fn awaiting_macros_are_barriers() {
    // `select!` awaits `put_object` with no `.await` in sight. Before, the statement was an
    // ordinary one with no effects, and ran beside the `get_object` of the key it writes.
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn f(store: &Store, key: &str) -> Result<Obj, E> {
                let done = tokio::select! {
                    r = store.put_object(key) => r,
                    _ = tokio::time::sleep(T) => Err(Timeout),
                };
                let obj = store.get_object(key).await?;
                let other = store.get_other(key).await?;
                Ok(obj)
            }
        },
    );
    assert!(
        r.barriers.iter().any(|b| b.contains("`select!` awaits")),
        "{:?}",
        r.barriers
    );
    // Only the two reads after it are a region; the `select!` is not in it.
    assert!(
        r.regions
            .iter()
            .all(|g| g.nodes.iter().all(|n| !n.label.contains("select")))
    );
    // In a loop body its effects are unknown writes, so the loop is not prefetched.
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn g(store: &Store, keys: &[Key]) {
                for k in keys {
                    let v = store.get_object(k).await;
                    futures::join!(store.put_object(k, v), log.append(k));
                }
            }
        },
    );
    assert!(!r.loops[0].changed, "{:?}", r.loops[0]);
}

#[test]
fn unchecked_overlap_on_a_service_is_reported_and_strict_keeps_its_order() {
    let body: ItemFn = syn::parse_quote! {
        async fn f(kv: &Kv) -> u64 {
            let a = kv.get("a").await;
            let b = kv.get("b").await;
            let c = helpers::inspect("c").await;
            let d = helpers::inspect("d").await;
            a + b + c + d
        }
    };
    let run = |attr| report(Options::parse(attr).unwrap(), body.clone());
    // Two reads of `kv`, and two free-function reads (unnamed services), all at once. An
    // unnamed service may be `kv`: every pair with one in it counts.
    let r = run(quote!(calls = read));
    assert_eq!(r.regions[0].levels.len(), 1);
    assert!(
        explain(&r)
            .contains("relies on P11a for `kv`, unnamed services (5 pair(s)): no other client"),
        "{}",
        explain(&r)
    );
    // `consistency = strict` keeps every service call in order, also those declared
    // `independent`: nothing is left to rely on P11a.
    for attr in [
        quote!(calls = read, consistency = strict),
        quote!(calls = independent, consistency = strict),
    ] {
        let r = run(attr);
        assert_eq!(r.regions[0].levels.len(), 4, "{}", explain(&r));
        assert!(r.regions[0].relies.is_empty());
    }
    // `snapshot(kv)` checks `kv`; the free functions still rely on it.
    let r = run(quote!(calls = read, snapshot(kv)));
    assert_eq!(
        effects::relies_summary(&r.regions[0].relies),
        "unnamed services (1 pair(s))"
    );
}

#[test]
fn calls_marks_the_whole_function() {
    // n0 may exit; n1 and n2 say nothing; n3 and n4 write one key of one service.
    let has = |attr: proc_macro2::TokenStream| {
        let r = report(
            Options::parse(attr).unwrap(),
            syn::parse_quote! {
                async fn f(api: &Api) -> Result<(), E> {
                    let a = api.first().await?;
                    api.zorp(1).await;
                    api.blit(2).await;
                    self.db.put("k", 1).await;
                    self.db.put("k", 2).await;
                    Ok(())
                }
            },
        );
        let e: Vec<(usize, usize)> = r.regions[0].edges.iter().map(|e| (e.0, e.1)).collect();
        move |i: usize, j: usize| e.contains(&(i, j))
    };
    // `guess` (an experiment): n1 and n2 read, run ahead of n0's `?` and beside each other.
    // The puts write, so they wait for the `?` and for each other.
    let e = has(quote!(guess));
    assert!(!e(0, 1) && !e(1, 2) && e(0, 3) && e(3, 4));
    // Unmarked, `strict` and `calls = write`: n1 and n2 write; they wait for the `?` and
    // each other.
    for attr in [quote!(), quote!(strict), quote!(calls = write)] {
        let e = has(attr);
        assert!(e(0, 1) && e(0, 2) && e(1, 2));
    }
    // `calls = read` wins over `strict`.
    let e = has(quote!(strict, calls = read));
    assert!(!e(0, 1) && !e(1, 2));
    // `calls = write_independent`: writes, so behind the `?`; but they commute, so no
    // edges between them, nor between the two puts.
    let e = has(quote!(calls = write_independent));
    assert!(e(0, 1) && e(0, 2) && !e(1, 2) && e(0, 3) && !e(3, 4));
    // `calls = independent`: n1 and n2 read; nothing is ordered by effects. The puts are
    // still writes, held behind the `?`.
    let e = has(quote!(calls = independent));
    assert!(!e(0, 1) && !e(1, 2) && e(0, 3) && !e(3, 4));
    assert!(Options::parse(quote!(calls = sometimes)).is_err());
}

#[test]
fn files_and_services_order_conflicting_awaits() {
    let r = report(
        Options::parse(quote!(path_text)).unwrap(),
        syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                tokio::fs::write("cfg.toml", b"x").await?;
                let s = tokio::fs::read_to_string("cfg.toml").await?;
                let o = tokio::fs::read_to_string("other.toml").await?;
                api.delete(name).await?;
                Ok(())
            }
        },
    );
    let e = edges(&r);
    assert!(
        e.iter().any(|w| w.starts_with("write file \"cfg.toml\"")),
        "{e:?}"
    );
    assert!(
        e.iter().any(|w| w.starts_with("may exit before `delete`")),
        "{e:?}"
    );
    // `other.toml` neither conflicts with the write nor is a write: it overlaps.
    assert!(r.regions[0].levels[0].len() >= 2);
}

#[test]
fn literal_paths_are_compared_when_compiling() {
    let region = |f: ItemFn| {
        let r = report(Options::parse(quote!(speculate, path_text)).unwrap(), f);
        r.regions[0].clone()
    };
    // Two literals are compared exactly: a directory and a file inside it stay ordered by an
    // edge, with nothing left to compare at run time, and the labels keep their paths.
    let r = region(syn::parse_quote! {
        async fn f() -> std::io::Result<()> {
            tokio::fs::remove_dir_all("out").await?;
            let a = tokio::fs::read("out/a.txt").await?;
            let b = tokio::fs::read("cfg.toml").await?;
            Ok(())
        }
    });
    assert_eq!(r.runtime_checks, 0);
    assert!(
        r.edges.iter().any(|e| (e.0, e.1) == (0, 1)),
        "{:?}",
        r.edges
    );
    assert!(!format!("{:?}", r.nodes).contains("compared at run time"));
    // A literal against a computed path is still compared at run time.
    let r = region(syn::parse_quote! {
        async fn f(p: &Path) -> std::io::Result<()> {
            tokio::fs::remove_dir_all("out").await?;
            let a = tokio::fs::read(p).await?;
            Ok(())
        }
    });
    assert_eq!(r.runtime_checks, 1);
}

#[test]
fn computed_paths_are_compared_at_run_time() {
    let checks = |f: ItemFn| {
        let r = report(Options::parse(quote!(speculate)).unwrap(), f);
        (r.regions[0].runtime_checks, r.regions[0].changed)
    };
    // Two parameters: concurrent, ordered at run time if they name one file.
    assert_eq!(
        checks(syn::parse_quote! {
            async fn f(a: &Path, b: &Path) -> Result<(), E> {
                let s = tokio::fs::read_to_string(a).await?;
                tokio::fs::write(b, b"x").await?;
                Ok(())
            }
        }),
        (1, true)
    );
    // A path bound in the region to a total value is substituted.
    assert_eq!(
        checks(syn::parse_quote! {
            async fn f(dir: &Path, name: &str) -> Result<(), E> {
                let p = dir.join(name);
                let s = tokio::fs::read_to_string(&p).await?;
                tokio::fs::write(dir.join("out"), b"x").await?;
                Ok(())
            }
        })
        .0,
        1
    );
    // The same expression is the same file: it stays ordered.
    let same = |f: ItemFn| assert_eq!(checks(f).0, 0);
    same(syn::parse_quote! {
        async fn f(a: &Path) -> Result<(), E> {
            let s = tokio::fs::read_to_string(a).await?;
            tokio::fs::write(a, b"x").await?;
            Ok(())
        }
    });
    // A path from awaited work, or from a `mut` binding, cannot be evaluated at the start.
    same(syn::parse_quote! {
        async fn f(api: &Api, a: &Path) -> Result<(), E> {
            let b = api.locate().await?;
            let s = tokio::fs::read_to_string(a).await?;
            tokio::fs::write(&b, b"x").await?;
            Ok(())
        }
    });
    same(syn::parse_quote! {
        async fn f(a: &Path, mut b: PathBuf) -> Result<(), E> {
            let s = tokio::fs::read_to_string(a).await?;
            tokio::fs::write(&b, b"x").await?;
            Ok(())
        }
    });
}

#[test]
fn urls_and_redis_keys_are_compared_at_run_time() {
    let checks = |f: ItemFn| {
        let r = report(Options::parse(quote!(speculate)).unwrap(), f);
        (r.regions[0].runtime_checks, r.regions[0].changed)
    };
    // A GET of one computed URL and a PUT of another: concurrent, ordered if they overlap.
    assert_eq!(
        checks(syn::parse_quote! {
            async fn f(client: &Client, a: &str, b: &str) -> Result<(), E> {
                let r = client.request(Method::GET, a).send().await?;
                client.request(Method::PUT, b).send().await?;
                Ok(())
            }
        }),
        (1, true)
    );
    // A POST may change anything: no URL makes it safe, so it stays in order.
    assert_eq!(
        checks(syn::parse_quote! {
            async fn f(client: &Client, a: &str, b: &str) -> Result<(), E> {
                let r = client.request(Method::GET, a).send().await?;
                client.request(Method::POST, b).send().await?;
                Ok(())
            }
        }),
        (0, false)
    );
    // Redis: a GET and a SET of computed keys, each on a connection of its own (through one
    // `&mut con`, the borrow already orders them).
    assert_eq!(
        checks(syn::parse_quote! {
            async fn f(pool: &Pool, a: &str, b: &str) -> Result<(), E> {
                let v: String = redis::cmd("GET").arg(a).query_async(&mut pool.get()).await?;
                redis::cmd("SET").arg(b).arg(1).query_async::<()>(&mut pool.get()).await?;
                Ok(())
            }
        }),
        (1, true)
    );
}

#[test]
fn per_item_files_are_checked_at_run_time() {
    let check = |f: ItemFn| {
        let r = report(Options::parse(quote!(speculate)).unwrap(), f);
        assert!(r.loops[0].changed, "{:?}", r.loops);
        r.loops[0].check.clone()
    };
    // The path is computed from the item: evaluated ahead for every item.
    let checked = |c: String| assert_eq!(c, "checked at run time");
    checked(check(syn::parse_quote! {
        async fn f(dir: &Path, names: &[String]) -> Result<(), E> {
            for name in names {
                let path = dir.join(name);
                let old = tokio::fs::read_to_string(&path).await?;
                std::fs::write(&path, old)?;
            }
            Ok(())
        }
    }));
    checked(check(syn::parse_quote! {
        async fn f(names: &[String]) -> Result<(), E> {
            for (i, name) in names.iter().enumerate() {
                tokio::fs::write(format!("{name}.json"), b"x").await?;
            }
            Ok(())
        }
    }));
    // URLs and Redis keys are checked like files: a PUT per item, to the item's own URL.
    checked(check(syn::parse_quote! {
        async fn f(client: &Client, ids: &[u64]) -> Result<(), E> {
            for id in ids {
                let url = format!("/items/{id}");
                let old = client.request(Method::GET, &url).send().await?;
                client.request(Method::PUT, &url).send().await?;
            }
            Ok(())
        }
    }));
    // Only reads: nothing to check.
    assert_eq!(
        check(syn::parse_quote! {
            async fn f(names: &[String]) -> Result<(), E> {
                for name in names {
                    let s = tokio::fs::read_to_string(format!("{name}.json")).await?;
                }
                Ok(())
            }
        }),
        ""
    );
    // Paths that cannot be evaluated ahead keep the assumption, and say why.
    let assumed =
        |c: String, why: &str| assert!(c.starts_with("assumed distinct") && c.contains(why), "{c}");
    assumed(
        check(syn::parse_quote! {
            async fn f(api: &Api, names: &[String]) -> Result<(), E> {
                for name in names {
                    let path = api.get_path(name).await?;
                    tokio::fs::write(&path, b"x").await?;
                }
                Ok(())
            }
        }),
        "computed in the body",
    );
    assumed(
        check(syn::parse_quote! {
            async fn f(paths: &[PathBuf]) -> Result<(), E> {
                for i in 0..paths.len() {
                    tokio::fs::write(&paths[i], b"x").await?;
                }
                Ok(())
            }
        }),
        "may panic",
    );
    assumed(
        check(syn::parse_quote! {
            async fn f(pairs: Vec<(String, u8)>) -> Result<(), E> {
                for (mut name, n) in pairs {
                    tokio::fs::write(&name, [n]).await?;
                }
                Ok(())
            }
        }),
        "`mut`",
    );
    // `independent` is the programmer's word for it.
    assert_eq!(
        check(syn::parse_quote! {
            async fn f(names: &[String]) -> Result<(), E> {
                #[psync::independent]
                for name in names {
                    tokio::fs::write(format!("{name}.json"), b"x").await?;
                }
                Ok(())
            }
        }),
        ""
    );
}

/// `#[psync::par]` on a streamed loop: the ready rests run together on threads, when they
/// share nothing they write.
#[test]
fn par_runs_streamed_rests_on_threads_when_they_share_no_write() {
    // Each rest writes its own table's file: compared at run time.
    let own_files: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, to: &Path, tables: Vec<String>) {
            #[psync::stream]
            #[psync::par]
            for t in tables {
                let rows = db.read_rows(&t).await;
                let text = render(&rows);
                std::fs::write(to.join(format!("{t}.yaml")), text).unwrap();
            }
        }
    };
    let l = &report(Options::default(), own_files).loops[0];
    assert!(l.changed, "{l:?}");
    assert_eq!(l.stream, "rests streamed, on threads");
    assert!(l.plan.ends_with(" streamed par"), "{}", l.plan);
    assert_eq!(l.check, "checked at run time");

    // A count every rest adds to: it outlives an item.
    let shared: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, tables: Vec<String>) -> usize {
            let mut n = 0;
            #[psync::stream]
            #[psync::par]
            for t in tables {
                let rows = db.read_rows(&t).await;
                n += rows.len();
            }
            n
        }
    };
    let l = &report(Options::default(), shared).loops[0];
    assert!(
        l.stream
            .starts_with("rests streamed, not on threads: its rest writes `n`"),
        "{}",
        l.stream
    );
    assert!(l.plan.ends_with(" streamed"), "{}", l.plan);

    // A rest that may end the loop runs in a closure, which cannot.
    let jumps: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, to: &Path, tables: Vec<String>) -> Result<(), E> {
            #[psync::stream]
            #[psync::par]
            for t in tables {
                let rows = db.read_rows(&t).await;
                std::fs::write(to.join(format!("{t}.yaml")), render(&rows))?;
            }
            Ok(())
        }
    };
    let l = &report(Options::default(), jumps).loops[0];
    assert_eq!(
        l.stream,
        "rests streamed, not on threads: its rest may end the loop (`?`, `return`, `break` or `continue`)"
    );

    // Without `#[psync::stream]`, `#[psync::par]` asks nothing of the loop.
    let unstreamed: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, to: &Path, tables: Vec<String>) {
            #[psync::par]
            for t in tables {
                let rows = db.read_rows(&t).await;
                std::fs::write(to.join(format!("{t}.yaml")), render(&rows)).unwrap();
            }
        }
    };
    let l = &report(Options::default(), unstreamed).loops[0];
    assert!(l.stream.is_empty() && !l.plan.contains("streamed"), "{l:?}");
}

#[test]
fn stream_streams_a_read_only_prefix_with_a_synchronous_rest() {
    let streamed: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, tables: Vec<String>) -> usize {
            let mut n = 0;
            #[psync::stream]
            for t in tables {
                let rows = db.read_rows(&t).await;
                n += rows.len();
            }
            n
        }
    };
    let r = report(Options::default(), streamed);
    let l = &r.loops[0];
    assert!(l.changed, "{l:?}");
    assert_eq!(l.stream, "rests streamed");
    assert!(l.plan.ends_with(" streamed"), "{}", l.plan);

    // A prefix that writes: cancelling it mid-way, when a rest ends the loop, could leave
    // half a write.
    let writes: ItemFn = syn::parse_quote! {
        async fn f(store: &Store, keys: Vec<String>) -> usize {
            let mut n = 0;
            #[psync::stream]
            for k in keys {
                let r = store.upload(&k).await;
                n += r;
            }
            n
        }
    };
    let l = &report(Options::default(), writes).loops[0];
    assert!(l.changed, "{l:?}");
    assert!(
        l.stream.starts_with("rests not streamed: its prefix would"),
        "{}",
        l.stream
    );
    assert!(!l.plan.ends_with(" streamed"), "{}", l.plan);

    // A rest that awaits: the remaining prefixes would not be polled meanwhile.
    let awaits: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, tables: Vec<String>) -> usize {
            let mut n = 0;
            #[psync::stream]
            for t in tables {
                let rows = db.read_rows(&t).await;
                n += rows.len();
                let more = db.read_rows(&n.to_string()).await;
                n += more.len();
            }
            n
        }
    };
    let l = &report(Options::default(), awaits).loops[0];
    assert!(l.changed, "{l:?}");
    assert_eq!(l.stream, "rests not streamed: its rest awaits");

    // Without the hint: no stream report, today's plan.
    let plain: ItemFn = syn::parse_quote! {
        async fn f(db: &Db, tables: Vec<String>) -> usize {
            let mut n = 0;
            for t in tables {
                let rows = db.read_rows(&t).await;
                n += rows.len();
            }
            n
        }
    };
    let l = &report(Options::default(), plain).loops[0];
    assert!(
        l.changed && l.stream.is_empty() && !l.plan.ends_with(" streamed"),
        "{l:?}"
    );
}

#[test]
fn loop_writes_past_exits_are_refused_unless_speculative() {
    let f: ItemFn = syn::parse_quote! {
        async fn f(store: &Store, keys: &[String]) -> Result<(), E> {
            for k in keys {
                store.upload(k).await?;
            }
            Ok(())
        }
    };
    let r = report(Options::default(), f.clone());
    assert!(
        !r.loops[0].changed && r.loops[0].reason.contains("speculate"),
        "{:?}",
        r.loops
    );
    let options = Options::parse(quote!(speculate)).unwrap();
    assert!(report(options, f).loops[0].changed);
}

#[test]
fn same_target_every_iteration_is_refused() {
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn f(store: &Store, keys: &[String]) {
                for k in keys {
                    let _ = store.put("counter", k).await;
                }
            }
        },
    );
    assert!(
        r.loops[0].reason.contains("every iteration"),
        "{:?}",
        r.loops
    );
}

#[test]
fn effect_options_parse() {
    let o = Options::parse(quote!(
        strict,
        effects(write(bump), read(peek_all), ordered(log_line))
    ))
    .unwrap();
    assert!(o.effects.strict && o.effects.writes == ["bump"] && o.effects.ordered == ["log_line"]);
    assert!(Options::parse(quote!(effects(maybe(x)))).is_err());
}

// ANCHOR: loop_tags_exercise
/// The loops chapter's first exercise. `tags` is no read verb, so as written the call is an
/// unclassified write and the loop stays as written; declaring it a read prefetches both calls.
/// Mutants: `tags` added to `READ_VERBS`, or declared reads ignored.
#[test]
fn a_second_lookup_is_prefetched_only_when_declared_a_read() {
    let sizes = |options| {
        report(
            options,
            syn::parse_quote! {
                async fn sizes(store: &Store, keys: &[String]) -> Result<u64, Error> {
                    let mut total = 0;
                    for key in keys {
                        let meta = store.head(key).await?;
                        let tags = store.tags(key).await?;
                        total += meta.size + tags.len() as u64;
                    }
                    Ok(total)
                }
            },
        )
        .loops
        .remove(0)
    };
    let undeclared = sizes(Options::parse(quote!(bound = 8)).unwrap());
    assert!(!undeclared.changed, "{undeclared:?}");
    assert!(
        undeclared.reason.contains("write unknown (tags)"),
        "{}",
        undeclared.reason
    );

    let declared = sizes(Options::parse(quote!(bound = 8, effects(read(tags)))).unwrap());
    assert!(declared.changed, "{}", declared.reason);
    assert_eq!(declared.prefetched, ["meta = head()?", "tags = tags()?"]);
    assert_eq!(declared.bound, 8);
}
// ANCHOR_END: loop_tags_exercise

/// Loops exercises 2–4 use these same inputs with `psync-expand`.
#[test]
fn remaining_loop_exercise_reports_match_the_answers() {
    let cases = [
        (
            include_str!("../../docs/research/exercise-audit-1668/loops/ex2.rs"),
            8,
            &["meta = head()?"][..],
            "",
        ),
        (
            include_str!("../../docs/research/exercise-audit-1668/loops/ex2-speculate.rs"),
            8,
            &["meta = head()?", "touch()?"],
            "",
        ),
        (
            include_str!("../../docs/research/exercise-audit-1668/loops/ex3a.rs"),
            0,
            &[],
            "would write file \"out.json\" (fs::write) in every iteration at once",
        ),
        (
            include_str!("../../docs/research/exercise-audit-1668/loops/ex3b.rs"),
            16,
            &["bytes = item . json ()", "fs::write()"],
            "",
        ),
        (
            include_str!("../../docs/research/exercise-audit-1668/loops/ex4.rs"),
            0,
            &[],
            "reads `last`, which the loop body writes",
        ),
    ];
    for (source, bound, prefetched, reason) in cases {
        let options = if source.contains("bound = 8") {
            Options::parse(quote!(bound = 8)).unwrap()
        } else {
            Options::default()
        };
        let r = report(options, syn::parse_str(source).unwrap());
        let l = &r.loops[0];
        assert_eq!(l.changed, reason.is_empty(), "{l:?}");
        assert_eq!(l.prefetched, prefetched, "{l:?}");
        assert_eq!(l.bound, bound, "{l:?}");
        assert_eq!(l.reason, reason, "{l:?}");
        if source.contains("format!") {
            assert_eq!(l.check, "checked at run time", "{l:?}");
        }
    }
}

#[test]
fn loop_exercise_return_keeps_the_read_prefix() {
    let source = include_str!("../../docs/research/exercise-audit-1668/loops/ex5.rs");
    let r = report(Options::default(), syn::parse_str(source).unwrap());
    let l = &r.loops[0];
    assert!(l.changed, "{l:?}");
    assert_eq!(l.prefetched, ["meta = head()"]);
    assert_eq!(l.bound, 16);
}
