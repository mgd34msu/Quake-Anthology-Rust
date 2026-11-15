// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 state storage (`entityState_t` / `playerState_t` wire records).
//! Port of `src/network/q3/state/entity.ts`, `player.ts`,
//! `trajectory.ts`, `product.ts`.

use quake_contracts::math::Vec3;

pub const ENTITYNUM_NONE: i32 = 1023;

/// Wire product tag (delta cannot cross products).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Baseq3,
    Missionpack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trajectory {
    pub temp_type: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

impl Trajectory {
    pub fn zero(temp_type: i32) -> Self {
        Trajectory {
            temp_type,
            time: 0,
            duration: 0,
            base: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            delta: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        }
    }
}

/// `entityState_t` wire fields.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityState {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub pos: Trajectory,
    pub apos: Trajectory,
    pub time: i32,
    pub time2: i32,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub ground_entity_num: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub client_num: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parm: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub generic1: i32,
}

impl EntityState {
    pub fn zero(temp_type: i32) -> Self {
        EntityState {
            number: 0,
            e_type: 0,
            e_flags: 0,
            pos: Trajectory::zero(temp_type),
            apos: Trajectory::zero(temp_type),
            time: 0,
            time2: 0,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            origin2: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            angles2: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            other_entity_num: 0,
            other_entity_num2: 0,
            ground_entity_num: 0,
            constant_light: 0,
            loop_sound: 0,
            modelindex: 0,
            modelindex2: 0,
            client_num: 0,
            frame: 0,
            solid: 0,
            event: 0,
            event_parm: 0,
            powerups: 0,
            weapon: 0,
            legs_anim: 0,
            torso_anim: 0,
            generic1: 0,
        }
    }

    /// `EntityStateRecord.copyFrom`: field-by-field copy.
    pub fn copy_from(&mut self, source: &EntityState) {
        self.number = source.number;
        self.e_type = source.e_type;
        self.e_flags = source.e_flags;
        self.pos = source.pos;
        self.apos = source.apos;
        self.time = source.time;
        self.time2 = source.time2;
        self.origin = source.origin;
        self.origin2 = source.origin2;
        self.angles = source.angles;
        self.angles2 = source.angles2;
        self.other_entity_num = source.other_entity_num;
        self.other_entity_num2 = source.other_entity_num2;
        self.ground_entity_num = source.ground_entity_num;
        self.constant_light = source.constant_light;
        self.loop_sound = source.loop_sound;
        self.modelindex = source.modelindex;
        self.modelindex2 = source.modelindex2;
        self.client_num = source.client_num;
        self.frame = source.frame;
        self.solid = source.solid;
        self.event = source.event;
        self.event_parm = source.event_parm;
        self.powerups = source.powerups;
        self.weapon = source.weapon;
        self.legs_anim = source.legs_anim;
        self.torso_anim = source.torso_anim;
        self.generic1 = source.generic1;
    }

    /// `EntityState.copy`: detached copy.
    pub fn copy(&self) -> EntityState {
        let mut out = EntityState::zero(self.pos.temp_type);
        out.copy_from(self);
        out
    }
}

/// `copyEntityStateFields` in `network/q3/state/entity.ts`.
pub fn copy_entity_state_fields(target: &mut EntityState, source: &EntityState) {
    target.copy_from(source);
}

/// 16-slot integer window (stats, persistant, ammo, powerups).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSlots {
    pub values: [i32; 16],
}

impl PlayerSlots {
    pub fn zero() -> Self {
        PlayerSlots { values: [0; 16] }
    }

    pub fn get(&self, index: usize) -> i32 {
        self.values[index]
    }

    pub fn set(&mut self, index: usize, value: i32) {
        self.values[index] = value;
    }
}

/// Two-slot integer window (events, eventParms).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSmallSlots {
    pub values: [i32; 2],
}

impl PlayerSmallSlots {
    pub fn zero() -> Self {
        PlayerSmallSlots { values: [0; 2] }
    }

    pub fn get(&self, index: usize) -> i32 {
        self.values[index]
    }

    pub fn set(&mut self, index: usize, value: i32) {
        self.values[index] = value;
    }
}

/// `playerState_t` wire fields.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub command_time: i32,
    pub pm_type: i32,
    pub bob_cycle: i32,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub weapon_time: i32,
    pub gravity: i32,
    pub speed: i32,
    pub delta_angles: Vec3,
    pub ground_entity_num: i32,
    pub legs_timer: i32,
    pub legs_anim: i32,
    pub torso_timer: i32,
    pub torso_anim: i32,
    pub movement_dir: i32,
    pub grapple_point: Vec3,
    pub e_flags: i32,
    pub event_sequence: i32,
    pub events: PlayerSmallSlots,
    pub event_parms: PlayerSmallSlots,
    pub external_event: i32,
    pub external_event_parm: i32,
    pub external_event_time: i32,
    pub client_num: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub viewangles: Vec3,
    pub viewheight: i32,
    pub damage_event: i32,
    pub damage_yaw: i32,
    pub damage_pitch: i32,
    pub damage_count: i32,
    pub stats: PlayerSlots,
    pub persistant: PlayerSlots,
    pub powerups: PlayerSlots,
    pub ammo: PlayerSlots,
    pub generic1: i32,
    pub loop_sound: i32,
    pub jumppad_ent: i32,
    pub ping: i32,
    pub pmove_framecount: i32,
    pub jumppad_frame: i32,
    pub entity_event_sequence: i32,
    pub product: Product,
}

fn zero3() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

impl PlayerState {
    pub fn zero(product: Product, pm_type: i32, weapon: i32, weapon_state: i32) -> Self {
        PlayerState {
            command_time: 0,
            pm_type,
            bob_cycle: 0,
            pm_flags: 0,
            pm_time: 0,
            origin: zero3(),
            velocity: zero3(),
            weapon_time: 0,
            gravity: 0,
            speed: 0,
            delta_angles: zero3(),
            ground_entity_num: 0,
            legs_timer: 0,
            legs_anim: 0,
            torso_timer: 0,
            torso_anim: 0,
            movement_dir: 0,
            grapple_point: zero3(),
            e_flags: 0,
            event_sequence: 0,
            events: PlayerSmallSlots::zero(),
            event_parms: PlayerSmallSlots::zero(),
            external_event: 0,
            external_event_parm: 0,
            external_event_time: 0,
            client_num: 0,
            weapon,
            weapon_state,
            viewangles: zero3(),
            viewheight: 0,
            damage_event: 0,
            damage_yaw: 0,
            damage_pitch: 0,
            damage_count: 0,
            stats: PlayerSlots::zero(),
            persistant: PlayerSlots::zero(),
            powerups: PlayerSlots::zero(),
            ammo: PlayerSlots::zero(),
            generic1: 0,
            loop_sound: 0,
            jumppad_ent: 0,
            ping: 0,
            pmove_framecount: 0,
            jumppad_frame: 0,
            entity_event_sequence: 0,
            product,
        }
    }
}

/// `copyBotPlayerState` in `src/bots/behavior/q3/ai-state.ts`: copy the
/// source state into the destination, requiring equal products. The
/// field struct copies all fields; the data-view binding of the source
/// has no equivalent here.
pub fn copy_bot_player_state(destination: &mut PlayerState, source: &PlayerState) -> Result<(), String> {
    if destination.product != source.product {
        return Err("Bot player-state product differs from its client state".to_string());
    }
    *destination = source.clone();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_all_fields_detached() {
        let mut source = EntityState::zero(3);
        source.number = 7;
        source.e_type = 4;
        source.pos.time = 99;
        source.origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        source.generic1 = 42;
        let mut target = EntityState::zero(0);
        copy_entity_state_fields(&mut target, &source);
        assert_eq!(target, source);
        let detached = source.copy();
        assert_eq!(detached, source);
        source.origin.x = 9.0;
        assert_eq!(detached.origin.x, 1.0);
    }

    #[test]
    fn bot_player_state_copy() {
        let mut source = PlayerState::zero(Product::Missionpack, 0, 0, 0);
        source.ping = 77;
        let mut target = PlayerState::zero(Product::Missionpack, 0, 0, 0);
        copy_bot_player_state(&mut target, &source).unwrap();
        assert_eq!(target, source);
        let mut other = PlayerState::zero(Product::Baseq3, 0, 0, 0);
        assert!(copy_bot_player_state(&mut other, &source).is_err());
    }
}
