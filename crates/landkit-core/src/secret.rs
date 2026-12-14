//! Secrets: a `secret` element describes a credential; its value never belongs in `.land`.
//! [`credential_ranges`] is the one detector. It reads text twice: as written, where an escape
//! (`\n`, `\u000A`) is a token boundary, and decoded (backslash escapes and XML entities), with
//! each hit mapped back to the bytes that spell it. `analyze` masks every hit before parsing
//! (L306), and every output sink writes through [`Redacted`], so a pasted key is reported
//! without being echoed anywhere, however it is escaped.

use std::borrow::Cow;

/// Prefixes of well-known token formats and the minimum run of token characters after them, so
/// prose that only names a format ("a sk_test_ key") stays legal.
const PREFIXES: [(&str, usize); 20] = [
    ("sk_live_", 8),
    ("sk_test_", 8),
    ("rk_live_", 8),
    ("rk_test_", 8),
    ("sk-", 20),
    ("ghp_", 20),
    ("gho_", 20),
    ("ghs_", 20),
    ("ghu_", 20),
    ("github_pat_", 20),
    ("glpat-", 20),
    ("npm_", 30),
    ("AIza", 30),
    ("xoxb-", 8),
    ("xoxp-", 8),
    ("xoxs-", 8),
    ("xoxa-", 8),
    ("xoxr-", 8),
    ("xapp-", 8),
    ("-----BEGIN", 0),
];

/// Below this, a random-looking run is more likely an id or a hash than a key.
const MIN_RUN: usize = 32;
/// Shannon entropy in bits per char; hex digests stay below 4, base64 keys land near 5.
const MIN_ENTROPY: f64 = 4.2;
/// Replaces a credential, padded with `_` to its byte length so spans stay valid.
pub const MASK: &str = "REDACTED";

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

/// Word characters: token characters plus the base64 `+` `/` and the JWT `.`.
fn word_char(c: char) -> bool {
    token_char(c) || matches!(c, '+' | '/' | '.')
}

/// Byte length of the run of token characters at the start of `s`.
fn run(s: &str) -> usize {
    s.find(|c: char| !token_char(c)).unwrap_or(s.len())
}

/// Byte ranges of credential-looking runs in `text`, sorted and disjoint: a known token prefix,
/// a PEM block header, a JWT, an AWS key id, or a long high-entropy token, found in the text as
/// written or after decoding its escapes and entities. Heuristic by design; false positives are
/// cheap (move the text), a leaked key is not.
pub fn credential_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = raw_ranges(text);
    if let Some((decoded, map)) = decode(text) {
        out.extend(
            raw_ranges(&decoded)
                .into_iter()
                .map(|(s, e)| (map[s].0, map[e - 1].1)),
        );
    }
    out.sort_unstable();
    let mut merged: Vec<(usize, usize)> = vec![];
    for (s, e) in out {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// `text` with backslash escapes (JSON and `.land`) and XML character references decoded, and
/// for every decoded byte the source range of the char it came from; `None` when nothing is
/// escaped. One level only: what a reader of the output would see.
fn decode(text: &str) -> Option<(String, Vec<(usize, usize)>)> {
    if !text.contains(['\\', '&']) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let (c, n) = escaped(rest).unwrap_or_else(|| {
            let c = rest.chars().next().expect("i < len");
            (c, c.len_utf8())
        });
        out.push(c);
        map.extend(std::iter::repeat_n((i, i + n), c.len_utf8()));
        i += n;
    }
    Some((out, map))
}

/// The char an escape or entity at the start of `s` stands for, and its source length.
fn escaped(s: &str) -> Option<(char, usize)> {
    let b = s.as_bytes();
    match *b.first()? {
        b'\\' => {
            let c = match *b.get(1)? {
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'u' => {
                    let hex = s.get(2..6)?;
                    let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)?;
                    return hex.bytes().all(|b| b.is_ascii_hexdigit()).then_some((c, 6));
                }
                // `.land` reads `\X` as `X` for every other char; JSON allows `"` `\\` `/`.
                _ => {
                    let c = s[1..].chars().next()?;
                    return Some((c, 1 + c.len_utf8()));
                }
            };
            Some((c, 2))
        }
        b'&' => {
            let end = b[..12.min(b.len())].iter().position(|&c| c == b';')?;
            let name = &s[1..end];
            let c = match name {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let n = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => name.strip_prefix('#')?.parse().ok()?,
                    };
                    char::from_u32(n)?
                }
            };
            Some((c, end + 1))
        }
        _ => None,
    }
}

/// Does `head` end in an escape such as `\n` or `\u000A`? Its last letter is then a boundary,
/// not part of the token after it.
fn escape_end(head: &str) -> bool {
    let b = head.as_bytes();
    let n = b.len();
    (n >= 2 && b[n - 2] == b'\\' && b"nrtbfv0".contains(&b[n - 1]))
        || (n >= 6
            && b[n - 6] == b'\\'
            && b[n - 5] == b'u'
            && b[n - 4..].iter().all(u8::is_ascii_hexdigit))
}

/// A prefix starts a token after a non-alphanumeric char (so `key_sk_live_…` counts) or after
/// an escape; glued to a word (`mask_live_…`) it is part of that word. After an escaping
/// backslash, a first letter such as the `n` of `\npm_…` belongs to the escape, and masking it
/// would break the escape.
fn boundary_before(text: &str, start: usize) -> bool {
    let head = &text[..start];
    let slashes = head.len() - head.trim_end_matches('\\').len();
    let escape_letter = text[start..].starts_with(['n', 'r', 't', 'b', 'f', 'u', 'v', '0']);
    !(slashes % 2 == 1 && escape_letter)
        && head
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() || escape_end(head))
}

fn raw_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (p, min) in PREFIXES {
        let mut from = 0;
        while let Some(at) = text[from..].find(p) {
            let start = from + at;
            let after = &text[start + p.len()..];
            from = start + p.len();
            if p == "-----BEGIN" {
                // The header up to the end of its line, string or element, or an escape: a mask
                // must never swallow the backslash of an escaped quote.
                let n = after
                    .find(['"', '\'', '\n', '\r', '<', '\\'])
                    .unwrap_or(after.len());
                out.push((start, from + n));
            } else if boundary_before(text, start) && run(after) >= min {
                out.push((start, from + run(after)));
            }
        }
    }
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let Some(skip) = rest.find(word_char) else {
            break;
        };
        let mut start = i + skip;
        // The letters of an escape (`\n`, `\u000A`) are not part of the word after it.
        if text[..start].ends_with('\\') {
            let w = &text[start..];
            if w.starts_with('u')
                && w.get(1..5)
                    .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                start += 5;
            } else if w.starts_with(['n', 'r', 't', 'b', 'f', 'v', '0']) {
                start += 1;
            }
        }
        let len = text[start..]
            .find(|c: char| !word_char(c))
            .unwrap_or(text.len() - start);
        if len > 0 {
            word(text, start, start + len, &mut out);
        }
        i = start + len;
    }
    out
}

/// Hits inside one word `text[s..e]`.
fn word(text: &str, s: usize, e: usize, out: &mut Vec<(usize, usize)>) {
    let w = &text[s..e];
    // An unsigned JWT ends in `.`; a signed one may be followed by a full stop.
    for j in [w, w.trim_end_matches('.')] {
        if jwt(j) {
            out.push((s, s + j.len()));
            return;
        }
    }
    // `https://host/path`: the word starts after `:`; only path segments can be keys.
    let url = w.starts_with("//");
    let mut part_at = s;
    for part in w.split('.') {
        let (ps, pe) = (part_at, part_at + part.len());
        part_at = pe + 1;
        if aws_key_id(part) || (!url && slashed_key(part)) {
            out.push((ps, pe));
            continue;
        }
        let mut seg_at = ps;
        for seg in part.split('/') {
            if aws_key_id(seg) || high_entropy(seg) {
                out.push((seg_at, seg_at + seg.len()));
            }
            seg_at += seg.len() + 1;
        }
    }
}

/// A base64 key with `/` in it (AWS secret access keys): a path has a slash every few chars.
fn slashed_key(w: &str) -> bool {
    let slashes = w.matches('/').count();
    slashes > 0 && slashes * 12 <= w.len() && !w.starts_with('/') && high_entropy(w)
}

/// Does `value` hold anything [`credential_ranges`] reports?
pub fn looks_like_credential(value: &str) -> bool {
    !credential_ranges(value).is_empty()
}

/// Does `new` hold a credential-looking run that `old` does not? One already in the file (the
/// user's to remove) does not block unrelated edits.
pub fn adds_credential(old: Option<&str>, new: &str) -> bool {
    let runs = |t: &str| -> Vec<String> {
        credential_ranges(t)
            .into_iter()
            .map(|(s, e)| t[s..e].to_string())
            .collect()
    };
    let mut have = old.map(runs).unwrap_or_default();
    runs(new)
        .into_iter()
        .any(|r| match have.iter().position(|h| *h == r) {
            Some(i) => {
                have.swap_remove(i);
                false
            }
            None => true,
        })
}

/// `text` with every credential-looking run replaced by [`MASK`] padded to the same byte length.
pub fn redact(text: &str) -> Cow<'_, str> {
    let ranges = credential_ranges(text);
    if ranges.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (s, e) in ranges {
        out.push_str(&text[at..s]);
        out.push_str(&mask(text[s..e].len()));
        at = e;
    }
    out.push_str(&text[at..]);
    Cow::Owned(out)
}

/// Text cleared for output. [`Redacted::new`] is the only constructor and it masks every
/// credential, so a sink that takes a `Redacted` cannot be handed raw text.
#[derive(Debug)]
pub struct Redacted<'a>(Cow<'a, str>);

impl<'a> Redacted<'a> {
    pub fn new(text: &'a str) -> Self {
        Self(redact(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn mask(n: usize) -> String {
    let mut m: String = MASK.chars().take(n).collect();
    m.extend(std::iter::repeat_n('_', n - m.len()));
    m
}

/// [`redact`] on every string and object key of `v`.
pub fn redact_value(v: &mut serde_json::Value) {
    use serde_json::Value;
    match v {
        Value::String(s) => {
            if let Cow::Owned(r) = redact(s) {
                *s = r;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(redact_value),
        Value::Object(o) => {
            if o.keys().any(|k| looks_like_credential(k)) {
                *o = std::mem::take(o)
                    .into_iter()
                    .map(|(k, v)| (redact(&k).into_owned(), v))
                    .collect();
            }
            o.values_mut().for_each(redact_value);
        }
        _ => {}
    }
}

fn aws_key_id(w: &str) -> bool {
    w.len() == 20
        && (w.starts_with("AKIA") || w.starts_with("ASIA"))
        && w[4..]
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn jwt(w: &str) -> bool {
    let parts: Vec<&str> = w.split('.').collect();
    let part = |p: &&str| p.len() >= 8 && p.chars().all(token_char);
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts[..2].iter().all(part)
        && (parts[2].is_empty() || part(&parts[2]))
}

fn high_entropy(w: &str) -> bool {
    if w.len() < MIN_RUN
        || !w
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '_' | '-'))
    {
        return false;
    }
    // Ids and slugs are lower case with separators; keys mix cases and digits.
    let upper = w.chars().any(|c| c.is_ascii_uppercase());
    let lower = w.chars().any(|c| c.is_ascii_lowercase());
    let digit = w.chars().any(|c| c.is_ascii_digit());
    if !(upper && lower && digit) || camel_case(w) {
        return false;
    }
    let mut counts = [0u32; 128];
    for b in w.bytes() {
        counts[b as usize] += 1;
    }
    let n = w.len() as f64;
    let entropy: f64 = counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = f64::from(*c) / n;
            -p * p.log2()
        })
        .sum();
    entropy >= MIN_ENTROPY
}

/// `ProcessOrderToCashV3Handler`: words, so lower-case runs average 3+ letters; in a random
/// key about every other char breaks the run.
fn camel_case(w: &str) -> bool {
    let runs: Vec<usize> = w
        .split(|c: char| !c.is_ascii_lowercase())
        .map(str::len)
        .filter(|n| *n > 0)
        .collect();
    !runs.is_empty() && runs.iter().sum::<usize>() >= 3 * runs.len()
}

/// `90d`, `12h`, `4w`, `6m`, `1y`: a positive number and one unit letter.
pub fn is_duration(s: &str) -> bool {
    let Some(unit) = s.chars().last() else {
        return false;
    };
    let num = &s[..s.len() - unit.len_utf8()];
    matches!(unit, 'h' | 'd' | 'w' | 'm' | 'y')
        && !num.is_empty()
        && num.chars().all(|c| c.is_ascii_digit())
        && num.parse::<u32>().is_ok_and(|n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_need_a_token_after_them() {
        assert!(looks_like_credential("sk_live_FAKEFAKE"));
        assert!(!looks_like_credential("sk_live_"));
        assert!(!looks_like_credential("mask_live_FAKEFAKE"));
        // Intentionally fake placeholder for the L306 detector test; not a credential.
        assert!(looks_like_credential("bot xoxp-FAKE-PLACEHOLDER"));
    }

    #[test]
    fn hex_and_ids_are_not_keys() {
        assert!(!looks_like_credential(
            "9fceb02d0ae598e95dc970b74767f19372d61af8"
        ));
        assert!(!looks_like_credential(
            "123e4567-e89b-12d3-a456-426614174000"
        ));
        assert!(looks_like_credential("q8Zt3Vw9Lr2Kp7Xy4Bn6Mj1Hc5Gd0Fs8Ea"));
    }

    // Intentionally fake placeholder with `/` and `+`, shaped like an AWS secret access key.
    const FAKE_AWS_SECRET: &str = "FAKEq8Zt3Vw9Lr2Kp/7Xy4Bn6Mj1Hc5G+d0Fs8EaTu3QFAKE";

    #[test]
    fn slashes_and_pluses_do_not_hide_a_key() {
        assert!(looks_like_credential(FAKE_AWS_SECRET));
        assert!(looks_like_credential(&format!("aws {FAKE_AWS_SECRET}.")));
        for ok in [
            "secret/data/billing/stripe",
            "/secrets.json",
            "src/main/java/com/acme/OrderService2Impl/Handler.java",
            "https://github.com/acme/Shop2/commit/9fceb02d0ae598e95dc970b74767f19372d61af8",
        ] {
            assert!(!looks_like_credential(ok), "{ok}");
        }
    }

    #[test]
    fn more_token_formats() {
        // Intentionally fake placeholders for the L306 detector test; not credentials.
        for t in [
            "sk-FAKEFAKEFAKEFAKEFAKEFAKE",
            "glpat-FAKEFAKEFAKEFAKEFAKE",
            "AIzaFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAK",
            "npm_FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE",
            "ASIAFAKEFAKEFAKEFAKE",
            "xapp-FAKE-PLACEHOLDER",
        ] {
            assert!(looks_like_credential(t), "{t}");
        }
        assert!(!looks_like_credential("task-runner and sk-learn"));
    }

    #[test]
    fn redact_masks_each_run_and_keeps_byte_offsets() {
        let text = "title \"sk_live_FAKEFAKE\" and q8Zt3Vw9Lr2Kp7Xy4Bn6Mj1Hc5Gd0Fs8Ea end";
        let r = redact(text);
        assert_eq!(r.len(), text.len());
        assert!(!r.contains("sk_live_"), "{r}");
        assert!(!r.contains("q8Zt3"), "{r}");
        assert!(r.starts_with("title \"REDACTED"), "{r}");
        assert!(r.ends_with(" end"), "{r}");
        assert_eq!(redact("plain text"), "plain text");
        let mut v = serde_json::json!({ "a": ["x sk_live_FAKEFAKE"], "sk_live_FAKEFAKE": 1 });
        redact_value(&mut v);
        assert!(!v.to_string().contains("sk_live_"), "{v}");
    }

    #[test]
    fn escapes_and_entities_are_boundaries_and_decoded() {
        // Intentionally fake placeholders for the L306 detector test; not credentials.
        for t in [
            r"a\nsk_live_FAKEFAKEZZ",
            r"a\tsk_live_FAKEFAKEZZ",
            r"a\\nsk_live_FAKEFAKEZZ",
            r"a\u000Ask_live_FAKEFAKEZZ",
            r"sk_live_FAKKEFAKE",
            r"x\nAKIAFAKEFAKEFAKEFAKE",
            r"x\neyJFAKEFAKE.eyJFAKEFAKE.FAKEFAKEsig",
            "&#10;&#115;k_live_FAKEFAKEZZ",
            "&#x73;k_live_FAKEFAKEZZ",
            "&quot;sk_live_FAKEFAKEZZ&quot;",
            "a&#10;sk_live_FAKEFAKEZZ",
        ] {
            assert!(looks_like_credential(t), "{t}");
            let r = redact(t);
            assert_eq!(r.len(), t.len(), "{t}");
            assert!(!r.contains("k_live_FAKE"), "{t} -> {r}");
            assert!(!r.contains("FAKEFAKE"), "{t} -> {r}");
        }
        // Escapes survive masking, so JSON and XML stay well formed; odd input never panics.
        let json = r#"{"a":"-----BEGIN FAKE\"x","b":"\npm_FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE"}"#;
        let v: serde_json::Value = serde_json::from_str(&redact(json)).expect("valid JSON");
        assert!(!v.to_string().contains("BEGIN FAKE"), "{v}");
        for odd in ["\\né", "\\u00e9é", "&#1234567890123;", "&#xZZ;é", "\\", "&"] {
            let _ = redact(odd);
        }
        // The mask covers the whole entity, so the XML stays well formed.
        assert_eq!(
            redact("n=\"&#115;k_live_FAKEFAKEZZ\""),
            "n=\"REDACTED_______________\""
        );
    }

    #[test]
    fn more_prefixes_glued_prefixes_and_unsigned_jwts() {
        // Intentionally fake placeholders for the L306 detector test; not credentials.
        for t in [
            // Intentionally fake placeholders for the L306 detector test; not credentials.
            "xoxs-FAKE-PLACEHOLDER",
            "xoxa-FAKE-PLACEHOLDER",
            "xoxr-FAKE-PLACEHOLDER",
            "rk_live_FAKEFAKE",
            "rk_test_FAKEFAKE",
            "ghs_FAKEFAKEFAKEFAKEFAKE",
            "ghu_FAKEFAKEFAKEFAKEFAKE",
            "key_sk_live_FAKEFAKE",
            "token-ghp_FAKEFAKEFAKEFAKEFAKE",
            "eyJFAKEFAKE.eyJFAKEFAKE.",
        ] {
            assert!(looks_like_credential(t), "{t}");
        }
        for ok in ["task_test_validation", "mask_live_FAKEFAKE", "eyJ.notes."] {
            assert!(!looks_like_credential(ok), "{ok}");
        }
    }

    #[test]
    fn long_camel_case_ids_are_not_keys() {
        for id in [
            "ProcessOrderToCashCustomerOnboardingV3Handler",
            "Activity_ValidateCustomerCreditLimit2Approval",
            "checkInventoryAvailabilityForWarehouse2Region",
        ] {
            assert!(!looks_like_credential(id), "{id}");
        }
    }

    #[test]
    fn durations() {
        for ok in ["90d", "1y", "12h"] {
            assert!(is_duration(ok), "{ok}");
        }
        for bad in ["d", "0d", "90", "90x", "-1d", "often"] {
            assert!(!is_duration(bad), "{bad}");
        }
    }
}
