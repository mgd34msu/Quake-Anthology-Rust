// SPDX-License-Identifier: GPL-2.0-or-later
//! Camera splines.
//! Pure core of `src/camera/spline.ts`: camera file parsing, serialization,
//! cubic B-spline points, and playback sampling.

/// Camera velocity segment.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraVelocity {
    pub start: f64,
    pub duration: f64,
    pub speed: f64,
}

/// Camera position kind.
#[derive(Clone, Debug, PartialEq)]
pub enum CameraPosition {
    Fixed {
        name: String,
        time: f64,
        base_velocity: f64,
        velocities: Vec<CameraVelocity>,
        point: [f64; 3],
    },
    Interpolated {
        name: String,
        time: f64,
        base_velocity: f64,
        velocities: Vec<CameraVelocity>,
        start: [f64; 3],
        end: [f64; 3],
    },
    Spline {
        name: String,
        time: f64,
        base_velocity: f64,
        velocities: Vec<CameraVelocity>,
        granularity: f64,
        points: Vec<[f64; 3]>,
    },
}

impl CameraPosition {
    fn name(&self) -> &str {
        match self {
            CameraPosition::Fixed { name, .. } => name,
            CameraPosition::Interpolated { name, .. } => name,
            CameraPosition::Spline { name, .. } => name,
        }
    }
}

/// Camera event.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraEvent {
    pub event_type: i64,
    pub param: String,
    pub time: f64,
}

/// Parsed camera definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraDefinition {
    pub seconds: f64,
    pub position: CameraPosition,
    pub targets: Vec<CameraPosition>,
    pub events: Vec<CameraEvent>,
    pub fov_value: f64,
    pub fov_start: f64,
    pub fov_end: f64,
    pub fov_time: f64,
}

fn f(value: f64) -> f64 {
    (value as f32) as f64
}

fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if character.is_whitespace() {
            index += 1;
            continue;
        }
        if character == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if character == '/' && chars.get(index + 1) == Some(&'*') {
            let mut end = index + 2;
            while end + 1 < chars.len() && !(chars[end] == '*' && chars[end + 1] == '/') {
                end += 1;
            }
            if end + 1 < chars.len() {
                index = end + 2;
                continue;
            }
        }
        if character == '"' {
            let mut token = String::new();
            let mut next = index + 1;
            while next < chars.len()
                && chars[next] != '"'
                && chars[next] != '\r'
                && chars[next] != '\n'
            {
                token.push(chars[next]);
                next += 1;
            }
            if next < chars.len() && chars[next] == '"' {
                tokens.push(format!("\"{token}\""));
                index = next + 1;
                continue;
            }
        }
        if character == '{' || character == '}' || character == '(' || character == ')' {
            tokens.push(character.to_string());
            index += 1;
            continue;
        }
        let mut token = String::new();
        while index < chars.len() {
            let character = chars[index];
            if character.is_whitespace()
                || character == '{'
                || character == '}'
                || character == '('
                || character == ')'
            {
                break;
            }
            token.push(character);
            index += 1;
        }
        tokens.push(token);
    }
    tokens
}

struct Tokens<'a> {
    tokens: &'a [String],
    index: usize,
}

impl<'a> Tokens<'a> {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.index).map(String::as_str)
    }
    fn next(&mut self) -> Result<String, String> {
        let token = self
            .tokens
            .get(self.index)
            .cloned()
            .ok_or_else(|| "Unexpected end of camera file".to_string())?;
        self.index += 1;
        Ok(if token.starts_with('"') {
            token[1..token.len() - 1].to_string()
        } else {
            token
        })
    }
    fn expect(&mut self, value: &str) -> Result<(), String> {
        if self.next()?.to_lowercase() != value {
            return Err(format!("Expected camera token {value}"));
        }
        Ok(())
    }
    fn number(&mut self) -> Result<f64, String> {
        let token = self.next()?;
        let value: f64 = token
            .parse()
            .map_err(|_| format!("Invalid camera number {token}"))?;
        if !value.is_finite() {
            return Err(format!("Invalid camera number {token}"));
        }
        Ok(value)
    }
    fn vector(&mut self) -> Result<[f64; 3], String> {
        self.expect("(")?;
        let point = [self.number()?, self.number()?, self.number()?];
        self.expect(")")?;
        Ok(point)
    }
}

fn position(tokens: &mut Tokens, kind: &str) -> Result<CameraPosition, String> {
    tokens.expect("{")?;
    let mut name = "position".to_string();
    let mut time = 0.0;
    let mut base_velocity = 0.0;
    let mut point = [0.0; 3];
    let mut start = [0.0; 3];
    let mut end = [0.0; 3];
    let mut granularity = 0.025;
    let mut velocities = Vec::new();
    let mut points = Vec::new();
    while tokens.peek() != Some("}") {
        let key = tokens.next()?.to_lowercase();
        match key.as_str() {
            "name" => name = tokens.next()?,
            "type" => {
                tokens.number()?;
            }
            "time" => time = tokens.number()?,
            "basevelocity" => base_velocity = tokens.number()?,
            "velocity" => velocities.push(CameraVelocity {
                start: tokens.number()?,
                duration: tokens.number()?,
                speed: tokens.number()?,
            }),
            "pos" => point = tokens.vector()?,
            "startpos" => start = tokens.vector()?,
            "endpos" => end = tokens.vector()?,
            "target" => {
                tokens.expect("{")?;
                while tokens.peek() != Some("}") {
                    if tokens.peek() == Some("(") {
                        points.push(tokens.vector()?);
                    } else {
                        let property = tokens.next()?.to_lowercase();
                        if property == "granularity" {
                            granularity = tokens.number()?;
                        } else if property == "name" {
                            tokens.next()?;
                        } else {
                            return Err(format!("Unknown spline property {property}"));
                        }
                    }
                }
                tokens.expect("}")?;
            }
            _ => return Err(format!("Unknown camera position property {key}")),
        }
    }
    tokens.expect("}")?;
    if time < 0.0
        || velocities
            .iter()
            .any(|value| value.start < 0.0 || value.duration < 0.0 || value.speed < 0.0)
    {
        return Err("Negative camera timing or speed".to_string());
    }
    match kind {
        "fixed" => Ok(CameraPosition::Fixed {
            name,
            time,
            base_velocity,
            velocities,
            point,
        }),
        "interpolated" => Ok(CameraPosition::Interpolated {
            name,
            time,
            base_velocity,
            velocities,
            start,
            end,
        }),
        _ => {
            if !(0.0001..=1.0).contains(&granularity) || points.len() < 4 {
                return Err(
                    "Spline requires four points and granularity between 0.0001 and 1".to_string(),
                );
            }
            Ok(CameraPosition::Spline {
                name,
                time,
                base_velocity,
                velocities,
                granularity,
                points,
            })
        }
    }
}

/// Parses a camera definition file.
pub fn parse_camera(text: &str) -> Result<CameraDefinition, String> {
    let tokens = tokenize(text);
    let mut cursor = Tokens {
        tokens: &tokens,
        index: 0,
    };
    if ["camera", "camerapathdef"].contains(&cursor.peek().unwrap_or("").to_lowercase().as_str()) {
        cursor.next()?;
    }
    cursor.expect("{")?;
    let mut seconds = 30.0;
    let mut camera: Option<CameraPosition> = None;
    let mut value = 90.0;
    let mut start = 90.0;
    let mut end = 90.0;
    let mut time = 0.0;
    let mut targets = Vec::new();
    let mut events = Vec::new();
    while cursor.peek() != Some("}") {
        let key = cursor.next()?.to_lowercase();
        if key == "time" {
            seconds = cursor.number()?;
        } else if key == "camera_fixed" {
            camera = Some(position(&mut cursor, "fixed")?);
        } else if key == "camera_interpolated" {
            camera = Some(position(&mut cursor, "interpolated")?);
        } else if key == "camera_spline" {
            camera = Some(position(&mut cursor, "spline")?);
        } else if key == "target_fixed" {
            targets.push(position(&mut cursor, "fixed")?);
        } else if key == "target_interpolated" {
            targets.push(position(&mut cursor, "interpolated")?);
        } else if key == "target_spline" {
            targets.push(position(&mut cursor, "spline")?);
        } else if key == "event" {
            let mut event_type = 0.0;
            let mut param = String::new();
            let mut event_time = 0.0;
            cursor.expect("{")?;
            while cursor.peek() != Some("}") {
                let field = cursor.next()?.to_lowercase();
                if field == "type" {
                    event_type = cursor.number()?;
                } else if field == "param" {
                    param = cursor.next()?;
                } else if field == "time" {
                    event_time = cursor.number()?;
                } else {
                    return Err(format!("Unknown camera event property {field}"));
                }
            }
            cursor.expect("}")?;
            if event_type.fract() != 0.0 || !(0.0..=9.0).contains(&event_type) || event_time < 0.0 {
                return Err("Invalid camera event".to_string());
            }
            if event_type == 1.0 {
                let duration: f64 = param
                    .parse()
                    .map_err(|_| "Invalid camera wait duration".to_string())?;
                if !duration.is_finite() || duration < 0.0 {
                    return Err("Invalid camera wait duration".to_string());
                }
            }
            events.push(CameraEvent {
                event_type: event_type as i64,
                param,
                time: event_time,
            });
        } else if key == "fov" {
            cursor.expect("{")?;
            while cursor.peek() != Some("}") {
                let field = cursor.next()?.to_lowercase();
                if field == "fov" {
                    value = cursor.number()?;
                } else if field == "startfov" {
                    start = cursor.number()?;
                } else if field == "endfov" {
                    end = cursor.number()?;
                } else if field == "time" {
                    time = cursor.number()?;
                } else {
                    return Err(format!("Unknown camera FOV property {field}"));
                }
            }
            cursor.expect("}")?;
        } else {
            return Err(format!("Unknown camera property {key}"));
        }
    }
    cursor.expect("}")?;
    let invalid_fov = value <= 0.0
        || value >= 180.0
        || (time > 0.0 && (start <= 0.0 || start >= 180.0 || end <= 0.0 || end >= 180.0));
    if cursor.peek().is_some() || camera.is_none() || seconds <= 0.0 || time < 0.0 || invalid_fov {
        return Err("Invalid camera definition".to_string());
    }
    for event in &events {
        if event.event_type == 4 && !targets.iter().any(|target| target.name() == event.param) {
            return Err(format!("Unknown camera target {}", event.param));
        }
    }
    Ok(CameraDefinition {
        seconds,
        position: camera.unwrap(),
        targets,
        events,
        fov_value: value,
        fov_start: start,
        fov_end: end,
        fov_time: time,
    })
}

fn quote(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\r') || value.contains('\n') {
        return Err("Camera names cannot contain quotes or newlines".to_string());
    }
    Ok(format!("\"{value}\""))
}

fn write_vector(value: [f64; 3]) -> String {
    format!("( {} {} {} )", value[0], value[1], value[2])
}

fn write_position(path: &CameraPosition, prefix: &str) -> Result<String, String> {
    let (name, time, base_velocity, velocities) = match path {
        CameraPosition::Fixed {
            name,
            time,
            base_velocity,
            velocities,
            ..
        } => (name, time, base_velocity, velocities),
        CameraPosition::Interpolated {
            name,
            time,
            base_velocity,
            velocities,
            ..
        } => (name, time, base_velocity, velocities),
        CameraPosition::Spline {
            name,
            time,
            base_velocity,
            velocities,
            ..
        } => (name, time, base_velocity, velocities),
    };
    let mut text = format!(
        "{prefix}_{} {{\nname {}\ntime {time}\nbaseVelocity {base_velocity}\n",
        kind_name(path),
        quote(name)?
    );
    for velocity in velocities {
        text.push_str(&format!(
            "velocity {} {} {}\n",
            velocity.start, velocity.duration, velocity.speed
        ));
    }
    match path {
        CameraPosition::Fixed { point, .. } => {
            text.push_str(&format!("pos {}\n", write_vector(*point)))
        }
        CameraPosition::Interpolated { start, end, .. } => {
            text.push_str(&format!(
                "startPos {}\nendPos {}\n",
                write_vector(*start),
                write_vector(*end)
            ));
        }
        CameraPosition::Spline {
            points,
            granularity,
            ..
        } => {
            text.push_str(&format!("target {{\ngranularity {granularity}\n"));
            text.push_str(
                &points
                    .iter()
                    .map(|point| write_vector(*point))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            text.push_str("\n}\n");
        }
    }
    text.push_str("}\n");
    Ok(text)
}

fn kind_name(path: &CameraPosition) -> &'static str {
    match path {
        CameraPosition::Fixed { .. } => "fixed",
        CameraPosition::Interpolated { .. } => "interpolated",
        CameraPosition::Spline { .. } => "spline",
    }
}

/// Serializes a camera definition.
pub fn serialize_camera(camera: &CameraDefinition) -> Result<String, String> {
    let mut text = format!("cameraPathDef {{\ntime {}\n", camera.seconds);
    text.push_str(&write_position(&camera.position, "camera")?);
    for target in &camera.targets {
        text.push_str(&write_position(target, "target")?);
    }
    for event in &camera.events {
        text.push_str(&format!(
            "event {{\ntype {}\nparam {}\ntime {}\n}}\n",
            event.event_type,
            quote(&event.param)?,
            event.time
        ));
    }
    text.push_str(&format!(
        "fov {{\nfov {}\nstartFOV {}\nendFOV {}\ntime {}\n}}\n}}\n",
        camera.fov_value, camera.fov_start, camera.fov_end, camera.fov_time
    ));
    Ok(text)
}

fn spline_points(path: &CameraPosition) -> Vec<[f64; 3]> {
    let (points, granularity) = match path {
        CameraPosition::Spline {
            points,
            granularity,
            ..
        } => (points, *granularity),
        _ => return Vec::new(),
    };
    let mut result = Vec::new();
    for index in 3..points.len() {
        let mut t = 0.0;
        while t < 1.001 {
            let weights = [
                f((1.0 - t) * (1.0 - t) * (1.0 - t) / 6.0),
                f((3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0),
                f((-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0),
                f(t * t * t / 6.0),
            ];
            let mut point = [0.0; 3];
            for (slot, weight) in weights.iter().enumerate() {
                let source = points[index - 3 + slot];
                for axis in 0..3 {
                    point[axis] = f(point[axis] + f(source[axis] * weight));
                }
            }
            result.push(point);
            t = f(t + granularity);
        }
    }
    result
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(value: [f64; 3], amount: f64) -> [f64; 3] {
    [value[0] * amount, value[1] * amount, value[2] * amount]
}

fn length(value: [f64; 3]) -> f64 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

fn normalize(value: [f64; 3]) -> [f64; 3] {
    let size = length(value);
    if size == 0.0 {
        value
    } else {
        scale(value, f(1.0 / size))
    }
}

/// Interpolated position playback with distance arclength.
pub struct PositionPlayback {
    path: CameraPosition,
    duration: f64,
    velocities: Vec<CameraVelocity>,
    points: Vec<[f64; 3]>,
    distances: Vec<f64>,
    distance: f64,
    start_time: f64,
    last_time: f64,
    traveled: f64,
}

impl PositionPlayback {
    /// Creates playback starting now with velocity segments attached.
    pub fn new(
        path: &CameraPosition,
        duration: f64,
        extra_velocities: Vec<CameraVelocity>,
    ) -> Self {
        let mut velocities = match path {
            CameraPosition::Fixed { velocities, .. } => velocities.clone(),
            CameraPosition::Interpolated { velocities, .. } => velocities.clone(),
            CameraPosition::Spline { velocities, .. } => velocities.clone(),
        };
        velocities.extend(extra_velocities);
        let points = match path {
            CameraPosition::Fixed { point, .. } => vec![*point],
            CameraPosition::Interpolated { start, end, .. } => vec![*start, *end],
            CameraPosition::Spline { .. } => spline_points(path),
        };
        let mut distances = vec![0.0];
        let mut distance = 0.0;
        for index in 1..points.len() {
            distance += length(sub(points[index], points[index - 1]));
            distances.push(distance);
        }
        PositionPlayback {
            path: path.clone(),
            duration,
            velocities,
            points,
            distances,
            distance,
            start_time: 0.0,
            last_time: 0.0,
            traveled: 0.0,
        }
    }

    /// Starts at the given time.
    pub fn start(&mut self, time: f64, duration: Option<f64>) {
        self.start_time = time;
        self.last_time = time;
        self.traveled = 0.0;
        if let Some(duration) = duration {
            self.duration = duration;
        }
    }

    /// Samples the position at a time.
    pub fn sample(&mut self, time: f64) -> [f64; 3] {
        match &self.path {
            CameraPosition::Fixed { point, .. } => return *point,
            CameraPosition::Interpolated { .. } => {}
            CameraPosition::Spline { .. } => {}
        }
        if matches!(self.path, CameraPosition::Interpolated { .. }) {
            let elapsed = time - self.start_time;
            let velocity = self
                .velocities
                .iter()
                .find(|item| elapsed >= item.start && elapsed <= item.start + item.duration)
                .map(|item| item.speed)
                .unwrap_or(self.distance / (self.duration / 1000.0));
            self.traveled += ((time - self.last_time).max(0.0) / 1000.0) * velocity;
            self.last_time = time;
            let fraction = if self.distance == 0.0 {
                0.0
            } else {
                (self.traveled / self.distance).clamp(0.0, 1.0)
            };
            let (start, end) = match &self.path {
                CameraPosition::Interpolated { start, end, .. } => (*start, *end),
                _ => return [0.0; 3],
            };
            return add(scale(start, 1.0 - fraction), scale(end, fraction));
        }
        let desired = if self.duration == 0.0 {
            self.distance
        } else {
            ((time - self.start_time) / self.duration) * self.distance
        };
        let index = self
            .distances
            .iter()
            .position(|distance| *distance >= desired)
            .unwrap_or(self.points.len() - 1);
        let low = if index > 0 {
            Some(self.points[index - 1])
        } else {
            None
        };
        let high = if index + 1 < self.points.len() {
            Some(self.points[index + 1])
        } else {
            None
        };
        let lo = if index > 0 {
            Some(self.distances[index - 1])
        } else {
            None
        };
        let hi = if index + 1 < self.distances.len() {
            Some(self.distances[index + 1])
        } else {
            None
        };
        if let (Some(low), Some(high), Some(lo), Some(hi)) = (low, high, lo, hi) {
            if hi > lo {
                let fraction = (desired - lo) / (hi - lo);
                return add(scale(low, 1.0 - fraction), scale(high, fraction));
            }
        }
        self.points[index]
    }
}

/// Camera playback sample.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraSample {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub fov: f64,
    pub events: Vec<CameraEvent>,
}

/// Full camera playback with targets and events.
pub struct CameraPlayback {
    definition: CameraDefinition,
    camera: PositionPlayback,
    targets: Vec<PositionPlayback>,
    triggered: Vec<bool>,
    active_target: usize,
    stopped: bool,
    total_milliseconds: f64,
    last_time: f64,
    start_time: f64,
}

impl CameraPlayback {
    /// Creates playback with wait and target-change events wired in.
    pub fn new(definition: CameraDefinition, start_time: f64) -> Self {
        let waits: Vec<&CameraEvent> = definition
            .events
            .iter()
            .filter(|event| event.event_type == 1)
            .collect();
        let total_milliseconds = definition.seconds * 1000.0
            + waits
                .iter()
                .map(|event| event.param.parse::<f64>().unwrap_or(0.0) * 1000.0)
                .sum::<f64>();
        let mut camera = PositionPlayback::new(
            &definition.position,
            definition.seconds * 1000.0,
            waits
                .iter()
                .map(|event| CameraVelocity {
                    start: event.time,
                    duration: event.param.parse::<f64>().unwrap_or(0.0) * 1000.0,
                    speed: 0.0,
                })
                .collect(),
        );
        camera.start(start_time, None);
        let mut targets: Vec<PositionPlayback> = definition
            .targets
            .iter()
            .map(|target| {
                let duration = target_time(target).unwrap_or(total_milliseconds);
                let mut playback = PositionPlayback::new(target, duration, Vec::new());
                playback.start(start_time, None);
                playback
            })
            .collect();
        let changes: Vec<&CameraEvent> = definition
            .events
            .iter()
            .filter(|event| event.event_type == 4)
            .collect();
        let mut active_target = 0usize;
        let mut time_so_far = 0.0;
        for (index, event) in changes.iter().enumerate() {
            let duration = changes
                .get(index + 1)
                .map(|next| next.time)
                .unwrap_or(total_milliseconds - time_so_far);
            if let Some(target_index) = definition
                .targets
                .iter()
                .position(|target| target.name() == event.param)
            {
                if let Some(target) = targets.get_mut(target_index) {
                    target.start(start_time, Some(duration));
                    active_target = target_index;
                }
            }
            time_so_far += duration;
        }
        let triggered = vec![false; definition.events.len()];
        CameraPlayback {
            definition,
            camera,
            targets,
            triggered,
            active_target,
            stopped: false,
            total_milliseconds,
            last_time: start_time,
            start_time,
        }
    }

    /// Samples the camera at a time.
    pub fn sample(&mut self, time: f64) -> Result<Option<CameraSample>, String> {
        if !time.is_finite() || time < self.last_time {
            return Err("Camera playback requires a monotonic clock".to_string());
        }
        self.last_time = time;
        if self.stopped
            || ((time - self.start_time) / 1000.0).trunc() > self.total_milliseconds / 1000.0
        {
            return Ok(None);
        }
        let mut events = Vec::new();
        for index in 0..self.definition.events.len() {
            if self.triggered[index] {
                continue;
            }
            let event = self.definition.events[index].clone();
            if time >= self.start_time + event.time {
                self.triggered[index] = true;
                if event.event_type == 9 {
                    self.stopped = true;
                    return Ok(None);
                }
                if event.event_type == 4 {
                    self.active_target = self
                        .definition
                        .targets
                        .iter()
                        .position(|target| target.name() == event.param)
                        .unwrap_or(0);
                    if let Some(target) = self.targets.get_mut(self.active_target) {
                        target.start(self.start_time + event.time, None);
                    }
                }
                events.push(event);
            }
        }
        let origin = self.camera.sample(time);
        let target = self
            .targets
            .get_mut(self.active_target)
            .map(|playback| playback.sample(time))
            .unwrap_or(origin);
        let fraction = if self.definition.fov_time == 0.0 {
            0.0
        } else {
            ((time - self.start_time) / self.definition.fov_time).clamp(0.0, 1.0)
        };
        let fov = if self.definition.fov_time == 0.0 {
            self.definition.fov_value
        } else {
            self.definition.fov_start
                + (self.definition.fov_end - self.definition.fov_start) * fraction
        };
        Ok(Some(CameraSample {
            origin,
            direction: normalize(sub(target, origin)),
            fov,
            events,
        }))
    }
}

fn target_time(path: &CameraPosition) -> Option<f64> {
    match path {
        CameraPosition::Fixed { time, .. } => Some(*time),
        CameraPosition::Interpolated { time, .. } => Some(*time),
        CameraPosition::Spline { time, .. } => Some(*time),
    }
}
