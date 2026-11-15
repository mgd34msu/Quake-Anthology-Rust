// Q1 expansion/addon monster sources (generated from content/monsters/expansions.ts).
use crate::monster_catalog::{MonsterCreature, MonsterSourceDefinition};
use crate::q1_monster_sources::q1_monster_sources;

fn monster_scourge() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/h_scourg.mdl".to_string(), "progs/scor.mdl".to_string(), "progs/spike.mdl".to_string(), "sound/misc/null.wav".to_string(), "sound/player/udeath.wav".to_string(), "sound/scourge/idle.wav".to_string(), "sound/scourge/pain.wav".to_string(), "sound/scourge/pain2.wav".to_string(), "sound/scourge/sight.wav".to_string(), "sound/scourge/tailswng.wav".to_string(), "sound/scourge/walk.wav".to_string(), "sound/shambler/smack.wav".to_string(), "sound/weapons/rocket1i.wav".to_string()] } }

fn monster_gremlin() -> MonsterCreature { MonsterCreature { resources: vec!["progs/backpack.mdl".to_string(), "progs/bolt.mdl".to_string(), "progs/bolt2.mdl".to_string(), "progs/bolt3.mdl".to_string(), "progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/grem.mdl".to_string(), "progs/grenade.mdl".to_string(), "progs/h_grem.mdl".to_string(), "progs/laser.mdl".to_string(), "progs/missile.mdl".to_string(), "progs/s_explod.spr".to_string(), "progs/spike.mdl".to_string(), "progs/zom_gib.mdl".to_string(), "sound/demon/dhit2.wav".to_string(), "sound/grem/attack.wav".to_string(), "sound/grem/death.wav".to_string(), "sound/grem/idle.wav".to_string(), "sound/grem/sight1.wav".to_string(), "sound/items/protect3.wav".to_string(), "sound/player/udeath.wav".to_string(), "sound/weapons/bounce.wav".to_string(), "sound/weapons/grenade.wav".to_string(), "sound/weapons/guncock.wav".to_string(), "sound/weapons/lstart.wav".to_string(), "sound/weapons/r_exp3.wav".to_string(), "sound/weapons/ric1.wav".to_string(), "sound/weapons/ric2.wav".to_string(), "sound/weapons/ric3.wav".to_string(), "sound/weapons/rocket1i.wav".to_string(), "sound/weapons/sgun1.wav".to_string(), "sound/weapons/shotgn2.wav".to_string(), "sound/weapons/tink1.wav".to_string()] } }

fn monster_armagon() -> MonsterCreature { MonsterCreature { resources: vec!["progs/armabody.mdl".to_string(), "progs/armalegs.mdl".to_string(), "progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/laser.mdl".to_string(), "progs/missile.mdl".to_string(), "progs/s_explod.spr".to_string(), "sound/armagon/death.wav".to_string(), "sound/armagon/footfall.wav".to_string(), "sound/armagon/pain.wav".to_string(), "sound/armagon/repel.wav".to_string(), "sound/armagon/servo.wav".to_string(), "sound/armagon/sight.wav".to_string(), "sound/misc/longexpl.wav".to_string(), "sound/player/udeath.wav".to_string(), "sound/weapons/r_exp3.wav".to_string(), "sound/weapons/sgun1.wav".to_string()] } }

fn monster_spikemine() -> MonsterCreature { MonsterCreature { resources: vec!["progs/demon.mdl".to_string(), "progs/h_demon.mdl".to_string(), "sound/demon/ddeath.wav".to_string(), "sound/demon/dhit2.wav".to_string(), "sound/demon/djump.wav".to_string(), "sound/demon/dpain1.wav".to_string(), "sound/demon/idle1.wav".to_string(), "sound/demon/sight2.wav".to_string()] } }

fn monster_eel() -> MonsterCreature { MonsterCreature { resources: vec!["progs/eel2.mdl".to_string(), "progs/eelgib.mdl".to_string(), "progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "sound/eel/eactive1.wav".to_string(), "sound/eel/eatt1.wav".to_string(), "sound/eel/edie3r.wav".to_string(), "sound/eel/eelc5.wav".to_string(), "sound/eel/epain3.wav".to_string(), "sound/player/udeath.wav".to_string()] } }

fn monster_sword() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/sword.mdl".to_string(), "sound/knight/ksight.wav".to_string(), "sound/knight/sword1.wav".to_string(), "sound/player/axhit2.wav".to_string(), "sound/player/udeath.wav".to_string()] } }

fn monster_wrath() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/s_explod.spr".to_string(), "progs/w_ball.mdl".to_string(), "progs/wrath.mdl".to_string(), "progs/wrthgib1.mdl".to_string(), "progs/wrthgib2.mdl".to_string(), "progs/wrthgib3.mdl".to_string(), "sound/player/udeath.wav".to_string(), "sound/weapons/r_exp3.wav".to_string(), "sound/wrath/watt.wav".to_string(), "sound/wrath/wdthc.wav".to_string(), "sound/wrath/wpain.wav".to_string(), "sound/wrath/wsee.wav".to_string()] } }

fn monster_mummy() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/h_zombie.mdl".to_string(), "progs/mummy.mdl".to_string(), "progs/zom_gib.mdl".to_string(), "sound/player/udeath.wav".to_string(), "sound/zombie/z_fall.wav".to_string(), "sound/zombie/z_gib.wav".to_string(), "sound/zombie/z_hit.wav".to_string(), "sound/zombie/z_idle.wav".to_string(), "sound/zombie/z_idle1.wav".to_string(), "sound/zombie/z_miss.wav".to_string(), "sound/zombie/z_pain.wav".to_string(), "sound/zombie/z_pain1.wav".to_string(), "sound/zombie/z_shot1.wav".to_string()] } }

fn monster_super_wrath() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/s_explod.spr".to_string(), "progs/s_wrath.mdl".to_string(), "progs/s_wrtgb2.mdl".to_string(), "progs/s_wrtgb3.mdl".to_string(), "progs/w_ball.mdl".to_string(), "progs/wrthgib1.mdl".to_string(), "progs/wrthgib2.mdl".to_string(), "progs/wrthgib3.mdl".to_string(), "sound/player/udeath.wav".to_string(), "sound/s_wrath/smash.wav".to_string(), "sound/weapons/r_exp3.wav".to_string(), "sound/wrath/watt.wav".to_string(), "sound/wrath/wpain.wav".to_string(), "sound/wrath/wsee.wav".to_string()] } }

fn monster_lava_man() -> MonsterCreature { MonsterCreature { resources: vec!["progs/lavaball.mdl".to_string(), "progs/lavaman.mdl".to_string(), "sound/boss1/death.wav".to_string(), "sound/boss1/out1.wav".to_string(), "sound/boss1/sight1.wav".to_string(), "sound/boss1/throw.wav".to_string()] } }

fn monster_dragon() -> MonsterCreature { MonsterCreature { resources: vec!["progs/dragon.mdl".to_string(), "progs/drggib01.mdl".to_string(), "progs/drggib02.mdl".to_string(), "progs/drggib03.mdl".to_string(), "progs/fireball.mdl".to_string(), "progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "sound/dragon/active.wav".to_string(), "sound/dragon/attack.wav".to_string(), "sound/dragon/death.wav".to_string(), "sound/dragon/pain.wav".to_string(), "sound/dragon/see.wav".to_string(), "sound/player/udeath.wav".to_string()] } }

fn monster_morph() -> MonsterCreature { MonsterCreature { resources: vec!["progs/gib1.mdl".to_string(), "progs/gib2.mdl".to_string(), "progs/gib3.mdl".to_string(), "progs/laser.mdl".to_string(), "progs/morph_az.mdl".to_string(), "progs/morph_eg.mdl".to_string(), "progs/morph_gr.mdl".to_string(), "sound/enforcer/enfire.wav".to_string(), "sound/guard/death.wav".to_string(), "sound/guard/pain1.wav".to_string(), "sound/guard/see1.wav".to_string(), "sound/player/udeath.wav".to_string()] } }

fn hipnotic_source(edition: &str) -> MonsterSourceDefinition {
    let mut source = q1_monster_sources()[if edition == "classic" { 0 } else { 1 }].clone();
    source.provider = format!("q1:monsters/{edition}/hipnotic");
    source.program = "hipnotic".to_string();
    source.creatures.push(("monster_scourge".to_string(), monster_scourge()));
    source.creatures.push(("monster_gremlin".to_string(), monster_gremlin()));
    source.creatures.push(("monster_armagon".to_string(), monster_armagon()));
    source.creatures.push(("monster_spikemine".to_string(), monster_spikemine()));
    source
}

fn rogue_source(edition: &str) -> MonsterSourceDefinition {
    let mut source = q1_monster_sources()[if edition == "classic" { 0 } else { 1 }].clone();
    source.provider = format!("q1:monsters/{edition}/rogue");
    source.program = "rogue".to_string();
    source.creatures.push(("monster_eel".to_string(), monster_eel()));
    source.creatures.push(("monster_sword".to_string(), monster_sword()));
    source.creatures.push(("monster_wrath".to_string(), monster_wrath()));
    source.creatures.push(("monster_mummy".to_string(), monster_mummy()));
    source.creatures.push(("monster_super_wrath".to_string(), monster_super_wrath()));
    source.creatures.push(("monster_lava_man".to_string(), monster_lava_man()));
    source.creatures.push(("monster_dragon".to_string(), monster_dragon()));
    source.creatures.push(("monster_morph".to_string(), monster_morph()));
    source
}

/// `q1ExpansionMonsterSources`: hipnotic + rogue per edition.
pub fn q1_expansion_monster_sources() -> Vec<MonsterSourceDefinition> {
    vec![
        hipnotic_source("classic"),
        rogue_source("classic"),
        hipnotic_source("rerelease"),
        rogue_source("rerelease"),
    ]
}

/// `q1AddonMonsterSources`: rerelease dopa/mg1/mg3 (mg3 gains its creatures).
pub fn q1_addon_monster_sources() -> Vec<MonsterSourceDefinition> {
    let base = q1_monster_sources()[1].clone();
    let mut dopa = base.clone();
    dopa.provider = "q1:monsters/rerelease/dopa".to_string();
    dopa.program = "dopa".to_string();
    let mut mg1 = base.clone();
    mg1.provider = "q1:monsters/rerelease/mg1".to_string();
    mg1.program = "mg1".to_string();
    let mut mg3 = base.clone();
    mg3.provider = "q1:monsters/rerelease/mg3".to_string();
    mg3.program = "mg3".to_string();
    for (key, value) in crate::mg3_resources::mg3_monster_resources() {
        if !mg3.creatures.iter().any(|(name, _)| *name == key) {
            mg3.creatures.push((key, value));
        }
    }
    vec![dopa, mg1, mg3]
}

#[cfg(test)]
mod tests_exp {
    use super::*;
    #[test]
    fn sources() {
        let sources = q1_expansion_monster_sources();
        assert_eq!(sources.len(), 4);
        assert_eq!(sources[0].provider, "q1:monsters/classic/hipnotic");
        assert_eq!(sources[0].program, "hipnotic");
        assert!(sources[0].creatures.iter().any(|(name, _)| name == "monster_armagon"));
        let addons = q1_addon_monster_sources();
        assert_eq!(addons.len(), 3);
        assert_eq!(addons[0].provider, "q1:monsters/rerelease/dopa");
        assert_eq!(addons[2].program, "mg3");
    }
}
