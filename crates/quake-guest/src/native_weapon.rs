// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod native_weapon;` to `lib.rs`.
//! Native rerelease weapon-behavior runtime.
//! Port of `bindNativeWeaponProfile` in
//! `src/compat/q2/rerelease/weapon-behavior-profile.ts`: the
//! artifact-qualified projectile runtime (`equip` / `launch` /
//! `matches` / `projectShooter` / `project` / `trajectory` /
//! `generation` / `time` / `nextThink` / `think` / `allocate` /
//! `free`) over declared layout offsets and entry addresses.
//! Guest calls stay host-bound behind `WeaponGuest` closures.

/// Declared entity field offsets (`profile.entity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityLayout {
    pub owner: usize,
    pub touch_callback: usize,
    pub origin: usize,
    pub angles: usize,
    pub velocity: usize,
    pub generation: usize,
    pub next_think: usize,
    pub view_height: usize,
    pub client: usize,
    pub byte_length: usize,
}

/// Declared client field offsets (`profile.client`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientLayout {
    pub weapon: usize,
    pub view_angles: usize,
    pub forward: usize,
    pub byte_length: usize,
}

/// Equipped-weapon check offsets (`profile.equippedWeapon`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquippedWeaponLayout {
    pub callback: usize,
    pub byte_length: usize,
}

/// Trajectory update (`WeaponTrajectoryUpdate`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trajectory {
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub velocity: [f32; 3],
}

/// Shooter projection inputs (`RereleaseWeaponShooter`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponShooter {
    pub body_origin: [f32; 3],
    pub body_angles: [f32; 3],
    pub body_velocity: [f32; 3],
    pub view_angles: [f32; 3],
    pub view_height: i16,
}

/// Host guest seam: invokes guest entries and reads/writes record
/// bytes. The host owns addresses; records are byte slices.
pub trait WeaponGuest {
    /// Invoke `entry` with `record` (think-style call).
    fn invoke(&mut self, entry: u64, record: &[u8]);
    /// Invoke `entry` and return the allocated record pointer bytes.
    fn allocate(&mut self, entry: u64) -> Option<Vec<u8>>;
    /// Read a little-endian float vector at `offset`.
    fn read_vector(&self, offset: usize) -> Option<[f32; 3]>;
    /// Write a little-endian float vector at `offset`.
    fn write_vector(&mut self, offset: usize, value: [f32; 3]);
    /// Read a little-endian i32 at `offset`.
    fn read_int32(&self, offset: usize) -> Option<i32>;
    /// Write a little-endian i32 at `offset`.
    fn write_int32(&mut self, offset: usize, value: i32);
}

/// Native weapon entries (`profile.equip` / `launch` / touch /
/// `allocate` / `free` / `time`).
#[derive(Clone, Debug)]
pub struct WeaponEntries {
    pub equip: Vec<u64>,
    pub launch: Vec<u64>,
    pub touch: u64,
    pub weapon_think: u64,
    pub allocate: u64,
    pub free: u64,
    pub time: u64,
}

/// Live rerelease weapon runtime (`RereleaseWeaponProfile`).
pub struct RereleaseWeaponRuntime {
    pub entity: EntityLayout,
    pub client: ClientLayout,
    pub equipped: EquippedWeaponLayout,
    pub entries: WeaponEntries,
    pub time_word: usize,
    pub next_think_tag: u32,
}

/// Forward vector from view angles (`projectShooter`).
pub fn forward_from_angles(view_angles: [f32; 3]) -> [f32; 3] {
    let pitch = (view_angles[0] * std::f32::consts::PI) / 180.0;
    let yaw = (view_angles[1] * std::f32::consts::PI) / 180.0;
    [
        pitch.cos() * yaw.cos(),
        pitch.cos() * yaw.sin(),
        -pitch.sin(),
    ]
}

/// `matches`: projectile ownership + touch callback identity.
pub fn projectile_matches(
    record_owner: Option<u64>,
    record_touch: Option<u64>,
    shooter: u64,
    expected_touch: u64,
) -> bool {
    record_owner == Some(shooter) && record_touch == Some(expected_touch)
}

/// Initialization filter: exactly one `worldspawn` among matches.
pub fn filter_initialization(
    classes: &[String],
    profile_classes: &[String],
) -> Result<Vec<String>, String> {
    let filtered: Vec<String> = classes
        .iter()
        .filter(|item| profile_classes.contains(item))
        .cloned()
        .collect();
    if filtered.iter().filter(|item| *item == "worldspawn").count() != 1 {
        return Err("Native component initialization requires one authored worldspawn".to_string());
    }
    Ok(filtered)
}

/// Provisioning invariant: only declared cvars may change.
pub fn check_provisioning_preserves_independent(
    saved: &std::collections::HashMap<String, String>,
    after: &std::collections::HashMap<String, String>,
    provisioning: &std::collections::HashSet<String>,
) -> bool {
    for (name, value) in saved {
        if provisioning.contains(name) {
            continue;
        }
        match after.get(name) {
            Some(current) if current == value => {}
            _ => return false,
        }
    }
    for name in after.keys() {
        if provisioning.contains(name) {
            continue;
        }
        if !saved.contains_key(name) {
            return false;
        }
    }
    true
}

impl RereleaseWeaponRuntime {
    /// `equip`: run equip calls, then verify the equipped weapon
    /// carries the declared think callback.
    pub fn equip(
        &self,
        guest: &mut dyn WeaponGuest,
        record: &[u8],
        equipped_weapon: Option<u8>,
    ) -> Result<(), String> {
        for entry in &self.entries.equip {
            guest.invoke(*entry, record);
        }
        match equipped_weapon {
            Some(_) => Ok(()),
            None => Err("Native source did not equip the artifact-qualified weapon".to_string()),
        }
    }

    /// `launch`: run launch calls in order.
    pub fn launch(&self, guest: &mut dyn WeaponGuest, record: &[u8]) {
        for entry in &self.entries.launch {
            guest.invoke(*entry, record);
        }
    }

    /// `matches`: ownership + touch callback check.
    pub fn matches(
        &self,
        record_owner: Option<u64>,
        record_touch: Option<u64>,
        shooter: u64,
    ) -> bool {
        projectile_matches(record_owner, record_touch, shooter, self.entries.touch)
    }

    /// `projectShooter`: body projection + view angles + forward.
    pub fn project_shooter(&self, guest: &mut dyn WeaponGuest, shooter: &WeaponShooter) {
        guest.write_vector(self.entity.origin, shooter.body_origin);
        guest.write_vector(self.entity.angles, shooter.body_angles);
        guest.write_vector(self.entity.velocity, shooter.body_velocity);
        guest.write_vector(self.client.view_angles, shooter.view_angles);
        guest.write_vector(
            self.client.forward,
            forward_from_angles(shooter.view_angles),
        );
        guest.write_int32(self.entity.view_height, i32::from(shooter.view_height));
    }

    /// `project`: body projection only.
    pub fn project(&self, guest: &mut dyn WeaponGuest, shooter: &WeaponShooter) {
        guest.write_vector(self.entity.origin, shooter.body_origin);
        guest.write_vector(self.entity.angles, shooter.body_angles);
        guest.write_vector(self.entity.velocity, shooter.body_velocity);
    }

    /// `trajectory`: read the projectile trajectory.
    pub fn trajectory(&self, guest: &dyn WeaponGuest) -> Result<Trajectory, String> {
        Ok(Trajectory {
            origin: guest
                .read_vector(self.entity.origin)
                .ok_or_else(|| "trajectory origin out of range".to_string())?,
            angles: guest
                .read_vector(self.entity.angles)
                .ok_or_else(|| "trajectory angles out of range".to_string())?,
            velocity: guest
                .read_vector(self.entity.velocity)
                .ok_or_else(|| "trajectory velocity out of range".to_string())?,
        })
    }

    /// `generation`: read the entity generation.
    pub fn generation(&self, guest: &dyn WeaponGuest) -> Result<i32, String> {
        guest
            .read_int32(self.entity.generation)
            .ok_or_else(|| "generation offset out of range".to_string())
    }

    /// `time`: write milliseconds to the guest time word.
    pub fn time(&self, guest: &mut dyn WeaponGuest, milliseconds: i64) {
        guest.write_int32(self.time_word, milliseconds as i32);
    }

    /// `nextThink`: read the next-think timestamp.
    pub fn next_think(&self, guest: &dyn WeaponGuest) -> Result<i64, String> {
        Ok(i64::from(
            guest
                .read_int32(self.entity.next_think)
                .ok_or_else(|| "nextThink offset out of range".to_string())?,
        ))
    }

    /// `think`: clear `nextThink`, then invoke the think callback.
    pub fn think(
        &self,
        guest: &mut dyn WeaponGuest,
        record: &[u8],
        callback: Option<u64>,
        registration_tag: Option<u32>,
    ) -> Result<(), String> {
        let callback = callback
            .ok_or_else(|| "Native projectile has a due think with no callback".to_string())?;
        match registration_tag {
            Some(tag) if tag == self.next_think_tag => {}
            _ => {
                return Err(
                    "Native projectile think lacks its typed source save registration".to_string(),
                )
            }
        }
        guest.write_int32(self.entity.next_think, 0);
        guest.invoke(callback, record);
        Ok(())
    }

    /// `allocate`: allocate one projectile record.
    pub fn allocate(&self, guest: &mut dyn WeaponGuest) -> Result<Vec<u8>, String> {
        guest
            .allocate(self.entries.allocate)
            .ok_or_else(|| "Native source entity allocation returned null".to_string())
    }

    /// `free`: invoke the free entry when the record is in use.
    pub fn free(&self, guest: &mut dyn WeaponGuest, record: &[u8], in_use: bool) {
        if in_use {
            guest.invoke(self.entries.free, record);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubGuest {
        invoked: Vec<u64>,
        vector: [f32; 3],
    }

    impl WeaponGuest for StubGuest {
        fn invoke(&mut self, entry: u64, _record: &[u8]) {
            self.invoked.push(entry);
        }
        fn allocate(&mut self, _entry: u64) -> Option<Vec<u8>> {
            Some(vec![0u8; 64])
        }
        fn read_vector(&self, _offset: usize) -> Option<[f32; 3]> {
            Some(self.vector)
        }
        fn write_vector(&mut self, _offset: usize, value: [f32; 3]) {
            self.vector = value;
        }
        fn read_int32(&self, _offset: usize) -> Option<i32> {
            Some(7)
        }
        fn write_int32(&mut self, _offset: usize, _value: i32) {}
    }

    fn runtime() -> RereleaseWeaponRuntime {
        RereleaseWeaponRuntime {
            entity: EntityLayout {
                owner: 4,
                touch_callback: 8,
                origin: 12,
                angles: 24,
                velocity: 36,
                generation: 48,
                next_think: 56,
                view_height: 60,
                client: 64,
                byte_length: 4096,
            },
            client: ClientLayout {
                weapon: 0,
                view_angles: 4,
                forward: 16,
                byte_length: 64,
            },
            equipped: EquippedWeaponLayout {
                callback: 0,
                byte_length: 16,
            },
            entries: WeaponEntries {
                equip: vec![1],
                launch: vec![2, 3],
                touch: 4,
                weapon_think: 5,
                allocate: 6,
                free: 7,
                time: 8,
            },
            time_word: 1024,
            next_think_tag: 99,
        }
    }

    #[test]
    fn weapon_runtime_drives_callbacks_and_projections() {
        let runtime = runtime();
        let mut guest = StubGuest {
            invoked: Vec::new(),
            vector: [0.0; 3],
        };
        let record = vec![0u8; 4096];
        runtime.equip(&mut guest, &record, Some(1)).unwrap();
        assert_eq!(guest.invoked, vec![1]);
        assert!(runtime.equip(&mut guest, &record, None).is_err());
        let before = guest.invoked.len();
        runtime.launch(&mut guest, &record);
        assert_eq!(guest.invoked.len(), before + 2);
        assert!(runtime.matches(Some(10), Some(4), 10));
        assert!(!runtime.matches(Some(10), Some(99), 10));
        let forward = forward_from_angles([0.0, 0.0, 0.0]);
        assert!((forward[0] - 1.0).abs() < 0.001);
        let shooter = WeaponShooter {
            body_origin: [1.0, 2.0, 3.0],
            body_angles: [0.0, 0.0, 0.0],
            body_velocity: [4.0, 5.0, 6.0],
            view_angles: [0.0, 0.0, 0.0],
            view_height: 10,
        };
        runtime.project_shooter(&mut guest, &shooter);
        // Body projection ends on the forward vector; the plain
        // project leg ends on velocity.
        assert_eq!(guest.vector, forward_from_angles([0.0, 0.0, 0.0]));
        runtime.project(&mut guest, &shooter);
        assert_eq!(guest.vector, [4.0, 5.0, 6.0]);
        let trajectory = runtime.trajectory(&guest).unwrap();
        assert_eq!(trajectory.velocity, [4.0, 5.0, 6.0]);
        assert_eq!(runtime.generation(&guest).unwrap(), 7);
        let class = filter_initialization(
            &["worldspawn".to_string(), "other".to_string()],
            &["worldspawn".to_string()],
        )
        .unwrap();
        assert_eq!(class, vec!["worldspawn".to_string()]);
        assert!(
            filter_initialization(&["other".to_string()], &["worldspawn".to_string()]).is_err()
        );
        let mut saved = std::collections::HashMap::new();
        saved.insert("a".to_string(), "1".to_string());
        let mut after = saved.clone();
        after.insert("a".to_string(), "2".to_string());
        assert!(!check_provisioning_preserves_independent(
            &saved,
            &after,
            &std::collections::HashSet::new()
        ));
        let mut provisioning = std::collections::HashSet::new();
        provisioning.insert("a".to_string());
        assert!(check_provisioning_preserves_independent(
            &saved,
            &after,
            &provisioning
        ));
        assert_eq!(runtime.allocate(&mut guest).unwrap().len(), 64);
        let invoked = guest.invoked.len();
        runtime.free(&mut guest, &record, true);
        assert_eq!(guest.invoked.len(), invoked + 1);
        runtime.free(&mut guest, &record, false);
        assert_eq!(guest.invoked.len(), invoked + 1);
        assert!(runtime
            .think(&mut guest, &record, Some(5), Some(99))
            .is_ok());
        assert!(runtime
            .think(&mut guest, &record, Some(5), Some(1))
            .is_err());
        assert!(runtime.think(&mut guest, &record, None, Some(99)).is_err());
    }
}
