//! Secrets: a `secret` element describes a credential; its value never belongs in `.land`.
//! [`looks_like_credential`] guards every property value (L306), so a pasted key is reported
//! without being echoed and never reaches the model, the JSON export or the viewer.

/// Prefixes of well-known token formats and the minimum run of token characters after them, so
/// prose that only names a format ("a sk_test_ key") stays legal.
const PREFIXES: [(&str, usize); 7] = [
    ("sk_live_", 8),
    ("sk_test_", 8),
    ("ghp_", 20),
    ("gho_", 20),
    ("github_pat_", 20),
    ("xoxb-", 8),
    ("xoxp-", 8),
];

/// Below this, a random-looking run is more likely an id or a hash than a key.
const MIN_RUN: usize = 32;
/// Shannon entropy in bits per char; hex digests stay below 4, base64 keys land near 5.
const MIN_ENTROPY: f64 = 4.2;

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

/// Run of token characters at the start of `s`.
fn run(s: &str) -> usize {
    s.chars().take_while(|c| token_char(*c)).count()
}

/// Does `value` look like a real credential: a known token prefix, a PEM block, a JWT, AWS access
/// key id, or a long high-entropy token? Heuristic by design; false positives are cheap (move the
/// text), a leaked key is not.
pub fn looks_like_credential(value: &str) -> bool {
    if value.contains("-----BEGIN") {
        return true;
    }
    for (p, min) in PREFIXES {
        let mut from = 0;
        while let Some(at) = value[from..].find(p) {
            let start = from + at;
            let before = value[..start].chars().next_back();
            let after = &value[start + p.len()..];
            if !before.is_some_and(token_char) && run(after) >= min {
                return true;
            }
            from = start + p.len();
        }
    }
    value
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '[' | ']' | '='))
        .filter(|w| !w.is_empty() && !w.contains("://"))
        .any(|w| aws_key_id(w) || jwt(w) || w.split('/').any(high_entropy))
}

fn aws_key_id(w: &str) -> bool {
    w.len() == 20
        && w.starts_with("AKIA")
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
    let w = w.trim_matches(|c: char| matches!(c, '.' | ':' | ';' | '(' | ')'));
    if w.chars().count() < MIN_RUN
        || !w
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '_' | '-'))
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
