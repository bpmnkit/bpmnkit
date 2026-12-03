//! Scope instances: one per entered sub-process and per multi-instance item.

use std::collections::{BTreeMap, BTreeSet};

use crate::api::ScopeId;
use crate::vars::Vars;

/// Instance id of the process-level scope.
pub(crate) const ROOT: u64 = 0;

pub(crate) struct ScopeInst<N> {
    /// Static scope this is an instance of.
    pub def: ScopeId,
    pub parent: Option<u64>,
    /// The activity in the parent scope that entered this instance.
    pub owner: Option<N>,
    /// The token of that activity. It stays alive (owning) while the instance runs, so the
    /// activity's boundaries keep their arms and the continuation is kept with it.
    pub owner_token: Option<u64>,
    pub vars: Vars,
    pub tokens: BTreeSet<u64>,
    pub children: BTreeSet<u64>,
}

pub(crate) struct Scopes<N> {
    map: BTreeMap<u64, ScopeInst<N>>,
    next: u64,
}

impl<N: Copy> Scopes<N> {
    pub fn new(vars: Vars) -> Self {
        let root = ScopeInst {
            def: ScopeId::ROOT,
            parent: None,
            owner: None,
            owner_token: None,
            vars,
            tokens: BTreeSet::new(),
            children: BTreeSet::new(),
        };
        Scopes {
            map: BTreeMap::from([(ROOT, root)]),
            next: ROOT + 1,
        }
    }

    /// Rebuilds the tree from a snapshot; `tokens` and `children` are filled by the caller.
    pub fn from_parts(instances: Vec<(u64, ScopeInst<N>)>, next: u64) -> Self {
        let mut map: BTreeMap<u64, ScopeInst<N>> = instances.into_iter().collect();
        let links: Vec<(u64, u64)> = map
            .iter()
            .filter_map(|(id, s)| s.parent.map(|p| (p, *id)))
            .collect();
        for (p, c) in links {
            if let Some(p) = map.get_mut(&p) {
                p.children.insert(c);
            }
        }
        Scopes { map, next }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&u64, &ScopeInst<N>)> {
        self.map.iter()
    }

    pub fn next_id(&self) -> u64 {
        self.next
    }

    /// The child instances entered by `token` (several for a parallel multi-instance).
    pub fn owned_by(&self, parent: u64, token: u64) -> Vec<u64> {
        self.map.get(&parent).map_or_else(Vec::new, |p| {
            p.children
                .iter()
                .copied()
                .filter(|c| {
                    self.map
                        .get(c)
                        .is_some_and(|c| c.owner_token == Some(token))
                })
                .collect()
        })
    }

    pub fn get(&self, id: u64) -> Option<&ScopeInst<N>> {
        self.map.get(&id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut ScopeInst<N>> {
        self.map.get_mut(&id)
    }

    pub fn spawn_child(&mut self, parent: u64, def: ScopeId, owner: N, owner_token: u64) -> u64 {
        let id = self.next;
        self.next += 1;
        self.map.insert(
            id,
            ScopeInst {
                def,
                parent: Some(parent),
                owner: Some(owner),
                owner_token: Some(owner_token),
                vars: Vars::new(),
                tokens: BTreeSet::new(),
                children: BTreeSet::new(),
            },
        );
        if let Some(p) = self.map.get_mut(&parent) {
            p.children.insert(id);
        }
        id
    }

    /// Detaches a finished instance from its parent and drops it.
    pub fn remove(&mut self, id: u64) {
        if let Some(s) = self.map.remove(&id) {
            if let Some(p) = s.parent.and_then(|p| self.map.get_mut(&p)) {
                p.children.remove(&id);
            }
        }
    }

    /// Variables visible from `id`: the chain flattened, inner shadowing outer.
    pub fn flatten(&self, id: u64) -> Vars {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(c) = cur.and_then(|c| self.map.get(&c)) {
            chain.push(c);
            cur = c.parent;
        }
        let mut out = Vars::new();
        for s in chain.iter().rev() {
            for (k, v) in &s.vars {
                out.insert(k.clone(), v.clone());
            }
        }
        out
    }

    /// Propagating write: the nearest instance (from `from` up) that defines `name`, else the root.
    pub fn set(&mut self, from: u64, name: &str, value: serde_json::Value) {
        let mut cur = Some(from);
        let mut target = ROOT;
        while let Some(c) = cur.and_then(|c| self.map.get(&c)) {
            if c.vars.contains_key(name) {
                target = cur.unwrap_or(ROOT);
                break;
            }
            cur = c.parent;
        }
        if let Some(s) = self.map.get_mut(&target) {
            s.vars.insert(name.to_owned(), value);
        }
    }

    /// Like [`Scopes::set`], but a new name stops at the nearest instance `isolated` accepts
    /// (by its owner activity) instead of reaching the root.
    pub fn set_isolated(
        &mut self,
        from: u64,
        name: &str,
        value: serde_json::Value,
        isolated: impl Fn(N) -> bool,
    ) where
        N: Copy,
    {
        let mut cur = Some(from);
        let mut target = ROOT;
        while let Some(c) = cur.and_then(|c| self.map.get(&c)) {
            if c.vars.contains_key(name) || c.owner.is_some_and(&isolated) {
                target = cur.unwrap_or(ROOT);
                break;
            }
            cur = c.parent;
        }
        if let Some(s) = self.map.get_mut(&target) {
            s.vars.insert(name.to_owned(), value);
        }
    }

    pub fn set_local(&mut self, id: u64, name: &str, value: serde_json::Value) {
        if let Some(s) = self.map.get_mut(&id) {
            s.vars.insert(name.to_owned(), value);
        }
    }

    /// The instance ids below `id` (children first-level and deeper), not including `id`.
    pub fn descendants(&self, id: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut stack: Vec<u64> = self
            .map
            .get(&id)
            .map(|s| s.children.iter().copied().collect())
            .unwrap_or_default();
        while let Some(c) = stack.pop() {
            out.push(c);
            if let Some(s) = self.map.get(&c) {
                stack.extend(s.children.iter().copied());
            }
        }
        out
    }

    /// Cancels everything below `id`: removes the descendant instances and returns the ids of the
    /// tokens they held, for the scheduler to abort. `id` itself keeps its own tokens.
    pub fn drop_descendants(&mut self, id: u64) -> Vec<u64> {
        let mut tokens = Vec::new();
        for d in self.descendants(id) {
            if let Some(s) = self.map.remove(&d) {
                tokens.extend(s.tokens);
            }
        }
        if let Some(s) = self.map.get_mut(&id) {
            s.children.clear();
        }
        tokens
    }
}
