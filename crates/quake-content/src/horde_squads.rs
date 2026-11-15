// SPDX-License-Identifier: GPL-2.0-or-later
//! Horde squads.
//! Port of `src/content/q1/addons/horde/squads.ts` (`hordeSquad`,
//! `chooseHordeSquad`). quakec_mg1/horde.qc SpawnSquad2/SpawnWave2.

/// One squad spawn.
#[derive(Clone, Debug, PartialEq)]
pub struct HordeSquadSpawn {
    pub monster: &'static str,
    pub offset: (f64, f64, f64),
}

fn spawn(monster: &'static str, x: f64, y: f64, z: f64) -> HordeSquadSpawn {
    HordeSquadSpawn {
        monster,
        offset: (x, y, z),
    }
}

/// `hordeSquad`: the spawns for a named squad at a skill level.
pub fn horde_squad(name: &str, skill: i64, random: &mut dyn FnMut() -> f64) -> Vec<HordeSquadSpawn> {
    match name {
        "3 grunts" => {
            if skill > 0 {
                vec![spawn("grunt", 0.0, -40.0, 0.0), spawn("grunt", 40.0, 40.0, 0.0), spawn("grunt", -40.0, 40.0, 0.0)]
            } else {
                vec![spawn("grunt", -40.0, 0.0, 0.0), spawn("grunt", 40.0, 0.0, 0.0)]
            }
        }
        "2 grunts, 1 dog" => vec![
            spawn("dog", 44.0, 0.0, 0.0),
            spawn("grunt", -40.0, -40.0, 0.0),
            spawn("grunt", -40.0, 40.0, 0.0),
        ],
        "2 dogs" => {
            if skill > 0 {
                vec![spawn("dog", 0.0, -44.0, 0.0), spawn("dog", 0.0, 44.0, 0.0)]
            } else {
                vec![spawn("dog", 0.0, -44.0, 0.0)]
            }
        }
        "1 enforcer" => vec![spawn("enforcer", 0.0, 0.0, 0.0)],
        "2 enforcers" => {
            if skill > 0 {
                vec![spawn("enforcer", 40.0, 0.0, 0.0), spawn("enforcer", -40.0, 0.0, 0.0)]
            } else {
                vec![spawn("enforcer", 0.0, 0.0, 0.0)]
            }
        }
        "1 ogre" => vec![spawn("ogre", 0.0, 0.0, 0.0)],
        "2 knights" => {
            if skill > 0 {
                vec![spawn("knight", 40.0, 0.0, 0.0), spawn("knight", -40.0, 0.0, 0.0)]
            } else {
                vec![spawn("knight", 40.0, 0.0, 0.0)]
            }
        }
        "2 zombies" => vec![spawn("zombie", 40.0, 0.0, 0.0), spawn("zombie", -40.0, 0.0, 0.0)],
        "1 wizard" => vec![spawn("wizard", 0.0, 0.0, 0.0)],
        "2 hellknights" => {
            if skill > 0 {
                vec![spawn("hellknight", 0.0, 40.0, 0.0), spawn("hellknight", 0.0, -40.0, 0.0)]
            } else {
                vec![spawn("hellknight", 0.0, 40.0, 0.0)]
            }
        }
        "2 knights, 1 hellknight" => vec![
            spawn("hellknight", 40.0, 0.0, 0.0),
            spawn("knight", -40.0, 40.0, 0.0),
            spawn("knight", -40.0, -40.0, 0.0),
        ],
        "3 wizards" => {
            if skill > 0 {
                vec![
                    spawn("wizard", 40.0, 40.0, 40.0),
                    spawn("wizard", -40.0, 40.0, 40.0),
                    spawn("wizard", -40.0, -40.0, 40.0),
                ]
            } else {
                vec![spawn("wizard", 40.0, 40.0, 40.0), spawn("wizard", -40.0, 40.0, 40.0)]
            }
        }
        "shambler" => vec![spawn("shambler", 0.0, 0.0, 0.0)],
        "double demon" => {
            if skill >= 3 && random() > 0.8 {
                vec![spawn("shambler", 40.0, 40.0, 0.0), spawn("shambler", -40.0, -40.0, 0.0)]
            } else if skill >= 1 {
                vec![spawn("demon", 40.0, 40.0, 0.0), spawn("demon", -40.0, -40.0, 0.0)]
            } else {
                vec![spawn("demon", 0.0, 0.0, 0.0)]
            }
        }
        "shalrath" => vec![spawn("shalrath", 0.0, 0.0, 0.0)],
        _ => Vec::new(),
    }
}

/// A chosen squad and its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenSquad {
    pub squad: &'static str,
    pub kind: &'static str,
}

/// `chooseHordeSquad`.
pub fn choose_horde_squad(army: bool, category: &str, random: &mut dyn FnMut() -> f64) -> Option<ChosenSquad> {
    if army {
        if category == "bosses" {
            return None;
        }
        if category == "elites" {
            return Some(ChosenSquad {
                squad: if random() * 2.0 < 1.5 { "2 enforcers" } else { "1 ogre" },
                kind: "ranged",
            });
        }
        let roll = random() * 4.0;
        return Some(ChosenSquad {
            squad: if roll < 1.0 {
                "3 grunts"
            } else if roll < 2.0 {
                "2 grunts, 1 dog"
            } else if roll < 3.5 {
                "2 dogs"
            } else {
                "1 enforcer"
            },
            kind: if roll < 3.5 { "normal" } else { "ranged" },
        });
    }
    if category == "fodder" {
        let roll = random() * 4.0;
        return Some(ChosenSquad {
            squad: if roll < 2.0 {
                "2 knights"
            } else if roll < 3.0 {
                "2 zombies"
            } else {
                "1 wizard"
            },
            kind: if roll < 3.0 { "normal" } else { "flying" },
        });
    }
    if category == "elites" {
        let roll = random() * 4.0;
        return Some(ChosenSquad {
            squad: if roll < 1.0 {
                "2 hellknights"
            } else if roll < 2.0 {
                "2 knights, 1 hellknight"
            } else if roll < 3.0 {
                "1 ogre"
            } else {
                "3 wizards"
            },
            kind: if roll < 2.0 {
                "normal"
            } else if roll < 3.0 {
                "ranged"
            } else {
                "flying"
            },
        });
    }
    let roll = random() * 3.0;
    Some(ChosenSquad {
        squad: if roll < 1.0 {
            "shambler"
        } else if roll < 2.5 {
            "double demon"
        } else {
            "shalrath"
        },
        kind: if (1.0..2.5).contains(&roll) { "normal" } else { "boss" },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(values: Vec<f64>) -> impl FnMut() -> f64 {
        let mut iter = values.into_iter();
        move || iter.next().unwrap_or(0.0)
    }

    #[test]
    fn squad_compositions() {
        let mut random = rng(vec![]);
        assert_eq!(horde_squad("3 grunts", 0, &mut random).len(), 2);
        assert_eq!(horde_squad("3 grunts", 1, &mut random).len(), 3);
        assert_eq!(horde_squad("2 dogs", 0, &mut random).len(), 1);
        assert_eq!(horde_squad("2 dogs", 1, &mut random).len(), 2);
        assert_eq!(horde_squad("1 enforcer", 1, &mut random).len(), 1);
        assert_eq!(horde_squad("bogus", 1, &mut random).len(), 0);
    }

    #[test]
    fn double_demon_skill_ladder() {
        let mut low = rng(vec![0.99]);
        assert_eq!(horde_squad("double demon", 3, &mut low)[0].monster, "shambler");
        let mut mid = rng(vec![0.5]);
        assert_eq!(horde_squad("double demon", 1, &mut mid)[0].monster, "demon");
        let mut zero = rng(vec![]);
        assert_eq!(horde_squad("double demon", 0, &mut zero).len(), 1);
    }

    #[test]
    fn army_choices() {
        let mut random = rng(vec![0.9]);
        let choice = choose_horde_squad(true, "elites", &mut random).unwrap();
        assert_eq!(choice.kind, "ranged");
        let mut random = rng(vec![0.1]);
        assert_eq!(choose_horde_squad(true, "elites", &mut random).unwrap().squad, "2 enforcers");
        let mut random = rng(vec![0.0]);
        assert!(choose_horde_squad(true, "bosses", &mut random).is_none());
    }

    #[test]
    fn non_army_choices() {
        let mut random = rng(vec![0.2]);
        assert_eq!(choose_horde_squad(false, "fodder", &mut random).unwrap().squad, "2 knights");
        let mut random = rng(vec![0.9]);
        assert_eq!(choose_horde_squad(false, "fodder", &mut random).unwrap().kind, "flying");
        let mut random = rng(vec![0.9]);
        assert_eq!(choose_horde_squad(false, "bosses", &mut random).unwrap().squad, "shalrath");
    }
}
