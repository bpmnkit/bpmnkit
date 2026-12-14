//! S1: lexer, lossless tree and parser (doc/landkit/03-plan.md section 4, S1).
use landkit_core::cst::{Node, SyntaxKind, TokenKind};
use landkit_core::lex::lex;
use landkit_core::parse::parse;
use landkit_core::Severity;
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn land_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            land_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "land") {
            out.push(p);
        }
    }
}

fn all_land() -> Vec<PathBuf> {
    let mut v = vec![];
    land_files(&fixtures(), &mut v);
    v
}

/// Tokens of the tree, in order, must tile the input exactly.
fn assert_lossless(text: &str) {
    let p = parse(0, text);
    let mut pos = 0u32;
    let mut rebuilt = String::new();
    for t in p.root.tokens() {
        assert_eq!(t.span.start, pos, "gap or overlap in {text:?}");
        rebuilt.push_str(t.text(text));
        pos = t.span.end;
    }
    assert_eq!(pos as usize, text.len());
    assert_eq!(rebuilt, text);
    assert_eq!((p.root.span.start, p.root.span.end), (0, text.len() as u32));
}

fn kinds(root: &Node, k: SyntaxKind) -> Vec<&Node> {
    root.find_all(k)
}

fn ok(text: &str) -> Node {
    let p = parse(0, text);
    assert!(p.diagnostics.is_empty(), "{text:?}: {:?}", p.diagnostics);
    p.root
}

fn top(root: &Node) -> Vec<SyntaxKind> {
    root.nodes().map(|n| n.kind).collect()
}

#[test]
fn lossless_for_every_fixture() {
    let files = all_land();
    assert!(files.len() > 25);
    for f in files {
        assert_lossless(&fs::read_to_string(&f).unwrap());
    }
}

#[test]
fn lexer_tokens_tile_the_input() {
    let text = "a -> b: \"x y\" # c\r\n<-> 'q' [ ] { } , . :";
    let toks = lex(0, text);
    assert_eq!(toks.iter().map(|t| t.text(text)).collect::<String>(), text);
    assert!(toks.iter().any(|t| t.kind == TokenKind::BiArrow));
    assert!(toks.iter().any(|t| t.kind == TokenKind::Comment));
}

#[test]
fn tiny_is_one_relation() {
    let root = ok("A -> B\n");
    assert_eq!(top(&root), [SyntaxKind::Relation]);
    let rel = root.nodes().next().unwrap();
    assert_eq!(kinds(rel, SyntaxKind::Refs).len(), 2);
}

#[test]
fn lists_and_chains() {
    let root = ok("a, b -> c, d: label\nx -> y -> z\n");
    assert_eq!(top(&root), [SyntaxKind::Relation, SyntaxKind::Relation]);
    let rels = kinds(&root, SyntaxKind::Relation);
    assert_eq!(kinds(rels[0], SyntaxKind::Refs).len(), 2);
    assert_eq!(kinds(rels[0], SyntaxKind::Path).len(), 4);
    assert_eq!(kinds(rels[1], SyntaxKind::Refs).len(), 3);
}

#[test]
fn sourceless_relation_in_block() {
    let src = "system a \"A\" {\n  -> psp: charge { tech: REST }\n}\n";
    let root = ok(src);
    let rel = kinds(&root, SyntaxKind::Relation);
    assert_eq!(rel.len(), 1);
    assert_eq!(kinds(rel[0], SyntaxKind::Refs).len(), 1);
    assert_eq!(kinds(rel[0], SyntaxKind::Block).len(), 1);
}

#[test]
fn one_line_block_with_commas() {
    let root = ok("system psp \"P\" { external: true, owner: payments, tags: [a, b] }\n");
    assert_eq!(kinds(&root, SyntaxKind::Property).len(), 3);
    assert_eq!(kinds(&root, SyntaxKind::List).len(), 1);
}

#[test]
fn flat_dotted_declaration() {
    let root = ok("component commerce.shop.api \"Shop API\" { tech: Rust }\n");
    let paths = kinds(&root, SyntaxKind::Path);
    assert_eq!(paths[0].tokens().len(), 5);
}

#[test]
fn keyword_then_arrow_is_a_relation() {
    let root = ok("team -> x\nsystem, b -> c\nview.x -> y\n");
    assert_eq!(top(&root), [SyntaxKind::Relation; 3]);
}

#[test]
fn hash_comment_rules() {
    let src = "# top\nprocess p \"P\" {\n  bpmn: f.bpmn#Id # tail\n  owner: \"#payments\"\n}\n";
    let root = ok(src);
    let vals: Vec<_> = kinds(&root, SyntaxKind::Value)
        .iter()
        .map(|v| v.text(src))
        .collect();
    assert_eq!(vals, ["f.bpmn#Id", "\"#payments\""]);
    let comments = root
        .tokens()
        .iter()
        .filter(|t| t.kind == TokenKind::Comment)
        .count();
    assert_eq!(comments, 2);
}

#[test]
fn bare_url_value() {
    let src = "system s \"S\" { repo: https://github.com/acme/shop }\n";
    let root = ok(src);
    assert_eq!(
        kinds(&root, SyntaxKind::Value)[0].text(src),
        "https://github.com/acme/shop"
    );
}

#[test]
fn spaces_around_separators() {
    let src = "a -> b : \"x\"\nsystem s \"S\" { tech : Rust , owner : p }\n";
    ok(src);
}

#[test]
fn ids_with_dashes() {
    let src = "feature place-order \"P\"\nreplaced-by-x -> a-b.c-d\na->b\n";
    let root = ok(src);
    let paths: Vec<_> = kinds(&root, SyntaxKind::Path)
        .iter()
        .map(|p| p.text(src))
        .collect();
    assert_eq!(paths, ["place-order", "replaced-by-x", "a-b.c-d", "a", "b"]);
}

#[test]
fn crlf_input() {
    let src = "system a \"A\" {\r\n  tech: Rust\r\n}\r\na -> b\r\n";
    ok(src);
    assert_lossless(src);
}

#[test]
fn meta_block_and_step() {
    let root = ok("process p \"P\" {\n  step T1 -> a.b, c: note here\n  meta { k: v }\n}\n");
    assert_eq!(kinds(&root, SyntaxKind::Step).len(), 1);
    assert_eq!(kinds(&root, SyntaxKind::Meta).len(), 1);
}

#[test]
fn error_fixtures_match_expected_json() {
    let mut n = 0;
    let dir = fixtures().join("errors");
    for f in all_land().into_iter().filter(|f| f.starts_with(&dir)) {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("L00") {
            continue;
        }
        n += 1;
        let text = fs::read_to_string(&f).unwrap();
        let expected: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(f.with_extension("json")).unwrap()).unwrap();
        // The fixture json is the full `check` result; the parser alone reports the L0xx part.
        let expected = serde_json::Value::Array(
            expected
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["code"].as_str().unwrap().starts_with("L0"))
                .cloned()
                .collect(),
        );
        let p = parse(0, &text);
        let got: Vec<_> = p
            .diagnostics
            .iter()
            .map(|d| {
                serde_json::json!({ "code": format!("{:?}", d.code), "severity": match d.severity {
                    Severity::Error => "error", Severity::Warning => "warning", Severity::Info => "info" },
                    "line": d.line, "col": d.col })
            })
            .collect();
        assert_eq!(serde_json::Value::Array(got), expected, "{name}");
        assert_lossless(&text);
    }
    assert_eq!(n, 5);
}

#[test]
fn l003_single_quote_has_fix() {
    let p = parse(0, "system a 'Sh\"op'\n");
    let d = &p.diagnostics[0];
    assert_eq!(d.code.name(), "bad-string");
    let fix = d.fix.as_ref().unwrap();
    assert_eq!(fix.range, [1, 10, 1, 17]);
    assert_eq!(fix.text, "\"Sh\\\"op\"");
}

#[test]
fn l003_unterminated_double_quote() {
    let p = parse(0, "system a \"Shop\nsystem b \"B\"\n");
    assert_eq!(p.diagnostics.len(), 1);
    assert_eq!(p.diagnostics[0].line, 1);
    assert!(p.diagnostics[0].fix.is_none());
}

#[test]
fn l004_has_quote_fix() {
    let p = parse(0, "system a \"A\" {\n  tech: Rust, Go\n}\n");
    let d = &p.diagnostics[0];
    assert_eq!(d.fix.as_ref().unwrap().text, "\"Rust, Go\"");
    assert_eq!(d.fix.as_ref().unwrap().range, [2, 9, 2, 17]);
}

#[test]
fn l004_three_unquoted_values() {
    let p = parse(0, "system a \"A\" {\n  tech: Rust, Go, C\n}\n");
    assert_eq!(p.diagnostics.len(), 1, "{:?}", p.diagnostics);
    let d = &p.diagnostics[0];
    assert_eq!(d.code, landkit_core::Code::L004);
    assert_eq!(d.fix.as_ref().unwrap().text, "\"Rust, Go, C\"");
}

#[test]
fn l003_single_quote_fix_keeps_escaped_double_quote() {
    // Value is `say "hi"`; naively escaping `"` again would leave `\\"` and end the string early.
    let p = parse(0, "system a 'say \\\"hi\\\"'\n");
    let d = &p.diagnostics[0];
    assert_eq!(d.code, landkit_core::Code::L003);
    assert_eq!(d.fix.as_ref().unwrap().text, "\"say \\\"hi\\\"\"");
    let p = parse(0, "system a 'a\\\\b \"q\" it\\'s'\n");
    assert_eq!(
        p.diagnostics[0].fix.as_ref().unwrap().text,
        "\"a\\\\b \\\"q\\\" it's\""
    );
}

#[test]
fn error_line_does_not_hide_next_statement() {
    let p = parse(0, "@@ junk here\nsystem a \"A\"\n% oops\na -> b\n");
    assert_eq!(p.diagnostics.len(), 2);
    assert_eq!((p.diagnostics[0].line, p.diagnostics[1].line), (1, 3));
    let kinds: Vec<_> = p.root.nodes().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        [
            SyntaxKind::Error,
            SyntaxKind::Element,
            SyntaxKind::Error,
            SyntaxKind::Relation
        ]
    );
}

#[test]
fn stray_close_brace_and_junk_after_statement() {
    let p = parse(0, "}\nsystem a \"A\" extra\na -> b\n");
    assert_eq!(p.diagnostics.len(), 2);
    assert!(p.root.nodes().any(|n| n.kind == SyntaxKind::Relation));
}

#[test]
fn unclosed_block_at_eof() {
    let p = parse(0, "system a \"A\" {\n  component b \"B\" {\n    tech: x\n");
    assert_eq!(p.diagnostics.len(), 2);
    assert!(p
        .diagnostics
        .iter()
        .all(|d| d.code.name() == "unclosed-block"));
    assert_eq!((p.diagnostics[0].line, p.diagnostics[1].line), (1, 2));
    assert_lossless("system a \"A\" {\n  component b \"B\" {\n    tech: x\n");
}

#[test]
fn writers_parse_clean() {
    let dir = fixtures().join("writers");
    let mut n = 0;
    for f in all_land().into_iter().filter(|f| f.starts_with(&dir)) {
        n += 1;
        ok(&fs::read_to_string(&f).unwrap());
    }
    assert_eq!(n, 4);
}

#[test]
fn non_error_fixtures_parse_clean() {
    let err_dir = fixtures().join("errors");
    for f in all_land().into_iter().filter(|f| !f.starts_with(&err_dir)) {
        ok(&fs::read_to_string(&f).unwrap());
    }
}

#[test]
fn no_panic_and_lossless_on_pseudo_random_input() {
    const ALPHABET: &[u8] = b"{}[]:,.->< #\"'\n\r@%\tabsystemteamstepmeta_9\xc3\xa9";
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..200 {
        let mut bytes = vec![];
        for _ in 0..(seed % 90) + 1 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let pick = (seed >> 33) as usize;
            if pick.is_multiple_of(5) {
                bytes.push((pick >> 3) as u8); // any byte, lossy-decoded below
            } else {
                bytes.push(ALPHABET[pick % ALPHABET.len()]);
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert_lossless(&text);
    }
}

#[test]
fn deep_nesting_is_capped_not_a_stack_overflow() {
    let n = 20_000;
    let text = format!("{}{}", "group g {\n".repeat(n), "}\n".repeat(n));
    let p = parse(0, &text);
    let l005: Vec<_> = p
        .diagnostics
        .iter()
        .filter(|d| format!("{:?}", d.code) == "L005")
        .collect();
    assert_eq!(l005.len(), 1);
    assert_eq!(p.diagnostics.len(), 1, "{:?}", p.diagnostics);
    assert_lossless(&text);
}

#[test]
fn one_line_relation_block_keeps_property_keys_out_of_refs() {
    let root = ok("system a { a -> b, tech: REST }\nsystem b\n");
    let rel = kinds(&root, SyntaxKind::Relation);
    assert_eq!(
        kinds(kinds(rel[0], SyntaxKind::Refs)[1], SyntaxKind::Path).len(),
        1
    );
    let root = ok("system a\nsystem b\na -> b { tech: REST, async: true }\n");
    let rel = kinds(&root, SyntaxKind::Relation);
    assert_eq!(rel.len(), 1);
    // target list holds just `b`
    let refs = kinds(rel[0], SyntaxKind::Refs);
    assert_eq!(refs.len(), 2);
    assert_eq!(kinds(refs[1], SyntaxKind::Path).len(), 1);
    assert_eq!(kinds(rel[0], SyntaxKind::Property).len(), 2);
}
