// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot shared circular storage + frame history.
//! Port of `src/network/q3/snapshot-store.ts` (`sv_snapshot.c`
//! shared circular entity storage and per-client frame history).

use quake_contracts::math::Vec3;

use crate::q3_message::MessageWriter;
use crate::q3_state::{EntityState, PlayerState, Product};
use crate::q3_state_delta::{write_delta_entity, write_delta_player_state};

/// `ServerOpcode::Snapshot` in `q3/server-message.ts`.
pub const SERVER_OPCODE_SNAPSHOT: i32 = 7;

/// `q3RateMilliseconds` in `network/q3/server.ts`: snapshot interval for
/// the message size and rate ceiling.
pub fn q3_rate_milliseconds(message_size: i64, rate: i64, max_rate: i64) -> i64 {
    let message_size = message_size.min(1500);
    let rate = if max_rate != 0 { rate.min(max_rate.max(1000)) } else { rate };
    if rate == 0 {
        panic!("Source snapshot rate division by zero");
    }
    ((message_size + 48) * 1000) / rate
}

/// Circular entity storage.
pub struct Q3SnapshotEntities {
    length: usize,
    cells: Vec<Option<EntityState>>,
    pub next: usize,
}

impl Q3SnapshotEntities {
    pub fn new(length: usize) -> std::result::Result<Self, String> {
        if !(1..=131072).contains(&length) {
            return Err("Q3 snapshot entity storage outside 1..131072".to_string());
        }
        Ok(Q3SnapshotEntities {
            length,
            cells: vec![None; length],
            next: 0,
        })
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn append(&mut self, entity: &EntityState) -> std::result::Result<(), String> {
        let index = self.next % self.length;
        let cell = self.cells[index].get_or_insert_with(|| EntityState::zero(0));
        *cell = entity.clone();
        self.next += 1;
        if self.next >= 0x7fff_fffe {
            return Err("svs.nextSnapshotEntities wrapped".to_string());
        }
        Ok(())
    }

    pub fn read(&self, absolute: usize) -> EntityState {
        self.cells[absolute % self.length]
            .clone()
            .unwrap_or_else(|| EntityState::zero(0))
    }
}

/// One history frame.
#[derive(Clone, Debug)]
pub struct Q3ServerFrame {
    pub player_state: PlayerState,
    pub area_mask: Vec<u8>,
    pub first_entity: usize,
    pub num_entities: usize,
    pub message_size: usize,
    pub message_sent: usize,
    pub message_acked: usize,
}

/// Captured snapshot copy (`Snapshot` in `q3/server-message.ts`).
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub message_number: i32,
    pub server_time: i32,
    pub delta_number: i32,
    pub flags: i32,
    pub server_command_number: i32,
    pub parse_entities_number: i32,
    pub area_mask: Vec<u8>,
    pub player_state: PlayerState,
    /// Source append order (may repeat numbers).
    pub entities: Vec<EntityState>,
}

/// `copySnapshot` (`q3/snapshot-history.ts`): published state never
/// aliases the simulation, decoder, or another consumer. The derive
/// clone already deep-copies the mask, player state, and entities.
pub fn copy_snapshot(snapshot: &Snapshot) -> Snapshot {
    Snapshot {
        message_number: snapshot.message_number,
        server_time: snapshot.server_time,
        delta_number: snapshot.delta_number,
        flags: snapshot.flags,
        server_command_number: snapshot.server_command_number,
        parse_entities_number: snapshot.parse_entities_number,
        area_mask: snapshot.area_mask.clone(),
        player_state: snapshot.player_state.clone(),
        entities: snapshot.entities.clone(),
    }
}

/// Per-client frame history.
pub struct Q3ServerSnapshotHistory {
    entities: Q3SnapshotEntities,
    product: Product,
    baseline: Box<dyn Fn(i32) -> EntityState>,
    frames: Vec<Q3ServerFrame>,
}

impl Q3ServerSnapshotHistory {
    pub fn new(
        entities: Q3SnapshotEntities,
        product: Product,
        baseline: impl Fn(i32) -> EntityState + 'static,
    ) -> Self {
        let mut frames = Vec::new();
        for _ in 0..32 {
            frames.push(Q3ServerFrame {
                player_state: PlayerState::zero(product, 0, 0, 0),
                area_mask: Vec::new(),
                first_entity: 0,
                num_entities: 0,
                message_size: 0,
                message_sent: 0,
                message_acked: 0,
            });
        }
        Q3ServerSnapshotHistory {
            entities,
            product,
            baseline: Box::new(baseline),
            frames,
        }
    }

    pub fn frame(&self, sequence: usize) -> &Q3ServerFrame {
        &self.frames[sequence & 31]
    }

    fn frame_mut(&mut self, sequence: usize) -> &mut Q3ServerFrame {
        &mut self.frames[sequence & 31]
    }

    pub fn capture(
        &mut self,
        sequence: usize,
        player: &PlayerState,
        area_mask: &[u8],
        entities: &[EntityState],
    ) -> std::result::Result<(), String> {
        if area_mask.len() > 32 || entities.len() > 256 {
            return Err("Q3 snapshot exceeds source area/entity capacities".to_string());
        }
        let first_entity = self.entities.next;
        let mut num_entities = 0usize;
        for entity in entities {
            self.entities.append(entity)?;
            num_entities += 1;
        }
        let frame = self.frame_mut(sequence);
        frame.player_state = player.clone();
        frame.area_mask = area_mask.to_vec();
        frame.first_entity = first_entity;
        frame.num_entities = num_entities;
        Ok(())
    }

    pub fn delta(&self, sequence: usize, requested: usize, active: bool) -> i32 {
        if requested == 0 || !active || sequence - requested >= 29 {
            return -1;
        }
        let old = self.frame(requested);
        if (old.first_entity as i64) <= self.entities.next as i64 - self.entities.length() as i64 {
            return -1;
        }
        requested as i32
    }

    /// Reads the physical source ring at emission time.
    pub fn write(
        &mut self,
        writer: &mut MessageWriter,
        sequence: usize,
        requested: usize,
        active: bool,
        server_time: i32,
        flags: i32,
    ) -> std::result::Result<(), String> {
        let delta = self.delta(sequence, requested, active);
        let current = self.frame(sequence).clone();
        writer.write_byte(SERVER_OPCODE_SNAPSHOT)?;
        writer.write_long(server_time)?;
        writer.write_byte(if delta < 0 {
            0
        } else {
            (sequence - delta as usize) as i32
        })?;
        writer.write_byte(flags)?;
        writer.write_byte(current.area_mask.len() as i32)?;
        writer.write_data(&current.area_mask)?;
        let old_player = if delta < 0 {
            None
        } else {
            Some(self.frame(delta as usize).player_state.clone())
        };
        write_delta_player_state(writer, old_player.as_ref(), &current.player_state)?;
        let mut new_index = 0usize;
        let mut old_index = 0usize;
        let old = if delta < 0 {
            None
        } else {
            Some(self.frame(delta as usize).clone())
        };
        let old_count = old.as_ref().map(|frame| frame.num_entities).unwrap_or(0);
        while new_index < current.num_entities || (old.is_some() && old_index < old_count) {
            let next = if new_index < current.num_entities {
                Some(self.entities.read(current.first_entity + new_index))
            } else {
                None
            };
            let previous = if old.is_some() && old_index < old_count {
                let old_frame = old.as_ref().unwrap();
                Some(self.entities.read(old_frame.first_entity + old_index))
            } else {
                None
            };
            if next.is_some()
                && previous.is_some()
                && next.as_ref().unwrap().number == previous.as_ref().unwrap().number
            {
                write_delta_entity(writer, previous.as_ref(), next.as_ref(), false)?;
                new_index += 1;
                old_index += 1;
            } else if next.is_some()
                && (previous.is_none()
                    || next.as_ref().unwrap().number < previous.as_ref().unwrap().number)
            {
                let baseline = (self.baseline)(next.as_ref().unwrap().number);
                write_delta_entity(writer, Some(&baseline), next.as_ref(), true)?;
                new_index += 1;
            } else if previous.is_some() {
                write_delta_entity(writer, previous.as_ref(), None, true)?;
                old_index += 1;
            } else {
                return Err("Missing snapshot merge entity".to_string());
            }
        }
        writer.write_bits(1023, 10)?;
        Ok(())
    }

    pub fn copy(
        &self,
        sequence: usize,
        delta_number: usize,
        server_time: i32,
        flags: i32,
        server_command_number: i32,
    ) -> Snapshot {
        let frame = self.frame(sequence);
        Snapshot {
            message_number: sequence as i32,
            server_time,
            delta_number: delta_number as i32,
            flags,
            server_command_number,
            parse_entities_number: frame.first_entity as i32,
            area_mask: frame.area_mask.clone(),
            player_state: frame.player_state.clone(),
            entities: (0..frame.num_entities)
                .map(|index| self.entities.read(frame.first_entity + index))
                .collect(),
        }
    }
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn entity(number: i32, e_type: i32, x: f32) -> EntityState {
    let mut state = EntityState::zero(0);
    state.number = number;
    state.e_type = e_type;
    state.origin = vec3(x, 0.0, 0.0);
    state
}

fn player(command_time: i32) -> PlayerState {
    let mut state = PlayerState::zero(Product::Baseq3, 0, 0, 0);
    state.command_time = command_time;
    state.origin = vec3(command_time as f32, 0.0, 0.0);
    state
}

fn baseline_fn(number: i32) -> EntityState {
    let mut state = EntityState::zero(0);
    state.number = number;
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_milliseconds() {
        assert_eq!(q3_rate_milliseconds(952, 25000, 0), 40);
        assert_eq!(q3_rate_milliseconds(1500, 25000, 0), 61);
        assert_eq!(q3_rate_milliseconds(5000, 25000, 0), 61);
        assert_eq!(q3_rate_milliseconds(952, 1, 1000), 1_000_000);
        assert_eq!(q3_rate_milliseconds(952, 5000, 1000), 1000);
    }

    #[test]
    fn ring_append_and_read() {
        let mut ring = Q3SnapshotEntities::new(8).unwrap();
        ring.append(&entity(1, 5, 10.0)).unwrap();
        ring.append(&entity(2, 6, 20.0)).unwrap();
        assert_eq!(ring.next, 2);
        assert_eq!(ring.read(0).number, 1);
        assert_eq!(ring.read(0).e_type, 5);
        assert_eq!(ring.read(1).number, 2);
        assert_eq!(ring.read(2).number, 0);
    }

    fn oracle_history() -> Q3ServerSnapshotHistory {
        // Mirrors the oracle: two pre-appends into the shared ring.
        let mut ring = Q3SnapshotEntities::new(8).unwrap();
        ring.append(&entity(1, 5, 10.0)).unwrap();
        ring.append(&entity(2, 6, 20.0)).unwrap();
        let mut history = Q3ServerSnapshotHistory::new(ring, Product::Baseq3, baseline_fn);
        history
            .capture(
                1,
                &player(100),
                &[1, 2, 3],
                &[entity(1, 5, 10.0), entity(2, 6, 20.0)],
            )
            .unwrap();
        history
            .capture(
                2,
                &player(200),
                &[1, 2, 3],
                &[entity(1, 9, 11.0), entity(3, 7, 30.0)],
            )
            .unwrap();
        history
    }

    #[test]
    fn delta_write_matches_oracle() {
        let mut history = oracle_history();
        assert_eq!(history.delta(2, 1, true), 1);
        assert_eq!(history.delta(2, 0, true), -1);
        let mut writer = MessageWriter::new(2048);
        history.write(&mut writer, 2, 1, true, 9999, 3).unwrap();
        assert_eq!(
            hex_bytes(&writer.to_bytes()),
            "3fabe675b3d91bc9468eaf8602a48d01601a006c7d7a6d0c00ff0030ff4d02"
        );
        let mut full = MessageWriter::new(2048);
        history.write(&mut full, 2, 0, true, 9999, 3).unwrap();
        assert_eq!(
            hex_bytes(&full.to_bytes()),
            "3fabe655367b23d9c8f1d55080b431004c0380ad6f6d0c00ff0030ff4d02"
        );
    }

    #[test]
    fn copy_shape() {
        let mut history = oracle_history();
        let snapshot = history.copy(2, 1, 9999, 3, 44);
        assert_eq!(snapshot.message_number, 2);
        assert_eq!(snapshot.delta_number, 1);
        assert_eq!(snapshot.parse_entities_number, 4);
        assert_eq!(
            snapshot
                .entities
                .iter()
                .map(|e| e.number)
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(snapshot.player_state.command_time, 200);
        assert_eq!(snapshot.area_mask, vec![1, 2, 3]);
    }

    #[test]
    fn copy_snapshot_detaches() {
        let snapshot = {
            let history = oracle_history();
            history.copy(1, 0, 9999, 3, 44)
        };
        let copy = copy_snapshot(&snapshot);
        assert_eq!(copy.message_number, 1);
        assert_eq!(copy.area_mask, snapshot.area_mask);
        assert_eq!(copy.entities.len(), 2);
    }
}
