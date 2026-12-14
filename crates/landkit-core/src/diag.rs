//! Diagnostic codes, diagnostics and the `check` report (design §3).

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// Stable codes; never reused. Ordering follows the number, which sorts diagnostics.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Code {
    L001,
    L002,
    L003,
    L004,
    L005,
    L101,
    L102,
    L103,
    L104,
    L110,
    L111,
    L112,
    L201,
    L202,
    L203,
    L204,
    L205,
    L210,
    L301,
    L302,
    L303,
    L304,
    L305,
    L306,
    L307,
    L308,
    L401,
    L402,
    L403,
    L404,
    L405,
    L406,
    L407,
    L408,
    L501,
    L502,
    L503,
}

impl Code {
    pub const ALL: [Code; 37] = [
        Code::L001,
        Code::L002,
        Code::L003,
        Code::L004,
        Code::L005,
        Code::L101,
        Code::L102,
        Code::L103,
        Code::L104,
        Code::L110,
        Code::L111,
        Code::L112,
        Code::L201,
        Code::L202,
        Code::L203,
        Code::L204,
        Code::L205,
        Code::L210,
        Code::L301,
        Code::L302,
        Code::L303,
        Code::L304,
        Code::L305,
        Code::L306,
        Code::L307,
        Code::L308,
        Code::L401,
        Code::L402,
        Code::L403,
        Code::L404,
        Code::L405,
        Code::L406,
        Code::L407,
        Code::L408,
        Code::L501,
        Code::L502,
        Code::L503,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Code::L001 => "unexpected-token",
            Code::L002 => "unclosed-block",
            Code::L003 => "bad-string",
            Code::L004 => "unquoted-value",
            Code::L005 => "nesting-too-deep",
            Code::L101 => "implicit-element",
            Code::L102 => "implicit-near-declared",
            Code::L103 => "conflicting-redeclaration",
            Code::L104 => "kind-not-allowed",
            Code::L110 => "unknown-property",
            Code::L111 => "bad-value",
            Code::L112 => "duplicate-property",
            Code::L201 => "unknown-ref",
            Code::L202 => "ambiguous-ref",
            Code::L203 => "duplicate-relation",
            Code::L204 => "self-relation",
            Code::L205 => "endpoint-kind",
            Code::L210 => "dependency-cycle",
            Code::L301 => "required-missing",
            Code::L302 => "unknown-team",
            Code::L303 => "no-relations",
            Code::L304 => "depends-on-retired",
            Code::L305 => "team-owns-nothing",
            Code::L306 => "credential-in-value",
            Code::L307 => "secret-incomplete",
            Code::L308 => "duplicate-env",
            Code::L401 => "bpmn-unreadable",
            Code::L402 => "bpmn-process-missing",
            Code::L403 => "step-id-unknown",
            Code::L404 => "step-target-unknown",
            Code::L405 => "service-task-unlinked",
            Code::L406 => "job-type-conflict",
            Code::L407 => "links-differ",
            Code::L408 => "bpmn-secret-unknown",
            Code::L501 => "empty-view",
            Code::L502 => "unknown-selector-key",
            Code::L503 => "view-id-clash",
        }
    }

    /// Severity outside strict mode; strict mode makes `L405` a warning and `L307` an error.
    pub fn default_severity(self) -> Severity {
        use Code::*;
        match self {
            L101 | L210 | L303 | L305 | L307 | L401 | L405 => Severity::Info,
            L102 | L110 | L112 | L203 | L204 | L304 | L308 | L407 | L408 | L501 => {
                Severity::Warning
            }
            _ => Severity::Error,
        }
    }
}

/// A text replacement; `range` is `[line, col, endLine, endCol]`, 1-based, end exclusive.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Fix {
    pub file: String,
    pub range: [u32; 4],
    pub text: String,
}

#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub code: Code,
    pub name: &'static str,
    pub severity: Severity,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
}

/// `name` is derived from `code` on input, so a `&'static str` survives deserialisation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticJson {
    code: Code,
    severity: Severity,
    file: String,
    line: u32,
    col: u32,
    end_line: u32,
    end_col: u32,
    message: String,
    #[serde(default)]
    hint: Option<String>,
    #[serde(default)]
    fix: Option<Fix>,
}

// Hand-written: a derived impl would tie `'de` to the `&'static str` of `name`.
impl<'de> Deserialize<'de> for Diagnostic {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        DiagnosticJson::deserialize(d).map(Into::into)
    }
}

impl From<DiagnosticJson> for Diagnostic {
    fn from(d: DiagnosticJson) -> Self {
        Diagnostic {
            code: d.code,
            name: d.code.name(),
            severity: d.severity,
            file: d.file,
            line: d.line,
            col: d.col,
            end_line: d.end_line,
            end_col: d.end_col,
            message: redact(d.message),
            hint: d.hint.map(redact),
            fix: d.fix.map(|f| Fix {
                text: redact(f.text),
                ..f
            }),
        }
    }
}

impl Diagnostic {
    /// `start` and `end` are 1-based `(line, col)`; severity is the code's default.
    pub fn new(
        code: Code,
        file: impl Into<String>,
        start: (u32, u32),
        end: (u32, u32),
        message: impl Into<String>,
    ) -> Self {
        Diagnostic {
            code,
            name: code.name(),
            severity: code.default_severity(),
            file: file.into(),
            line: start.0,
            col: start.1,
            end_line: end.0,
            end_col: end.1,
            message: redact(message.into()),
            hint: None,
            fix: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(redact(hint.into()));
        self
    }

    pub fn with_fix(mut self, text: impl Into<String>) -> Self {
        self.fix = Some(Fix {
            file: self.file.clone(),
            range: [self.line, self.col, self.end_line, self.end_col],
            text: redact(text.into()),
        });
        self
    }
}

/// Every message, hint and fix passes here: a diagnostic may quote source or BPMN text, and a
/// credential in it must never be echoed.
fn redact(s: String) -> String {
    match crate::secret::redact(&s) {
        std::borrow::Cow::Owned(r) => r,
        std::borrow::Cow::Borrowed(_) => s,
    }
}

/// The one output order of diagnostics: file, line, col, code.
pub fn sort_diagnostics(diags: &mut [Diagnostic]) {
    diags.sort_by(|a, b| (&a.file, a.line, a.col, a.code).cmp(&(&b.file, b.line, b.col, b.code)));
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Counts {
    pub error: u32,
    pub warning: u32,
    pub info: u32,
}

impl Counts {
    pub fn of(diags: &[Diagnostic]) -> Self {
        let mut c = Counts::default();
        for d in diags {
            match d.severity {
                Severity::Error => c.error += 1,
                Severity::Warning => c.warning += 1,
                Severity::Info => c.info += 1,
            }
        }
        c
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Report {
    pub ok: bool,
    pub counts: Counts,
    pub diagnostics: Vec<Diagnostic>,
}

impl Report {
    /// `ok` fails on errors, and with `strict` also on warnings (`check --strict`).
    pub fn new(mut diagnostics: Vec<Diagnostic>, strict: bool) -> Self {
        sort_diagnostics(&mut diagnostics);
        let counts = Counts::of(&diagnostics);
        let ok = counts.error == 0 && !(strict && counts.warning > 0);
        Report {
            ok,
            counts,
            diagnostics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn range(lo: u32, hi: u32) -> Vec<Code> {
        Code::ALL
            .into_iter()
            .filter(|c| {
                let n: u32 = format!("{c:?}")[1..].parse().unwrap();
                (lo..hi).contains(&n)
            })
            .collect()
    }

    #[test]
    fn table_is_complete_and_unique() {
        assert_eq!(Code::ALL.len(), 37);
        let names: HashSet<_> = Code::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), 37);
        let mut sorted = Code::ALL;
        sorted.sort();
        assert_eq!(sorted, Code::ALL);
    }

    #[test]
    fn syntax_codes() {
        assert_eq!(range(0, 100).len(), 5);
        assert!(range(0, 100)
            .iter()
            .all(|c| c.default_severity() == Severity::Error));
        assert_eq!(Code::L003.name(), "bad-string");
    }

    #[test]
    fn declaration_codes() {
        let sev: Vec<_> = range(100, 200)
            .iter()
            .map(|c| c.default_severity())
            .collect();
        use Severity::*;
        assert_eq!(sev, [Info, Warning, Error, Error, Warning, Error, Warning]);
        assert_eq!(Code::L104.name(), "kind-not-allowed");
    }

    #[test]
    fn reference_codes() {
        let sev: Vec<_> = range(200, 300)
            .iter()
            .map(|c| c.default_severity())
            .collect();
        use Severity::*;
        assert_eq!(sev, [Error, Error, Warning, Warning, Error, Info]);
        assert_eq!(Code::L201.name(), "unknown-ref");
    }

    #[test]
    fn policy_codes() {
        let sev: Vec<_> = range(300, 400)
            .iter()
            .map(|c| c.default_severity())
            .collect();
        use Severity::*;
        assert_eq!(
            sev,
            [Error, Error, Info, Warning, Info, Error, Info, Warning]
        );
    }

    #[test]
    fn bpmn_codes() {
        let sev: Vec<_> = range(400, 500)
            .iter()
            .map(|c| c.default_severity())
            .collect();
        use Severity::*;
        assert_eq!(
            sev,
            [Info, Error, Error, Error, Info, Error, Warning, Warning]
        );
    }

    #[test]
    fn view_codes() {
        let sev: Vec<_> = range(500, 600)
            .iter()
            .map(|c| c.default_severity())
            .collect();
        use Severity::*;
        assert_eq!(sev, [Warning, Error, Error]);
    }

    #[test]
    fn report_json_equals_design_example() {
        let d = Diagnostic::new(
            Code::L201,
            "main.land",
            (14, 13),
            (14, 20),
            "unknown element `shop.apo`",
        )
        .with_hint("did you mean `shop.api`?")
        .with_fix("shop.api");
        let other = Diagnostic::new(
            Code::L110,
            "main.land",
            (3, 3),
            (3, 7),
            "unknown property `colr`",
        );
        let report = Report::new(vec![d, other], false);
        let json = serde_json::to_value(&report).unwrap();
        let expected: serde_json::Value = serde_json::from_str(
            r#"{ "ok": false, "counts": { "error": 1, "warning": 1, "info": 0 },
  "diagnostics": [
    { "code": "L110", "name": "unknown-property", "severity": "warning",
      "file": "main.land", "line": 3, "col": 3, "endLine": 3, "endCol": 7,
      "message": "unknown property `colr`" },
    { "code": "L201", "name": "unknown-ref", "severity": "error",
      "file": "main.land", "line": 14, "col": 13, "endLine": 14, "endCol": 20,
      "message": "unknown element `shop.apo`",
      "hint": "did you mean `shop.api`?",
      "fix": { "file": "main.land", "range": [14, 13, 14, 20], "text": "shop.api" } } ] }"#,
        )
        .unwrap();
        assert_eq!(json, expected);
        let back: Report = serde_json::from_value(json).unwrap();
        assert_eq!(back, report);
        assert_eq!(back.diagnostics[1].name, "unknown-ref");
    }

    #[test]
    fn strict_fails_on_warnings() {
        let w = Diagnostic::new(Code::L203, "a.land", (1, 1), (1, 2), "duplicate");
        assert!(Report::new(vec![w.clone()], false).ok);
        assert!(!Report::new(vec![w], true).ok);
    }
}
