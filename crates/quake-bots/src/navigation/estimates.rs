// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared metadata travel estimates (reverse Dijkstra over the edge
//! list) plus the LRU store they cache into.
//!
//! Port of `bots/navigation/estimates.ts` and
//! `bots/navigation/estimate-store.ts`, with the AAS delegate
//! (`estimate-aas.ts`) wired through when an asset is present.

use std::cell::RefCell;
use std::collections::HashMap;

use quake_contracts::math::Vec3;
use quake_foundation::{IdIndex, StringTable};

use super::{distance, MinHeap, NavigationEdge};

/// About 16 MB of cached tails per store, matching the AAS estimate cache.
const MAXIMUM_CACHED_ENTRIES: usize = 200_000;

/// Metadata cost query; a null origin excludes the approach within the first area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationEstimateQuery {
    pub start_node: u32,
    pub goal_node: u32,
    pub origin: Option<Vec3>,
    /// TS `travelFlags?: number`; the integer/mask gate is enforced.
    pub travel_flags: Option<f64>,
}

impl NavigationEstimateQuery {
    pub fn new(start_node: u32, goal_node: u32) -> Self {
        NavigationEstimateQuery {
            start_node,
            goal_node,
            origin: None,
            travel_flags: None,
        }
    }
}

/// Source centiseconds are estimates, never a movement-admitted
/// trajectory or duration.
#[derive(Clone, Debug, PartialEq)]
pub enum NavigationEstimateResult {
    Estimate {
        travel_time: u32,
        first_edge: Option<NavigationEdge>,
    },
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EstimateTail {
    pub seconds: f64,
    pub first_edge: Option<NavigationEdge>,
}

/// An LRU cache keyed by (scope, a, b, tag) integers: the scope text
/// is interned once, and the three numbers resolve through an
/// IdIndex, so a lookup formats and allocates nothing. `used` is the
/// running size the owner budgets against (entries or bytes).
pub struct EstimateStore<V> {
    pub used: usize,
    scopes: StringTable,
    index: IdIndex,
    values: Vec<Option<V>>,
    scope_ids: Vec<u32>,
    tags: Vec<u32>,
    keys_a: Vec<u32>,
    keys_b: Vec<u32>,
    costs: Vec<f64>,
    stamps: Vec<f64>,
    live: Vec<u8>,
    free: Vec<usize>,
    slot_count: usize,
    live_count: usize,
    tick: f64,
}

const NO_SLOT: i32 = -1;

impl<V> EstimateStore<V> {
    pub fn new() -> Self {
        EstimateStore {
            used: 0,
            scopes: StringTable::with_classifier(|_| 0),
            index: IdIndex::new(),
            values: Vec::new(),
            scope_ids: Vec::new(),
            tags: Vec::new(),
            keys_a: Vec::new(),
            keys_b: Vec::new(),
            costs: Vec::new(),
            stamps: Vec::new(),
            live: Vec::new(),
            free: Vec::new(),
            slot_count: 0,
            live_count: 0,
            tick: 0.0,
        }
    }

    pub fn size(&self) -> usize {
        self.live_count
    }

    pub fn is_empty(&self) -> bool {
        self.live_count == 0
    }

    fn grow(&mut self) {
        let capacity = std::cmp::max(64, self.live.len() * 2);
        self.scope_ids.resize(capacity, 0);
        self.tags.resize(capacity, 0);
        self.keys_a.resize(capacity, 0);
        self.keys_b.resize(capacity, 0);
        self.costs.resize(capacity, 0.0);
        self.stamps.resize(capacity, 0.0);
        self.live.resize(capacity, 0);
    }

    /// Returns the cached value and marks it most recently used.
    pub fn find(&mut self, scope: &str, a: u32, b: u32, tag: u32) -> Option<&V> {
        let scope_id = self.scopes.find(scope);
        if scope_id == 0 {
            return None;
        }
        let mut cursor = self.index.begin(a, b);
        loop {
            let slot = self.index.next(&mut cursor);
            if slot == NO_SLOT {
                return None;
            }
            let slot = slot as usize;
            if self.scope_ids[slot] == scope_id && self.tags[slot] == tag {
                self.tick += 1.0;
                self.stamps[slot] = self.tick;
                return self.values[slot].as_ref();
            }
        }
    }

    pub fn put(&mut self, scope: &str, a: u32, b: u32, tag: u32, value: V, cost: usize) {
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                if self.slot_count >= self.live.len() {
                    self.grow();
                }
                let slot = self.slot_count;
                self.slot_count += 1;
                slot
            }
        };
        self.index.reserve(1);
        let scope_id = self.scopes.intern(scope);
        self.scope_ids[slot] = scope_id;
        self.tags[slot] = tag;
        self.keys_a[slot] = a;
        self.keys_b[slot] = b;
        self.costs[slot] = cost as f64;
        self.tick += 1.0;
        self.stamps[slot] = self.tick;
        self.live[slot] = 1;
        if slot >= self.values.len() {
            self.values.resize_with(slot + 1, || None);
        }
        self.values[slot] = Some(value);
        self.index.insert(a, b, slot as i32);
        self.live_count += 1;
        self.used += cost;
    }

    /// Drops the least recently used entry and returns its cost, or
    /// 0 when empty.
    pub fn evict_oldest(&mut self) {
        let mut oldest: Option<usize> = None;
        for slot in 0..self.slot_count {
            if self.live[slot] == 1 {
                match oldest {
                    None => oldest = Some(slot),
                    Some(o) => {
                        if self.stamps[slot] < self.stamps[o] {
                            oldest = Some(slot);
                        }
                    }
                }
            }
        }
        let oldest = match oldest {
            Some(o) => o,
            None => return,
        };
        self.index
            .remove_value(self.keys_a[oldest], self.keys_b[oldest], oldest as i32);
        self.used -= self.costs[oldest] as usize;
        self.values[oldest] = None;
        self.live[oldest] = 0;
        self.free.push(oldest);
        self.live_count -= 1;
    }

    pub fn clear(&mut self) {
        self.index.clear();
        for value in self.values.iter_mut() {
            *value = None;
        }
        for slot in self.live.iter_mut() {
            *slot = 0;
        }
        self.free.clear();
        self.slot_count = 0;
        self.live_count = 0;
        self.used = 0;
    }
}

/// Everything derived from one edge list: shared by every runtime
/// over it, keyed by eligibility scope.
pub struct GraphEstimateIndex {
    pub incoming: HashMap<u32, Vec<NavigationEdge>>,
    pub edges_by_id: HashMap<u32, NavigationEdge>,
    tails: RefCell<EstimateStore<HashMap<u32, EstimateTail>>>,
    pub aas: RefCell<EstimateStore<crate::navigation::estimate_aas::AasEstimateCache>>,
}

impl GraphEstimateIndex {
    /// Validates the edge list exactly like the TS constructor:
    /// every edge needs a destination node and a finite,
    /// non-negative duration.
    pub fn new(node_ids: &[u32], edges: &[NavigationEdge]) -> Result<Self, String> {
        let mut incoming: HashMap<u32, Vec<NavigationEdge>> = HashMap::new();
        let mut edges_by_id: HashMap<u32, NavigationEdge> = HashMap::new();
        for &id in node_ids {
            incoming.entry(id).or_default();
        }
        for edge in edges {
            let list = incoming
                .get_mut(&edge.to)
                .ok_or_else(|| "Estimate edge has no destination node".to_string())?;
            if !edge.travel_seconds.is_finite() || edge.travel_seconds < 0.0 {
                return Err("Invalid estimated edge duration".to_string());
            }
            list.push(edge.clone());
            edges_by_id.insert(edge.id, edge.clone());
        }
        Ok(GraphEstimateIndex {
            incoming,
            edges_by_id,
            tails: RefCell::new(EstimateStore::new()),
            aas: RefCell::new(EstimateStore::new()),
        })
    }
}

/// Cache identity is the graph and an eligibility scope. Runtimes
/// over one edge list whose `scope` strings match share tails,
/// because the tails are a pure function of the graph and what
/// `allowed` answers; a runtime whose eligibility changes takes a
/// new scope instead of clearing what the others still use. Without
/// a scope the cache is private and `invalidate` clears it.
///
/// The `heuristic` is the Kex `asset.heuristic` for nav2/nav3
/// graphs, else 1. When `aas_asset` is present, queries delegate
/// to the AAS relaxation after the shared gates.
pub struct NavigationEstimates<'a> {
    index: &'a GraphEstimateIndex,
    allowed: std::rc::Rc<dyn Fn(&NavigationEdge, Option<f64>) -> bool + 'a>,
    scope: Option<std::rc::Rc<dyn Fn() -> String + 'a>>,
    heuristic: f64,
    private_store: RefCell<EstimateStore<HashMap<u32, EstimateTail>>>,
    aas: Option<crate::navigation::estimate_aas::AasNavigationEstimates<'a>>,
}

impl<'a> NavigationEstimates<'a> {
    pub fn new(
        index: &'a GraphEstimateIndex,
        aas_asset: Option<&'a crate::navigation::aas::AasAsset>,
        allowed: std::rc::Rc<dyn Fn(&NavigationEdge, Option<f64>) -> bool + 'a>,
        scope: Option<std::rc::Rc<dyn Fn() -> String + 'a>>,
        heuristic: f64,
    ) -> Self {
        let aas = aas_asset.map(|asset| {
            crate::navigation::estimate_aas::AasNavigationEstimates::new(
                index,
                asset,
                allowed.clone(),
                scope.clone(),
            )
        });
        NavigationEstimates {
            index,
            allowed,
            scope,
            heuristic,
            private_store: RefCell::new(EstimateStore::new()),
            aas,
        }
    }

    pub fn invalidate(&self) {
        if self.scope.is_some() {
            return;
        }
        self.private_store.borrow_mut().clear();
        if let Some(aas) = &self.aas {
            aas.invalidate();
        }
    }

    fn tails(&self, goal: u32, flags: Option<f64>) -> HashMap<u32, EstimateTail> {
        let scope = self.scope.as_ref().map(|f| f()).unwrap_or_default();
        let (b, tag) = match flags {
            None => (0, 1),
            Some(f) => (f as i64 as u32, 0),
        };
        let scoped = self.scope.is_some();
        if scoped {
            if let Some(cached) = self.index.tails.borrow_mut().find(&scope, goal, b, tag) {
                return cached.clone();
            }
        } else if let Some(cached) = self.private_store.borrow_mut().find(&scope, goal, b, tag) {
            return cached.clone();
        }
        let mut tails: HashMap<u32, EstimateTail> = HashMap::new();
        tails.insert(
            goal,
            EstimateTail {
                seconds: 0.0,
                first_edge: None,
            },
        );
        struct Cost {
            node: u32,
            seconds: f64,
        }
        let mut queue = MinHeap::new(|c: &Cost| c.seconds);
        queue.push(Cost {
            node: goal,
            seconds: 0.0,
        });
        while let Some(current) = queue.pop() {
            match tails.get(&current.node) {
                Some(t) if t.seconds == current.seconds => {}
                _ => continue,
            }
            if let Some(edges) = self.index.incoming.get(&current.node) {
                for edge in edges {
                    if !(self.allowed)(edge, flags) {
                        continue;
                    }
                    let seconds = current.seconds + edge.travel_seconds;
                    let known = tails.get(&edge.from).map(|t| t.seconds);
                    if seconds >= known.unwrap_or(f64::INFINITY) {
                        continue;
                    }
                    tails.insert(
                        edge.from,
                        EstimateTail {
                            seconds,
                            first_edge: Some(edge.clone()),
                        },
                    );
                    queue.push(Cost {
                        node: edge.from,
                        seconds,
                    });
                }
            }
        }
        let size = tails.len();
        if scoped {
            let mut store = self.index.tails.borrow_mut();
            store.put(&scope, goal, b, tag, tails.clone(), size);
            // Each cache holds one entry per reachable node, so the
            // budget counts entries, not tables.
            while store.size() > 1 && (store.size() > 128 || store.used > MAXIMUM_CACHED_ENTRIES) {
                store.evict_oldest();
            }
        } else {
            let mut store = self.private_store.borrow_mut();
            store.put(&scope, goal, b, tag, tails.clone(), size);
            // Each cache holds one entry per reachable node, so the
            // budget counts entries, not tables.
            while store.size() > 1 && (store.size() > 128 || store.used > MAXIMUM_CACHED_ENTRIES) {
                store.evict_oldest();
            }
        }
        tails
    }

    pub fn estimate(
        &self,
        query: &NavigationEstimateQuery,
    ) -> Result<NavigationEstimateResult, String> {
        // AAS_AreaRouteToGoalArea answers equal areas before it
        // range-tests them.
        if self.aas.is_some()
            && query.start_node == query.goal_node
            && !self.index.incoming.contains_key(&query.start_node)
        {
            return Ok(NavigationEstimateResult::Estimate {
                travel_time: 1,
                first_edge: None,
            });
        }
        if !self.index.incoming.contains_key(&query.start_node)
            || !self.index.incoming.contains_key(&query.goal_node)
        {
            return Ok(NavigationEstimateResult::Unreachable);
        }
        if let Some(flags) = query.travel_flags {
            if flags.fract() != 0.0 || flags < -2_147_483_648.0 || flags > 4_294_967_295.0 {
                return Err("Estimate travel flags must be a 32-bit mask".to_string());
            }
        }
        if let Some(aas) = &self.aas {
            return aas.estimate(query);
        }
        if let Some(origin) = query.origin {
            if !f32_finite(origin.x) || !f32_finite(origin.y) || !f32_finite(origin.z) {
                return Err("Estimate origin must contain finite float32 coordinates".to_string());
            }
        }
        if query.start_node == query.goal_node {
            return Ok(NavigationEstimateResult::Estimate {
                travel_time: 1,
                first_edge: None,
            });
        }
        let tails = self.tails(query.goal_node, query.travel_flags);
        let tail = match tails.get(&query.start_node) {
            Some(t) => t.clone(),
            None => return Ok(NavigationEstimateResult::Unreachable),
        };
        let mut seconds = tail.seconds;
        if let (Some(origin), Some(first)) = (query.origin, tail.first_edge.clone()) {
            seconds += (distance(first.start, origin) * self.heuristic) / 320.0;
        }
        Ok(NavigationEstimateResult::Estimate {
            travel_time: std::cmp::max(1, ((seconds * 100.0) as f32 as f64).trunc() as u32),
            first_edge: if query.origin.is_none() {
                None
            } else {
                tail.first_edge
            },
        })
    }
}

fn f32_finite(v: f32) -> bool {
    // TS: Number.isFinite(Math.fround(v)); Rust Vec3 is already f32.
    v.is_finite()
}

#[cfg(test)]
mod tests;
