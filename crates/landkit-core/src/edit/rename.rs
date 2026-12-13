//! Rename and move across references (S5): declarations, relation endpoints (relative and
//! dotted), step targets, view selectors, and `owner:` for teams.

use std::collections::HashSet;

use super::place::{indent_at, line_start, scalar_of, scalar_text};
use super::{
    child, in_sub, invalid, join, last_seg, lookup, parent_of, segs, Doc, EditError, Edits, Tgt,
    What,
};
use crate::cst::{Node, SyntaxKind as K, TokenKind as T};
use crate::resolve::{contains, is_id};

impl Doc<'_> {
    pub(crate) fn rename(&self, id: &str, to: &str, ed: &mut Edits) -> Result<(), EditError> {
        let t = match self.target(id) {
            Ok(t) => t,
            Err(e) => {
                let to_bare = to.strip_prefix("process:").unwrap_or(to);
                let done = [
                    to.to_string(),
                    join(parent_of(id), to),
                    format!("process:{to_bare}"),
                ]
                .iter()
                .any(|c| self.target(c).is_ok());
                return if done { Ok(()) } else { Err(e) };
            }
        };
        match t {
            Tgt::Elem(old) => {
                let new = if to.contains('.') {
                    to.to_string()
                } else {
                    join(parent_of(&old), to)
                };
                if parent_of(&new) != parent_of(&old) {
                    return Err(invalid("`rename` keeps the parent; use `move`"));
                }
                let seg = last_seg(&new);
                if new == old {
                    return Ok(());
                }
                self.fresh(seg, self.m.elements.contains_key(&new), &new)?;
                self.no_capture(seg, parent_of(&old))?;
                if self.m.processes.contains_key(seg) {
                    return Err(invalid(format!("`{seg}` is already a process id")));
                }
                let k = old.split('.').count();
                for p in self.paths() {
                    let Some(r) = p.target.as_deref().filter(|r| in_sub(r, &old)) else {
                        continue;
                    };
                    let s = &self.st[p.st];
                    let toks: Vec<_> = p
                        .node
                        .child_tokens()
                        .filter(|t| t.kind == T::Ident)
                        .collect();
                    let off = r.split('.').count() - toks.len();
                    if k > off {
                        let tok = toks[k - 1 - off];
                        ed.put(
                            self.path(s.file),
                            tok.span.start as usize,
                            tok.span.end as usize,
                            seg,
                        );
                    }
                }
                self.selectors(&|x| path_map(x, &old, &new), ed);
                self.secret_stores(&old, k, seg, ed);
            }
            Tgt::Team(old) => {
                self.fresh(to, self.m.teams.contains_key(to), to)?;
                self.decl_name(&What::Team(old.clone()), to, ed);
                for s in &self.st {
                    let owned = matches!(
                        s.owner.map(|o| &self.st[o].what),
                        Some(What::Elem(_) | What::Process(_))
                    );
                    if s.what != What::Prop("owner".into()) || !owned {
                        continue;
                    }
                    if let Some(v) = child(s.node, K::Value) {
                        if scalar_of(v, self.src(s.file)).as_deref() == Some(old.as_str()) {
                            let (a, b) = (v.span.start as usize, v.span.end as usize);
                            ed.put(self.path(s.file), a, b, to);
                        }
                    }
                }
                self.selectors(&|x| key_map(x, "owner", &old, to), ed);
            }
            Tgt::Process(old) => {
                let to = to.strip_prefix("process:").unwrap_or(to);
                self.fresh(to, self.m.processes.contains_key(to), to)?;
                // Bare step targets prefer elements, so a shared segment would retarget them.
                if self.m.elements.keys().any(|k| last_seg(k) == to) {
                    return Err(invalid(format!("`{to}` is already an element id")));
                }
                self.decl_name(&What::Process(old.clone()), to, ed);
                let me = format!("process:{old}");
                for p in self.paths() {
                    if p.target.as_deref() == Some(me.as_str()) {
                        let s = &self.st[p.st];
                        let (a, b) = (p.node.span.start as usize, p.node.span.end as usize);
                        ed.put(self.path(s.file), a, b, to);
                    }
                }
                self.selectors(&|x| key_map(x, "process", &old, to), ed);
            }
            Tgt::View(old) => {
                let taken = self.m.views.contains_key(to);
                self.fresh(to, taken, to)?;
                self.decl_name(&What::View(old), to, ed);
            }
            Tgt::Rel(_) => return Err(invalid("a relation id follows its endpoints and label")),
        }
        Ok(())
    }

    /// A new segment `seg` under `parent` must not shadow, or be shadowed by, an element of
    /// the same name in an enclosing or nested scope: lexical lookup would silently retarget
    /// references that are not rewritten.
    fn no_capture(&self, seg: &str, parent: &str) -> Result<(), EditError> {
        for k in self.m.elements.keys().filter(|k| last_seg(k) == seg) {
            let kp = parent_of(k);
            let anc = |a: &str, b: &str| a.is_empty() || in_sub(b, a);
            if kp != parent && (anc(kp, parent) || anc(parent, kp)) {
                return Err(invalid(format!(
                    "`{seg}` would capture references to `{k}`; pick another name"
                )));
            }
        }
        Ok(())
    }

    fn fresh(&self, seg: &str, taken: bool, full: &str) -> Result<(), EditError> {
        if !is_id(seg) {
            return Err(invalid(format!("`{seg}` is not a valid id")));
        }
        if taken {
            return Err(invalid(format!("`{full}` already exists")));
        }
        Ok(())
    }

    /// Renames the declaration paths of a team, process or view.
    fn decl_name(&self, what: &What, to: &str, ed: &mut Edits) {
        for s in self.st.iter().filter(|s| &s.what == what) {
            if let Some(p) = child(s.node, K::Path) {
                let (a, b) = (p.span.start as usize, p.span.end as usize);
                ed.put(self.path(s.file), a, b, to);
            }
        }
    }

    /// Rewrites the segment `k` (1-based, of the renamed FQN) of every secret `in:` value that
    /// resolves into the renamed subtree; relative values keep their form, as relation paths do.
    fn secret_stores(&self, old: &str, k: usize, seg: &str, ed: &mut Edits) {
        for s in &self.st {
            if s.what != What::Prop("in".into()) {
                continue;
            }
            let Some(What::Elem(secret)) = s.owner.map(|o| &self.st[o].what) else {
                continue;
            };
            let Some(stored) = self
                .m
                .elements
                .get(secret)
                .and_then(|e| e.stored_in.as_deref())
                .filter(|r| in_sub(r, old))
            else {
                continue;
            };
            let Some(v) = child(s.node, K::Value) else {
                continue;
            };
            let Some(text) = scalar_of(v, self.src(s.file)) else {
                continue;
            };
            let mut parts: Vec<&str> = text.split('.').collect();
            let off = stored.split('.').count() - parts.len();
            if k > off {
                parts[k - 1 - off] = seg;
                let (a, b) = (v.span.start as usize, v.span.end as usize);
                ed.put(self.path(s.file), a, b, scalar_text(&parts.join(".")));
            }
        }
    }

    /// Rewrites view selector items (`of`, `include`, `exclude`) that `f` maps.
    fn selectors(&self, f: &dyn Fn(&str) -> Option<String>, ed: &mut Edits) {
        for s in &self.st {
            let What::Prop(k) = &s.what else { continue };
            let in_view = matches!(s.owner.map(|o| &self.st[o].what), Some(What::View(_)));
            if !in_view || !matches!(k.as_str(), "of" | "include" | "exclude") {
                continue;
            }
            let src = self.src(s.file);
            let Some(v) = child(s.node, K::Value) else {
                continue;
            };
            let items: Vec<&Node> = match child(v, K::List) {
                Some(l) => l.nodes().collect(),
                None => vec![v],
            };
            for it in items {
                if let Some(n) = scalar_of(it, src).and_then(|x| f(&x)) {
                    let (a, b) = (it.span.start as usize, it.span.end as usize);
                    ed.put(self.path(s.file), a, b, scalar_text(&n));
                }
            }
        }
    }

    pub(crate) fn move_to(
        &self,
        id: &str,
        parent: Option<&str>,
        ed: &mut Edits,
    ) -> Result<(), EditError> {
        let np = parent.unwrap_or("");
        let new = join(np, last_seg(id));
        let Some(e) = self.m.elements.get(id) else {
            return if self.m.elements.contains_key(&new) {
                Ok(())
            } else {
                Err(self.unknown(id))
            };
        };
        if parent_of(id) == np {
            return Ok(());
        }
        if !np.is_empty() {
            let Some(pe) = self.m.elements.get(np) else {
                return Err(self.unknown(np));
            };
            if in_sub(np, id) {
                return Err(invalid(format!("`{id}` cannot move into itself")));
            }
            if !contains(pe.kind, e.kind) {
                let (p, k) = (pe.kind.as_str(), e.kind.as_str());
                return Err(invalid(format!("a {p} cannot hold a {k}")));
            }
        }
        if self.m.elements.contains_key(&new) {
            return Err(invalid(format!("`{new}` already exists")));
        }
        let decls = self.decls(&Tgt::Elem(id.into()));
        let [d] = decls[..] else {
            return Err(invalid(format!(
                "`{id}` has {} declarations; `move` needs exactly one",
                decls.len()
            )));
        };
        let map = |x: &str| match x.strip_prefix(id) {
            Some(rest) if rest.is_empty() || rest.starts_with('.') => format!("{new}{rest}"),
            _ => x.to_string(),
        };
        let set: HashSet<String> = self.m.elements.keys().map(|k| map(k)).collect();
        let has = |x: &str| set.contains(x);
        let s = &self.st[d];
        let t = self.src(s.file);
        let (start, end) = (s.node.span.start as usize, s.node.span.end as usize);
        let a = line_start(t, start);
        let b = t[end..].find('\n').map_or(t.len(), |i| end + i + 1);
        let tail = t[end..b].trim();
        if !t[a..start].trim().is_empty() || !(tail.is_empty() || tail.starts_with('#')) {
            return Err(invalid(format!(
                "`{id}` shares its line with other statements"
            )));
        }
        let inside: HashSet<usize> = [d].into();
        let mut inner: Vec<(usize, usize, String)> = vec![];
        for p in self.paths() {
            let st = &self.st[p.st];
            let Some(r) = p.target.as_deref() else {
                continue;
            };
            if (p.st == d && p.decl) || r.starts_with("process:") {
                continue;
            }
            let within = self.under(p.st, &inside);
            let scope = map(&st.scope);
            let target = map(r);
            let src = self.src(st.file);
            let text = if p.decl {
                if within || !in_sub(r, id) {
                    continue;
                }
                match target.strip_prefix(&format!("{scope}.")) {
                    _ if scope.is_empty() => target.clone(),
                    Some(rest) => rest.to_string(),
                    None => {
                        return Err(invalid(format!("cannot rewrite the declaration of `{r}`")))
                    }
                }
            } else {
                if lookup(&has, &scope, &segs(p.node, src)).as_deref() == Some(target.as_str()) {
                    continue;
                }
                self.short_in(&has, &scope, &target)?
            };
            let (ps, pe) = (p.node.span.start as usize, p.node.span.end as usize);
            if within {
                inner.push((ps - a, pe - a, text));
            } else {
                ed.put(self.path(st.file), ps, pe, text);
            }
        }
        self.selectors(&|x| path_map(x, id, &new), ed);
        let pn = child(s.node, K::Path).ok_or_else(|| invalid("no name"))?;
        inner.push((
            pn.span.start as usize - a,
            pn.span.end as usize - a,
            "\u{0}".into(),
        ));
        inner.sort_by_key(|e| std::cmp::Reverse(e.0));
        // Offsets were measured on the original text, so splice first and normalise after.
        let mut body = t[a..b].to_string();
        for (x, y, txt) in inner {
            body.replace_range(x..y, &txt);
        }
        let body = body.replace("\r\n", "\n");
        let ind = indent_at(t, start);
        let body: Vec<&str> = body
            .trim_end_matches('\n')
            .split('\n')
            .map(|l| l.strip_prefix(ind).unwrap_or(l))
            .collect();
        let body = body.join("\n");
        self.hidden.set(Some(d));
        self.delete(vec![d], ed);
        self.place_elem(&new, &|p: &str| body.replace('\u{0}', p), ed);
        self.hidden.set(None);
        Ok(())
    }
}

/// A selector path item under `old`, moved to `new` (`shop.*` included); not `key=value`.
fn path_map(x: &str, old: &str, new: &str) -> Option<String> {
    if x.contains('=') {
        return None;
    }
    let rest = x.strip_prefix(old)?;
    (rest.is_empty() || rest.starts_with('.')).then(|| format!("{new}{rest}"))
}

fn key_map(x: &str, key: &str, old: &str, new: &str) -> Option<String> {
    let (k, v) = x.split_once('=')?;
    (k.trim() == key && v.trim() == old).then(|| format!("{key}={new}"))
}

#[cfg(test)]
mod tests {
    use super::{key_map, path_map};

    #[test]
    fn path_map_rewrites_the_element_and_its_descendants_only() {
        assert_eq!(
            path_map("shop", "shop", "x.shop").as_deref(),
            Some("x.shop")
        );
        assert_eq!(
            path_map("shop.db", "shop", "x.shop").as_deref(),
            Some("x.shop.db")
        );
        assert_eq!(path_map("shop.*", "shop", "y").as_deref(), Some("y.*"));
        // A shared prefix that is not a path segment boundary is a different element.
        assert_eq!(path_map("shopping", "shop", "y"), None);
        assert_eq!(path_map("other", "shop", "y"), None);
        // `key=value` selectors are handled by `key_map`.
        assert_eq!(path_map("owner=shop", "shop", "y"), None);
    }

    #[test]
    fn key_map_rewrites_matching_selector_values() {
        assert_eq!(
            key_map("owner = a", "owner", "a", "b").as_deref(),
            Some("owner=b")
        );
        assert_eq!(key_map("owner=c", "owner", "a", "b"), None);
        assert_eq!(key_map("team=a", "owner", "a", "b"), None);
        assert_eq!(key_map("plain", "owner", "a", "b"), None);
    }
}
