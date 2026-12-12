//! Unified diff (S5): line based, three lines of context, LCS over the changed middle.

/// `--- a/path` / `+++ b/path` (`/dev/null` for a new file) and its hunks; empty when equal.
pub fn unified(path: &str, old: Option<&str>, new: &str) -> String {
    let a: Vec<&str> = old
        .map(|o| o.split_inclusive('\n').collect())
        .unwrap_or_default();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = lines(&a, &b);
    let changed: Vec<usize> = (0..ops.len()).filter(|&i| ops[i].0 != ' ').collect();
    if changed.is_empty() {
        return String::new();
    }
    let from = old.map_or("/dev/null".to_string(), |_| format!("a/{path}"));
    let mut out = format!("--- {from}\n+++ b/{path}\n");
    // Line numbers before each op.
    let (mut oa, mut ob) = (vec![0usize], vec![0usize]);
    for (c, _) in &ops {
        oa.push(oa.last().unwrap() + usize::from(*c != '+'));
        ob.push(ob.last().unwrap() + usize::from(*c != '-'));
    }
    let mut i = 0;
    while i < changed.len() {
        let mut j = i;
        while j + 1 < changed.len() && changed[j + 1] - changed[j] <= 7 {
            j += 1;
        }
        let (s, e) = (
            changed[i].saturating_sub(3),
            (changed[j] + 4).min(ops.len()),
        );
        let (ca, cb) = (oa[e] - oa[s], ob[e] - ob[s]);
        let start = |n: usize, c: usize| if c == 0 { n } else { n + 1 };
        out.push_str(&format!(
            "@@ -{},{ca} +{},{cb} @@\n",
            start(oa[s], ca),
            start(ob[s], cb)
        ));
        for (c, l) in &ops[s..e] {
            out.push(*c);
            // Lines keep their terminator so newline-only edits (final newline, LF vs CRLF)
            // are visible; a missing one gets GNU diff's marker.
            match l.strip_suffix('\n') {
                Some(body) => out.push_str(body),
                None => out.push_str(&format!("{l}\n\\ No newline at end of file")),
            }
            out.push('\n');
        }
        i = j + 1;
    }
    out
}

/// The LCS table has (n+1)*(m+1) cells, so that is what the guard must bound (n=4M, m=1 is
/// 8M cells although n*m is small).
fn too_big(n: usize, m: usize) -> bool {
    (n + 1).saturating_mul(m + 1) > 4_000_000
}

fn lines<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(char, &'a str)> {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let s = a[p..]
        .iter()
        .rev()
        .zip(b[p..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[p..a.len() - s], &b[p..b.len() - s]);
    let mut out: Vec<(char, &str)> = a[..p].iter().map(|l| (' ', *l)).collect();
    if too_big(ma.len(), mb.len()) {
        out.extend(ma.iter().map(|l| ('-', *l)));
        out.extend(mb.iter().map(|l| ('+', *l)));
    } else {
        // LCS lengths of suffixes, then a forward walk.
        let (n, m) = (ma.len(), mb.len());
        // One flat table: per-row Vecs cost a header each, which dominates when m is tiny.
        let w = m + 1;
        let mut d = vec![0u32; (n + 1) * w];
        for x in (0..n).rev() {
            for y in (0..m).rev() {
                d[x * w + y] = if ma[x] == mb[y] {
                    d[(x + 1) * w + y + 1] + 1
                } else {
                    d[(x + 1) * w + y].max(d[x * w + y + 1])
                };
            }
        }
        let (mut x, mut y) = (0, 0);
        while x < n || y < m {
            if x < n && y < m && ma[x] == mb[y] {
                out.push((' ', ma[x]));
                x += 1;
                y += 1;
            } else if y == m || (x < n && d[(x + 1) * w + y] >= d[x * w + y + 1]) {
                out.push(('-', ma[x]));
                x += 1;
            } else {
                out.push(('+', mb[y]));
                y += 1;
            }
        }
    }
    out.extend(a[a.len() - s..].iter().map(|l| (' ', *l)));
    out
}

#[cfg(test)]
mod tests {
    use super::{too_big, unified};

    #[test]
    fn final_newline_changes_show() {
        assert_eq!(
            unified("f", Some("a\n"), "a"),
            "--- a/f\n+++ b/f\n@@ -1,1 +1,1 @@\n-a\n+a\n\\ No newline at end of file\n"
        );
        assert_eq!(
            unified("f", Some("a"), "a\n"),
            "--- a/f\n+++ b/f\n@@ -1,1 +1,1 @@\n-a\n\\ No newline at end of file\n+a\n"
        );
    }

    #[test]
    fn line_ending_changes_show() {
        let d = unified("f", Some("a\nb\n"), "a\r\nb\r\n");
        assert!(d.contains("-a\n-b\n+a\r\n+b\r\n"), "{d:?}");
    }

    #[test]
    fn lcs_guard_uses_table_size() {
        assert!(too_big(4_000_000, 1));
        assert!(too_big(1, 4_000_000));
        assert!(!too_big(100, 100));
    }

    #[test]
    fn hunks_with_context() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
        let new = "a\nb\nc\nd\nE\nf\ng\nh\ni\nj\nk\n";
        let d = unified("m.land", Some(old), new);
        assert_eq!(
            d,
            "--- a/m.land\n+++ b/m.land\n@@ -2,9 +2,10 @@\n b\n c\n d\n-e\n+E\n f\n g\n h\n i\n j\n+k\n"
        );
        assert_eq!(unified("m.land", Some(old), old), "");
        assert_eq!(
            unified("n.land", None, "x\n"),
            "--- /dev/null\n+++ b/n.land\n@@ -0,0 +1,1 @@\n+x\n"
        );
    }
}
