// Q1 monster source tables (generated from content/monsters/q1.ts).
use crate::monster_catalog::{MonsterCreature, MonsterSourceDefinition};

fn fish() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/fish.mdl".to_string(),
            "sound/fish/death.wav".to_string(),
            "sound/fish/bite.wav".to_string(),
            "sound/fish/idle.wav".to_string(),
        ],
    }
}

fn army() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/soldier.mdl".to_string(),
            "progs/h_guard.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/backpack.mdl".to_string(),
            "sound/soldier/death1.wav".to_string(),
            "sound/soldier/idle.wav".to_string(),
            "sound/soldier/pain1.wav".to_string(),
            "sound/soldier/pain2.wav".to_string(),
            "sound/soldier/sattck1.wav".to_string(),
            "sound/soldier/sight1.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/lock4.wav".to_string(),
        ],
    }
}

fn dog() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/dog.mdl".to_string(),
            "progs/h_dog.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "sound/dog/dattack1.wav".to_string(),
            "sound/dog/ddeath.wav".to_string(),
            "sound/dog/dpain1.wav".to_string(),
            "sound/dog/dsight.wav".to_string(),
            "sound/dog/idle.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn enforcer() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/enforcer.mdl".to_string(),
            "progs/h_mega.mdl".to_string(),
            "progs/laser.mdl".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/backpack.mdl".to_string(),
            "sound/enforcer/death1.wav".to_string(),
            "sound/enforcer/enfire.wav".to_string(),
            "sound/enforcer/enfstop.wav".to_string(),
            "sound/enforcer/idle1.wav".to_string(),
            "sound/enforcer/pain1.wav".to_string(),
            "sound/enforcer/pain2.wav".to_string(),
            "sound/enforcer/sight1.wav".to_string(),
            "sound/enforcer/sight2.wav".to_string(),
            "sound/enforcer/sight3.wav".to_string(),
            "sound/enforcer/sight4.wav".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/lock4.wav".to_string(),
        ],
    }
}

fn knight() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/knight.mdl".to_string(),
            "progs/h_knight.mdl".to_string(),
            "sound/knight/kdeath.wav".to_string(),
            "sound/knight/khurt.wav".to_string(),
            "sound/knight/ksight.wav".to_string(),
            "sound/knight/sword1.wav".to_string(),
            "sound/knight/sword2.wav".to_string(),
            "sound/knight/idle.wav".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn demon() -> MonsterCreature {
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
            "progs/gib1.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn ogre() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/ogre.mdl".to_string(),
            "progs/h_ogre.mdl".to_string(),
            "progs/grenade.mdl".to_string(),
            "sound/ogre/ogdrag.wav".to_string(),
            "sound/ogre/ogdth.wav".to_string(),
            "sound/ogre/ogidle.wav".to_string(),
            "sound/ogre/ogidle2.wav".to_string(),
            "sound/ogre/ogpain1.wav".to_string(),
            "sound/ogre/ogsawatk.wav".to_string(),
            "sound/ogre/ogwake.wav".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "progs/backpack.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/grenade.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
            "sound/weapons/bounce.wav".to_string(),
            "sound/weapons/lock4.wav".to_string(),
        ],
    }
}

fn hellknight() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/hknight.mdl".to_string(),
            "progs/k_spike.mdl".to_string(),
            "progs/h_hellkn.mdl".to_string(),
            "sound/hknight/attack1.wav".to_string(),
            "sound/hknight/death1.wav".to_string(),
            "sound/hknight/pain1.wav".to_string(),
            "sound/hknight/sight1.wav".to_string(),
            "sound/hknight/hit.wav".to_string(),
            "sound/hknight/slash1.wav".to_string(),
            "sound/hknight/idle.wav".to_string(),
            "sound/hknight/grunt.wav".to_string(),
            "sound/knight/sword1.wav".to_string(),
            "sound/knight/sword2.wav".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn shambler() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/shambler.mdl".to_string(),
            "progs/s_light.mdl".to_string(),
            "progs/h_shams.mdl".to_string(),
            "progs/bolt.mdl".to_string(),
            "sound/shambler/sattck1.wav".to_string(),
            "sound/shambler/sboom.wav".to_string(),
            "sound/shambler/sdeath.wav".to_string(),
            "sound/shambler/shurt2.wav".to_string(),
            "sound/shambler/sidle.wav".to_string(),
            "sound/shambler/ssight.wav".to_string(),
            "sound/shambler/melee1.wav".to_string(),
            "sound/shambler/melee2.wav".to_string(),
            "sound/shambler/smack.wav".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn wizard() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/wizard.mdl".to_string(),
            "progs/h_wizard.mdl".to_string(),
            "progs/w_spike.mdl".to_string(),
            "sound/wizard/hit.wav".to_string(),
            "sound/wizard/wattack.wav".to_string(),
            "sound/wizard/wdeath.wav".to_string(),
            "sound/wizard/widle1.wav".to_string(),
            "sound/wizard/widle2.wav".to_string(),
            "sound/wizard/wpain.wav".to_string(),
            "sound/wizard/wsight.wav".to_string(),
            "progs/gib2.mdl".to_string(),
            "sound/player/udeath.wav".to_string(),
        ],
    }
}

fn shalrath() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/shalrath.mdl".to_string(),
            "progs/h_shal.mdl".to_string(),
            "progs/v_spike.mdl".to_string(),
            "sound/shalrath/attack.wav".to_string(),
            "sound/shalrath/attack2.wav".to_string(),
            "sound/shalrath/death.wav".to_string(),
            "sound/shalrath/idle.wav".to_string(),
            "sound/shalrath/pain.wav".to_string(),
            "sound/shalrath/sight.wav".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
            "progs/s_explod.spr".to_string(),
            "sound/player/udeath.wav".to_string(),
            "sound/weapons/r_exp3.wav".to_string(),
        ],
    }
}

fn tarbaby() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/tarbaby.mdl".to_string(),
            "sound/blob/death1.wav".to_string(),
            "sound/blob/hit1.wav".to_string(),
            "sound/blob/land1.wav".to_string(),
            "sound/blob/sight1.wav".to_string(),
        ],
    }
}

fn zombie() -> MonsterCreature {
    MonsterCreature {
        resources: vec![
            "progs/zombie.mdl".to_string(),
            "progs/h_zombie.mdl".to_string(),
            "progs/zom_gib.mdl".to_string(),
            "sound/zombie/z_idle.wav".to_string(),
            "sound/zombie/z_idle1.wav".to_string(),
            "sound/zombie/z_shot1.wav".to_string(),
            "sound/zombie/z_gib.wav".to_string(),
            "sound/zombie/z_pain.wav".to_string(),
            "sound/zombie/z_pain1.wav".to_string(),
            "sound/zombie/z_fall.wav".to_string(),
            "sound/zombie/z_miss.wav".to_string(),
            "sound/zombie/z_hit.wav".to_string(),
            "sound/zombie/idle_w2.wav".to_string(),
            "progs/gib1.mdl".to_string(),
            "progs/gib2.mdl".to_string(),
            "progs/gib3.mdl".to_string(),
        ],
    }
}

fn ordinary_creatures() -> Vec<(String, MonsterCreature)> {
    vec![
        ("monster_fish".to_string(), fish()),
        ("monster_army".to_string(), army()),
        ("monster_dog".to_string(), dog()),
        ("monster_enforcer".to_string(), enforcer()),
        ("monster_knight".to_string(), knight()),
        ("monster_demon1".to_string(), demon()),
        ("monster_ogre".to_string(), ogre()),
        ("monster_ogre_marksman".to_string(), ogre()),
        ("monster_hell_knight".to_string(), hellknight()),
        ("monster_shambler".to_string(), shambler()),
        ("monster_wizard".to_string(), wizard()),
        ("monster_shalrath".to_string(), shalrath()),
        ("monster_tarbaby".to_string(), tarbaby()),
        ("monster_zombie".to_string(), zombie()),
    ]
}

/// `q1MonsterSources`: classic and rerelease id1 sources.
pub fn q1_monster_sources() -> Vec<MonsterSourceDefinition> {
    vec![
        MonsterSourceDefinition {
            provider: "q1:monsters/classic/id1".to_string(),
            family: "q1".to_string(),
            edition: "classic".to_string(),
            program: "id1".to_string(),
            creatures: ordinary_creatures(),
        },
        MonsterSourceDefinition {
            provider: "q1:monsters/rerelease/id1".to_string(),
            family: "q1".to_string(),
            edition: "rerelease".to_string(),
            program: "id1".to_string(),
            creatures: ordinary_creatures(),
        },
    ]
}
