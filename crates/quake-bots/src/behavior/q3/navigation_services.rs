// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation host construction. Port of
//! `bots/behavior/q3/navigation-services.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::math::{Bounds, Vec3};
use quake_core::math::add3;

use crate::behavior::library::bsp_entities::AasBspEntities;
use crate::behavior::q3::game_host::SourceBotGame;
use crate::behavior::q3::library::BotLibrary;
use crate::behavior::q3::navigation::{
    BotMovementPrediction, PredictedMovement, ServerTrace, SourceBotNavigation,
    SourceBotNavigationHost,
};

/// Selected movement projections owned by the caller.
pub struct SelectedBotNavigation {
    pub runtime: Rc<RefCell<crate::navigation::runtime::NavigationRuntime<'static>>>,
    pub for_client:
        Rc<dyn Fn(i32) -> Rc<RefCell<crate::navigation::runtime::NavigationRuntime<'static>>>>,
    pub crouched_bounds: Bounds,
    pub predict_client_movement: Rc<dyn Fn(BotMovementPrediction) -> PredictedMovement>,
    pub travel_weapon:
        Rc<dyn Fn(i32, crate::behavior::q3::travel::controller::TravelWeaponMode) -> Option<i32>>,
}

struct Q3NavigationHost<G: SourceBotGame> {
    game: Rc<G>,
    library: Rc<BotLibrary>,
    predict: Rc<dyn Fn(BotMovementPrediction) -> PredictedMovement>,
}

impl<G: SourceBotGame> SourceBotNavigationHost for Q3NavigationHost<G> {
    fn time(&self) -> f64 {
        self.game.time_ms() / 1000.0
    }
    fn point_contents(&self, point: Vec3) -> i32 {
        self.game.point_contents(point, -1)
    }
    fn model_bounds(&self, model: i32) -> Option<Bounds> {
        for slot in 0..self.game.entity_count() {
            let entity = self.game.entity(slot);
            if entity.present && entity.inline_model == Some(model) {
                return Some(Bounds {
                    min: add3(entity.origin, entity.bounds.min),
                    max: add3(entity.origin, entity.bounds.max),
                });
            }
        }
        None
    }
    fn entity_model_index(&self, entity: i32) -> i32 {
        self.game.entity(entity as usize).state.modelindex
    }
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        hull: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> ServerTrace {
        // Hulls are staged: `SourceGameRuntime::trace` is
        // point-only (TS passes a box shape when non-null).
        let _ = hull;
        let result = self.game.trace(start, end, pass_entity, mask);
        ServerTrace {
            solidity: result.solidity,
            fraction: result.fraction,
            entity_num: result.entity_num,
            end: result.end,
        }
    }
    fn predict_client_movement(&self, query: BotMovementPrediction) -> PredictedMovement {
        (self.predict)(query)
    }
    fn move_states_sv_gravity(&self) -> Option<f32> {
        Some(
            self.library
                .variables
                .borrow_mut()
                .value("sv_gravity", "800"),
        )
    }
    fn move_state(&self, handle: i32) -> Option<crate::behavior::q3::movement_state::BotMoveState> {
        self.library.move_states.from_handle(handle)
    }
}

pub fn q3_bot_navigation<G: SourceBotGame>(
    game: Rc<G>,
    library: Rc<BotLibrary>,
    selected: SelectedBotNavigation,
    bsp_entities: AasBspEntities,
) -> SourceBotNavigation<'static, Q3NavigationHost<G>> {
    let host = Q3NavigationHost {
        game: game.clone(),
        library,
        predict: selected.predict_client_movement.clone(),
    };
    let base = selected.runtime.clone();
    let for_client = selected.for_client.clone();
    SourceBotNavigation::new(
        host,
        base,
        for_client,
        bsp_entities,
        selected.crouched_bounds,
    )
}

#[cfg(test)]
mod tests;
