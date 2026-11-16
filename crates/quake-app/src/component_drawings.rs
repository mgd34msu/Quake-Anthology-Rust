// SPDX-License-Identifier: GPL-2.0-or-later
//! Component drawings.
//! Port of `src/app/bootstrap/component-drawings.ts`
//! (`ComponentDrawings`): owner-keyed debug drawing stores with
//! receive/prepareGraphs/drawGraphs/snapshot over the contracts
//! presentation events. The debug-line, world-text, and graph
//! stores mirror `debug/world.ts`, `text/world.ts`, and
//! `render/debug-graph.ts` locally (this crate does not depend
//! on `quake-render`).

use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::session::{
    DebugLine, PresentationOwnerEvent, Q2RereleaseEvent, SimulationPresentation,
    SimulationPresentationEvent, WorldTextOrientation,
};
use quake_contracts::ui::Rect;

/// `DebugGraphSettings` in `render/debug-graph.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugGraphSettings {
    pub debuggraph: f64,
    pub timegraph: f64,
    pub netgraph: f64,
    pub height: f64,
    pub scale: f64,
    pub shift: f64,
}

impl Default for DebugGraphSettings {
    fn default() -> Self {
        Self {
            debuggraph: 0.0,
            timegraph: 0.0,
            netgraph: 0.0,
            height: 0.0,
            scale: 1.0,
            shift: 0.0,
        }
    }
}

/// One graph bar (`DebugGraphBar` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct GraphBar {
    pub rect: Rect,
    pub color: i64,
}

/// `debugGraphColor` output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugColor {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

/// `debugGraphColor` in `render/debug-graph.ts`.
pub fn debug_graph_color(palette: &[u8], index: i64) -> Result<DebugColor, String> {
    let offset = ((index & 255) * 3) as usize;
    let (r, g, b) = (
        palette.get(offset),
        palette.get(offset + 1),
        palette.get(offset + 2),
    );
    match (r, g, b) {
        (Some(r), Some(g), Some(b)) => Ok(DebugColor {
            x: f64::from(*r) / 255.0,
            y: f64::from(*g) / 255.0,
            z: f64::from(*b) / 255.0,
            w: 1.0,
        }),
        _ => Err("Incomplete debug graph palette".to_string()),
    }
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `SourceDebugGraph` in `render/debug-graph.ts` (1024-entry ring).
#[derive(Clone, Debug)]
pub struct SourceDebugGraph {
    values: [f64; 1024],
    colors: [i64; 1024],
    current: usize,
}

impl Default for SourceDebugGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceDebugGraph {
    pub fn new() -> Self {
        Self {
            values: [0.0; 1024],
            colors: [0; 1024],
            current: 0,
        }
    }

    pub fn add(&mut self, value: f64, color: i64) {
        self.values[self.current] = value;
        self.colors[self.current] = color;
        self.current = self.current.wrapping_add(1) & 1023;
    }

    pub fn bars(&self, rect: Rect, settings: &DebugGraphSettings) -> Vec<GraphBar> {
        if settings.debuggraph == 0.0 && settings.timegraph == 0.0 && settings.netgraph == 0.0 {
            return Vec::new();
        }
        let height = settings.height.trunc();
        if !settings.height.is_finite() || height <= 0.0 {
            return Vec::new();
        }
        let y = rect.y + rect.height;
        let mut bars = vec![GraphBar {
            rect: Rect {
                x: rect.x,
                y: y - settings.height,
                width: rect.width,
                height: settings.height,
            },
            color: 8,
        }];
        let mut a = 0i64;
        while (a as f64) < rect.width {
            let index = (self.current as i64 - 1 - a + 1024) & 1023;
            let value = self.values[index as usize];
            let mut v = fround(fround(value * fround(settings.scale)) + fround(settings.shift));
            if v < 0.0 {
                v = fround(v + fround(settings.height * (1.0 + (-v / settings.height).trunc())));
            }
            let h = v.trunc() as i64 % height as i64;
            bars.push(GraphBar {
                rect: Rect {
                    x: rect.x + rect.width - 1.0 - a as f64,
                    y: y - h as f64,
                    width: 1.0,
                    height: h as f64,
                },
                color: self.colors[index as usize],
            });
            a += 1;
        }
        bars
    }
}

/// A baked world text (`WorldText` in `text/world.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldText {
    pub text: String,
    pub origin: Vec3,
    pub color: Vec4,
    pub cell_size: f64,
    pub distance_cull_factor: Option<f64>,
    pub orientation: WorldTextOrientation,
    pub depth_test: bool,
    pub font: String,
    pub content: String,
}

fn line_finite(line: &DebugLine) -> bool {
    [
        line.start.x, line.start.y, line.start.z, line.end.x, line.end.y, line.end.z, line.color.x,
        line.color.y, line.color.z, line.color.w,
    ]
    .iter()
    .map(|value| *value as f32 as f64)
    .all(|value| value.is_finite())
}

/// `WorldDebugLineStore` in `debug/world.ts`.
#[derive(Clone, Debug)]
pub struct WorldDebugLineStore {
    entries: Vec<(DebugLine, Option<u32>, Option<i64>)>,
    capacity: usize,
}

impl Default for WorldDebugLineStore {
    fn default() -> Self {
        Self::with_capacity(9216)
    }
}

impl WorldDebugLineStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        assert!(capacity > 0, "Invalid debug line capacity");
        Self {
            entries: Vec::new(),
            capacity,
        }
    }

    pub fn submit(
        &mut self,
        lines: &[DebugLine],
        now_milliseconds: f64,
        lifetime_milliseconds: u32,
    ) -> Result<(), String> {
        if !now_milliseconds.is_finite() {
            return Err("Invalid debug line lifetime".to_string());
        }
        for line in lines {
            if !line_finite(line) {
                return Err("Invalid debug line geometry".to_string());
            }
        }
        let now = now_milliseconds.trunc() as u32;
        let deadline = if lifetime_milliseconds == 0 {
            None
        } else {
            Some(now.wrapping_add(lifetime_milliseconds))
        };
        self.entries
            .retain(|(_, expires, _)| expires.map(|e| e > now).unwrap_or(true));
        for line in lines {
            self.entries.push((line.clone(), deadline, None));
        }
        if self.entries.len() > self.capacity {
            self.entries
                .drain(0..self.entries.len() - self.capacity);
        }
        Ok(())
    }

    pub fn snapshot(&mut self, now_milliseconds: f64, frame: i64) -> Vec<DebugLine> {
        if !now_milliseconds.is_finite() {
            return Vec::new();
        }
        let now = now_milliseconds.trunc() as u32;
        let mut out = Vec::new();
        let mut kept = Vec::new();
        for (line, expires, first_frame) in std::mem::take(&mut self.entries) {
            match expires {
                None => {
                    if first_frame.is_none() {
                        out.push(line.clone());
                        kept.push((line, None, Some(frame)));
                    } else if first_frame == Some(frame) {
                        out.push(line.clone());
                        kept.push((line, None, first_frame));
                    }
                }
                Some(deadline) => {
                    if deadline > now {
                        out.push(line.clone());
                        kept.push((line, Some(deadline), first_frame));
                    }
                }
            }
        }
        self.entries = kept;
        out
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TextLifetime {
    Seconds { expires: f64 },
    Frame { first_frame: Option<i64> },
}

/// `WorldTextStore` in `text/world.ts`.
#[derive(Clone, Debug, Default)]
pub struct WorldTextStore {
    entries: Vec<(WorldText, TextLifetime)>,
}

impl WorldTextStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn submit(
        &mut self,
        text: WorldText,
        now_seconds: f64,
        lifetime_seconds: f64,
    ) -> Result<(), String> {
        let mut values = vec![
            now_seconds,
            lifetime_seconds,
            text.cell_size,
            text.origin.x as f64,
            text.origin.y as f64,
            text.origin.z as f64,
            text.color.x as f64,
            text.color.y as f64,
            text.color.z as f64,
            text.color.w as f64,
        ];
        if let Some(factor) = text.distance_cull_factor {
            values.push(factor);
        }
        if let WorldTextOrientation::Fixed { angles } = text.orientation {
            values.extend_from_slice(&[angles.x as f64, angles.y as f64, angles.z as f64]);
        }
        if !values.iter().all(|value| value.is_finite())
            || lifetime_seconds < 0.0
            || text.cell_size <= 0.0
        {
            return Err("Invalid world text geometry or lifetime".to_string());
        }
        self.prune(now_seconds);
        self.entries.push((
            text,
            if lifetime_seconds == 0.0 {
                TextLifetime::Frame { first_frame: None }
            } else {
                TextLifetime::Seconds {
                    expires: now_seconds + lifetime_seconds,
                }
            },
        ));
        Ok(())
    }

    pub fn snapshot(&mut self, now_seconds: f64, frame: i64) -> Vec<WorldText> {
        self.prune(now_seconds);
        let mut out = Vec::new();
        let mut kept = Vec::new();
        for (text, lifetime) in std::mem::take(&mut self.entries) {
            match lifetime {
                TextLifetime::Seconds { .. } => {
                    out.push(text.clone());
                    kept.push((text, lifetime));
                }
                TextLifetime::Frame { first_frame } => {
                    if first_frame.is_none() {
                        out.push(text.clone());
                        kept.push((text, TextLifetime::Frame { first_frame: Some(frame) }));
                    } else if first_frame == Some(frame) {
                        out.push(text.clone());
                        kept.push((text, lifetime));
                    }
                }
            }
        }
        self.entries = kept;
        out
    }

    fn prune(&mut self, now_seconds: f64) {
        self.entries.retain(|(_, lifetime)| match lifetime {
            TextLifetime::Seconds { expires } => *expires > now_seconds,
            TextLifetime::Frame { .. } => true,
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Debug graph owner state (`DrawingOwner.graph` in TS).
#[derive(Clone, Debug)]
pub struct GraphState {
    pub content: String,
    pub samples: SourceDebugGraph,
    pub palette: Option<Vec<u8>>,
}

/// Snapshot pair returned by [`ComponentDrawings::snapshot`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawingSnapshot {
    pub text: Vec<WorldText>,
    pub lines: Vec<DebugLine>,
}

/// Owner drawing state.
#[derive(Clone, Debug, Default)]
pub struct DrawingOwner {
    pub provider: String,
    pub generation: i64,
    pub sequence: i64,
    pub retired: bool,
    pub lines: WorldDebugLineStore,
    pub text: WorldTextStore,
    pub graph: Option<GraphState>,
}

/// `ComponentDrawings` owner tracking.
#[derive(Clone, Debug, Default)]
pub struct ComponentDrawings {
    owners: Vec<DrawingOwner>,
}

impl ComponentDrawings {
    pub fn new() -> Self {
        Self::default()
    }

    /// `receive`: newer generations replace the owner state;
    /// older generations are skipped.
    pub fn admit(&mut self, provider: &str, generation: i64, sequence: i64) -> bool {
        if let Some(state) = self
            .owners
            .iter_mut()
            .find(|entry| entry.provider == provider)
        {
            if state.generation > generation {
                return false;
            }
            if state.generation < generation {
                state.generation = generation;
                state.sequence = -1;
                state.retired = false;
            }
            if sequence <= state.sequence {
                return false;
            }
            state.sequence = sequence;
            return true;
        }
        self.owners.push(DrawingOwner {
            provider: provider.to_string(),
            generation,
            sequence,
            retired: false,
            lines: WorldDebugLineStore::new(),
            text: WorldTextStore::new(),
            graph: None,
        });
        true
    }

    pub fn retire(&mut self, provider: &str) {
        if let Some(state) = self.owners.iter_mut().find(|entry| entry.provider == provider) {
            state.retired = true;
        }
    }

    pub fn active_count(&self) -> usize {
        self.owners.iter().filter(|entry| !entry.retired).count()
    }

    pub fn clear(&mut self) {
        self.owners.clear();
    }

    /// `drawGraphs` gate: settings debug/time/net must be off.
    pub fn graphs_enabled(debuggraph: i32, timegraph: i32, netgraph: i32) -> bool {
        debuggraph != 0 || timegraph != 0 || netgraph != 0
    }

    /// `receive` in TS: consume drawing events per owner generation
    /// and sequence.
    pub fn receive(
        &mut self,
        events: &[SimulationPresentation],
    ) -> Result<(), String> {
        for source in events {
            let lifecycle = matches!(
                source.event,
                SimulationPresentationEvent::PresentationOwner { .. }
            );
            if !lifecycle
                && !matches!(
                    source.event,
                    SimulationPresentationEvent::DebugGraph { .. }
                )
                && !matches!(
                    &source.event,
                    SimulationPresentationEvent::Q2Rerelease { event }
                        if matches!(
                            event,
                            Q2RereleaseEvent::WorldText { .. }
                                | Q2RereleaseEvent::DebugShapes { .. }
                        )
                )
            {
                continue;
            }
            let owner = match &source.event {
                SimulationPresentationEvent::PresentationOwner { event } => match event {
                    PresentationOwnerEvent::Retired { owner }
                    | PresentationOwnerEvent::Refreshed { owner } => owner.clone(),
                },
                _ => match &source.owner {
                    Some(owner) => owner.clone(),
                    None => continue,
                },
            };
            let provider = owner.provider.clone();
            let position = self
                .owners
                .iter()
                .position(|entry| entry.provider == provider);
            if let Some(index) = position {
                if self.owners[index].generation > owner.generation {
                    continue;
                }
                if self.owners[index].generation < owner.generation {
                    self.owners[index].generation = owner.generation;
                    self.owners[index].sequence = -1;
                    self.owners[index].retired = false;
                    self.owners[index].lines =
                        WorldDebugLineStore::new();
                    self.owners[index].text = WorldTextStore::new();
                    self.owners[index].graph = None;
                }
            } else {
                self.owners.push(DrawingOwner {
                    provider: provider.clone(),
                    generation: owner.generation,
                    sequence: -1,
                    retired: false,
                    lines: WorldDebugLineStore::new(),
                    text: WorldTextStore::new(),
                    graph: None,
                });
            }
            let state = self
                .owners
                .iter_mut()
                .find(|entry| entry.provider == provider)
                .expect("owner just ensured");
            if source.sequence <= state.sequence {
                continue;
            }
            state.sequence = source.sequence;
            if let SimulationPresentationEvent::PresentationOwner { event } =
                &source.event
            {
                state.lines.clear();
                state.text.clear();
                state.graph = None;
                if matches!(
                    event,
                    PresentationOwnerEvent::Retired { .. }
                ) {
                    state.retired = true;
                }
                continue;
            }
            if !state.retired {
                if let SimulationPresentationEvent::DebugGraph { event, .. } =
                    &source.event
                {
                    if state.graph.is_none() {
                        state.graph = Some(GraphState {
                            content: source.content.clone(),
                            samples: SourceDebugGraph::new(),
                            palette: None,
                        });
                    }
                    let graph = state.graph.as_ref().expect("graph just created");
                    if graph.content != source.content {
                        return Err(
                            "Component debug graph changed source content".to_string()
                        );
                    }
                    state
                        .graph
                        .as_mut()
                        .expect("graph checked")
                        .samples
                        .add(event.value, event.color);
                    continue;
                }
            }
            if state.retired {
                continue;
            }
            if let SimulationPresentationEvent::Q2Rerelease { event } = &source.event {
                match event {
                    Q2RereleaseEvent::WorldText { text, lifetime } => {
                        state.text.submit(
                            WorldText {
                                text: text.text.clone(),
                                origin: text.origin,
                                color: text.color,
                                cell_size: text.cell_size,
                                distance_cull_factor: text.distance_cull_factor,
                                orientation: text.orientation.clone(),
                                depth_test: text.depth_test,
                                font: text.font.clone(),
                                content: source.content.clone(),
                            },
                            source.seconds,
                            *lifetime,
                        )?;
                    }
                    Q2RereleaseEvent::DebugShapes {
                        lines,
                        lifetime_milliseconds,
                    } => {
                        if !lifetime_milliseconds.is_finite() {
                            return Err("Invalid debug lifetime".to_string());
                        }
                        let lifetime = lifetime_milliseconds.trunc() as u32;
                        state
                            .lines
                            .submit(lines, source.seconds * 1000.0, lifetime)?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// `prepareGraphs` in TS: load palettes for pending graphs.
    pub fn prepare_graphs(
        &mut self,
        load_palette: &impl Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let mut pending: Vec<(usize, String)> = Vec::new();
        for (index, state) in self.owners.iter().enumerate() {
            if state.retired {
                continue;
            }
            match &state.graph {
                Some(graph) if graph.palette.is_none() => {
                    pending.push((index, graph.content.clone()));
                }
                _ => {}
            }
        }
        for (index, content) in pending {
            let palette = load_palette(&content)?;
            if let Some(state) = self.owners.get_mut(index) {
                if state.retired {
                    continue;
                }
                if let Some(graph) = &mut state.graph {
                    if graph.content == content && graph.palette.is_none() {
                        graph.palette = Some(palette);
                    }
                }
            }
        }
        Ok(())
    }

    /// `drawGraphs` in TS: emit bars bottom-up until the view is
    /// full; returns the consumed height.
    pub fn draw_graphs(
        &mut self,
        view: &Rect,
        settings: &DebugGraphSettings,
        emit: &mut dyn FnMut(GraphBar, DebugColor),
    ) -> Result<f64, String> {
        if settings.debuggraph == 0.0
            && settings.timegraph == 0.0
            && settings.netgraph == 0.0
        {
            return Ok(0.0);
        }
        if !settings.height.is_finite() || settings.height.trunc() <= 0.0 {
            return Ok(0.0);
        }
        let mut bottom = view.y + view.height;
        for state in self.owners.iter() {
            if state.retired {
                continue;
            }
            let Some(graph) = &state.graph else {
                continue;
            };
            let Some(palette) = &graph.palette else {
                continue;
            };
            let bars = graph.samples.bars(
                Rect {
                    x: view.x,
                    y: view.y,
                    width: view.width,
                    height: bottom - view.y,
                },
                settings,
            );
            for bar in bars {
                let color = debug_graph_color(palette, bar.color)?;
                emit(bar, color);
            }
            bottom -= settings.height;
            if bottom <= view.y {
                break;
            }
        }
        Ok((view.y + view.height - bottom).min(view.height))
    }

    /// `snapshot` in TS: world text and lines across live owners.
    pub fn snapshot(&mut self, seconds: f64, frame: i64) -> DrawingSnapshot {
        let mut text = Vec::new();
        let mut lines = Vec::new();
        for state in self.owners.iter_mut() {
            if state.retired {
                continue;
            }
            text.extend(state.text.snapshot(seconds, frame));
            lines.extend(state.lines.snapshot(seconds * 1000.0, frame));
        }
        DrawingSnapshot { text, lines }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_drawings() {
        let mut drawings = ComponentDrawings::new();
        assert!(drawings.admit("q2", 1, 5));
        assert!(!drawings.admit("q2", 1, 4));
        assert!(!drawings.admit("q2", 0, 9));
        drawings.retire("q2");
        assert_eq!(drawings.active_count(), 0);
        assert!(ComponentDrawings::graphs_enabled(1, 0, 0));
        assert!(!ComponentDrawings::graphs_enabled(0, 0, 0));
    }
}
