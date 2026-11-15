// SPDX-License-Identifier: GPL-2.0-or-later
//! Application spline camera (`camera/application.ts`).
//!
//! The spline core is [`crate::camera_spline`]; this file ports
//! the application owner over it: command registration, file
//! load/save, and the per-frame [`SceneCamera`] override. File
//! access, the clock, console output, and the command registry
//! are host seams (the TS `ApplicationCameraServices` and
//! `CommandBuffer` are host-shaped): they are traits here and
//! the host wires `dispatch_command` to its console. The TS
//! async load queue collapses to synchronous calls.

use crate::camera_spline::{parse_camera, serialize_camera, CameraDefinition, CameraPlayback};
use crate::view::{perspective_projection, SceneCamera};
use quake_contracts::math::{Axis, Vec3};
use quake_core::math::{angles_to_axis, length3, vector_to_angles};

/// `ApplicationCameraServices` in `camera/application.ts`.
pub trait ApplicationCameraServices {
    fn read_text(&mut self, path: &str) -> Result<Option<String>, String>;
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), String>;
    fn milliseconds(&self) -> f64;
    fn print(&mut self, text: &str);
}

/// Command-registry seam for `CommandBuffer` registration.
/// The host owns invocation marshalling and calls
/// [`ApplicationSplineCamera::dispatch_command`].
pub trait CameraCommandHost {
    fn exists(&self, name: &str) -> bool;
    fn register(&mut self, name: &str, summary: &str, usage: &str) -> Result<(), String>;
    fn unregister(&mut self, name: &str);
}

/// Commands owned by the application camera.
pub const CAMERA_COMMANDS: [&str; 4] = ["loadcamera", "startcamera", "stopcamera", "savecamera"];

/// `ApplicationSplineCamera` in `camera/application.ts`: one
/// view override owner; loading completes before a later command
/// can start it.
pub struct ApplicationSplineCamera<S: ApplicationCameraServices> {
    services: S,
    definition: Option<CameraDefinition>,
    playback: Option<CameraPlayback>,
    load_generation: u64,
    registered: Vec<String>,
}

impl<S: ApplicationCameraServices> ApplicationSplineCamera<S> {
    pub fn new(services: S) -> Self {
        Self {
            services,
            definition: None,
            playback: None,
            load_generation: 0,
            registered: Vec::new(),
        }
    }

    /// Registers the four camera commands on the host.
    /// `activate` in TS registers on `services.commands`.
    pub fn register(&mut self, host: &mut dyn CameraCommandHost) -> Result<Vec<String>, String> {
        if !self.registered.is_empty() {
            return Ok(self.registered.clone());
        }
        for name in CAMERA_COMMANDS {
            if host.exists(name) {
                return Err(format!("Camera command already registered: {name}"));
            }
            let usage = if name == "loadcamera" || name == "savecamera" {
                format!("{name} <file.camera>")
            } else {
                name.to_string()
            };
            host.register(name, "Control the loaded source spline camera.", &usage)?;
            self.registered.push(name.to_string());
        }
        Ok(self.registered.clone())
    }

    /// Unregisters previously added commands.
    pub fn unregister(&mut self, host: &mut dyn CameraCommandHost) {
        for name in std::mem::take(&mut self.registered) {
            host.unregister(&name);
        }
    }

    /// Dispatches one camera command with its arguments.
    pub fn dispatch_command(&mut self, name: &str, args: &[String]) -> Result<(), String> {
        match name {
            "loadcamera" => {
                if args.len() != 1 {
                    return Err("Camera: Usage: loadcamera <file.camera>".to_string());
                }
                self.load(&args[0])
            }
            "startcamera" => {
                if !args.is_empty() {
                    return Err("Camera: Usage: startcamera".to_string());
                }
                self.start()
            }
            "stopcamera" => {
                self.stop();
                Ok(())
            }
            "savecamera" => {
                if args.len() != 1 {
                    return Err("Camera: Usage: savecamera <file.camera>".to_string());
                }
                self.save(&args[0])
            }
            _ => Err(format!("Camera: Usage: {name}")),
        }
    }

    /// `load(path)`: reads, parses, and stages a definition.
    pub fn load(&mut self, path: &str) -> Result<(), String> {
        self.load_generation += 1;
        let generation = self.load_generation;
        let text = self.services.read_text(path)?;
        if generation != self.load_generation {
            return Ok(());
        }
        let text = text.ok_or_else(|| format!("Camera file not found: {path}"))?;
        let definition = parse_camera(&text)?;
        self.stop();
        self.services.print(&format!(
            "Loaded camera {path}: {}s, {} events\n",
            definition.seconds,
            definition.events.len()
        ));
        self.definition = Some(definition);
        Ok(())
    }

    /// `start()`.
    pub fn start(&mut self) -> Result<(), String> {
        let definition = self
            .definition
            .clone()
            .ok_or("No camera loaded".to_string())?;
        self.playback = Some(CameraPlayback::new(
            definition,
            self.services.milliseconds(),
        ));
        Ok(())
    }

    /// `stop()`.
    pub fn stop(&mut self) {
        self.playback = None;
    }

    /// `reset()`.
    pub fn reset(&mut self) {
        self.load_generation += 1;
        self.stop();
        self.definition = None;
    }

    /// `savecamera` body: serializes the loaded definition.
    pub fn save(&mut self, path: &str) -> Result<(), String> {
        let definition = self
            .definition
            .clone()
            .ok_or("No camera loaded".to_string())?;
        self.services
            .write_text(path, &serialize_camera(&definition)?)
    }

    /// `apply(camera, milliseconds)`: overrides origin, axis, and
    /// projection from the playback sample. Portal cameras and
    /// ended playbacks pass through unchanged.
    pub fn apply(
        &mut self,
        camera: &SceneCamera,
        milliseconds: f64,
    ) -> Result<SceneCamera, String> {
        if self.playback.is_none() || matches!(camera.clip, crate::view::ClipKind::Portal { .. }) {
            return Ok(camera.clone());
        }
        let sample = self
            .playback
            .as_mut()
            .expect("playback checked above")
            .sample(milliseconds)?;
        let Some(sample) = sample else {
            self.stop();
            return Ok(camera.clone());
        };
        let projection = camera.projection;
        let near = projection[14] as f64 / (projection[10] as f64 - 1.0);
        let far = projection[14] as f64 / (projection[10] as f64 + 1.0);
        let aspect = projection[5] as f64 / projection[0] as f64;
        let fov_y = ((sample.fov * std::f64::consts::PI / 360.0).tan() / aspect).atan() * 360.0
            / std::f64::consts::PI;
        let axis: Axis = if length3(Vec3 {
            x: sample.direction[0] as f32,
            y: sample.direction[1] as f32,
            z: sample.direction[2] as f32,
        }) == 0.0
        {
            camera.axis.clone()
        } else {
            angles_to_axis(vector_to_angles(Vec3 {
                x: sample.direction[0] as f32,
                y: sample.direction[1] as f32,
                z: sample.direction[2] as f32,
            }))
        };
        Ok(SceneCamera {
            origin: Vec3 {
                x: sample.origin[0] as f32,
                y: sample.origin[1] as f32,
                z: sample.origin[2] as f32,
            },
            axis,
            projection: perspective_projection(sample.fov, fov_y, far, Some(near))?,
            clip: camera.clip.clone(),
        })
    }

    /// `drain()`: synchronous port; nothing is pending.
    pub fn drain(&self) -> Result<(), String> {
        Ok(())
    }

    /// `close()`: stops, drops the definition. The caller
    /// unregisters via [`ApplicationSplineCamera::unregister`].
    pub fn close(&mut self) {
        self.load_generation += 1;
        self.stop();
        self.definition = None;
    }

    /// Loaded definition, for hosts and tests.
    pub fn definition(&self) -> Option<&CameraDefinition> {
        self.definition.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::ClipKind;
    use quake_core::math::vec3;
    use std::collections::{HashMap, HashSet};

    struct MemoryServices {
        files: HashMap<String, String>,
        clock: f64,
        printed: Vec<String>,
    }

    impl ApplicationCameraServices for MemoryServices {
        fn read_text(&mut self, path: &str) -> Result<Option<String>, String> {
            Ok(self.files.get(path).cloned())
        }
        fn write_text(&mut self, path: &str, text: &str) -> Result<(), String> {
            self.files.insert(path.to_string(), text.to_string());
            Ok(())
        }
        fn milliseconds(&self) -> f64 {
            self.clock
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
    }

    struct Host {
        names: HashSet<String>,
    }

    impl CameraCommandHost for Host {
        fn exists(&self, name: &str) -> bool {
            self.names.contains(name)
        }
        fn register(&mut self, name: &str, _summary: &str, _usage: &str) -> Result<(), String> {
            self.names.insert(name.to_string());
            Ok(())
        }
        fn unregister(&mut self, name: &str) {
            self.names.remove(name);
        }
    }

    const FIXED_CAMERA: &str = "cameraPathDef {\ntime 10\ncamera_fixed {\nname \"a\"\ntime 0\nbaseVelocity 0\npos ( 1 2 3 )\n}\nfov {\nfov 90\nstartFOV 90\nendFOV 90\ntime 0\n}\n}\n";

    fn camera() -> ApplicationSplineCamera<MemoryServices> {
        ApplicationSplineCamera::new(MemoryServices {
            files: HashMap::new(),
            clock: 1000.0,
            printed: Vec::new(),
        })
    }

    #[test]
    fn registers_and_loads_fixed_camera() {
        let mut subject = camera();
        let mut host = Host {
            names: HashSet::new(),
        };
        assert_eq!(
            subject.register(&mut host).unwrap(),
            vec![
                "loadcamera".to_string(),
                "startcamera".to_string(),
                "stopcamera".to_string(),
                "savecamera".to_string()
            ]
        );
        subject
            .services
            .files
            .insert("a.camera".to_string(), FIXED_CAMERA.to_string());
        subject
            .dispatch_command("loadcamera", &["a.camera".to_string()])
            .unwrap();
        assert!(subject.definition().is_some());
        subject.dispatch_command("startcamera", &[]).unwrap();
        let view = SceneCamera {
            origin: vec3(0.0, 0.0, 0.0),
            axis: angles_to_axis(vec3(0.0, 0.0, 0.0)),
            projection: perspective_projection(90.0, 90.0, 4096.0, None).unwrap(),
            clip: ClipKind::None,
        };
        let applied = subject.apply(&view, 1500.0).unwrap();
        assert_eq!(applied.origin, vec3(1.0, 2.0, 3.0));
        subject.unregister(&mut host);
        assert!(host.names.is_empty());
    }

    #[test]
    fn missing_file_and_save_guards() {
        let mut subject = camera();
        assert!(subject.load("missing.camera").is_err());
        assert!(subject.save("a.camera").is_err());
        assert!(subject.start().is_err());
        subject
            .services
            .files
            .insert("a.camera".to_string(), FIXED_CAMERA.to_string());
        subject.load("a.camera").unwrap();
        subject.save("b.camera").unwrap();
        assert_eq!(
            subject.services.files.get("b.camera").unwrap(),
            FIXED_CAMERA
        );
    }
}
