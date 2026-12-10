//! Tests of `cargo xtask reader-lint` (specs/tooling/reader-lint.md, Tests).

use super::*;
use std::os::unix::fs::symlink;

const SYNTAX: &str = "crates/jpdf-syntax/src/x.rs";

/// The sites of `src` linted as a `jpdf-syntax` file, as `(line, function, rule)`.
fn sites(src: &str) -> Vec<(usize, String, Rule)> {
    let got = lint_file(SYNTAX, src, true).unwrap_or_else(|e| panic!("{e}: {src}"));
    got.sites
        .into_iter()
        .map(|s| (s.line, s.function, s.rule))
        .collect()
}

/// The rules of the sites of `src`.
fn rules(src: &str) -> Vec<Rule> {
    sites(src).into_iter().map(|(_, _, r)| r).collect()
}

/// `fn f() { match r { <arms> } }`.
fn arms(a: &str) -> String {
    format!("fn f() {{ match r {{ {a} }} }}")
}

use Rule::{CatchAll, Cell as CellRule, NeedDataArm, Unreadable};

#[test]
fn lexer_skips_comments_strings_and_literals() {
    let quiet = [
        "// match r { Err(_) => 0 }",
        "/* /* match r { Err(_) => 0 } */ match */",
        r#"const S: &str = "match r { Err(_) => 0 } \" {";"#,
        r##"const S: &str = r#"match "r" { Err(_) => 0 }"#;"##,
        r#"const S: &[u8] = b"match r { Err(_) => 0 }";"#,
        r#"const S: &[u8] = br"{ match";"#,
        "const C: char = '{'; const D: char = '\\''; const E: char = '\\u{7b}';",
        "const B: u8 = b'{'; fn f<'a>(x: &'a u8) -> &'a u8 { x }",
        "fn r#match() { let r#match = 1; }",
        r#"const S: &str = r"\"; const T: &str = "match r { Err(_) => 0 }";"#,
    ];
    for src in quiet {
        let got = lint_file(SYNTAX, src, true).unwrap_or_else(|e| panic!("{e}: {src}"));
        assert_eq!((got.matches, got.sites.len()), (0, 0), "{src}");
    }
    // The control: the same text as code is read.
    assert_eq!(rules(&arms("Err(_) => 0")), [CatchAll]);
}

#[test]
fn lexer_errors_fail_the_file() {
    let broken = [
        "const S: &str = \"open;",
        "/* /* */",
        "fn f() { (",
        "fn f() { ) }",
        "fn f() { [ } ]",
        "const C: char = ';",
        r##"const S: &str = r#"open";"##,
    ];
    for src in broken {
        assert!(lint_file(SYNTAX, src, true).is_err(), "{src}");
    }
}

#[test]
fn lines_count_across_comments_and_strings() {
    let src = "/*\n\n*/\nconst S: &str = \"a\nb\";\nfn f() {\n match r { Err(_) => 0 } }";
    assert_eq!(sites(src), [(7, "f".to_owned(), CatchAll)]);
}

#[test]
fn need_data_arms() {
    let bad = [
        "SyntaxError::NeedData(_) => Self::Unsupported(\"x\")",
        "Err(SyntaxError::NeedData(_)) => Ok(0)",
        "Err(e @ SyntaxError::NeedData(_)) => Ok(0)",
        "Err(e @ SyntaxError::NeedData(_)) => e",
        "Err(e @ SyntaxError::NeedData(_)) => Err(other)",
        "Err(e @ SyntaxError::NeedData(_)) => { log(); Err(e) }",
        "Err(e @ SyntaxError::NeedData(_)) => Err(e)?",
        "Err(e @ SyntaxError::NeedData(_)) => Err(wrap(e))",
        "e @ SyntaxError::NeedData(_) => Malformed",
        "NeedData(c) => Err(NeedData(c))",
        "Err(SyntaxError::r#NeedData(_)) => Ok(None)",
    ];
    for a in bad {
        assert_eq!(rules(&arms(a)), [NeedDataArm], "{a}");
    }
    let good = [
        "Err(e @ SyntaxError::NeedData(_)) => Err(e)",
        "Err(e @ SyntaxError::NeedData(_)) => return Err(e)",
        "Err(e @ SyntaxError::NeedData(_)) => { return Err(e); }",
        "Err(e @ SyntaxError::NeedData(_)) => { Err(e) }",
        "Err(e @ SyntaxError::NeedData(_)) => Err(e.into())",
        "Err(e @ (SyntaxError::LimitExceeded(_) | SyntaxError::NeedData(_))) => { return Err(e); }",
        "e @ SyntaxError::NeedData(_) => e",
        "e @ SyntaxError::NeedData(_) => e.into()",
        "e @ SyntaxError::NeedData(_) => Err(e)",
        "e @ SyntaxError::NeedData(_) => return Err(e.into())",
        "Err(e @ SyntaxError::NeedData(_)) if c => Err(e)",
    ];
    for a in good {
        assert_eq!(rules(&arms(a)), [], "{a}");
    }
}

#[test]
fn need_data_in_if_let_and_while_let() {
    let bad = [
        "fn f() { if let Err(SyntaxError::NeedData(_)) = &got { restore(); } }",
        "fn f() { if let Err(e @ SyntaxError::NeedData(_)) = got { return Ok(0); } }",
        "fn f() { while let Err(SyntaxError::NeedData(_)) = r() { supply(); } }",
        "fn f() { if let Some(x) = a && let Err(SyntaxError::NeedData(_)) = b { } }",
        "fn f() { if x { } else if let Err(SyntaxError::NeedData(_)) = b { } }",
        // R2.1: a guard's `let`s, with no `{` later in the `match`, or a struct literal before.
        "fn f() { match q { Ok(_) if x && let Err(SyntaxError::NeedData(_)) = r => Ok(None), Ok(v) => Ok(Some(v)), Err(e) => Err(e) } }",
        "fn f() { match q { Ok(_) if let Err(SyntaxError::NeedData(_)) = r => Ok(None), Err(e) => Err(e) } }",
        "fn f() { match q { Ok(_) if s == S { a: 1 } && let Err(SyntaxError::NeedData(_)) = r => Ok(None), Err(e) => Err(e) } }",
        // A guard's condition ends at its `=>`: the body's `let` is read once.
        "fn f() { match r { Ok(v) if v => if let Err(SyntaxError::NeedData(_)) = x { }, Ok(_) => 0 } }",
        // R1.1: a chain whose first condition is not a `let`.
        "fn f() { if x && let Err(SyntaxError::NeedData(_)) = r { return Ok(None); } }",
        "fn f() { while x && let Err(SyntaxError::NeedData(_)) = r { break; } }",
        "fn f() { if y { } else if x && let Err(e @ SyntaxError::NeedData(_)) = r { log(e); } }",
    ];
    for src in bad {
        assert_eq!(rules(src), [NeedDataArm], "{src}");
    }
    let good = [
        "fn f() { if let Err(e @ SyntaxError::NeedData(_)) = got { return Err(e); } }",
        "fn f() { if let e @ SyntaxError::NeedData(_) = got { return Err(e) } }",
        "fn f() { if let Err(SyntaxError::Malformed { .. }) = got { restore(); } }",
        "fn f() { if let Some(x) = a && let Err(e @ SyntaxError::NeedData(_)) = b { Err(e) } }",
        "fn f() { if x && let Err(e @ SyntaxError::NeedData(_)) = r { return Err(e); } }",
        // R2.2: a guard's `let` returned unchanged by its arm's body.
        "fn f() { match q { Ok(_) if let Err(e @ SyntaxError::NeedData(_)) = r => Err(e), Err(e) => Err(e) } }",
        // A guard's condition ends at its `=>`, with or without a block after it.
        "fn f() { match r { Ok(v) if v => 1, Ok(_) => { 2 } } }",
        "fn f() { match r { Ok(v) if v => 1 } }",
        // Not a pattern: the lint reads arms, not predicates (Behavior item 3).
        "fn f() { if matches!(e, SyntaxError::NeedData(_)) { } }",
    ];
    for src in good {
        assert_eq!(rules(src), [], "{src}");
    }
}

#[test]
fn catch_all_err_arms() {
    let bad = [
        "Err(_) => 0",
        "Err(..) => 0",
        "Err(e) => Err(wrap(e))",
        "Err(e) => Ok(e)",
        "Err(mut e) => 0",
        "Err(ref e) => 0",
        "Err(ref mut e) => 0",
        "Err(e @ _) => 0",
        "Err(_) if c => 0",
        "#[allow(unused)] Err(_) => 0",
        "Result::Err(_) => 0",
        "(Err(_), Ok(g)) => g",
        "Some(Err(e)) => Err(e)",
        "Ok(_) | Err(_) => 0",
        // R1.6: an or-pattern under `Err` with a wildcard alternative.
        "Err(SyntaxError::Limit | _) => 0",
        "Err(e @ SyntaxError::Limit(_) | e) => Ok(None)",
        // R3.1: parentheses around one alternative, or after `@`.
        "Err(SyntaxError::Limit(_) | (_)) => Ok(None)",
        "Err((SyntaxError::Limit(_)) | (_)) => Ok(None)",
        "Err(e @ (SyntaxError::Limit(_) | _)) => Ok(None)",
        "Err(e @ (_)) => Ok(None)",
        // R4.2: `ref` and `mut` before `@`.
        "Err(ref e @ (_)) => Ok(None)",
        "Err(mut e @ (_)) => Ok(None)",
        "Err(ref mut e @ _) => Ok(None)",
        // R2.3: parentheses change nothing.
        "Err((SyntaxError::Limit(_) | _)) => 0",
        "Err((_)) => 0",
        // R1.3: `r#Err` names `Err`.
        "r#Err(_) => 0",
    ];
    for a in bad {
        assert_eq!(rules(&arms(a)), [CatchAll], "{a}");
    }
    let good = [
        "Err(e) => Err(e)",
        "Err(e) => return Err(e)",
        "Err(e) => { return Err(e); }",
        "Err(e) => Err(e.into())",
        "Err(mut e) => Err(e)",
        "Err(e) if c => Err(e)",
        "Err(SyntaxError::Malformed { .. }) => 0",
        "Err(MEMORY) => 0",
        "Err(true) => 0",
        "Err(self) => 0",
        "Err(Kind::A) => 0",
        "Ok(_) => 0",
        "Err(SyntaxError::Limit(_) | SyntaxError::Malformed { .. }) => 0",
        "Err(e @ (SyntaxError::Limit(_) | SyntaxError::Malformed { .. })) => 0",
    ];
    for a in good {
        assert_eq!(rules(&arms(a)), [], "{a}");
    }
}

#[test]
fn an_earlier_unchanged_need_data_arm_covers_later_catch_alls() {
    let covered = [
        "Err(e @ SyntaxError::NeedData(_)) => Err(e), Err(_) => 0",
        "Err(e @ SyntaxError::NeedData(_)) => Err(e), Ok(v) => v, _ => 0",
        "Err(e @ SyntaxError::NeedData(_)) => Err(e), read => { check()?; read }",
    ];
    for a in covered {
        assert_eq!(rules(&arms(a)), [], "{a}");
    }
    let open = [
        // Later, not earlier.
        "Err(_) => 0, Err(e @ SyntaxError::NeedData(_)) => Err(e)",
        // A guarded arm doesn't return every `NeedData`.
        "Err(e @ SyntaxError::NeedData(_)) if c => Err(e), Err(_) => 0",
    ];
    for a in open {
        assert_eq!(rules(&arms(a)), [CatchAll], "{a}");
    }
    // An arm that names `NeedData` but changes it covers nothing.
    let a = "Err(SyntaxError::NeedData(_)) => Ok(0), Err(_) => 0";
    assert_eq!(rules(&arms(a)), [NeedDataArm, CatchAll]);
}

#[test]
fn catch_all_arms_over_a_result_or_an_error() {
    let bad = [
        "Ok(v) => v, _ => 0",
        "Ok(v) => v, r => r.ok()",
        "Ok(v) => v, r => Err(r)",
        "Err(SyntaxError::Malformed { .. }) => 0, other => 1",
        "SyntaxError::Malformed { .. } => 1, _ => 2",
        "CosError::Malformed(_) => 1, e => wrap(e)",
    ];
    for a in bad {
        assert_eq!(rules(&arms(a)), [CatchAll], "{a}");
    }
    let good = [
        "Ok(v) => v, r => r",
        "Ok(v) => v, r => r?",
        "Ok(v) => v, r => Some(r?)",
        "Ok(v) => v, r => Ok(r?)",
        "Ok(v) => v, r => return r",
        "SyntaxError::Malformed { .. } => 1, e => e",
        "SyntaxError::Malformed { .. } => 1, e => Err(e.into())",
        "CosError::Malformed(_) => x, other => Err(other)",
        // Not a `Result` nor an error: the near misses of each opener.
        "Some(v) => v, _ => 0",
        "Token::Integer(_) => 1, _ => 2",
        "Self::Malformed => 1, _ => 2",
        "Okay(v) => v, _ => 0",
    ];
    for a in good {
        assert_eq!(rules(&arms(a)), [], "{a}");
    }
}

#[test]
fn arm_bodies_without_commas() {
    let cases = [
        "Ok(v) => { v } Err(_) => 0",
        "Ok(v) => if v { 1 } else { 2 } Err(_) => 0",
        "Ok(v) => if v { 1 } else if w { 2 } else { 3 } Err(_) => 0",
        "Ok(v) => if v { 1 } Err(_) => 0",
        "Ok(v) => match v { _ => 1 } Err(_) => 0",
        "Ok(v) => loop { break 1; } Err(_) => 0",
        "Ok(v) => while v { } Err(_) => 0",
        "Ok(v) => for x in v { } Err(_) => 0",
        "Ok(v) => { v }, Err(_) => 0",
        // R1.2: labeled, `async` and `const` blocks.
        "Ok(v) => 'outer: loop { break 'outer v; } Err(_) => 0",
        "Ok(v) => 'l: { v } Err(_) => 0",
        "Ok(v) => 'l: while v { } Err(_) => 0",
        "Ok(v) => async move { v } Err(_) => 0",
        "Ok(v) => async { v } Err(_) => 0",
        "Ok(v) => const { 1 } Err(_) => 0",
        "Ok(v) => async move |x| { x }, Err(_) => 0",
        "Ok(v) => f(v, w), Err(_) => 0",
    ];
    for a in cases {
        let got = rules(&arms(a));
        assert_eq!(got.last(), Some(&CatchAll), "{a}");
        assert!(!got.contains(&Unreadable), "{a}");
    }
    // The nested `match` is read as its own.
    let got = lint_file(
        SYNTAX,
        &arms("Ok(v) => match v { Err(_) => 1 }, _ => 0"),
        true,
    );
    let got = got.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(got.matches, 2);
    let r: Vec<Rule> = got.sites.iter().map(|s| s.rule).collect();
    assert_eq!(r, [CatchAll, CatchAll]);
}

#[test]
fn unreadable_matches() {
    let bad = [
        "fn f() { match if c { a } else { b } { _ => 1 } }",
        "fn f() { match 'a: { 1 } { _ => 1 } }",
        "fn f() { match 'a: { Some(v) => v } { _ => 1 } }",
        "fn f() { match { x } { _ => 1 } }",
        "fn f() { match loop { break 1 } { _ => 1 } }",
        "fn f() { match async { 1 } { _ => 1 } }",
        "fn f() { match const { 1 } { _ => 1 } }",
        "fn f() { match r { Ok(v) => { v }.len(), _ => 0 } }",
        "fn f() { match r { Ok(v) => { v }?, _ => 0 } }",
        "fn f() { match r { Ok(v) } }",
        "fn f() { match r { => 1 } }",
        "fn f() { match r { Ok(v) => } }",
        "fn f() { match r { Ok(v) => if v { 1 } else 2 } }",
        "fn f() { match r { Ok(v) => 'a: v, _ => 0 } }",
        "fn f() { match r; }",
        "fn f() { include!(\"x.rs\"); }",
        "fn f() { if let Some(x) { } }",
    ];
    for src in bad {
        assert_eq!(rules(src), [Unreadable], "{src}");
    }
    let good = [
        "fn f() { match x.map(|a| { a }) { _ => 1 } }",
        "fn f() { match (a, b) { _ => 1 } }",
        "fn f() { match r { Some(v) => { v } _ => 0 } }",
        "fn f() { include_str!(\"x.txt\"); }",
    ];
    for src in good {
        assert_eq!(rules(src), [], "{src}");
    }
}

#[test]
fn unreadable_sites_are_never_allowed() {
    let report = Report {
        files: 1,
        matches: 1,
        sites: vec![Site {
            file: SYNTAX.to_owned(),
            line: 1,
            function: "f".to_owned(),
            rule: Unreadable,
            what: "x".to_owned(),
        }],
    };
    let entry = Entry {
        file: SYNTAX,
        function: "f",
        rule: Unreadable,
        count: 1,
        why: Why::Reason("r"),
    };
    let v = judge(&report, &[entry]);
    assert_eq!(v.problems.len(), 2, "{v:?}");
}

#[test]
fn test_code_is_skipped() {
    let skipped = [
        "#[cfg(test)] fn f() { match r { Err(_) => 0 } }",
        "#[cfg(test)] #[allow(dead_code)] fn f() { match r { Err(_) => 0 } }",
        "#[cfg(test)] mod tests { fn f() { match r { Err(_) => 0 } } }",
        "#[cfg(test)] thread_local! { static C: Cell<usize> = Cell::new(0); }",
        "struct S { #[cfg(test)] a: Cell<u8>, }",
        "fn f() { #[cfg(test)] C.with(|c| c.set(Cell::new(1))); }",
        "fn f() { match r { #[cfg(test)] Err(_) => 0, Ok(v) => v } }",
    ];
    for src in skipped {
        assert_eq!(rules(src), [], "{src}");
    }
    let linted = [
        "#[cfg(all(test))] fn f() { match r { Err(_) => 0 } }",
        "#[cfg(not(test))] fn f() { match r { Err(_) => 0 } }",
        "#[cfg(any(test, x))] fn f() { match r { Err(_) => 0 } }",
        "#![cfg(test)] fn f() { match r { Err(_) => 0 } }",
        "#[cfg(test)] use x::Y; fn f() { match r { Err(_) => 0 } }",
        "#[cfg(test)] const A: u8 = 1; fn f() { match r { Err(_) => 0 } }",
        "fn f() { #[cfg(test)] C.with(|c| c.set(1)); match r { Err(_) => 0 } }",
        "struct S { #[cfg(test)] a: u8, b: u8 } fn f() { match r { Err(_) => 0 } }",
    ];
    for src in linted {
        assert_eq!(rules(src), [CatchAll], "{src}");
    }
    // A field after the skipped one is still read.
    let src = "struct S { #[cfg(test)] a: Cell<u8>, b: Cell<u8> }";
    assert_eq!(rules(src), [CellRule]);
}

#[test]
fn sites_name_the_innermost_function() {
    let src = "fn outer() {\n fn inner() { match r { Err(_) => 0 } }\n match r { Err(_) => 0 }\n \
               let g = |x: fn(u8) -> u8| match x { Err(_) => 0 };\n}\n\
               const K: u8 = match r { Err(_) => 0 };\nimpl T { fn m(&self); }";
    let got = sites(src);
    let want = [
        (2, "inner".to_owned(), CatchAll),
        (3, "outer".to_owned(), CatchAll),
        (4, "outer".to_owned(), CatchAll),
        (6, "-".to_owned(), CatchAll),
    ];
    assert_eq!(got, want);
}

#[test]
fn cell_rule() {
    let flagged = [
        "struct S { c: Cell<u8> }",
        "struct S { c: RefCell<u8> }",
        "struct S { c: std::cell::Cell<u8> }",
        "struct S { c: std::cell::r#Cell<u8> }",
        "type C = Cell<u8>; struct S { c: C }",
        "fn f() { let c = Cell::new(0); }",
    ];
    for src in flagged {
        assert_eq!(rules(src), [CellRule], "{src}");
        // `jpdf-engine`'s files: no `Cell` rule.
        let engine = lint_file("crates/jpdf-engine/src/lib.rs", src, false);
        assert_eq!(engine.map(|f| f.sites.len()), Ok(0), "{src}");
        for module in CELL_MODULES {
            let got = lint_file(module, src, true);
            assert_eq!(got.map(|f| f.sites.len()), Ok(0), "{module}: {src}");
        }
    }
    let quiet = [
        "struct S { c: CellRef<u8> }",
        "struct S { cell: u8 }",
        "struct S { c: OnceCell<u8> }",
        "// Cell<u8>",
        "const S: &str = \"RefCell\";",
    ];
    for src in quiet {
        assert_eq!(rules(src), [], "{src}");
    }
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-reader-lint-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(d).unwrap()
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

const BAD: &str = "fn f() { match r { Err(_) => 0 } }";
const ONE: [(&str, bool); 1] = [("k", true)];

#[test]
fn the_module_walk_reads_non_test_modules() {
    let root = scratch("walk");
    write(
        &root,
        "k/src/lib.rs",
        "mod a;\n#[cfg(test)]\nmod a_tests;\n#[path = \"x/y.rs\"]\nmod b;\npub(crate) mod c;\n\
         pub mod d { fn g() {} }\n#[cfg(test)]\n#[path = \"t.rs\"]\nmod t;\n#[doc = \"missing.rs\"]\nmod z;",
    );
    write(&root, "k/src/a.rs", &format!("mod inner;\n{BAD}"));
    write(&root, "k/src/a/inner.rs", BAD);
    write(&root, "k/src/x/y.rs", BAD);
    write(&root, "k/src/c/mod.rs", &format!("mod e;\n{BAD}"));
    write(&root, "k/src/c/e.rs", BAD);
    write(&root, "k/src/z.rs", BAD);
    // Not reached: test modules and a file no `mod` names.
    write(&root, "k/src/a_tests.rs", BAD);
    write(&root, "k/src/t.rs", BAD);
    write(&root, "k/src/orphan.rs", BAD);
    let r = lint(&root, &ONE).unwrap();
    assert_eq!(r.files, 7);
    let files: Vec<&str> = r.sites.iter().map(|s| s.file.as_str()).collect();
    let want = [
        "k/src/a.rs",
        "k/src/a/inner.rs",
        "k/src/c/e.rs",
        "k/src/c/mod.rs",
        "k/src/x/y.rs",
        "k/src/z.rs",
    ];
    assert_eq!(files, want);
    assert_eq!(r.matches, 6);
}

#[test]
fn module_walk_errors() {
    let cases: [(&str, &[(&str, &str)]); 7] = [
        ("missing lib", &[]),
        ("no file", &[("k/src/lib.rs", "mod a;")]),
        (
            "both",
            &[
                ("k/src/lib.rs", "mod a;"),
                ("k/src/a.rs", ""),
                ("k/src/a/mod.rs", ""),
            ],
        ),
        (
            "in a block",
            // `k/src/a.rs` too, so only the block makes it an error.
            &[
                ("k/src/lib.rs", "mod m { mod a; }"),
                ("k/src/m/a.rs", ""),
                ("k/src/a.rs", ""),
            ],
        ),
        (
            "parent path",
            &[
                ("k/src/lib.rs", "#[path = \"../x.rs\"] mod a;"),
                ("k/x.rs", ""),
            ],
        ),
        (
            "absolute path",
            &[("k/src/lib.rs", "#[path = \"/x.rs\"] mod a;")],
        ),
        (
            "named twice",
            &[
                ("k/src/lib.rs", "mod a; #[path = \"a.rs\"] mod b;"),
                ("k/src/a.rs", ""),
            ],
        ),
    ];
    for (i, (what, files)) in cases.iter().enumerate() {
        let root = scratch(&format!("err{i}"));
        for (rel, text) in *files {
            write(&root, rel, text);
        }
        assert!(lint(&root, &ONE).is_err(), "{what}");
    }
    // A symlinked module file is refused.
    let root = scratch("symlink");
    write(&root, "k/src/lib.rs", "mod a;");
    write(&root, "elsewhere.rs", "");
    symlink(root.join("elsewhere.rs"), root.join("k/src/a.rs")).unwrap();
    assert!(lint(&root, &ONE).is_err());
    // A symlinked directory on the way out of the checkout is refused too (R1.5).
    let root = scratch("symdir");
    let outside = scratch("symdir-outside");
    write(&root, "k/src/lib.rs", "mod a;");
    write(&outside, "mod.rs", BAD);
    symlink(&outside, root.join("k/src/a")).unwrap();
    assert!(lint(&root, &ONE).is_err());
    // A file that doesn't lex fails the run, not only its sites.
    let root = scratch("lex");
    write(&root, "k/src/lib.rs", "const S: &str = \"open;");
    assert!(lint(&root, &ONE).is_err());
}

/// The caps at their boundary: a file of `max_file` bytes and a crate of `max_files` files
/// pass; one byte or one file more is an error (R1.4).
#[test]
fn file_size_and_count_caps() {
    let root = scratch("caps");
    let lib = "mod a;\nfn f() { match r { _ => 1 } }\n";
    write(&root, "k/src/lib.rs", lib);
    write(&root, "k/src/a.rs", "");
    let size = u64::try_from(lib.len()).unwrap();
    assert!(lint_capped(&root, &ONE, size, 2).is_ok());
    assert!(lint_capped(&root, &ONE, size - 1, 2).is_err());
    assert!(lint_capped(&root, &ONE, size, 1).is_err());
    assert_eq!((MAX_FILE, MAX_FILES), (4 << 20, 512));
}

/// R4.1, R4.3: a pattern nested past `MAX_PATTERN_DEPTH` is a catch-all, and a deep one is
/// read in bounded time and stack (20000 levels of each form).
#[test]
fn deep_patterns_are_bounded() {
    let n = 20_000;
    let forms = [
        format!("{}_{}", "(".repeat(n), ")".repeat(n)),
        format!("{}_", "e @ ".repeat(n)),
        format!("{}_{}", "A | (".repeat(n), ")".repeat(n)),
        format!("{}A{}", "(".repeat(n), ")".repeat(n)),
    ];
    for p in forms {
        let started = std::time::Instant::now();
        assert_eq!(rules(&arms(&format!("Err({p}) => Ok(None)"))), [CatchAll]);
        assert!(started.elapsed().as_secs() < 5, "{}", &p[..20]);
    }
    // At the cap a specific pattern stays specific; one level deeper is a catch-all.
    let at = |k: usize| format!("Err({}A{}) => 0", "(".repeat(k), ")".repeat(k));
    assert_eq!(rules(&arms(&at(MAX_PATTERN_DEPTH))), []);
    assert_eq!(rules(&arms(&at(MAX_PATTERN_DEPTH + 1))), [CatchAll]);
    // The spec's example: a parenthesized or-group is two levels (parentheses, then `|`).
    let groups = "Err(A | (B | (C | (D | E)))) => 0";
    assert_eq!(rules(&arms(groups)), []);
    let deeper = "Err(A | (B | (C | (D | (E | F))))) => 0";
    assert_eq!(rules(&arms(deeper)), [CatchAll]);
}

fn site(function: &str, rule: Rule) -> Site {
    Site {
        file: SYNTAX.to_owned(),
        line: 1,
        function: function.to_owned(),
        rule,
        what: "w".to_owned(),
    }
}

fn entry(function: &'static str, rule: Rule, count: usize, why: Why) -> Entry {
    Entry {
        file: SYNTAX,
        function,
        rule,
        count,
        why,
    }
}

#[test]
fn judge_entries() {
    let report = |sites: Vec<Site>| Report {
        files: 1,
        matches: 1,
        sites,
    };
    let two = report(vec![site("f", CatchAll), site("f", CatchAll)]);
    // Exactly the count: covered.
    let v = judge(&two, &[entry("f", CatchAll, 2, Why::Reason("r"))]);
    assert_eq!(v, Verdict::default());
    // Fewer or more than the count: a problem, and the sites stay problems.
    for count in [1, 3] {
        let v = judge(&two, &[entry("f", CatchAll, count, Why::Reason("r"))]);
        assert_eq!(v.problems.len(), 3, "count {count}: {v:?}");
    }
    // A function whose name ends with the entry's is another function.
    let pre = report(vec![site("pre_f", CatchAll)]);
    let v = judge(&pre, &[entry("f", CatchAll, 0, Why::Reason("r"))]);
    assert_eq!(v.problems.len(), 1, "{v:?}");
    // A stale entry's problem names it and its reason.
    let v = judge(&two, &[entry("f", CatchAll, 3, Why::Reason("r"))]);
    let stale = "entry `crates/jpdf-syntax/src/x.rs f catch-all` (r) expects 3 site(s), found 2";
    assert_eq!(v.problems.first().map(String::as_str), Some(stale));
    // Another function, rule or file covers nothing; the entry is stale.
    let other_file = Entry {
        file: "crates/jpdf-cos/src/lib.rs",
        ..entry("f", CatchAll, 2, Why::Reason("r"))
    };
    for e in [
        entry("g", CatchAll, 2, Why::Reason("r")),
        entry("f", NeedDataArm, 2, Why::Reason("r")),
        other_file,
    ] {
        let v = judge(&two, &[e]);
        assert_eq!(v.problems.len(), 3, "{e:?}: {v:?}");
    }
    // No sites: ok; nothing read: a problem.
    assert_eq!(judge(&report(vec![]), &[]), Verdict::default());
    let empty = Report::default();
    assert_eq!(judge(&empty, &[]).problems.len(), 1);
}

/// The repository's own crates pass with the committed entries, and every entry is used,
/// reasoned and of an allowable rule.
#[test]
fn the_repository_passes() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let report = lint(&repo, &SCOPE).unwrap();
    let v = judge(&report, &ENTRIES);
    assert_eq!(v.problems, Vec::<String>::new());
    assert!(report.files >= 19, "{}", report.files);
    for e in ENTRIES {
        assert_ne!(e.rule, Unreadable);
        let Why::Reason(r) = e.why;
        assert!(!r.trim().is_empty());
    }
}
