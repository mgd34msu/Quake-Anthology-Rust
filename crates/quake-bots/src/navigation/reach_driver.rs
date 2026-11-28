// SPDX-License-Identifier: GPL-2.0-or-later
//! Reachability construction from id Software `be_aas_reach.c`.
//! Port of `bots/navigation/aas-reachability.ts`.
//!
//! The live scene is staged behind `ReachabilityWorld` and
//! movement prediction behind `ReachabilityPrediction`.

use quake_contracts::math::Vec3;

use super::aas::{aas_point_area, AasAsset, AasReach, AasSetting};
use super::reach_geometry::AasReachabilityGeometry;
use super::reach_settings::{
    init_aas_movement_settings, AasLinkedReachability, AasMovementSettings,
};
use super::reach_spatial::{
    AasReachabilityEntities, AasReachabilitySpatial, ReachabilityPrediction, ReachabilityWorld,
};
use super::reach_special::AasReachabilitySpecial;
use super::{aas_at, NavigationProfile};

const MAX_REACHABILITY: usize = 65536;

/// Shared builder state (`AasReachabilityContext`).
pub struct ReachabilityContext<'a> {
    pub asset: &'a AasAsset,
    pub settings: Vec<AasSetting>,
    pub spatial: AasReachabilitySpatial<'a>,
    pub entities: &'a AasReachabilityEntities,
    pub movement_settings: AasMovementSettings,
    pub variables: &'a dyn Fn(&str, &str) -> f64,
    pub debug: bool,
    pub debug_line: &'a dyn Fn(Vec3, Vec3, i32),
    pub debug_counts: std::collections::BTreeMap<String, u32>,
    pub heads: Vec<Option<Box<AasLinkedReachability>>>,
    free: Vec<AasLinkedReachability>,
    allocated: usize,
}

impl<'a> ReachabilityContext<'a> {
    pub fn setting(&self, area: i32) -> &AasSetting {
        aas_at(&self.settings, area as usize).expect("AAS area setting")
    }

    pub fn setting_mut(&mut self, area: i32) -> &mut AasSetting {
        self.settings
            .get_mut(area as usize)
            .expect("AAS area setting")
    }

    pub fn point_area(&self, point: Vec3) -> i32 {
        aas_point_area(self.asset, point).expect("AAS point area on a valid asset")
    }

    pub fn print(&self, severity: u8, text: &str) {
        (self.spatial.print)(severity, text);
    }

    pub fn log(&self, text: &str) {
        self.print(1, text);
    }

    pub fn permanent_line(&self, start: Vec3, end: Vec3, color: i32) {
        (self.debug_line)(start, end, color);
    }

    pub fn count(&mut self, category: &str) {
        *self.debug_counts.entry(category.to_string()).or_insert(0) += 1;
    }

    pub fn allocate(&mut self) -> Option<Box<AasLinkedReachability>> {
        if self.allocated >= MAX_REACHABILITY {
            self.print(4, "AAS_MAX_REACHABILITYSIZE");
            return None;
        }
        self.allocated += 1;
        Some(Box::new(self.free.pop().unwrap_or_default()))
    }

    #[allow(clippy::boxed_local)]
    pub fn free(&mut self, mut link: Box<AasLinkedReachability>) {
        link.clear();
        self.free.push(*link);
        self.allocated -= 1;
    }

    pub fn exists(&self, from: i32, to: i32) -> bool {
        let mut link = self.heads[from as usize].as_deref();
        while let Some(current) = link {
            if current.area() == to {
                return true;
            }
            link = current.next.as_deref();
        }
        false
    }

    pub fn link(&mut self, from: i32, mut reach: Box<AasLinkedReachability>) {
        reach.next = self.heads[from as usize].take();
        self.heads[from as usize] = Some(reach);
    }
}

pub struct AasReachabilityOptions<'a> {
    pub asset: &'a AasAsset,
    pub world: &'a dyn ReachabilityWorld,
    pub entities_text: &'a str,
    pub profile: &'a NavigationProfile,
    pub prediction_client: i32,
    pub predict: &'a dyn ReachabilityPrediction,
    pub force: bool,
    pub debug: bool,
    pub settings: Option<AasMovementSettings>,
    pub variable: Option<&'a dyn Fn(&str, &str) -> f64>,
    pub print: Option<&'a dyn Fn(u8, &str)>,
    pub debug_line: Option<&'a dyn Fn(Vec3, Vec3, i32)>,
}

/// Rebuilds source links without mutating the input asset or its
/// live movement actor.
pub fn build_aas_reachability(options: AasReachabilityOptions) -> Result<AasAsset, String> {
    if !options.asset.reachability.is_empty() && !options.force {
        return Ok(options.asset.clone());
    }
    if options.prediction_client < 0 {
        return Err("AAS generation requires a selected prediction client".to_string());
    }
    let settings: Vec<AasSetting> = options.asset.settings.clone();
    let default_variable = |_name: &str, initial: &str| initial.parse::<f64>().unwrap_or(0.0);
    let variables: &dyn Fn(&str, &str) -> f64 = options.variable.unwrap_or(&default_variable);
    let movement_settings = options.settings.unwrap_or_else(|| {
        init_aas_movement_settings(&mut |name, initial| variables(name, initial))
    });
    let entities = AasReachabilityEntities::new(options.entities_text)?;
    let print_noop = |_severity: u8, _text: &str| {};
    let print: &dyn Fn(u8, &str) = options.print.unwrap_or(&print_noop);
    let line_noop = |_start: Vec3, _end: Vec3, _color: i32| {};
    let debug_line: &dyn Fn(Vec3, Vec3, i32) = options.debug_line.unwrap_or(&line_noop);
    let spatial = AasReachabilitySpatial {
        world: options.world,
        asset: options.asset,
        entities: &entities,
        settings: movement_settings,
        profile: options.profile,
        prediction: options.predict,
        prediction_client: options.prediction_client,
        print,
    };
    let area_count = options.asset.areas.len() as i32;
    let grapple = variables("grapplereach", "0").trunc() != 0.0;
    let mut context = ReachabilityContext {
        asset: options.asset,
        settings,
        spatial,
        entities: &entities,
        movement_settings,
        variables,
        debug: options.debug,
        debug_line,
        debug_counts: std::collections::BTreeMap::new(),
        heads: options.asset.areas.iter().map(|_| None).collect(),
        free: Vec::new(),
        allocated: 0,
    };
    {
        let mut special = AasReachabilitySpecial { context };
        special.set_weapon_jump_area_flags();
        context = special.context;
    }
    {
        let mut geometry = AasReachabilityGeometry { context };
        for from in 1..area_count {
            if (geometry.context.setting(from).contents & 128) != 0 {
                continue;
            }
            for to in 1..area_count {
                if from == to || geometry.context.exists(from, to) {
                    continue;
                }
                if (geometry.context.setting(from).contents & (64 | 128)) != 0
                    && (geometry.context.setting(to).contents & (64 | 128)) == 0
                {
                    continue;
                }
                if geometry.swim(from, to)
                    || geometry.equal_floor_height(from, to)
                    || geometry.step_barrier_water_jump_walk_off_ledge(from, to)
                    || geometry.ladder(from, to)
                    || geometry.jump(from, to)
                {
                    continue;
                }
            }
        }
        context = geometry.context;
    }
    {
        let mut special = AasReachabilitySpecial { context };
        for from in 1..area_count {
            if (special.context.setting(from).contents & (64 | 128)) != 0 {
                continue;
            }
            for to in 1..area_count {
                if from == to || special.context.exists(from, to) {
                    continue;
                }
                if grapple {
                    special.grapple(from, to);
                }
                special.weapon_jump(from, to);
            }
        }
        context = special.context;
    }
    {
        let mut geometry = AasReachabilityGeometry { context };
        for area in 1..area_count {
            if (geometry.context.setting(area).contents & 128) == 0 {
                geometry.walk_off_ledge(area);
            }
        }
        context = geometry.context;
    }
    {
        let mut special = AasReachabilitySpecial { context };
        special.jump_pad();
        special.teleport();
        special.elevator();
        special.func_bobbing();
        context = special.context;
    }
    let zero = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut reachability: Vec<AasReach> = vec![AasReach {
        area: 0,
        face: 0,
        edge: 0,
        start: zero,
        end: zero,
        travel_type: 0,
        travel_time: 0,
        padding: 0,
    }];
    for area in 0..area_count {
        let reach_count: i32 = {
            let setting = context.setting_mut(area);
            setting.first_reach = reachability.len() as i32;
            setting.reach_count = 0;
            setting.reach_count
        };
        let mut link = context.heads[area as usize].take();
        let mut count = reach_count;
        while let Some(current) = link.take() {
            let mut current = current;
            let next = current.next.take();
            reachability.push(AasReach {
                area: current.area(),
                face: current.face(),
                edge: current.edge(),
                start: current.start(),
                end: current.end(),
                travel_type: current.travel_type(),
                travel_time: current.travel_time(),
                padding: 0,
            });
            count += 1;
            link = next;
        }
        context.setting_mut(area).reach_count = count;
    }
    let mut out = options.asset.clone();
    out.settings = context.settings;
    out.reachability = reachability;
    Ok(out)
}
