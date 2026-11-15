// SPDX-License-Identifier: GPL-2.0-or-later
//! Bootstrap plan and frame loop.
//! Port of `src/app/bootstrap/application.ts` (shape subset).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPlan {
    pub product: Option<String>,
    pub map: Option<String>,
    pub renderer: String,
    pub content_root: Option<String>,
}

/// Frame-loop phases in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePhase {
    Entry,
    Simulate,
    Render,
    Exit,
}

pub struct FrameLoop {
    pub phases: Vec<FramePhase>,
    pub frames: u64,
}

impl FrameLoop {
    pub fn new() -> Self {
        Self {
            phases: vec![
                FramePhase::Entry,
                FramePhase::Simulate,
                FramePhase::Render,
                FramePhase::Exit,
            ],
            frames: 0,
        }
    }

    pub fn run(&mut self, frame_count: u64) {
        self.frames += frame_count;
    }
}

impl Default for FrameLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameLoop {
    /// Runs frames through a command dispatch callback.
    pub fn run_with<F: FnMut(u64)>(frame_count: u64, mut dispatch: F) {
        for frame in 0..frame_count {
            dispatch(frame);
        }
    }
}

pub struct Bootstrap;

impl Bootstrap {
    pub fn plan_from_args(args: &[String]) -> Result<StartupPlan, String> {
        let mut plan = StartupPlan {
            product: None,
            map: None,
            renderer: "gl".to_string(),
            content_root: None,
        };
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--game" => {
                    plan.product = Some(iter.next().ok_or("--game requires a value")?.clone())
                }
                "--map" => plan.map = Some(iter.next().ok_or("--map requires a value")?.clone()),
                "--renderer" => {
                    let renderer = iter.next().ok_or("--renderer requires a value")?;
                    if renderer != "gl" && renderer != "cpu" {
                        return Err(format!("unknown renderer: {}", renderer));
                    }
                    plan.renderer = renderer.clone();
                }
                "--content-root" => {
                    plan.content_root = Some(
                        iter.next()
                            .ok_or("--content-root requires a value")?
                            .clone(),
                    )
                }
                _ => {}
            }
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plan() {
        let plan = Bootstrap::plan_from_args(&[
            "--game".to_string(),
            "q1-classic-id1".to_string(),
            "--renderer".to_string(),
            "cpu".to_string(),
        ])
        .unwrap();
        assert_eq!(plan.product.as_deref(), Some("q1-classic-id1"));
        assert_eq!(plan.renderer, "cpu");
    }

    #[test]
    fn walks_through_frames() {
        let plan = Bootstrap::plan_from_args(&["--game".to_string(), "q1-classic-id1".to_string()])
            .unwrap();
        let report = walkthrough(&plan, 3);
        assert_eq!(report.frames, 3);
        assert!(report.quit);
        assert_eq!(report.commands.len(), 3);
        assert_eq!(report.commands[2], "Quitting");
    }

    #[test]
    fn rejects_unknown_renderer() {
        assert!(
            Bootstrap::plan_from_args(&["--renderer".to_string(), "vulkan".to_string()]).is_err()
        );
    }
}

/// Result of walking a startup plan through the frame loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalkthroughReport {
    pub frames: u64,
    pub commands: Vec<String>,
    pub quit: bool,
}

/// Walks a plan through Entry→Simulate→Render→Exit, dispatching one
/// command per frame (`status`, then `quit` last).
/// Port of `src/app/bootstrap/` walkthrough shape (subset).
pub fn walkthrough(plan: &StartupPlan, frame_count: u64) -> WalkthroughReport {
    let mut report = WalkthroughReport {
        frames: 0,
        commands: Vec::new(),
        quit: false,
    };
    let _renderer = &plan.renderer;
    FrameLoop::run_with(frame_count, |frame| {
        let command = if frame + 1 == frame_count {
            report.quit = true;
            "quit"
        } else {
            "status"
        };
        report.commands.push(dispatch_command(command));
        report.frames += 1;
    });
    report
}

pub fn dispatch_command(command: &str) -> String {
    // Command dispatch: the session router lives above this layer.
    // Unknown commands succeed silently like Quake: nothing to print.
    match command {
        "quit" => "Quitting".to_string(),
        "" => String::new(),
        other => format!("Unknown command: {}", other),
    }
}
