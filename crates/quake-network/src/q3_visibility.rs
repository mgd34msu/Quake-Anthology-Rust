// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot entity visibility (`SV_AddEntitiesVisibleFromPoint`).
//! Port of `src/network/q3/visibility.ts`.

use std::collections::HashSet;

use quake_contracts::math::Vec3;
use quake_core::math::dot3;

use crate::q3_state::{EntityState, PlayerState};

pub const FLAG_NO_CLIENT: i32 = 1;
pub const FLAG_CLIENT_MASK: i32 = 2;
pub const FLAG_BOT: i32 = 8;
pub const FLAG_BROADCAST: i32 = 32;
pub const FLAG_PORTAL: i32 = 64;
pub const FLAG_USE_CURRENT_ORIGIN: i32 = 128;
pub const FLAG_SINGLE_CLIENT: i32 = 256;
pub const FLAG_NO_SERVER_INFO: i32 = 512;
pub const FLAG_NOT_SINGLE_CLIENT: i32 = 2048;

/// Link-time collision world queries.
pub trait Q3VisibilityWorld {
    fn point_leafnum(&self, point: Vec3) -> usize;
    fn leaf_area(&self, leaf: usize) -> i32;
    fn leaf_cluster(&self, leaf: usize) -> i32;
    fn write_area_bits(&self, bytes: &mut [u8; 32], area: i32) -> i32;
    fn cluster_pvs(&self, cluster: i32) -> Box<dyn Fn(i32) -> bool>;
    fn areas_connected(&self, first: i32, second: i32) -> bool;
}

#[derive(Clone, Debug)]
pub struct VisibilityEntity {
    pub state: EntityState,
    pub linked: bool,
    pub flags: i32,
    pub single_client: i32,
}

#[derive(Clone, Debug)]
pub struct VisibilityLink {
    pub areanum: i32,
    pub areanum2: i32,
    pub clusters: Vec<i32>,
    pub last_cluster: i32,
}

/// Bindings supplied by the game (gameentity access + link records).
pub struct VisibilityBindings<'a> {
    pub collision: &'a (dyn Q3VisibilityWorld + 'a),
    pub entity_count: usize,
    pub dead: bool,
    pub entity: &'a (dyn Fn(i32) -> VisibilityEntity + 'a),
    pub link: &'a (dyn Fn(i32) -> Option<VisibilityLink> + 'a),
    pub print: &'a (dyn Fn(String) + 'a),
}

#[derive(Clone, Debug)]
pub struct VisibleEntities {
    pub area_mask: Vec<u8>,
    pub entities: Vec<EntityState>,
}

struct Selection<'a> {
    host: &'a VisibilityBindings<'a>,
    client_num: i32,
    selected: Vec<i32>,
    visited: HashSet<i32>,
    area_bits: [u8; 32],
    area_bytes: i32,
}

impl<'a> Selection<'a> {
    fn add(&mut self, number: i32) -> Result<(), String> {
        if !self.visited.insert(number) {
            return Ok(());
        }
        if self.selected.len() == 256 {
            return Ok(());
        }
        if !(0..1024).contains(&number) {
            return Err("Server snapshot entity outside source storage".to_string());
        }
        self.selected.push(number);
        Ok(())
    }

    fn visible_from(&mut self, origin: Vec3) -> Result<(), String> {
        if self.host.dead {
            return Ok(());
        }
        let collision = self.host.collision;
        let leaf = collision.point_leafnum(origin);
        let area = collision.leaf_area(leaf);
        self.area_bytes = collision.write_area_bits(&mut self.area_bits, area);
        let pvs = collision.cluster_pvs(collision.leaf_cluster(leaf));
        for number in 0..self.host.entity_count as i32 {
            let mut entity = (self.host.entity)(number);
            let state = entity.state.clone();
            let flags = entity.flags;
            if !entity.linked {
                continue;
            }
            if state.number != number {
                (self.host.print)("FIXING ENT->S.NUMBER!!!\n".to_string());
                entity.state.number = number;
            }
            if flags & FLAG_NO_CLIENT != 0 {
                continue;
            }
            if flags & FLAG_SINGLE_CLIENT != 0 && entity.single_client != self.client_num {
                continue;
            }
            if flags & FLAG_NOT_SINGLE_CLIENT != 0 && entity.single_client == self.client_num {
                continue;
            }
            if flags & FLAG_CLIENT_MASK != 0 {
                if self.client_num >= 32 {
                    return Err("drop: SVF_CLIENTMASK: cientNum > 32\n".to_string());
                }
                if (!entity.single_client) & (1 << self.client_num) != 0 {
                    continue;
                }
            }
            if self.visited.contains(&number) {
                continue;
            }
            if flags & FLAG_BROADCAST != 0 {
                self.add(number)?;
                continue;
            }
            let Some(link) = (self.host.link)(number) else {
                continue;
            };
            if !collision.areas_connected(area, link.areanum)
                && !collision.areas_connected(area, link.areanum2)
            {
                continue;
            }
            if link.clusters.is_empty() {
                continue;
            }
            let mut cluster = 0i32;
            let mut index = 0usize;
            while index < link.clusters.len() {
                cluster = link.clusters[index];
                if pvs(cluster) {
                    break;
                }
                index += 1;
            }
            if index == link.clusters.len() {
                if link.last_cluster == 0 {
                    continue;
                }
                while cluster <= link.last_cluster {
                    if pvs(cluster) {
                        break;
                    }
                    cluster += 1;
                }
                // Original source compares equality here, including overflow-cluster behavior.
                if cluster == link.last_cluster {
                    continue;
                }
            }
            self.add(number)?;
            if flags & FLAG_PORTAL != 0 {
                if state.generic1 != 0 {
                    let delta = Vec3 {
                        x: state.origin.x - origin.x,
                        y: state.origin.y - origin.y,
                        z: state.origin.z - origin.z,
                    };
                    let scaled = state.generic1 as f32;
                    let distance = scaled * scaled;
                    if dot3(delta, delta) > distance {
                        continue;
                    }
                }
                self.visible_from(state.origin2)?;
            }
        }
        Ok(())
    }
}

/// Filters snapshot entities visible from the player eye point.
pub fn select_q3_snapshot_entities(
    player: &PlayerState,
    host: &VisibilityBindings,
) -> Result<VisibleEntities, String> {
    if !(0..1024).contains(&player.client_num) {
        return Err("drop: SV_SvEntityForGentity: bad gEnt".to_string());
    }
    let mut selection = Selection {
        host,
        client_num: player.client_num,
        selected: Vec::new(),
        visited: HashSet::new(),
        area_bits: [0; 32],
        area_bytes: 0,
    };
    selection.visited.insert(player.client_num);
    let origin = Vec3 {
        x: player.origin.x,
        y: player.origin.y,
        z: player.origin.z + player.viewheight as f32,
    };
    selection.visible_from(origin)?;
    selection.selected.sort();
    if !(0..=32).contains(&selection.area_bytes) {
        return Err("Source area bits exceed 32 bytes".to_string());
    }
    for byte in selection.area_bits.iter_mut() {
        *byte ^= 255;
    }
    let mut entities = Vec::new();
    for number in &selection.selected {
        entities.push((host.entity)(*number).state);
    }
    Ok(VisibleEntities {
        area_mask: selection.area_bits[..selection.area_bytes as usize].to_vec(),
        entities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeWorld {
        visible: Vec<i32>,
    }

    impl Q3VisibilityWorld for FakeWorld {
        fn point_leafnum(&self, _point: Vec3) -> usize {
            7
        }

        fn leaf_area(&self, _leaf: usize) -> i32 {
            5
        }

        fn leaf_cluster(&self, _leaf: usize) -> i32 {
            12
        }

        fn write_area_bits(&self, bytes: &mut [u8; 32], area: i32) -> i32 {
            bytes[0] = (area & 0xff) as u8;
            bytes[1] = ((area >> 8) & 0xff) as u8;
            2
        }

        fn cluster_pvs(&self, _cluster: i32) -> Box<dyn Fn(i32) -> bool> {
            let visible = self.visible.clone();
            Box::new(move |cluster| visible.contains(&cluster))
        }

        fn areas_connected(&self, first: i32, second: i32) -> bool {
            first == second || (first == 5 && second == 6)
        }
    }

    fn ent(number: i32) -> EntityState {
        let mut state = EntityState::zero(0);
        state.number = number;
        state
    }

    fn link(areanum: i32, clusters: Vec<i32>, last_cluster: i32) -> VisibilityLink {
        VisibilityLink {
            areanum,
            areanum2: 99,
            clusters,
            last_cluster,
        }
    }

    #[test]
    fn oracle_selection() {
        // Mirrors the TS oracle fixture.
        let world = FakeWorld {
            visible: vec![10, 13, 14, 20],
        };
        let mut by_number: std::collections::HashMap<i32, VisibilityEntity> =
            std::collections::HashMap::new();
        let mut add = |number: i32, flags: i32, single_client: i32| {
            by_number.insert(
                number,
                VisibilityEntity {
                    state: ent(number),
                    linked: true,
                    flags,
                    single_client,
                },
            );
        };
        add(0, 0, 0);
        add(1, 0, 0);
        add(2, FLAG_BROADCAST, 0);
        add(3, FLAG_NO_CLIENT, 0);
        add(4, FLAG_SINGLE_CLIENT, 9);
        add(5, FLAG_SINGLE_CLIENT, 0);
        add(6, FLAG_CLIENT_MASK, 1);
        add(7, FLAG_CLIENT_MASK, 0);
        add(8, 0, 0);
        add(9, 0, 0);
        add(10, 0, 0);
        add(11, FLAG_PORTAL, 0);
        add(12, FLAG_PORTAL, 0);
        let origins: [(i32, Vec3); 13] = [
            (
                0,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                1,
                Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                2,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                3,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                4,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                5,
                Vec3 {
                    x: 2.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                6,
                Vec3 {
                    x: 3.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                7,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                8,
                Vec3 {
                    x: 4.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                9,
                Vec3 {
                    x: 5.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                10,
                Vec3 {
                    x: 6.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                11,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            (
                12,
                Vec3 {
                    x: 100.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
        ];
        for (number, origin) in origins {
            by_number.get_mut(&number).unwrap().state.origin = origin;
        }
        by_number.get_mut(&11).unwrap().state.origin2 = Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        by_number.get_mut(&11).unwrap().state.generic1 = 10;
        by_number.get_mut(&12).unwrap().state.origin2 = Vec3 {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        };
        by_number.get_mut(&12).unwrap().state.generic1 = 10;
        let links: [(i32, VisibilityLink); 9] = [
            (1, link(5, vec![10], 0)),
            (5, link(6, vec![13], 0)),
            (6, link(5, vec![14], 0)),
            (8, link(5, vec![30], 30)),
            (9, link(5, vec![15], 22)),
            (10, link(42, vec![13], 0)),
            (11, link(5, vec![10], 0)),
            (12, link(5, vec![10], 0)),
            (2, link(5, vec![10], 0)),
        ];
        let link_map: std::collections::HashMap<i32, VisibilityLink> = links.into_iter().collect();
        let bindings = VisibilityBindings {
            collision: &world,
            entity_count: 13,
            dead: false,
            entity: &|number| by_number.get(&number).unwrap().clone(),
            link: &|number| link_map.get(&number).cloned(),
            print: &|_text| {},
        };
        let player = PlayerState::zero(crate::q3_state::Product::Baseq3, 0, 0, 0);
        let result = select_q3_snapshot_entities(&player, &bindings).unwrap();
        assert_eq!(
            result.entities.iter().map(|e| e.number).collect::<Vec<_>>(),
            vec![1, 2, 5, 6, 8, 9, 11, 12]
        );
        assert_eq!(result.area_mask, vec![250, 255]);
    }
}
