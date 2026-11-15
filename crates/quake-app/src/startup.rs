// SPDX-License-Identifier: GPL-2.0-or-later
//! StartupApplication validation.
//! Port of `src/app/bootstrap/startup.ts` (subset).

use crate::bootstrap::{Bootstrap, StartupPlan};

/// Validates a launch plan the same way `StartupApplication` does:
/// rejects impossible flags early, before any world exists.
pub fn validate_plan(plan: &StartupPlan) -> Result<(), String> {
    if plan.renderer != "gl" && plan.renderer != "cpu" {
        return Err(format!("unknown renderer: {}", plan.renderer));
    }
    // Product and map consistency is enforced by the content catalog
    // at launch; here we only check the plan shape.
    Ok(())
}

/// `StartupAction` from `startup.ts`: launch intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupActionKind {
    Gtv,
    Connect,
    Initial,
    LobbyHost,
    Frontend,
    Play,
    Preset,
    Load,
}

impl StartupActionKind {
    pub fn name(self) -> &'static str {
        match self {
            StartupActionKind::Gtv => "gtv",
            StartupActionKind::Connect => "connect",
            StartupActionKind::Initial => "initial",
            StartupActionKind::LobbyHost => "lobby-host",
            StartupActionKind::Frontend => "frontend",
            StartupActionKind::Play => "play",
            StartupActionKind::Preset => "preset",
            StartupActionKind::Load => "load",
        }
    }
}

pub struct StartupApplication {
    pub plan: StartupPlan,
}

impl StartupApplication {
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let plan = Bootstrap::plan_from_args(args)?;
        validate_plan(&plan)?;
        Ok(Self { plan })
    }

    pub fn is_dedicated(&self) -> bool {
        // Dedicated implies no renderer UI; the CLI passes --dedicated.
        self.plan.renderer == "gl" && self.plan.map.as_deref() == Some("__dedicated__")
    }

    /// Build simulation options from this launch plan.
    pub fn simulation_options(&self) -> crate::simulation_runtime::SimulationOptions {
        crate::simulation_runtime::SimulationOptions {
            recipe: self.plan.product.clone().unwrap_or_default(),
            map: self.plan.map.clone().unwrap_or_default(),
            mode: "singleplayer".to_string(),
            skill: 1,
            seed: 0,
            max_clients: 1,
            dedicated: self.is_dedicated(),
        }
    }
}

pub fn plan_from_args_with_dedicated(args: &[String]) -> Result<(StartupPlan, bool), String> {
    let dedicated = args.iter().any(|a| a == "--dedicated");
    let filtered: Vec<String> = args
        .iter()
        .filter(|a| *a != "--dedicated")
        .cloned()
        .collect();
    let plan = Bootstrap::plan_from_args(&filtered)?;
    validate_plan(&plan)?;
    Ok((plan, dedicated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_names_and_options() {
        assert_eq!(StartupActionKind::Play.name(), "play");
        assert_eq!(StartupActionKind::LobbyHost.name(), "lobby-host");
        let app = StartupApplication::from_args(&[
            "--game".to_string(),
            "q1-classic-id1".to_string(),
            "--map".to_string(),
            "start".to_string(),
        ])
        .unwrap();
        let options = app.simulation_options();
        assert_eq!(options.recipe, "q1-classic-id1");
        assert_eq!(options.map, "start");
    }

    #[test]
    fn accepts_gl_and_cpu() {
        for renderer in ["gl", "cpu"] {
            let plan = StartupPlan {
                product: None,
                map: None,
                renderer: renderer.to_string(),
                content_root: None,
            };
            assert!(validate_plan(&plan).is_ok());
        }
    }

    #[test]
    fn rejects_unknown_renderer() {
        let plan = StartupPlan {
            product: None,
            map: None,
            renderer: "vulkan".to_string(),
            content_root: None,
        };
        assert!(validate_plan(&plan).is_err());
    }
}
