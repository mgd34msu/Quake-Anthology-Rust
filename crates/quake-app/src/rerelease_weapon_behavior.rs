// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease weapon behavior state cleanup.
//! Port of `retireRereleaseWeaponActor` from
//! `src/app/bootstrap/simulation/rerelease-weapon-behavior.ts`.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, OwnedActor};

/// Weapon behavior binding kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RereleaseBindingKind {
    Client,
    Target,
    Projectile,
}

/// Weapon behavior binding state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RereleaseWeaponBinding {
    pub actor: OwnedActor,
    pub kind: RereleaseBindingKind,
    pub generation: i64,
}

/// Rerelease weapon behavior maps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseWeaponState {
    pub slots: HashMap<ActorId, i64>,
    pub bindings: HashMap<i64, RereleaseWeaponBinding>,
    pub retired: HashMap<ActorId, crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate>,
}

/// `retireRereleaseWeaponActor`.
pub fn retire_rerelease_weapon_actor(
    actor: &ActorId,
    state: &mut RereleaseWeaponState,
    dispose: impl FnOnce(i64, &RereleaseWeaponBinding),
) {
    state.retired.remove(actor);
    let Some(slot) = state.slots.get(actor).copied() else {
        return;
    };
    let Some(binding) = state.bindings.get(&slot) else {
        return;
    };
    if *binding.actor.id() != *actor {
        return;
    }
    let binding = binding.clone();
    state.slots.remove(actor);
    state.bindings.remove(&slot);
    dispose(slot, &binding);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rerelease_weapon_checkpoint::WeaponTrajectoryUpdate;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn removes_retired_and_binding_before_dispose() {
        let owner = create_identity_owner("retire-test");
        let actor = owner.actor(1, 0);
        let owned = owner.owned_actor(actor.clone(), "q2".to_string());
        let trajectory = WeaponTrajectoryUpdate {
            origin: (0.0, 0.0, 0.0),
            angles: (0.0, 0.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
        };
        let mut state = RereleaseWeaponState {
            slots: HashMap::from([(actor.clone(), 7)]),
            bindings: HashMap::from([(
                7,
                RereleaseWeaponBinding {
                    actor: owned,
                    kind: RereleaseBindingKind::Client,
                    generation: 3,
                },
            )]),
            retired: HashMap::from([(actor.clone(), trajectory)]),
        };
        let mut disposed = None;
        let empty_before_dispose = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let recorded = empty_before_dispose.clone();
        retire_rerelease_weapon_actor(&actor, &mut state, |slot, binding| {
            disposed = Some((slot, binding.generation));
            recorded.borrow_mut().push(true);
        });
        assert_eq!(empty_before_dispose.borrow().len(), 1);
        assert!(state.retired.is_empty());
        assert!(!state.slots.contains_key(&actor));
        assert!(!state.bindings.contains_key(&7));
        assert_eq!(disposed, Some((7, 3)));
    }

    #[test]
    fn mismatched_binding_is_kept() {
        let owner = create_identity_owner("retire-test-2");
        let actor = owner.actor(1, 0);
        let other = owner.owned_actor(owner.actor(2, 0), "q2".to_string());
        let mut state = RereleaseWeaponState {
            slots: HashMap::from([(actor.clone(), 4)]),
            bindings: HashMap::from([(
                4,
                RereleaseWeaponBinding {
                    actor: other,
                    kind: RereleaseBindingKind::Target,
                    generation: 1,
                },
            )]),
            retired: HashMap::new(),
        };
        retire_rerelease_weapon_actor(&actor, &mut state, |_, _| panic!("must not dispose"));
        assert!(state.slots.contains_key(&actor));
        assert!(state.bindings.contains_key(&4));
    }
}
