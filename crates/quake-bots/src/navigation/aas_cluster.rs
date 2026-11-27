// SPDX-License-Identifier: GPL-2.0-or-later
//! Source clustering and portal discovery from id Software
//! `be_aas_cluster.c`. Port of `bots/navigation/aas-cluster.ts`.

use super::aas::{AasAsset, AasCluster, AasPortal, AasSetting};
use super::at;

const MAX_PORTALS: i32 = 65536;
const MAX_PORTAL_INDEX: i32 = 65536;
const MAX_CLUSTERS: i32 = 65536;
const MAX_PORTAL_AREAS: usize = 1024;
const CLUSTER_PORTAL: i32 = 8;
const ROUTE_PORTAL: i32 = 32;
const VIEW_PORTAL: i32 = 512;
const AREA_GROUNDED: i32 = 1;
const FACE_SOLID: i32 = 1;

pub struct AasClusteringOptions<'a> {
    pub variables: &'a dyn Fn(&str) -> i32,
    pub print: &'a dyn Fn(u8, &str),
    pub log: &'a dyn Fn(&str),
}

/// Borrowed area geometry/reachabilities with owned clustering
/// allocations (`ClusteringWorld`).
pub struct ClusteringWorld {
    pub areas: Vec<super::aas::AasArea>,
    pub areas_len: i32,
    pub faces_len: i32,
    pub faces: Vec<super::aas::AasFace>,
    pub face_indexes: Vec<i32>,
    pub edge_indexes: Vec<i32>,
    pub reachability: Vec<super::aas::AasReach>,
    pub settings: Vec<AasSetting>,
    pub portals: Vec<AasPortal>,
    pub clusters: Vec<AasCluster>,
    pub portal_indexes: Vec<i32>,
    pub num_portals: i32,
    pub num_clusters: i32,
    pub portal_index_size: i32,
    pub save_file: bool,
}

impl ClusteringWorld {
    fn from_asset(asset: &AasAsset) -> ClusteringWorld {
        ClusteringWorld {
            areas: asset.areas.clone(),
            areas_len: asset.areas.len() as i32,
            faces_len: asset.faces.len() as i32,
            faces: asset.faces.clone(),
            face_indexes: asset.face_indexes.clone(),
            edge_indexes: asset.edge_indexes.clone(),
            reachability: asset.reachability.clone(),
            settings: asset.settings.clone(),
            portals: Vec::new(),
            clusters: Vec::new(),
            portal_indexes: Vec::new(),
            num_portals: 0,
            num_clusters: 0,
            portal_index_size: 0,
            save_file: false,
        }
    }

    fn area_settings_record(&mut self, index: i32) -> &mut AasSetting {
        self.settings
            .get_mut(index as usize)
            .expect("AAS area setting")
    }

    fn portal_record(&mut self, index: i32) -> &mut AasPortal {
        self.portals.get_mut(index as usize).expect("AAS portal")
    }

    fn cluster_record(&mut self, index: i32) -> &mut AasCluster {
        self.clusters.get_mut(index as usize).expect("AAS cluster")
    }

    fn portal_index_value(&self, index: i32) -> i32 {
        *at(&self.portal_indexes, index as usize).expect("portal index")
    }

    fn set_portal_index(&mut self, index: i32, value: i32) {
        at(&self.portal_indexes, index as usize).expect("portal index");
        self.portal_indexes[index as usize] = value;
    }

    fn allocate_portals(&mut self, count: i32) {
        self.portals = (0..count)
            .map(|_| AasPortal {
                area: 0,
                front_cluster: 0,
                back_cluster: 0,
                cluster_areas: [0, 0],
            })
            .collect();
    }

    fn allocate_clusters(&mut self, count: i32) {
        self.clusters = (0..count)
            .map(|_| AasCluster {
                area_count: 0,
                reachability_area_count: 0,
                portal_count: 0,
                first_portal: 0,
            })
            .collect();
    }

    fn allocate_portal_indexes(&mut self, count: i32) {
        self.portal_indexes = vec![0; count as usize];
    }
}

fn source_integer(value: i32) -> i32 {
    value
}

fn portal_area_push(values: &mut Vec<i32>, value: i32, allocation: &str) {
    if values.len() == MAX_PORTAL_AREAS {
        panic!(
            "AAS_CheckAreaForPossiblePortals: source {}[{}] write exceeds allocation",
            allocation, MAX_PORTAL_AREAS
        );
    }
    values.push(value);
}

/** `AAS_ConnectedAreas_r` and `AAS_ConnectedAreas`. */
fn connected_areas(world: &ClusteringWorld, area_numbers: &[i32]) -> bool {
    if area_numbers.is_empty() {
        return false;
    }
    if area_numbers.len() == 1 {
        return true;
    }
    let mut connected = vec![0u8; MAX_PORTAL_AREAS];
    let mut pending: Vec<usize> = vec![0];
    while let Some(current) = pending.pop() {
        if connected[current] != 0 {
            continue;
        }
        connected[current] = 1;
        let area_number = *at(area_numbers, current).expect("area number");
        let (face_count, first_face) = {
            let area = *at(&world.areas, area_number as usize).expect("area");
            (area.face_count, area.first_face)
        };
        // Reverse pushes retain the recursive source face order.
        for face_index in (0..face_count).rev() {
            let face = {
                let index = *at(&world.face_indexes, (first_face + face_index) as usize)
                    .expect("face index");
                *at(&world.faces, index.unsigned_abs() as usize).expect("face")
            };
            if (face.flags & FACE_SOLID) != 0 {
                continue;
            }
            let other_area = if face.front_area != area_number {
                face.front_area
            } else {
                face.back_area
            };
            let other_index = area_numbers.iter().position(|&other| other == other_area);
            if let Some(other_index) = other_index {
                if connected[other_index] == 0 {
                    pending.push(other_index);
                }
            }
        }
    }
    area_numbers
        .iter()
        .enumerate()
        .all(|(index, _)| connected[index] != 0)
}

enum FloodFrame {
    Enter {
        area_number: i32,
    },
    Faces {
        area_number: i32,
        face_count: i32,
        first_face: i32,
        index: i32,
    },
    Reachabilities {
        area_number: i32,
        index: i32,
    },
}

pub struct AasClustering<'a> {
    world: ClusteringWorld,
    options: AasClusteringOptions<'a>,
    no_face_flood: bool,
}

impl<'a> AasClustering<'a> {
    fn remove_cluster_areas(&mut self) {
        for area in 1..self.world.areas_len {
            self.world.area_settings_record(area).cluster = 0;
        }
    }

    #[allow(dead_code)]
    fn clear_cluster(&mut self, cluster: i32) {
        for area in 1..self.world.areas_len {
            let settings = self.world.area_settings_record(area);
            if settings.cluster == cluster {
                settings.cluster = 0;
            }
        }
    }

    #[allow(dead_code)]
    fn remove_portals_cluster_reference(&mut self, cluster: i32) {
        for portal_number in 1..self.world.num_portals {
            let portal = self.world.portal_record(portal_number);
            if portal.front_cluster == cluster {
                portal.front_cluster = 0;
            }
            if portal.back_cluster == cluster {
                portal.back_cluster = 0;
            }
        }
    }

    fn update_portal(&mut self, area: i32, cluster_number: i32) -> bool {
        let mut portal_number = 1;
        while portal_number < self.world.num_portals {
            if self.world.portal_record(portal_number).area == area {
                break;
            }
            portal_number += 1;
        }
        if portal_number == self.world.num_portals {
            (self.options.print)(4, &format!("no portal of area {}", area));
            return true;
        }
        let (front_cluster, back_cluster) = {
            let portal = self.world.portal_record(portal_number);
            (portal.front_cluster, portal.back_cluster)
        };
        if front_cluster == cluster_number || back_cluster == cluster_number {
            return true;
        }
        let portal = self.world.portal_record(portal_number);
        if portal.front_cluster == 0 {
            portal.front_cluster = cluster_number;
        } else if portal.back_cluster == 0 {
            portal.back_cluster = cluster_number;
        } else {
            self.world.area_settings_record(area).contents &= !CLUSTER_PORTAL;
            (self.options.log)(&format!(
                "portal area {} is seperating more than two clusters\r\n",
                area
            ));
            return false;
        }
        if self.world.portal_index_size >= MAX_PORTAL_INDEX {
            (self.options.print)(4, "AAS_MAX_PORTALINDEXSIZE");
            return true;
        }
        self.world.area_settings_record(area).cluster = -portal_number;
        let first_portal = self.world.cluster_record(cluster_number).first_portal;
        let portal_count = self.world.cluster_record(cluster_number).portal_count;
        self.world
            .set_portal_index(first_portal + portal_count, portal_number);
        self.world.portal_index_size += 1;
        self.world.cluster_record(cluster_number).portal_count += 1;
        true
    }

    /** `AAS_FloodClusterAreas_r`, with continuations replacing the C call stack. */
    fn flood_cluster_areas(&mut self, area_number: i32, cluster_number: i32) -> bool {
        let mut pending: Vec<FloodFrame> = vec![FloodFrame::Enter { area_number }];
        while let Some(frame) = pending.pop() {
            match frame {
                FloodFrame::Enter { area_number } => {
                    if area_number <= 0 || area_number >= self.world.areas_len {
                        (self.options.print)(4, "AAS_FloodClusterAreas_r: areanum out of range");
                        return false;
                    }
                    let (cluster, contents) = {
                        let settings = self.world.area_settings_record(area_number);
                        (settings.cluster, settings.contents)
                    };
                    if cluster > 0 {
                        if cluster == cluster_number {
                            continue;
                        }
                        (self.options.print)(
                            4,
                            &format!(
                                "cluster {} touched cluster {} at area {}\r\n",
                                cluster_number, cluster, area_number
                            ),
                        );
                        return false;
                    }
                    if (contents & CLUSTER_PORTAL) != 0 {
                        if !self.update_portal(area_number, cluster_number) {
                            return false;
                        }
                        continue;
                    }
                    let cluster_area_count = self.world.cluster_record(cluster_number).area_count;
                    {
                        let settings = self.world.area_settings_record(area_number);
                        settings.cluster = cluster_number;
                        settings.cluster_area = cluster_area_count;
                    }
                    self.world.cluster_record(cluster_number).area_count += 1;
                    let (face_count, first_face) = {
                        let area = *at(&self.world.areas, area_number as usize).expect("area");
                        (area.face_count, area.first_face)
                    };
                    if self.no_face_flood {
                        pending.push(FloodFrame::Reachabilities {
                            area_number,
                            index: 0,
                        });
                    } else {
                        pending.push(FloodFrame::Faces {
                            area_number,
                            face_count,
                            first_face,
                            index: 0,
                        });
                    }
                }
                FloodFrame::Faces {
                    area_number,
                    face_count,
                    first_face,
                    index,
                } => {
                    if index >= face_count {
                        pending.push(FloodFrame::Reachabilities {
                            area_number,
                            index: 0,
                        });
                        continue;
                    }
                    let face = {
                        let face_index =
                            *at(&self.world.face_indexes, (first_face + index) as usize)
                                .expect("face index");
                        *at(&self.world.faces, face_index.unsigned_abs() as usize).expect("face")
                    };
                    pending.push(FloodFrame::Faces {
                        area_number,
                        face_count,
                        first_face,
                        index: index + 1,
                    });
                    let other_area = if face.front_area == area_number {
                        face.back_area
                    } else {
                        face.front_area
                    };
                    if other_area != 0 {
                        pending.push(FloodFrame::Enter {
                            area_number: other_area,
                        });
                    }
                }
                FloodFrame::Reachabilities { area_number, index } => {
                    let (reach_count, first_reach) = {
                        let settings = self.world.area_settings_record(area_number);
                        (settings.reach_count, settings.first_reach)
                    };
                    if index >= reach_count {
                        continue;
                    }
                    let other_area = at(&self.world.reachability, (first_reach + index) as usize)
                        .expect("reachability")
                        .area;
                    pending.push(FloodFrame::Reachabilities {
                        area_number,
                        index: index + 1,
                    });
                    if other_area != 0 {
                        pending.push(FloodFrame::Enter {
                            area_number: other_area,
                        });
                    }
                }
            }
        }
        true
    }

    fn flood_cluster_areas_using_reachabilities(&mut self, cluster_number: i32) -> bool {
        let mut area = 1;
        while area < self.world.areas_len {
            let (cluster, contents, reach_count, first_reach) = {
                let settings = self.world.area_settings_record(area);
                (
                    settings.cluster,
                    settings.contents,
                    settings.reach_count,
                    settings.first_reach,
                )
            };
            if cluster != 0 || (contents & CLUSTER_PORTAL) != 0 {
                area += 1;
                continue;
            }
            for index in 0..reach_count {
                let target = at(&self.world.reachability, (first_reach + index) as usize)
                    .expect("reachability")
                    .area;
                let other = self.world.area_settings_record(target);
                if (other.contents & CLUSTER_PORTAL) != 0 {
                    continue;
                }
                if other.cluster != 0 {
                    if !self.flood_cluster_areas(area, cluster_number) {
                        return false;
                    }
                    area = 0;
                    break;
                }
            }
            area += 1;
        }
        true
    }

    #[allow(dead_code)]
    fn number_cluster_portals(&mut self, cluster_number: i32) {
        let (first_portal, portal_count, _) = {
            let cluster = self.world.cluster_record(cluster_number);
            (cluster.first_portal, cluster.portal_count, ())
        };
        for index in 0..portal_count {
            let portal_index = self.world.portal_index_value(first_portal + index);
            let portal = self.world.portal_record(portal_index);
            let slot = if portal.front_cluster == cluster_number {
                0
            } else {
                1
            };
            let next = self.world.cluster_record(cluster_number).area_count;
            let portal = self.world.portal_record(portal_index);
            portal.cluster_areas[slot] = next;
            self.world.cluster_record(cluster_number).area_count += 1;
        }
    }

    fn number_cluster_areas(&mut self, cluster_number: i32) {
        {
            let cluster = self.world.cluster_record(cluster_number);
            cluster.area_count = 0;
            cluster.reachability_area_count = 0;
        }
        for with_reachabilities in [true, false] {
            for area in 1..self.world.areas_len {
                let cluster = self.world.area_settings_record(area).cluster;
                if cluster != cluster_number
                    || (self.area_reachability(area) != 0) != with_reachabilities
                {
                    continue;
                }
                let next = self.world.cluster_record(cluster_number).area_count;
                self.world.area_settings_record(area).cluster_area = next;
                self.world.cluster_record(cluster_number).area_count += 1;
                if with_reachabilities {
                    self.world
                        .cluster_record(cluster_number)
                        .reachability_area_count += 1;
                }
            }
            let (first_portal, portal_count) = {
                let cluster = self.world.cluster_record(cluster_number);
                (cluster.first_portal, cluster.portal_count)
            };
            for index in 0..portal_count {
                let portal_index = self.world.portal_index_value(first_portal + index);
                let portal_area = self.world.portal_record(portal_index).area;
                if (self.area_reachability(portal_area) != 0) != with_reachabilities {
                    continue;
                }
                let front = self.world.portal_record(portal_index).front_cluster == cluster_number;
                let next = self.world.cluster_record(cluster_number).area_count;
                let portal = self.world.portal_record(portal_index);
                portal.cluster_areas[if front { 0 } else { 1 }] = next;
                self.world.cluster_record(cluster_number).area_count += 1;
                if with_reachabilities {
                    self.world
                        .cluster_record(cluster_number)
                        .reachability_area_count += 1;
                }
            }
        }
    }

    fn find_clusters(&mut self) -> bool {
        self.remove_cluster_areas();
        for area in 1..self.world.areas_len {
            let settings = self.world.area_settings_record(area);
            if settings.cluster != 0 {
                continue;
            }
            if self.no_face_flood && settings.reach_count == 0 {
                continue;
            }
            if (settings.contents & CLUSTER_PORTAL) != 0 {
                continue;
            }
            if self.world.num_clusters >= MAX_CLUSTERS {
                (self.options.print)(4, "AAS_MAX_CLUSTERS");
                return false;
            }
            {
                let size = self.world.portal_index_size;
                let cluster = self.world.cluster_record(self.world.num_clusters);
                cluster.area_count = 0;
                cluster.reachability_area_count = 0;
                cluster.first_portal = size;
                cluster.portal_count = 0;
            }
            let cluster_number = self.world.num_clusters;
            if !self.flood_cluster_areas(area, cluster_number) {
                return false;
            }
            if !self.flood_cluster_areas_using_reachabilities(cluster_number) {
                return false;
            }
            self.number_cluster_areas(cluster_number);
            self.world.num_clusters += 1;
        }
        true
    }

    fn create_portals(&mut self) {
        for area in 1..self.world.areas_len {
            if (self.world.area_settings_record(area).contents & CLUSTER_PORTAL) == 0 {
                continue;
            }
            if self.world.num_portals >= MAX_PORTALS {
                (self.options.print)(4, "AAS_MAX_PORTALS");
                return;
            }
            let portal = self.world.portal_record(self.world.num_portals);
            portal.area = area;
            portal.front_cluster = 0;
            portal.back_cluster = 0;
            self.world.num_portals += 1;
        }
    }

    /** `AAS_GetAdjacentAreasWithLessPresenceTypes_r`. */
    fn adjacent_areas_with_less_presence_types(
        &mut self,
        area_numbers: &mut Vec<i32>,
        area_number: i32,
    ) -> i32 {
        portal_area_push(area_numbers, area_number, "areanums");
        let (face_count, first_face) = {
            let area = *at(&self.world.areas, area_number as usize).expect("area");
            (area.face_count, area.first_face)
        };
        let presence = self.world.area_settings_record(area_number).presence;
        for index in 0..face_count {
            let face = {
                let face_index = *at(&self.world.face_indexes, (first_face + index) as usize)
                    .expect("face index");
                *at(&self.world.faces, face_index.unsigned_abs() as usize).expect("face")
            };
            if (face.flags & FACE_SOLID) != 0 {
                continue;
            }
            let other_area = if face.front_area != area_number {
                face.front_area
            } else {
                face.back_area
            };
            let other_presence = self.world.area_settings_record(other_area).presence;
            if (presence & !other_presence) == 0
                || (other_presence & !presence) != 0
                || area_numbers.contains(&other_area)
            {
                continue;
            }
            if area_numbers.len() >= MAX_PORTAL_AREAS {
                (self.options.print)(4, "MAX_PORTALAREAS");
                return area_numbers.len() as i32;
            }
            self.adjacent_areas_with_less_presence_types(area_numbers, other_area);
        }
        area_numbers.len() as i32
    }

    fn check_area_for_possible_portals(&mut self, area_number: i32) -> i32 {
        let settings = self.world.area_settings_record(area_number);
        if (settings.contents & CLUSTER_PORTAL) != 0 || (settings.flags & AREA_GROUNDED) == 0 {
            return 0;
        }
        let mut area_numbers: Vec<i32> = Vec::new();
        let mut front_face_counts = vec![0i32; MAX_PORTAL_AREAS];
        let mut back_face_counts = vec![0i32; MAX_PORTAL_AREAS];
        let mut front_faces: Vec<i32> = Vec::new();
        let mut back_faces: Vec<i32> = Vec::new();
        let mut front_areas: Vec<i32> = Vec::new();
        let mut back_areas: Vec<i32> = Vec::new();
        let mut front_plane: i32 = -1;
        let mut back_plane: i32 = -1;
        self.adjacent_areas_with_less_presence_types(&mut area_numbers, area_number);
        for index in 0..area_numbers.len() {
            let current_area = *at(&area_numbers, index).expect("area number");
            let (face_count, first_face) = {
                let area = *at(&self.world.areas, current_area as usize).expect("area");
                (area.face_count, area.first_face)
            };
            for face_index in 0..face_count {
                let face_number =
                    (*at(&self.world.face_indexes, (first_face + face_index) as usize)
                        .expect("face index"))
                    .abs();
                let face = *at(&self.world.faces, face_number as usize).expect("face");
                if (face.flags & FACE_SOLID) != 0 {
                    continue;
                }
                let touches_sibling =
                    area_numbers
                        .iter()
                        .enumerate()
                        .any(|(other_index, &other)| {
                            other_index != index
                                && (face.front_area == other || face.back_area == other)
                        });
                if touches_sibling {
                    continue;
                }
                let other_area = if face.front_area == current_area {
                    face.back_area
                } else {
                    face.front_area
                };
                if (self.world.area_settings_record(other_area).contents & CLUSTER_PORTAL) != 0 {
                    return 0;
                }
                let plane = face.plane & !1;
                if front_plane < 0 || plane == front_plane {
                    front_plane = plane;
                    portal_area_push(&mut front_faces, face_number, "frontfacenums");
                    if !front_areas.contains(&other_area) {
                        portal_area_push(&mut front_areas, other_area, "frontareanums");
                    }
                    front_face_counts[index] += 1;
                } else if back_plane < 0 || plane == back_plane {
                    back_plane = plane;
                    portal_area_push(&mut back_faces, face_number, "backfacenums");
                    if !back_areas.contains(&other_area) {
                        portal_area_push(&mut back_areas, other_area, "backareanums");
                    }
                    back_face_counts[index] += 1;
                } else {
                    return 0;
                }
            }
        }
        for index in 0..area_numbers.len() {
            if front_face_counts[index] == 0 || back_face_counts[index] == 0 {
                return 0;
            }
        }
        if !connected_areas(&self.world, &front_areas) || !connected_areas(&self.world, &back_areas)
        {
            return 0;
        }
        for &front_number in &front_faces {
            let front = *at(&self.world.faces, front_number as usize).expect("face");
            for front_edge in 0..front.edge_count {
                let edge_number = (*at(
                    &self.world.edge_indexes,
                    (front.first_edge + front_edge) as usize,
                )
                .expect("edge index"))
                .abs();
                for &back_number in &back_faces {
                    let back = *at(&self.world.faces, back_number as usize).expect("face");
                    for back_edge in 0..back.edge_count {
                        if edge_number
                            == (*at(
                                &self.world.edge_indexes,
                                (back.first_edge + back_edge) as usize,
                            )
                            .expect("edge index"))
                            .abs()
                        {
                            return 0;
                        }
                    }
                }
            }
        }
        for &area in &area_numbers {
            self.world.area_settings_record(area).contents |= CLUSTER_PORTAL;
            self.world.area_settings_record(area).contents |= ROUTE_PORTAL;
            (self.options.log)(&format!("possible portal: {}\r\n", area));
        }
        area_numbers.len() as i32
    }

    fn find_possible_portals(&mut self) {
        let mut count: i32 = 0;
        for area in 1..self.world.areas_len {
            count = count.wrapping_add(self.check_area_for_possible_portals(area));
        }
        (self.options.print)(1, &format!("\r{:>6} possible portal areas\n", count));
    }

    #[allow(dead_code)]
    fn remove_all_portals(&mut self) {
        for area in 1..self.world.areas_len {
            self.world.area_settings_record(area).contents &= !CLUSTER_PORTAL;
        }
    }

    fn test_portals(&mut self) -> bool {
        for portal_number in 1..self.world.num_portals {
            let portal = self.world.portal_record(portal_number);
            if portal.front_cluster == 0 {
                let area = portal.area;
                self.world.area_settings_record(area).contents &= !CLUSTER_PORTAL;
                (self.options.log)(&format!("portal area {} has no front cluster\r\n", area));
                return false;
            }
            if portal.back_cluster == 0 {
                let area = portal.area;
                self.world.area_settings_record(area).contents &= !CLUSTER_PORTAL;
                (self.options.log)(&format!("portal area {} has no back cluster\r\n", area));
                return false;
            }
        }
        true
    }

    fn count_forced_cluster_portals(&mut self) {
        let mut count: i32 = 0;
        for area in 1..self.world.areas_len {
            if (self.world.area_settings_record(area).contents & CLUSTER_PORTAL) == 0 {
                continue;
            }
            (self.options.log)(&format!("area {} is a forced portal area\r\n", area));
            count += 1;
        }
        (self.options.print)(1, &format!("{:>6} forced portal areas\n", count));
    }

    fn create_view_portals(&mut self) {
        for area in 1..self.world.areas_len {
            let settings = self.world.area_settings_record(area);
            if (settings.contents & CLUSTER_PORTAL) != 0 {
                settings.contents |= VIEW_PORTAL;
            }
        }
    }

    fn set_view_portals_as_cluster_portals(&mut self) {
        for area in 1..self.world.areas_len {
            let settings = self.world.area_settings_record(area);
            if (settings.contents & VIEW_PORTAL) != 0 {
                settings.contents |= CLUSTER_PORTAL;
            }
        }
    }

    /** `AAS_InitClustering`, called only after the runtime has loaded this world. */
    fn initialize(&mut self) {
        if self.world.num_clusters >= 1
            && source_integer((self.options.variables)("forceclustering")) == 0
            && source_integer((self.options.variables)("forcereachability")) == 0
        {
            return;
        }
        self.set_view_portals_as_cluster_portals();
        self.count_forced_cluster_portals();
        self.remove_cluster_areas();
        self.find_possible_portals();
        self.create_view_portals();
        self.world.allocate_portals(MAX_PORTALS);
        self.world.allocate_portal_indexes(MAX_PORTAL_INDEX);
        self.world.allocate_clusters(MAX_CLUSTERS);
        let mut removed_portal_areas: i32 = 0;
        (self.options.print)(
            1,
            &format!("\r{:>6} removed portal areas", removed_portal_areas),
        );
        loop {
            (self.options.print)(1, &format!("\r{:>6}", removed_portal_areas));
            self.world.num_portals = 1;
            self.world.portal_index_size = 0;
            self.world.num_clusters = 1;
            self.create_portals();
            removed_portal_areas = removed_portal_areas.wrapping_add(1);
            if !self.find_clusters() {
                continue;
            }
            if !self.test_portals() {
                continue;
            }
            break;
        }
        (self.options.print)(1, "\n");
        self.world.save_file = true;
        for portal in 1..self.world.num_portals {
            (self.options.log)(&format!(
                "portal {}: area {}\r\n",
                portal,
                self.world.portal_record(portal).area
            ));
        }
        (self.options.print)(
            1,
            &format!("{:>6} portals created\n", self.world.num_portals),
        );
        (self.options.print)(
            1,
            &format!("{:>6} clusters created\n", self.world.num_clusters),
        );
        for cluster in 1..self.world.num_clusters {
            (self.options.print)(
                1,
                &format!(
                    "cluster {} has {} reachability areas\n",
                    cluster,
                    self.world.cluster_record(cluster).reachability_area_count
                ),
            );
        }
        let mut reachability_areas: i32 = 0;
        let mut total: i32 = 0;
        for cluster in 0..self.world.num_clusters {
            let count = self.world.cluster_record(cluster).reachability_area_count;
            reachability_areas = reachability_areas.wrapping_add(count);
            total = total.wrapping_add(count.wrapping_mul(count));
        }
        total = total.wrapping_add(reachability_areas.wrapping_mul(self.world.num_portals));
        (self.options.print)(
            1,
            &format!("{:>6} total reachability areas\n", reachability_areas),
        );
        (self.options.print)(
            1,
            &format!(
                "{:>6} AAS memory/CPU usage (the lower the better)\n",
                total.wrapping_mul(3)
            ),
        );
    }

    fn area_reachability(&mut self, area: i32) -> i32 {
        if area < 0 || area >= self.world.areas_len {
            (self.options.print)(
                4,
                &format!("AAS_AreaReachability: areanum {} out of range", area),
            );
            return 0;
        }
        self.world.area_settings_record(area).reach_count
    }
}

/// Rebuild clusters on borrowed area geometry/reachabilities; no
/// engine heap or VFS is introduced.
pub fn cluster_aas(asset: &AasAsset, print: &mut dyn FnMut(&str)) -> AasAsset {
    let world = ClusteringWorld::from_asset(asset);
    let sink = std::cell::RefCell::new(print);
    let options = AasClusteringOptions {
        variables: &|_name: &str| 1,
        print: &|_severity: u8, text: &str| {
            (sink.borrow_mut())(text);
        },
        log: &|text: &str| {
            (sink.borrow_mut())(text);
        },
    };
    let mut clustering = AasClustering {
        world,
        options,
        no_face_flood: true,
    };
    clustering.initialize();
    let mut world = clustering.world;
    let mut out = asset.clone();
    out.lumps = Vec::new();
    out.settings = std::mem::take(&mut world.settings);
    out.portals = world.portals[..(world.num_portals as usize).min(world.portals.len())].to_vec();
    out.portal_indexes = world
        .portal_indexes
        .get(..(world.portal_index_size as usize).min(world.portal_indexes.len()))
        .unwrap_or(&[])
        .to_vec();
    out.clusters =
        world.clusters[..(world.num_clusters as usize).min(world.clusters.len())].to_vec();
    out
}
