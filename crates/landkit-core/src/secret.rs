//! Secrets: a `secret` element describes a credential; its value never belongs in `.land`.
//! [`credential_ranges`] is the one detector: `analyze` masks every hit in the source before
//! parsing (L306), [`Diagnostic`](crate::Diagnostic) constructors and every output sink run
//! [`redact`], so a pasted key is reported without being echoed anywhere.

use std::borrow::Cow;

/// Prefixes of well-known token formats and the minimum run of token characters after them, so
/// prose that only names a format ("a sk_test_ key") stays legal.
const PREFIXES: [(&str, usize); 13] = [
    ("sk_live_", 8),
    ("sk_test_", 8),
    ("sk-", 20),
    ("ghp_", 20),
    ("gho_", 20),
    ("github_pat_", 20),
    ("glpat-", 20),
    ("npm_", 30),
    ("AIza", 30),
    ("xoxb-", 8),
    ("xoxp-", 8),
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
/// a PEM block header, a JWT, an AWS key id, or a long high-entropy token. Heuristic by design;
/// false positives are cheap (move the text), a leaked key is not.
pub fn credential_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (p, min) in PREFIXES {
        let mut from = 0;
        while let Some(at) = text[from..].find(p) {
            let start = from + at;
            let before = text[..start].chars().next_back();
            let after = &text[start + p.len()..];
            from = start + p.len();
            if p == "-----BEGIN" {
                // The header up to the end of its line or string.
                let n = after.find(['"', '\'', '\n', '\r']).unwrap_or(after.len());
                out.push((start, from + n));
            } else if !before.is_some_and(token_char) && run(after) >= min {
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
        let start = i + skip;
        let len = text[start..]
            .find(|c: char| !word_char(c))
            .unwrap_or(text.len() - start);
        word(text, start, start + len, &mut out);
        i = start + len;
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

/// Hits inside one word `text[s..e]`.
fn word(text: &str, s: usize, e: usize, out: &mut Vec<(usize, usize)>) {
    let w = &text[s..e];
    if jwt(w.trim_end_matches('.')) {
        out.push((s, s + w.trim_end_matches('.').len()));
        return;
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
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts
            .iter()
            .all(|p| p.len() >= 8 && p.chars().all(token_char))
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
    if !(upper && lower && digit) {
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
    fn durations() {
        for ok in ["90d", "1y", "12h"] {
            assert!(is_duration(ok), "{ok}");
        }
        for bad in ["d", "0d", "90", "90x", "-1d", "often"] {
            assert!(!is_duration(bad), "{bad}");
        }
    }
}
