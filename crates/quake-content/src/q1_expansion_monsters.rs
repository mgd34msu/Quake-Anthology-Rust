// Q1 expansion/addon monster sources (generated from content/monsters/expansions.ts).
use crate::monster_catalog::{MonsterCreature, MonsterSourceDefinition};
use crate::q1_monster_sources::q1_monster_sources;

fn monster_scourge() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/h_scourg.mdl".to_string(),
            "progs/scor.mdl".to_string(),
            "progs/spike.mdl".to_string(),
            "sound/misc/null.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/scourge/idle.wav".to_string(),
            "sound/scourge/pain.wav".to_string(),
            "sound/scourge/pain2.wav".to_string(),
            "sound/scourge/sight.wav".to_string(),
            "sound/scourge/tailswng.wav".to_string(),
            "sound/scourge/walk.wav".to_string(),
            "sound/shambler/smack.wav".to_string(),
            "sound/weapons/rocket1i.wav".to_string(),
        ],
    }
}

fn monster_gremlin() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/backpack.mdl".to_string(),
            "progs/bolt.mdl".to_string(),
            "progs/bolt2.mdl".to_string(),
            "progs/bolt3.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/grem.mdl".to_string(),
            "progs/grenade.mdl".to_string(),
            "progs/h_grem.mdl".to_string(),
            "progs/laser.mdl".to_string(),
            "progs/missile.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "progs/spike.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "sound/demon/dhit2.wav".to_string(),
            "sound/grem/attack.wav".to_string(),
            "sound/grem/death.wav".to_string(),
            "sound/grem/idle.wav".to_string(),
            "sound/grem/sight1.wav".to_string(),
            "sound/items/protect3.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/bounce.wav".to_string(),
            "sound/weapons/grenade.wav".to_string(),
            "sound/weapons/guncock.wav".to_string(),
            "sound/weapons/lstart.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
            "sound/weapons/ric1.wav".to_string(),
            "sound/weapons/ric2.wav".to_string(),
            "sound/weapons/ric3.wav".to_string(),
            "sound/weapons/rocket1i.wav".to_string(),
            "sound/weapons/sgun1.wav".to_string(),
            "sound/weapons/shotgn2.wav".to_string(),
            "sound/weapons/tink1.wav".to_string(),
        ],
    }
}

fn monster_armagon() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/armabody.mdl".to_string(),
            "progs/armalegs.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/laser.mdl".to_string(),
            "progs/missile.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "sound/armagon/death.wav".to_string(),
            "sound/armagon/footfall.wav".to_string(),
            "sound/armagon/pain.wav".to_string(),
            "sound/armagon/repel.wav".to_string(),
            "sound/armagon/servo.wav".to_string(),
            "sound/armagon/sight.wav".to_string(),
            "sound/misc/longexpl.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
            "sound/weapons/sgun1.wav".to_string(),
        ],
    }
}

fn monster_spikemine() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/demon.mdl".to_string(),
            "progs/h_demon.mdl".to_string(),
            "sound/demon/ddeath.wav".to_string(),
            "sound/demon/dhit2.wav".to_string(),
            "sound/demon/djump.wav".to_string(),
            "sound/demon/dpain1.wav".to_string(),
            "sound/demon/idle1.wav".to_string(),
            "sound/demon/sight2.wav".to_string(),
        ],
    }
}

fn monster_eel() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/eel2.mdl".to_string(),
            "progs/eelgib.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "sound/eel/eactive1.wav".to_string(),
            "sound/eel/eatt1.wav".to_string(),
            "sound/eel/edie3r.wav".to_string(),
            "sound/eel/eelc5.wav".to_string(),
            "sound/eel/epain3.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn monster_sword() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/sword.mdl".to_string(),
            "sound/knight/ksight.wav".to_string(),
            "sound/knight/sword1.wav".to_string(),
            "sound/player/axhit2.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn monster_wrath() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "progs/w_ball.mdl".to_string(),
            "progs/wrath.mdl".to_string(),
            "progs/wrthgib1.mdl".to_string(),
            "progs/wrthgib2.mdl".to_string(),
            "progs/wrthgib3.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
            "sound/wrath/watt.wav".to_string(),
            "sound/wrath/wdthc.wav".to_string(),
            "sound/wrath/wpain.wav".to_string(),
            "sound/wrath/wsee.wav".to_string(),
        ],
    }
}

fn monster_mummy() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/h_zombie.mdl".to_string(),
            "progs/mummy.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/zombie/z_fall.wav".to_string(),
            "sound/zombie/z_gib.wav".to_string(),
            "sound/zombie/z_hit.wav".to_string(),
            "sound/zombie/z_idle.wav".to_string(),
            "sound/zombie/z_idle1.wav".to_string(),
            "sound/zombie/z_miss.wav".to_string(),
            "sound/zombie/z_pain.wav".to_string(),
            "sound/zombie/z_pain1.wav".to_string(),
            "sound/zombie/z_shot1.wav".to_string(),
        ],
    }
}

fn monster_super_wrath() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "progs/s_wrath.mdl".to_string(),
            "progs/s_wrtgb2.mdl".to_string(),
            "progs/s_wrtgb3.mdl".to_string(),
            "progs/w_ball.mdl".to_string(),
            "progs/wrthgib1.mdl".to_string(),
            "progs/wrthgib2.mdl".to_string(),
            "progs/wrthgib3.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/s_wrath/smash.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
            "sound/wrath/watt.wav".to_string(),
            "sound/wrath/wpain.wav".to_string(),
            "sound/wrath/wsee.wav".to_string(),
        ],
    }
}

fn monster_lava_man() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/lavaball.mdl".to_string(),
            "progs/lavaman.mdl".to_string(),
            "sound/boss1/death.wav".to_string(),
            "sound/boss1/out1.wav".to_string(),
            "sound/boss1/sight1.wav".to_string(),
            "sound/boss1/throw.wav".to_string(),
        ],
    }
}

fn monster_dragon() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/dragon.mdl".to_string(),
            "progs/drggib01.mdl".to_string(),
            "progs/drggib02.mdl".to_string(),
            "progs/drggib03.mdl".to_string(),
            "progs/fireball.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "sound/dragon/active.wav".to_string(),
            "sound/dragon/attack.wav".to_string(),
            "sound/dragon/death.wav".to_string(),
            "sound/dragon/pain.wav".to_string(),
            "sound/dragon/see.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn monster_morph() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/laser.mdl".to_string(),
            "progs/morph_az.mdl".to_string(),
            "progs/morph_eg.mdl".to_string(),
            "progs/morph_gr.mdl".to_string(),
            "sound/enforcer/enfire.wav".to_string(),
            "sound/guard/death.wav".to_string(),
            "sound/guard/pain1.wav".to_string(),
            "sound/guard/see1.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

/// `{ ...base, ...extra }` record spread: a later classname replaces the
/// earlier entry in place; new classnames append in order.
fn overlay_creatures(
    base: Vec<(String, MonsterCreature)>,
    extra: Vec<(String, MonsterCreature)>,
) -> Vec<(String, MonsterCreature)> {
    let mut out = base;
    for (name, creature) in extra {
        if let Some(entry) = out.iter_mut().find(|(existing, _)| *existing == name) {
            *entry = (name, creature);
        } else {
            out.push((name, creature));
        }
    }
    out
}

fn hipnotic_creatures() -> Vec<(String, MonsterCreature)> {
    vec![
        ("monster_scourge".to_string(), monster_scourge()),
        ("monster_gremlin".to_string(), monster_gremlin()),
        ("monster_armagon".to_string(), monster_armagon()),
        ("monster_spikemine".to_string(), monster_spikemine()),
    ]
}

fn rogue_creatures() -> Vec<(String, MonsterCreature)> {
    vec![
        ("monster_eel".to_string(), monster_eel()),
        ("monster_sword".to_string(), monster_sword()),
        ("monster_wrath".to_string(), monster_wrath()),
        ("monster_mummy".to_string(), monster_mummy()),
        ("monster_super_wrath".to_string(), monster_super_wrath()),
        ("monster_lava_man".to_string(), monster_lava_man()),
        ("monster_dragon".to_string(), monster_dragon()),
        ("monster_morph".to_string(), monster_morph()),
    ]
}

/// `q1ExpansionMonsterSources`: hipnotic + rogue per base source, in order.
pub fn q1_expansion_monster_sources() -> Vec<MonsterSourceDefinition> {
    let mut sources = Vec::new();
    for source in q1_monster_sources() {
        let mut hipnotic = source.clone();
        hipnotic.provider = format!("q1:monsters/{}/hipnotic", source.edition);
        hipnotic.family = "q1".to_string();
        hipnotic.program = "hipnotic".to_string();
        hipnotic.creatures = overlay_creatures(source.creatures.clone(), hipnotic_creatures());
        sources.push(hipnotic);
        let mut rogue = source.clone();
        rogue.provider = format!("q1:monsters/{}/rogue", source.edition);
        rogue.family = "q1".to_string();
        rogue.program = "rogue".to_string();
        rogue.creatures = overlay_creatures(source.creatures.clone(), rogue_creatures());
        sources.push(rogue);
    }
    sources
}

/// `q1AddonMonsterSources`: rerelease dopa/mg1/mg3 per rerelease base
/// source; mg3 creatures overlay the base creatures.
pub fn q1_addon_monster_sources() -> Vec<MonsterSourceDefinition> {
    let mut sources = Vec::new();
    for source in q1_monster_sources()
        .into_iter()
        .filter(|source| source.edition == "rerelease")
    {
        let mut dopa = source.clone();
        dopa.provider = "q1:monsters/rerelease/dopa".to_string();
        dopa.family = "q1".to_string();
        dopa.program = "dopa".to_string();
        sources.push(dopa);
        let mut mg1 = source.clone();
        mg1.provider = "q1:monsters/rerelease/mg1".to_string();
        mg1.family = "q1".to_string();
        mg1.program = "mg1".to_string();
        sources.push(mg1);
        let mut mg3 = source.clone();
        mg3.provider = "q1:monsters/rerelease/mg3".to_string();
        mg3.family = "q1".to_string();
        mg3.program = "mg3".to_string();
        mg3.creatures = overlay_creatures(
            source.creatures.clone(),
            crate::mg3_resources::mg3_monster_resources(),
        );
        sources.push(mg3);
    }
    sources
}
