//! Source checks that run before rustc sees the code. They close the holes the generated
//! `Cargo.toml` cannot: reading host files at compile time (`include*!`, `#[path]`), build-env
//! leaks (`env!`), extra crates (`extern crate`) and loosened lints (crate attributes). This is a
//! guard against accidents and prompt-injected shortcuts, not a sandbox: the builder service
//! isolates rustc itself.

use bpmnkit_wasm_contract::Diagnostic;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::visit::Visit;

/// Macros that read the build host, by any spelling of the path.
const INCLUDES: [&str; 3] = ["include", "include_str", "include_bytes"];
const ENV: [&str; 2] = ["env", "option_env"];

pub const MAX_FILE_BYTES: usize = 256 * 1024;
pub const MAX_TOTAL_BYTES: usize = 1024 * 1024;
pub const MAX_FILES: usize = 32;

fn diag(file: &str, at: proc_macro2::Span, code: &str, message: &str, hint: &str) -> Diagnostic {
    let s = at.start();
    Diagnostic {
        file: file.into(),
        line: s.line as u32,
        col: s.column as u32 + 1,
        code: code.into(),
        message: message.into(),
        suggestion: Some(hint.into()),
    }
}

struct Checker<'a> {
    file: &'a str,
    out: Vec<Diagnostic>,
}

impl Checker<'_> {
    fn forbidden_macro(&mut self, at: proc_macro2::Span, name: &str) {
        self.out.push(diag(
            self.file,
            at,
            "forbidden-macro",
            &format!("`{name}!` is not allowed: workers cannot read the build host"),
            "pass data in through job variables or the manifest instead",
        ));
    }

    fn name(&mut self, id: &proc_macro2::Ident, bang: bool) {
        // `r#include_str!` still resolves to the built-in macro.
        let raw = id.to_string();
        let n = raw.strip_prefix("r#").unwrap_or(&raw).to_owned();
        if INCLUDES.contains(&n.as_str()) || (bang && ENV.contains(&n.as_str())) {
            self.forbidden_macro(id.span(), &n);
        }
    }

    fn tokens(&mut self, ts: TokenStream) {
        let mut it = ts.into_iter().peekable();
        while let Some(tt) = it.next() {
            match tt {
                TokenTree::Ident(id) => {
                    let bang = matches!(it.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '!');
                    self.name(&id, bang);
                    if id == "extern"
                        && matches!(it.peek(), Some(TokenTree::Ident(n)) if n == "crate")
                    {
                        self.extern_crate(id.span());
                    }
                }
                TokenTree::Punct(p) if p.as_char() == '#' => {
                    if matches!(it.peek(), Some(TokenTree::Punct(b)) if b.as_char() == '!') {
                        it.next();
                    }
                    if let Some(TokenTree::Group(g)) = it.peek() {
                        if g.delimiter() == Delimiter::Bracket && has_path_assign(g.stream()) {
                            self.path_attr(p.span());
                        }
                    }
                }
                TokenTree::Group(g) => self.tokens(g.stream()),
                _ => {}
            }
        }
    }

    fn extern_crate(&mut self, at: proc_macro2::Span) {
        self.out.push(diag(
            self.file,
            at,
            "extern-crate",
            "`extern crate` is not allowed: no crates can be added",
            "use the SDK prelude, serde and serde_json only",
        ));
    }

    fn path_attr(&mut self, at: proc_macro2::Span) {
        self.out.push(diag(
            self.file,
            at,
            "path-attribute",
            "`#[path]` is not allowed: modules must live next to their parent",
            "remove it and put the module at the default location",
        ));
    }
}

/// `path =` anywhere in the stream, at any nesting depth.
fn has_path_assign(ts: TokenStream) -> bool {
    let mut it = ts.into_iter().peekable();
    while let Some(tt) = it.next() {
        match tt {
            TokenTree::Ident(i) if i == "path" || i == "r#path" => {
                if matches!(it.peek(), Some(TokenTree::Punct(e)) if e.as_char() == '=') {
                    return true;
                }
            }
            TokenTree::Group(g) if has_path_assign(g.stream()) => return true,
            _ => {}
        }
    }
    false
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_item_extern_crate(&mut self, i: &'ast syn::ItemExternCrate) {
        self.extern_crate(i.extern_token.span);
    }

    fn visit_attribute(&mut self, a: &'ast syn::Attribute) {
        use syn::spanned::Spanned;
        if a.path().is_ident("path") {
            self.path_attr(a.span());
        } else if a.path().is_ident("cfg_attr") {
            if let syn::Meta::List(l) = &a.meta {
                // `#[cfg_attr(all(), cfg_attr(all(), path = "…"))]` hides it at any depth.
                if has_path_assign(l.tokens.clone()) {
                    self.path_attr(a.span());
                }
            }
        }
        syn::visit::visit_attribute(self, a);
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if let Some(last) = m.path.segments.last() {
            self.name(&last.ident, true);
        }
        self.tokens(m.tokens.clone());
    }

    fn visit_use_name(&mut self, u: &'ast syn::UseName) {
        self.name(&u.ident, true);
    }

    fn visit_use_rename(&mut self, u: &'ast syn::UseRename) {
        self.name(&u.ident, true);
    }
}

/// Deepest nesting of groups, operators and types accepted. `syn` recurses once or more per level.
const MAX_NESTING: usize = 1024;

/// Stack of the checking thread. Covers [`MAX_NESTING`] in a debug build, and the long but flat
/// chains (`a + b + …`, `a.b()…`) that nest in the syntax tree up to [`MAX_FILE_BYTES`].
const CHECK_STACK_BYTES: usize = 256 << 20;

/// Upper bound of how deep the parser recurses at any token: open groups, plus the operators and
/// keywords since the expression or type began. `None` is within [`MAX_NESTING`].
fn too_deep(ts: TokenStream) -> Option<proc_macro2::Span> {
    struct Level {
        tokens: std::iter::Peekable<proc_macro2::token_stream::IntoIter>,
        base: usize,
        run: usize,
        /// A `,` inside `<…>` or `|…|` does not end the expression around it.
        in_list: bool,
    }
    let level = |ts: TokenStream, base| Level {
        tokens: ts.into_iter().peekable(),
        base,
        run: 0,
        in_list: false,
    };
    let mut open = vec![level(ts, 0)];
    while let Some(l) = open.last_mut() {
        let Some(tt) = l.tokens.next() else {
            open.pop();
            continue;
        };
        let span = tt.span();
        match tt {
            TokenTree::Punct(p) => match p.as_char() {
                ';' => (l.run, l.in_list) = (0, false),
                ',' if !l.in_list => l.run = 0,
                ',' | '.' | ':' | '+' | '?' => {}
                c => {
                    l.in_list |= matches!(c, '<' | '|');
                    l.run += 1;
                }
            },
            TokenTree::Ident(i) => {
                if i == "else" {
                    // `else if` chains are long in real code and cheap to recurse into.
                    l.tokens
                        .next_if(|t| matches!(t, TokenTree::Ident(i) if i == "if"));
                }
                let keyword = [
                    "return", "break", "yield", "if", "match", "while", "for", "in",
                ]
                .iter()
                .any(|k| i == k);
                l.run += usize::from(keyword);
            }
            TokenTree::Group(g) => {
                let base = l.base + l.run + 1;
                // A block ends its statement or item unless the expression goes on after it.
                let goes_on = match l.tokens.peek() {
                    Some(TokenTree::Punct(p)) => p.as_char() != '#',
                    Some(TokenTree::Ident(i)) => i == "else",
                    _ => false,
                };
                if g.delimiter() == Delimiter::Brace && !goes_on {
                    (l.run, l.in_list) = (0, false);
                }
                open.push(level(g.stream(), base));
            }
            TokenTree::Literal(_) => {}
        }
        if open.last().is_some_and(|l| l.base + l.run > MAX_NESTING) {
            return Some(span);
        }
    }
    None
}

/// Checks one `src/**.rs` file. A file that does not parse yields one `parse` diagnostic.
///
/// Runs on its own thread: the default stack of the service's worker threads overflows, which
/// aborts the whole process, at a few hundred levels.
pub fn check_source(file: &str, text: &str) -> Vec<Diagnostic> {
    let failed = |message: String| {
        vec![Diagnostic {
            file: file.into(),
            line: 0,
            col: 0,
            code: "parse".into(),
            message,
            suggestion: None,
        }]
    };
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("bpmnkit-wasm-check".into())
            .stack_size(CHECK_STACK_BYTES)
            .spawn_scoped(s, || check_on_this_stack(file, text))
            .map_or_else(
                |e| failed(format!("cannot start the source check: {e}")),
                |t| {
                    t.join()
                        .unwrap_or_else(|_| failed("the source check failed".into()))
                },
            )
    })
}

fn check_on_this_stack(file: &str, text: &str) -> Vec<Diagnostic> {
    // Text that does not lex falls through to `parse_file` for its error.
    if let Some(at) = text.parse().ok().and_then(too_deep) {
        return vec![diag(
            file,
            at,
            "too-deep",
            &format!("nested deeper than {MAX_NESTING} levels"),
            "split the expression or type into smaller ones",
        )];
    }
    let ast = match syn::parse_file(text) {
        Ok(a) => a,
        Err(e) => {
            let s = e.span().start();
            return vec![Diagnostic {
                file: file.into(),
                line: s.line as u32,
                col: s.column as u32 + 1,
                code: "parse".into(),
                message: e.to_string(),
                suggestion: None,
            }];
        }
    };
    let mut c = Checker {
        file,
        out: Vec::new(),
    };
    for a in &ast.attrs {
        if !a.path().is_ident("doc") {
            use syn::spanned::Spanned;
            c.out.push(diag(
                file,
                a.span(),
                "crate-attribute",
                "crate-level attributes are not allowed (they could loosen lints or features)",
                "remove the `#![…]` line",
            ));
        }
    }
    c.visit_file(&ast);
    c.out.sort_by_key(|a| (a.line, a.col));
    c.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<String> {
        check_source("src/lib.rs", src)
            .into_iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn clean_source_passes() {
        let src = r#"
            //! doc
            use bpmnkit_wasm_sdk::prelude::*;
            #[derive(Debug)] struct W;
            fn f(env: &str) -> String { format!("{env} {}", 1) }
            mod inner { pub fn g() {} }
        "#;
        assert_eq!(codes(src), Vec::<String>::new());
    }

    #[test]
    fn negative_fixtures() {
        let cases: &[(&str, &str)] = &[
            (
                r#"const X: &[u8] = include_bytes!("/etc/passwd");"#,
                "forbidden-macro",
            ),
            (
                r#"const X: &str = std::include_str!("/etc/passwd");"#,
                "forbidden-macro",
            ),
            (r#"include!("/tmp/x.rs");"#, "forbidden-macro"),
            (r#"const X: &str = env!("HOME");"#, "forbidden-macro"),
            (
                r#"const X: Option<&str> = option_env!("HOME");"#,
                "forbidden-macro",
            ),
            ("extern crate libc;", "extern-crate"),
            (
                r#"const X: &str = r#include_str!("/etc/passwd");"#,
                "forbidden-macro",
            ),
            (r#"const X: &str = r#env!("HOME");"#, "forbidden-macro"),
            (
                r#"#[cfg_attr(all(), cfg_attr(all(), path = "/etc/x.rs"))] mod m;"#,
                "path-attribute",
            ),
            (
                r#"macro_rules! m { () => { #[cfg_attr(all(), path = "/x.rs")] mod q; } }"#,
                "path-attribute",
            ),
            (r#"#[path = "/etc/x.rs"] mod m;"#, "path-attribute"),
            (
                r#"#[cfg_attr(all(), path = "/etc/x.rs")] mod m;"#,
                "path-attribute",
            ),
            ("#![allow(unsafe_code)]\nfn f() {}", "crate-attribute"),
            ("#![feature(x)]", "crate-attribute"),
            ("use std::include_str;", "forbidden-macro"),
            // Hidden in a macro_rules body or passed as a bare ident.
            (
                r#"macro_rules! m { () => { include_str!("/etc/passwd") } }"#,
                "forbidden-macro",
            ),
            (
                "macro_rules! m { ($n:ident) => { $n!(\"/x\") } } m!(include_str);",
                "forbidden-macro",
            ),
            (
                "macro_rules! m { () => { extern crate libc; } }",
                "extern-crate",
            ),
            (
                r##"macro_rules! m { () => { #[path = "/x"] mod q; } }"##,
                "path-attribute",
            ),
        ];
        for (src, code) in cases {
            assert!(
                codes(src).contains(&(*code).to_string()),
                "{src} -> {:?}",
                codes(src)
            );
        }
    }

    #[test]
    fn deep_nesting_is_a_diagnostic() {
        let n = 40_000;
        let wrap = |open: &str, inner: &str, close: &str| {
            format!("{}{inner}{}", open.repeat(n), close.repeat(n))
        };
        for e in [
            wrap("(", "1", ")"),
            wrap("{", "", "}"),
            wrap("!", "a", ""),
            wrap("return ", "", ""),
            wrap("||", "1", ""),
            wrap("|a, b|", "1", ""),
            wrap("a = ", "1", ""),
            wrap("a = {} = ", "1", ""),
            wrap("if ", "a", ""),
            format!("a as {}", wrap("V<", "u8", ">")),
            format!("a as {}", wrap("V<u8, ", "u8", ">")),
            format!("a as {}", wrap("&", "u8", "")),
        ] {
            let d = codes(&format!("fn f() {{ {e}; }}"));
            assert_eq!(d, ["too-deep"], "{}", &e[..20]);
        }
    }

    #[test]
    fn long_flat_source_passes() {
        for e in [
            format!("1{}", "+1".repeat(100_000)),
            format!("a{}", ".b()".repeat(50_000)),
            format!("if a {{}} {}", "else if a {}".repeat(15_000)),
            format!("[{}]", "-1, ".repeat(50_000)),
            format!("match a {{ {} }}", "1 => &2, ".repeat(20_000)),
        ] {
            let d = codes(&format!("fn f() {{ {e}; }}"));
            assert!(d.is_empty(), "{d:?} {}", &e[..20]);
        }
        assert!(codes(&"fn f() -> bool { !a }\n".repeat(10_000)).is_empty());
    }

    #[test]
    fn parse_error_has_position() {
        let d = check_source("src/lib.rs", "fn f() {\n  let x = ;\n}");
        assert_eq!((d[0].code.as_str(), d[0].line), ("parse", 2));
    }

    #[test]
    fn diagnostics_carry_file_line_and_a_hint() {
        let d = check_source("src/a.rs", "\n\nextern crate x;");
        assert_eq!(
            (d[0].file.as_str(), d[0].line, d[0].col),
            ("src/a.rs", 3, 1)
        );
        assert!(d[0].suggestion.is_some());
    }
}
