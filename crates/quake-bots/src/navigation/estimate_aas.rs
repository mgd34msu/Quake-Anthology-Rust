// SPDX-License-Identifier: GPL-2.0-or-later
//! AAS area/portal cost relaxation (route metadata).
//! Port of `bots/navigation/estimate-aas.ts`.
//!
//! AAS area/portal cost relaxation from id Software be_aas_route.c
//! and the reference port routing.ts.
//! Copyright (C) 1999-2005 Id Software, Inc.

use quake_contracts::math::Vec3;

use super::aas::{AasAsset, AasSetting};
use super::estimates::{
    EstimateStore, GraphEstimateIndex, NavigationEstimateQuery, NavigationEstimateResult,
};
use super::{aas_area_travel_flags, aas_travel_flag, NavigationEdge};

fn at<T>(values: &[T], index: i32) -> Result<T, String>
where
    T: Copy,
{
    values
        .get(index as usize)
        .copied()
        .ok_or_else(|| format!("Missing AAS estimate metadata {}", index))
}

fn at_ref<'v, T>(values: &'v [T], index: i32) -> Result<&'v T, String> {
    values
        .get(index as usize)
        .ok_or_else(|| format!("Missing AAS estimate metadata {}", index))
}

/// Area crossing time between two points in centiseconds.
pub fn aas_estimate_area_time(settings: &AasSetting, start: Vec3, end: Vec3) -> u16 {
    let x = (start.x as f64 - end.x as f64) as f32;
    let y = (start.y as f64 - end.y as f64) as f32;
    let z = (start.z as f64 - end.z as f64) as f32;
    // fround chain: products summed in f32 rounding.
    let x2 = x * x;
    let y2 = y * y;
    let z2 = z * z;
    let distance = ((x2 + y2) + z2).sqrt();
    let factor = if settings.presence & 2 == 0 {
        1.3f32
    } else if settings.flags & 4 != 0 {
        1.0
    } else {
        0.33f32
    };
    let converted = (distance * factor) as f64;
    // The C float-to-int conversion yields INT_MIN for NaN and
    // out-of-range values, which the later clamp turns into 1.
    let value: i64 = if converted.is_finite() && converted <= 2_147_483_647.0 {
        converted as i64
    } else {
        -2_147_483_648i64
    };
    (std::cmp::max(1, value) & 0xffff) as u16
}

/// Cached per-cluster area costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AasEstimateCache {
    pub times: Vec<u16>,
    pub reaches: Vec<u8>,
}

struct Incoming {
    area: i32,
    reach: i32,
}

struct Topology {
    incoming: Vec<Vec<Incoming>>,
    crossings: Vec<Vec<Vec<u16>>>,
    portal_maxima: Vec<u16>,
}

fn topology(asset: &AasAsset) -> Topology {
    let mut incoming: Vec<Vec<Incoming>> = asset.areas.iter().map(|_| Vec::new()).collect();
    for area in 1..asset.areas.len() {
        let settings = at(&asset.settings, area as i32).expect("settings validated in parse");
        for offset in 0..std::cmp::min(settings.reach_count, 128) {
            let reach = settings.first_reach + offset;
            let target = at(&asset.reachability, reach)
                .expect("reach validated in parse")
                .area;
            incoming[target as usize].push(Incoming {
                area: area as i32,
                reach,
            });
        }
    }
    for links in incoming.iter_mut() {
        links.reverse();
    }
    let mut crossings: Vec<Vec<Vec<u16>>> = Vec::with_capacity(asset.settings.len());
    for (area, settings) in asset.settings.iter().enumerate() {
        let mut rows: Vec<Vec<u16>> = Vec::with_capacity(settings.reach_count as usize);
        for offset in 0..settings.reach_count {
            let start = at(&asset.reachability, settings.first_reach + offset)
                .expect("reach validated in parse")
                .start;
            let row = incoming[area]
                .iter()
                .map(|link| {
                    let end = at(&asset.reachability, link.reach)
                        .expect("reach validated in parse")
                        .end;
                    aas_estimate_area_time(settings, end, start)
                })
                .collect();
            rows.push(row);
        }
        crossings.push(rows);
    }
    let mut portal_maxima: Vec<u16> = Vec::with_capacity(asset.portals.len());
    for portal in &asset.portals {
        let mut maximum = 0u16;
        for row in crossings
            .get(portal.area as usize)
            .expect("crossings validated")
        {
            for time in row {
                maximum = std::cmp::max(maximum, *time);
            }
        }
        portal_maxima.push(maximum);
    }
    Topology {
        incoming,
        crossings,
        portal_maxima,
    }
}

#[derive(Clone)]
struct Update {
    area: i32,
    cluster: i32,
    time: u16,
    row: Vec<u16>,
    queued: bool,
}

impl Default for Update {
    fn default() -> Self {
        Update {
            area: 0,
            cluster: 0,
            time: 0,
            row: Vec::new(),
            queued: false,
        }
    }
}

/// Immutable AAS metadata plus explicit static eligibility; no
/// world or movement services.
pub struct AasNavigationEstimates<'a> {
    topology: Topology,
    index: &'a GraphEstimateIndex,
    asset: &'a AasAsset,
    allowed: std::rc::Rc<dyn Fn(&NavigationEdge, Option<f64>) -> bool + 'a>,
    scope: Option<std::rc::Rc<dyn Fn() -> String + 'a>>,
    private_store: std::cell::RefCell<EstimateStore<AasEstimateCache>>,
}

impl<'a> AasNavigationEstimates<'a> {
    pub fn new(
        index: &'a GraphEstimateIndex,
        asset: &'a AasAsset,
        allowed: std::rc::Rc<dyn Fn(&NavigationEdge, Option<f64>) -> bool + 'a>,
        scope: Option<std::rc::Rc<dyn Fn() -> String + 'a>>,
    ) -> Self {
        AasNavigationEstimates {
            topology: topology(asset),
            index,
            asset,
            allowed,
            scope,
            private_store: std::cell::RefCell::new(EstimateStore::new()),
        }
    }

    pub fn invalidate(&self) {
        if self.scope.is_some() {
            return;
        }
        self.private_store.borrow_mut().clear();
    }

    fn remember(
        &self,
        scope: &str,
        a: u32,
        b: u32,
        tag: u32,
        cache: AasEstimateCache,
    ) -> AasEstimateCache {
        let cost = cache.times.len() * 2 + cache.reaches.len();
        // Store lives on the shared index when scoped, else private.
        if self.scope.is_some() {
            let mut store = self.index.aas.borrow_mut();
            store.put(scope, a, b, tag, cache.clone(), cost);
            while store.used > 16 * 1024 * 1024 && store.size() > 1 {
                store.evict_oldest();
            }
        } else {
            let mut store = self.private_store.borrow_mut();
            store.put(scope, a, b, tag, cache.clone(), cost);
            while store.used > 16 * 1024 * 1024 && store.size() > 1 {
                store.evict_oldest();
            }
        }
        cache
    }

    fn cluster_area(&self, cluster: i32, area: i32) -> Result<i32, String> {
        let settings = at(&self.asset.settings, area)?;
        if settings.cluster > 0 {
            return Ok(settings.cluster_area);
        }
        let portal = at(&self.asset.portals, -settings.cluster)?;
        Ok(portal.cluster_areas[if portal.front_cluster == cluster {
            0
        } else {
            1
        }])
    }

    fn area_cache(
        &self,
        cluster: i32,
        goal: i32,
        flags: i32,
        edge_flags: Option<f64>,
    ) -> Result<AasEstimateCache, String> {
        let scope = self.scope.as_ref().map(|f| f()).unwrap_or_default();
        let tag = (cluster as u32).wrapping_mul(2);
        let cached = if self.scope.is_some() {
            let mut store = self.index.aas.borrow_mut();
            store.find(&scope, goal as u32, flags as u32, tag).cloned()
        } else {
            self.private_store
                .borrow_mut()
                .find(&scope, goal as u32, flags as u32, tag)
                .cloned()
        };
        if let Some(cached) = cached {
            return Ok(cached.clone());
        }
        let count = at(&self.asset.clusters, cluster)?.reachability_area_count;
        let mut cache = AasEstimateCache {
            times: vec![0; count as usize],
            reaches: vec![0; count as usize],
        };
        let goal_index = self.cluster_area(cluster, goal)?;
        if goal_index >= count {
            return Ok(self.remember(&scope, goal as u32, flags as u32, tag, cache));
        }
        let mut updates = vec![Update::default(); count as usize];
        let first = &mut updates[goal_index as usize];
        first.area = goal;
        first.time = 1;
        first.row = vec![0; at_ref(&self.topology.incoming, goal)?.len()];
        cache.times[goal_index as usize] = 1;
        let mut queue: Vec<usize> = vec![goal_index as usize];
        let mut cursor = 0;
        while cursor < queue.len() {
            let current = &mut updates[queue[cursor]];
            current.queued = false;
            let current_area = current.area;
            let current_time = current.time;
            let current_row = current.row.clone();
            cursor += 1;
            for (ordinal, link) in at_ref(&self.topology.incoming, current_area)?
                .iter()
                .enumerate()
            {
                let reach = at(&self.asset.reachability, link.reach)?;
                let edge = self.index.edges_by_id.get(&(link.reach as u32));
                let allowed = match edge {
                    Some(e) => (self.allowed)(e, edge_flags),
                    None => false,
                };
                if edge.is_none()
                    || (aas_travel_flag(reach.travel_type as u32) as i32 & !flags) != 0
                    || !allowed
                    || (aas_area_travel_flags(
                        at(&self.asset.settings, reach.area)?.contents as u32,
                        at(&self.asset.settings, reach.area)?.flags as u32,
                    ) as i32
                        & !flags)
                        != 0
                {
                    continue;
                }
                let settings = at(&self.asset.settings, link.area)?;
                if settings.cluster > 0 && settings.cluster != cluster {
                    continue;
                }
                let index = self.cluster_area(cluster, link.area)?;
                if index >= count {
                    continue;
                }
                let time = ((current_time as u32
                    + current_row.get(ordinal).copied().unwrap_or(0) as u32
                    + reach.travel_time as u32)
                    & 0xffff) as u16;
                let previous = at(&cache.times, index)?;
                if previous != 0 && previous <= time {
                    continue;
                }
                cache.times[index as usize] = time;
                let offset = link.reach - settings.first_reach;
                cache.reaches[index as usize] = offset as u8;
                let next = &mut updates[index as usize];
                next.area = link.area;
                next.time = time;
                next.row = at_ref(at_ref(&self.topology.crossings, link.area)?, offset)?.clone();
                if !next.queued {
                    next.queued = true;
                    queue.push(index as usize);
                }
            }
        }
        Ok(self.remember(&scope, goal as u32, flags as u32, tag, cache))
    }

    fn portal_cache(
        &self,
        cluster: i32,
        goal: i32,
        flags: i32,
        edge_flags: Option<f64>,
    ) -> Result<AasEstimateCache, String> {
        let scope = self.scope.as_ref().map(|f| f()).unwrap_or_default();
        let cached = if self.scope.is_some() {
            let mut store = self.index.aas.borrow_mut();
            store.find(&scope, goal as u32, flags as u32, 1).cloned()
        } else {
            self.private_store
                .borrow_mut()
                .find(&scope, goal as u32, flags as u32, 1)
                .cloned()
        };
        if let Some(cached) = cached {
            return Ok(cached.clone());
        }
        let count = self.asset.portals.len() as i32;
        let mut cache = AasEstimateCache {
            times: vec![0; count as usize],
            reaches: vec![0; count as usize],
        };
        let mut updates = vec![Update::default(); count as usize + 1];
        let first = &mut updates[count as usize];
        first.cluster = cluster;
        first.area = goal;
        first.time = 1;
        let goal_cluster = at(&self.asset.settings, goal)?.cluster;
        if goal_cluster < 0 {
            cache.times[-goal_cluster as usize] = 1;
        }
        let mut queue: Vec<usize> = vec![count as usize];
        let mut cursor = 0;
        while cursor < queue.len() {
            let current = &mut updates[queue[cursor]];
            current.queued = false;
            let current_cluster = current.cluster;
            let current_area = current.area;
            let current_time = current.time;
            cursor += 1;
            let record = at(&self.asset.clusters, current_cluster)?;
            let local = self.area_cache(current_cluster, current_area, flags, edge_flags)?;
            for offset in 0..record.portal_count {
                let number = at(&self.asset.portal_indexes, record.first_portal + offset)?;
                let portal = at(&self.asset.portals, number)?;
                if portal.area == current_area {
                    continue;
                }
                let index = self.cluster_area(current_cluster, portal.area)?;
                if index >= record.reachability_area_count {
                    continue;
                }
                let local_time = at(&local.times, index)?;
                if local_time == 0 {
                    continue;
                }
                let time = ((local_time as u32 + current_time as u32) & 0xffff) as u16;
                let previous = at(&cache.times, number)?;
                if previous != 0 && previous <= time {
                    continue;
                }
                cache.times[number as usize] = time;
                let next = &mut updates[number as usize];
                next.cluster = if portal.front_cluster == current_cluster {
                    portal.back_cluster
                } else {
                    portal.front_cluster
                };
                next.area = portal.area;
                next.time = ((time as u32 + at(&self.topology.portal_maxima, number)? as u32)
                    & 0xffff) as u16;
                if !next.queued {
                    next.queued = true;
                    queue.push(number as usize);
                }
            }
        }
        Ok(self.remember(&scope, goal as u32, flags as u32, 1, cache))
    }

    pub fn estimate(
        &self,
        query: &NavigationEstimateQuery,
    ) -> Result<NavigationEstimateResult, String> {
        let area = query.start_node as i32;
        let goal = query.goal_node as i32;
        if area <= 0
            || area as usize >= self.asset.areas.len()
            || goal <= 0
            || goal as usize >= self.asset.areas.len()
        {
            return Ok(NavigationEstimateResult::Unreachable);
        }
        if area == goal {
            return Ok(NavigationEstimateResult::Estimate {
                travel_time: 1,
                first_edge: None,
            });
        }
        let start = at(&self.asset.settings, area)?;
        let end = at(&self.asset.settings, goal)?;
        let mut flags: i32 = query
            .travel_flags
            .map(|f| f as i64 as i32)
            .unwrap_or(0x011c_0fbe);
        if (start.contents | end.contents) & 256 != 0 {
            flags |= 0x0080_0000;
        }
        let mut cluster = start.cluster;
        let mut goal_cluster = end.cluster;
        if cluster < 0 && goal_cluster > 0 {
            let portal = at(&self.asset.portals, -cluster)?;
            if portal.front_cluster == goal_cluster || portal.back_cluster == goal_cluster {
                cluster = goal_cluster;
            }
        } else if cluster > 0 && goal_cluster < 0 {
            let portal = at(&self.asset.portals, -goal_cluster)?;
            if portal.front_cluster == cluster || portal.back_cluster == cluster {
                goal_cluster = cluster;
            }
        }
        if cluster > 0 && cluster == goal_cluster {
            let cache = self.area_cache(cluster, goal, flags, query.travel_flags)?;
            let index = self.cluster_area(cluster, area)?;
            if index >= at(&self.asset.clusters, cluster)?.reachability_area_count {
                return Ok(NavigationEstimateResult::Unreachable);
            }
            let time = at(&cache.times, index)?;
            if time != 0 {
                if query.origin.is_none() {
                    return Ok(NavigationEstimateResult::Estimate {
                        travel_time: time as u32,
                        first_edge: None,
                    });
                }
                let reach = start.first_reach + at(&cache.reaches, index)? as i32;
                return Ok(NavigationEstimateResult::Estimate {
                    travel_time: time as u32
                        + aas_estimate_area_time(
                            &start,
                            query.origin.expect("checked"),
                            at(&self.asset.reachability, reach)?.start,
                        ) as u32,
                    first_edge: self.index.edges_by_id.get(&(reach as u32)).cloned(),
                });
            }
        }
        cluster = start.cluster;
        goal_cluster = end.cluster;
        if goal_cluster < 0 {
            goal_cluster = at(&self.asset.portals, -goal_cluster)?.front_cluster;
        }
        let portal_cache = self.portal_cache(goal_cluster, goal, flags, query.travel_flags)?;
        if cluster < 0 {
            let times = at(&portal_cache.times, -cluster)?;
            return Ok(NavigationEstimateResult::Estimate {
                travel_time: times as u32,
                first_edge: query
                    .origin
                    .map(|_| {
                        let reach = start.first_reach
                            + at(&portal_cache.reaches, -cluster).unwrap_or(0) as i32;
                        self.index.edges_by_id.get(&(reach as u32)).cloned()
                    })
                    .flatten(),
            });
        }
        let mut best = NavigationEstimateResult::Unreachable;
        let mut best_time = 0u32;
        let record = at(&self.asset.clusters, cluster)?;
        for offset in 0..record.portal_count {
            let number = at(&self.asset.portal_indexes, record.first_portal + offset)?;
            let portal_time = at(&portal_cache.times, number)?;
            if portal_time == 0 {
                continue;
            }
            let portal = at(&self.asset.portals, number)?;
            let local = self.area_cache(cluster, portal.area, flags, query.travel_flags)?;
            let index = self.cluster_area(cluster, area)?;
            if index >= record.reachability_area_count {
                continue;
            }
            let local_time = at(&local.times, index)?;
            if local_time == 0 {
                continue;
            }
            let reach = query
                .origin
                .map(|_| Ok::<i32, String>(start.first_reach + at(&local.reaches, index)? as i32));
            let reach = reach.transpose()?;
            let mut time = ((portal_time as u32 + local_time as u32) & 0xffff) as u16;
            time =
                ((time as u32 + at(&self.topology.portal_maxima, number)? as u32) & 0xffff) as u16;
            if let (Some(origin), Some(reach)) = (query.origin, reach) {
                time = ((time as u32
                    + aas_estimate_area_time(
                        &start,
                        origin,
                        at(&self.asset.reachability, reach)?.start,
                    ) as u32)
                    & 0xffff) as u16;
            }
            if best_time == 0 || (time as u32) < best_time {
                best_time = time as u32;
                best = NavigationEstimateResult::Estimate {
                    travel_time: time as u32,
                    first_edge: reach
                        .and_then(|r| self.index.edges_by_id.get(&(r as u32)).cloned()),
                };
            }
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests;
