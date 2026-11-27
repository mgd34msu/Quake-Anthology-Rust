// Q2 monster source tables (generated from content/monsters/q2*.ts).
use crate::monster_catalog::{MonsterCreature, MonsterSourceDefinition};
use crate::q1_expansion_monsters::{q1_addon_monster_sources, q1_expansion_monster_sources};
use crate::q1_monster_sources::q1_monster_sources;

fn creature(resources: Vec<String>) -> MonsterCreature {
    MonsterCreature { resources }
}

fn classic_berserk() -> MonsterCreature {
    creature(vec![
        "models/monsters/berserk/tris.md2".to_string(),
        "models/monsters/berserk/skin.pcx".to_string(),
        "models/monsters/berserk/pain.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "sound/berserk/sight.wav".to_string(),
        "sound/berserk/bersrch1.wav".to_string(),
        "sound/berserk/berpain2.wav".to_string(),
        "sound/berserk/berdeth2.wav".to_string(),
        "sound/berserk/beridle1.wav".to_string(),
        "sound/berserk/attack.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn classic_infantry() -> MonsterCreature {
    creature(vec![
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
    ])
}

fn rerelease_infantry() -> MonsterCreature {
    creature(vec![
        "sound/arm".to_string(),
        "sound/chest".to_string(),
        "sound/foot".to_string(),
        "sound/head".to_string(),
        "models/monsters/infantry/gibs/gun.pcx".to_string(),
        "sound/arm".to_string(),
        "sound/chest".to_string(),
        "sound/foot".to_string(),
        "sound/gun".to_string(),
        "sound/head".to_string(),
    ])
}

fn classic_brain() -> MonsterCreature {
    creature(vec![
        "models/monsters/brain/pain.pcx".to_string(),
        "models/monsters/brain/skin.pcx".to_string(),
        "models/monsters/brain/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/brain/brnatck1.wav".to_string(),
        "sound/brain/brnatck3.wav".to_string(),
        "sound/brain/brndeth1.wav".to_string(),
        "sound/brain/brnlens1.wav".to_string(),
        "sound/brain/brnpain1.wav".to_string(),
        "sound/brain/brnpain2.wav".to_string(),
        "sound/brain/brnsght1.wav".to_string(),
        "sound/brain/brnsrch1.wav".to_string(),
        "sound/brain/melee1.wav".to_string(),
        "sound/brain/melee2.wav".to_string(),
        "sound/brain/melee3.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_brain() -> MonsterCreature {
    creature(vec![
        "models/monsters/brain/gibs/arm.md2".to_string(),
        "models/monsters/brain/gibs/arm.pcx".to_string(),
        "models/monsters/brain/gibs/boot.md2".to_string(),
        "models/monsters/brain/gibs/boot.pcx".to_string(),
        "models/monsters/brain/gibs/chest.md2".to_string(),
        "models/monsters/brain/gibs/chest.pcx".to_string(),
        "models/monsters/brain/gibs/door.md2".to_string(),
        "models/monsters/brain/gibs/door.pcx".to_string(),
        "models/monsters/brain/gibs/head.md2".to_string(),
        "models/monsters/brain/gibs/head.pcx".to_string(),
        "models/monsters/brain/gibs/pelvis.md2".to_string(),
        "models/monsters/brain/gibs/pelvis.pcx".to_string(),
        "models/monsters/brain/pain.pcx".to_string(),
        "models/monsters/brain/skin.pcx".to_string(),
        "models/monsters/brain/tris.md2".to_string(),
        "models/monsters/parasite/segment/skin.pcx".to_string(),
        "models/monsters/parasite/segment/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/brain/brnatck1.wav".to_string(),
        "sound/brain/brnatck3.wav".to_string(),
        "sound/brain/brndeth1.wav".to_string(),
        "sound/brain/brnlens1.wav".to_string(),
        "sound/brain/brnpain1.wav".to_string(),
        "sound/brain/brnpain2.wav".to_string(),
        "sound/brain/brnsght1.wav".to_string(),
        "sound/brain/brnsrch1.wav".to_string(),
        "sound/brain/melee1.wav".to_string(),
        "sound/brain/melee2.wav".to_string(),
        "sound/brain/melee3.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn classic_flipper() -> MonsterCreature {
    creature(vec![
        "models/monsters/flipper/tris.md2".to_string(),
        "models/monsters/flipper/skin.pcx".to_string(),
        "models/monsters/flipper/pain.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "sound/flipper/flpsght1.wav".to_string(),
        "sound/flipper/flppain1.wav".to_string(),
        "sound/flipper/flppain2.wav".to_string(),
        "sound/flipper/flpdeth1.wav".to_string(),
        "sound/flipper/flpatck1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_flipper() -> MonsterCreature {
    creature(vec![
        "models/monsters/flipper/tris.md2".to_string(),
        "models/monsters/flipper/skin.pcx".to_string(),
        "models/monsters/flipper/pain.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "sound/flipper/flpsght1.wav".to_string(),
        "sound/flipper/flppain1.wav".to_string(),
        "sound/flipper/flppain2.wav".to_string(),
        "sound/flipper/flpdeth1.wav".to_string(),
        "sound/flipper/flpatck1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
    ])
}

fn classic_soldier() -> MonsterCreature {
    creature(vec![
        "models/objects/smoke/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/monsters/soldier/pain.pcx".to_string(),
        "models/monsters/soldier/skin.pcx".to_string(),
        "models/monsters/soldier/skin_lt.pcx".to_string(),
        "models/monsters/soldier/skin_ltp.pcx".to_string(),
        "models/monsters/soldier/skin_ss.pcx".to_string(),
        "models/monsters/soldier/skin_ssp.pcx".to_string(),
        "models/monsters/soldier/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/chest/skin.pcx".to_string(),
        "models/objects/gibs/chest/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/infantry/infatck3.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/soldier/solatck1.wav".to_string(),
        "sound/soldier/solatck2.wav".to_string(),
        "sound/soldier/solatck3.wav".to_string(),
        "sound/soldier/soldeth1.wav".to_string(),
        "sound/soldier/soldeth2.wav".to_string(),
        "sound/soldier/soldeth3.wav".to_string(),
        "sound/soldier/solidle1.wav".to_string(),
        "sound/soldier/solpain1.wav".to_string(),
        "sound/soldier/solpain2.wav".to_string(),
        "sound/soldier/solpain3.wav".to_string(),
        "sound/soldier/solsght1.wav".to_string(),
        "sound/soldier/solsrch1.wav".to_string(),
    ])
}

fn rerelease_soldier() -> MonsterCreature {
    creature(vec![
        "sound/soldier/solatck1.wav".to_string(),
        "sound/soldier/solatck2.wav".to_string(),
        "sound/soldier/solatck3.wav".to_string(),
        "models/objects/smoke/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/explode/rskin.pcx".to_string(),
        "models/objects/explode/skin2.pcx".to_string(),
        "models/monsters/soldier/gibs/arm.md2".to_string(),
        "models/monsters/soldier/gibs/arm.pcx".to_string(),
        "models/monsters/soldier/gibs/arm_lt.pcx".to_string(),
        "models/monsters/soldier/gibs/arm_sold01.pcx".to_string(),
        "models/monsters/soldier/gibs/arm_sold02.pcx".to_string(),
        "models/monsters/soldier/gibs/arm_sold03.pcx".to_string(),
        "models/monsters/soldier/gibs/arm_ss.pcx".to_string(),
        "models/monsters/soldier/gibs/chest.md2".to_string(),
        "models/monsters/soldier/gibs/chest.pcx".to_string(),
        "models/monsters/soldier/gibs/chest_lt.pcx".to_string(),
        "models/monsters/soldier/gibs/chest_sold01.pcx".to_string(),
        "models/monsters/soldier/gibs/chest_sold02.pcx".to_string(),
        "models/monsters/soldier/gibs/chest_sold03.pcx".to_string(),
        "models/monsters/soldier/gibs/chest_ss.pcx".to_string(),
        "models/monsters/soldier/gibs/gun.md2".to_string(),
        "models/monsters/soldier/gibs/gun.pcx".to_string(),
        "models/monsters/soldier/gibs/gun_lt.pcx".to_string(),
        "models/monsters/soldier/gibs/gun_sold01.pcx".to_string(),
        "models/monsters/soldier/gibs/gun_sold02.pcx".to_string(),
        "models/monsters/soldier/gibs/gun_sold03.pcx".to_string(),
        "models/monsters/soldier/gibs/gun_ss.pcx".to_string(),
        "models/monsters/soldier/gibs/head.md2".to_string(),
        "models/monsters/soldier/gibs/head.pcx".to_string(),
        "models/monsters/soldier/gibs/head_lt.pcx".to_string(),
        "models/monsters/soldier/gibs/head_sold01.pcx".to_string(),
        "models/monsters/soldier/gibs/head_sold02.pcx".to_string(),
        "models/monsters/soldier/gibs/head_sold03.pcx".to_string(),
        "models/monsters/soldier/gibs/head_ss.pcx".to_string(),
        "models/monsters/soldier/pain.pcx".to_string(),
        "models/monsters/soldier/skin.pcx".to_string(),
        "models/monsters/soldier/skin_lt.pcx".to_string(),
        "models/monsters/soldier/skin_ltp.pcx".to_string(),
        "models/monsters/soldier/skin_ss.pcx".to_string(),
        "models/monsters/soldier/skin_ssp.pcx".to_string(),
        "models/monsters/soldier/sold01.pcx".to_string(),
        "models/monsters/soldier/sold01_p.pcx".to_string(),
        "models/monsters/soldier/sold02.pcx".to_string(),
        "models/monsters/soldier/sold02_p.pcx".to_string(),
        "models/monsters/soldier/sold03.pcx".to_string(),
        "models/monsters/soldier/sold03_p.pcx".to_string(),
        "models/monsters/soldier/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/bone2/skin.pcx".to_string(),
        "models/objects/gibs/bone2/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/skinb.pcx".to_string(),
        "models/objects/laser/sking.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/infantry/infatck3.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/soldier/soldeth1.wav".to_string(),
        "sound/soldier/soldeth2.wav".to_string(),
        "sound/soldier/soldeth3.wav".to_string(),
        "sound/soldier/solidle1.wav".to_string(),
        "sound/soldier/solpain1.wav".to_string(),
        "sound/soldier/solpain2.wav".to_string(),
        "sound/soldier/solpain3.wav".to_string(),
        "sound/soldier/solsght1.wav".to_string(),
        "sound/soldier/solsrch1.wav".to_string(),
    ])
}

fn classic_tank() -> MonsterCreature {
    creature(vec![
        "models/objects/smoke/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/ctank/pain.pcx".to_string(),
        "models/monsters/ctank/skin.pcx".to_string(),
        "models/monsters/tank/pain.pcx".to_string(),
        "models/monsters/tank/skin.pcx".to_string(),
        "models/monsters/tank/tris.md2".to_string(),
        "models/objects/debris2/skin.pcx".to_string(),
        "models/objects/debris2/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/chest/skin.pcx".to_string(),
        "models/objects/gibs/chest/tris.md2".to_string(),
        "models/objects/gibs/gear/skin.pcx".to_string(),
        "models/objects/gibs/gear/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_metal/skin.pcx".to_string(),
        "models/objects/gibs/sm_metal/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "models/objects/rocket/skin.pcx".to_string(),
        "models/objects/rocket/tris.md2".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/tank/death.wav".to_string(),
        "sound/tank/sight1.wav".to_string(),
        "sound/tank/step.wav".to_string(),
        "sound/tank/tnkatck1.wav".to_string(),
        "sound/tank/tnkatck3.wav".to_string(),
        "sound/tank/tnkatck4.wav".to_string(),
        "sound/tank/tnkatck5.wav".to_string(),
        "sound/tank/tnkatk2a.wav".to_string(),
        "sound/tank/tnkatk2b.wav".to_string(),
        "sound/tank/tnkatk2c.wav".to_string(),
        "sound/tank/tnkatk2d.wav".to_string(),
        "sound/tank/tnkatk2e.wav".to_string(),
        "sound/tank/tnkdeth2.wav".to_string(),
        "sound/tank/tnkidle1.wav".to_string(),
        "sound/tank/tnkpain2.wav".to_string(),
        "sound/weapons/rockfly.wav".to_string(),
    ])
}

fn rerelease_tank() -> MonsterCreature {
    creature(vec![
        "models/monsters/tank/cpain.pcx".to_string(),
        "models/monsters/tank/cskin.pcx".to_string(),
        "models/monsters/tank/gibs/barm.md2".to_string(),
        "models/monsters/tank/gibs/barm.pcx".to_string(),
        "models/monsters/tank/gibs/barm_c.pcx".to_string(),
        "models/monsters/tank/gibs/chest.md2".to_string(),
        "models/monsters/tank/gibs/chest.pcx".to_string(),
        "models/monsters/tank/gibs/chest_c.pcx".to_string(),
        "models/monsters/tank/gibs/foot.md2".to_string(),
        "models/monsters/tank/gibs/foot.pcx".to_string(),
        "models/monsters/tank/gibs/foot_c.pcx".to_string(),
        "models/monsters/tank/gibs/head.md2".to_string(),
        "models/monsters/tank/gibs/head.pcx".to_string(),
        "models/monsters/tank/gibs/head_c.pcx".to_string(),
        "models/monsters/tank/gibs/thigh.md2".to_string(),
        "models/monsters/tank/gibs/thigh.pcx".to_string(),
        "models/monsters/tank/gibs/thigh_c.pcx".to_string(),
        "models/monsters/tank/pain.pcx".to_string(),
        "models/monsters/tank/skin.pcx".to_string(),
        "models/monsters/tank/tris.md2".to_string(),
        "models/objects/explode/rskin.pcx".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/explode/skin2.pcx".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/gibs/chest/skin.pcx".to_string(),
        "models/objects/gibs/chest/tris.md2".to_string(),
        "models/objects/gibs/gear/skin.pcx".to_string(),
        "models/objects/gibs/gear/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_metal/skin.pcx".to_string(),
        "models/objects/gibs/sm_metal/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/skinb.pcx".to_string(),
        "models/objects/laser/sking.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/rocket/skin.pcx".to_string(),
        "models/objects/rocket/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/smoke/tris.md2".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/tank/death.wav".to_string(),
        "sound/tank/pain.wav".to_string(),
        "sound/tank/sight1.wav".to_string(),
        "sound/tank/step.wav".to_string(),
        "sound/tank/tnkatck1.wav".to_string(),
        "sound/tank/tnkatck3.wav".to_string(),
        "sound/tank/tnkatck4.wav".to_string(),
        "sound/tank/tnkatck5.wav".to_string(),
        "sound/tank/tnkatk2a.wav".to_string(),
        "sound/tank/tnkatk2b.wav".to_string(),
        "sound/tank/tnkatk2c.wav".to_string(),
        "sound/tank/tnkatk2d.wav".to_string(),
        "sound/tank/tnkatk2e.wav".to_string(),
        "sound/tank/tnkdeth2.wav".to_string(),
        "sound/tank/tnkidle1.wav".to_string(),
        "sound/tank/tnkpain2.wav".to_string(),
        "sound/weapons/rockfly.wav".to_string(),
    ])
}

fn classic_gladiator() -> MonsterCreature {
    creature(vec![
        "models/monsters/gladiatr/pain.pcx".to_string(),
        "models/monsters/gladiatr/skin.pcx".to_string(),
        "models/monsters/gladiatr/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/gladiator/glddeth2.wav".to_string(),
        "sound/gladiator/gldidle1.wav".to_string(),
        "sound/gladiator/gldpain2.wav".to_string(),
        "sound/gladiator/gldsrch1.wav".to_string(),
        "sound/gladiator/melee1.wav".to_string(),
        "sound/gladiator/melee2.wav".to_string(),
        "sound/gladiator/melee3.wav".to_string(),
        "sound/gladiator/pain.wav".to_string(),
        "sound/gladiator/railgun.wav".to_string(),
        "sound/gladiator/sight.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_gladiator() -> MonsterCreature {
    creature(vec![
        "models/monsters/gladiatr/gibs/chest.md2".to_string(),
        "models/monsters/gladiatr/gibs/chest.pcx".to_string(),
        "models/monsters/gladiatr/gibs/chest2.pcx".to_string(),
        "models/monsters/gladiatr/gibs/head.md2".to_string(),
        "models/monsters/gladiatr/gibs/head.pcx".to_string(),
        "models/monsters/gladiatr/gibs/head2.pcx".to_string(),
        "models/monsters/gladiatr/gibs/larm.md2".to_string(),
        "models/monsters/gladiatr/gibs/larm.pcx".to_string(),
        "models/monsters/gladiatr/gibs/larm2.pcx".to_string(),
        "models/monsters/gladiatr/gibs/rarm.md2".to_string(),
        "models/monsters/gladiatr/gibs/rarm.pcx".to_string(),
        "models/monsters/gladiatr/gibs/rarm2.pcx".to_string(),
        "models/monsters/gladiatr/gibs/thigh.md2".to_string(),
        "models/monsters/gladiatr/gibs/thigh.pcx".to_string(),
        "models/monsters/gladiatr/gibs/thigh2.pcx".to_string(),
        "models/monsters/gladiatr/pain.pcx".to_string(),
        "models/monsters/gladiatr/pain2.pcx".to_string(),
        "models/monsters/gladiatr/skin.pcx".to_string(),
        "models/monsters/gladiatr/skin2.pcx".to_string(),
        "models/monsters/gladiatr/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/gladiator/death.wav".to_string(),
        "sound/gladiator/glddeth2.wav".to_string(),
        "sound/gladiator/gldidle1.wav".to_string(),
        "sound/gladiator/gldpain2.wav".to_string(),
        "sound/gladiator/gldsrch1.wav".to_string(),
        "sound/gladiator/melee1.wav".to_string(),
        "sound/gladiator/melee2.wav".to_string(),
        "sound/gladiator/melee3.wav".to_string(),
        "sound/gladiator/pain.wav".to_string(),
        "sound/gladiator/railgun.wav".to_string(),
        "sound/gladiator/sight.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/weapons/rg_hum.wav".to_string(),
    ])
}

fn classic_gunner() -> MonsterCreature {
    creature(vec![
        "models/objects/smoke/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/gunner/pain.pcx".to_string(),
        "models/monsters/gunner/skin.pcx".to_string(),
        "models/monsters/gunner/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/grenade/skin.pcx".to_string(),
        "models/objects/grenade/tris.md2".to_string(),
        "sound/gunner/death1.wav".to_string(),
        "sound/gunner/gunatck1.wav".to_string(),
        "sound/gunner/gunatck2.wav".to_string(),
        "sound/gunner/gunatck3.wav".to_string(),
        "sound/gunner/gunidle1.wav".to_string(),
        "sound/gunner/gunpain1.wav".to_string(),
        "sound/gunner/gunpain2.wav".to_string(),
        "sound/gunner/gunsrch1.wav".to_string(),
        "sound/gunner/sight1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/weapons/grenlb1b.wav".to_string(),
    ])
}

fn rerelease_gunner() -> MonsterCreature {
    creature(vec![
        "sound/gunner/gunatck2.wav".to_string(),
        "sound/gunner/gunatck3.wav".to_string(),
        "models/objects/smoke/tris.md2".to_string(),
        "models/objects/smoke/skin.pcx".to_string(),
        "models/objects/flash/tris.md2".to_string(),
        "models/objects/flash/skin.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/gunner/cpain.pcx".to_string(),
        "models/monsters/gunner/cskin.pcx".to_string(),
        "models/monsters/gunner/gibs/cchest.pcx".to_string(),
        "models/monsters/gunner/gibs/cfoot.pcx".to_string(),
        "models/monsters/gunner/gibs/cgarm.pcx".to_string(),
        "models/monsters/gunner/gibs/cgun.pcx".to_string(),
        "models/monsters/gunner/gibs/chead.pcx".to_string(),
        "models/monsters/gunner/gibs/chest.md2".to_string(),
        "models/monsters/gunner/gibs/chest.pcx".to_string(),
        "models/monsters/gunner/gibs/foot.md2".to_string(),
        "models/monsters/gunner/gibs/foot.pcx".to_string(),
        "models/monsters/gunner/gibs/garm.md2".to_string(),
        "models/monsters/gunner/gibs/garm.pcx".to_string(),
        "models/monsters/gunner/gibs/gun.md2".to_string(),
        "models/monsters/gunner/gibs/gun.pcx".to_string(),
        "models/monsters/gunner/gibs/head.md2".to_string(),
        "models/monsters/gunner/gibs/head.pcx".to_string(),
        "models/monsters/gunner/pain.pcx".to_string(),
        "models/monsters/gunner/skin.pcx".to_string(),
        "models/monsters/gunner/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/grenade/skin.pcx".to_string(),
        "models/objects/grenade/tris.md2".to_string(),
        "sound/gunner/death1.wav".to_string(),
        "sound/gunner/gunatck1.wav".to_string(),
        "sound/gunner/gunidle1.wav".to_string(),
        "sound/gunner/gunpain1.wav".to_string(),
        "sound/gunner/gunpain2.wav".to_string(),
        "sound/gunner/gunsrch1.wav".to_string(),
        "sound/gunner/sight1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/weapons/grenlb1b.wav".to_string(),
    ])
}

fn classic_parasite() -> MonsterCreature {
    creature(vec![
        "models/monsters/parasite/pain.pcx".to_string(),
        "models/monsters/parasite/skin.pcx".to_string(),
        "models/monsters/parasite/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/parasite/paratck1.wav".to_string(),
        "sound/parasite/paratck2.wav".to_string(),
        "sound/parasite/paratck3.wav".to_string(),
        "sound/parasite/paratck4.wav".to_string(),
        "sound/parasite/pardeth1.wav".to_string(),
        "sound/parasite/paridle1.wav".to_string(),
        "sound/parasite/paridle2.wav".to_string(),
        "sound/parasite/parpain1.wav".to_string(),
        "sound/parasite/parpain2.wav".to_string(),
        "sound/parasite/parsght1.wav".to_string(),
        "sound/parasite/parsrch1.wav".to_string(),
    ])
}

fn rerelease_parasite() -> MonsterCreature {
    creature(vec![
        "models/monsters/parasite/gibs/bleg.md2".to_string(),
        "models/monsters/parasite/gibs/bleg.pcx".to_string(),
        "models/monsters/parasite/gibs/chest.md2".to_string(),
        "models/monsters/parasite/gibs/chest.pcx".to_string(),
        "models/monsters/parasite/gibs/fleg.md2".to_string(),
        "models/monsters/parasite/gibs/fleg.pcx".to_string(),
        "models/monsters/parasite/gibs/head.md2".to_string(),
        "models/monsters/parasite/gibs/head.pcx".to_string(),
        "models/monsters/parasite/pain.pcx".to_string(),
        "models/monsters/parasite/segment/skin.pcx".to_string(),
        "models/monsters/parasite/segment/tris.md2".to_string(),
        "models/monsters/parasite/skin.pcx".to_string(),
        "models/monsters/parasite/tip/base.pcx".to_string(),
        "models/monsters/parasite/tip/tris.md2".to_string(),
        "models/monsters/parasite/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/parasite/paratck1.wav".to_string(),
        "sound/parasite/paratck2.wav".to_string(),
        "sound/parasite/paratck3.wav".to_string(),
        "sound/parasite/paratck4.wav".to_string(),
        "sound/parasite/pardeth1.wav".to_string(),
        "sound/parasite/paridle1.wav".to_string(),
        "sound/parasite/paridle2.wav".to_string(),
        "sound/parasite/parpain1.wav".to_string(),
        "sound/parasite/parpain2.wav".to_string(),
        "sound/parasite/parsght1.wav".to_string(),
        "sound/parasite/parsrch1.wav".to_string(),
    ])
}

fn classic_flyer() -> MonsterCreature {
    creature(vec![
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/flyer/pain.pcx".to_string(),
        "models/monsters/flyer/skin.pcx".to_string(),
        "models/monsters/flyer/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/flyer/flyatck1.wav".to_string(),
        "sound/flyer/flyatck2.wav".to_string(),
        "sound/flyer/flyatck3.wav".to_string(),
        "sound/flyer/flydeth1.wav".to_string(),
        "sound/flyer/flyidle1.wav".to_string(),
        "sound/flyer/flypain1.wav".to_string(),
        "sound/flyer/flypain2.wav".to_string(),
        "sound/flyer/flysght1.wav".to_string(),
        "sound/flyer/flysrch1.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_flyer() -> MonsterCreature {
    creature(vec![
        "sound/flyer/flyatck3.wav".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/explode/rskin.pcx".to_string(),
        "models/objects/explode/skin2.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/flyer/gibs/base.md2".to_string(),
        "models/monsters/flyer/gibs/base.pcx".to_string(),
        "models/monsters/flyer/gibs/gun.md2".to_string(),
        "models/monsters/flyer/gibs/gun.pcx".to_string(),
        "models/monsters/flyer/gibs/head.md2".to_string(),
        "models/monsters/flyer/gibs/head.pcx".to_string(),
        "models/monsters/flyer/gibs/wing.md2".to_string(),
        "models/monsters/flyer/gibs/wing.pcx".to_string(),
        "models/monsters/flyer/pain.pcx".to_string(),
        "models/monsters/flyer/skin.pcx".to_string(),
        "models/monsters/flyer/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_metal/skin.pcx".to_string(),
        "models/objects/gibs/sm_metal/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/skinb.pcx".to_string(),
        "models/objects/laser/sking.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/flyer/flyatck1.wav".to_string(),
        "sound/flyer/flyatck2.wav".to_string(),
        "sound/flyer/flydeth1.wav".to_string(),
        "sound/flyer/flyidle1.wav".to_string(),
        "sound/flyer/flypain1.wav".to_string(),
        "sound/flyer/flypain2.wav".to_string(),
        "sound/flyer/flysght1.wav".to_string(),
        "sound/flyer/flysrch1.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
    ])
}

fn classic_floater() -> MonsterCreature {
    creature(vec![
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/float/pain.pcx".to_string(),
        "models/monsters/float/skin.pcx".to_string(),
        "models/monsters/float/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/floater/fltatck1.wav".to_string(),
        "sound/floater/fltatck2.wav".to_string(),
        "sound/floater/fltatck3.wav".to_string(),
        "sound/floater/fltdeth1.wav".to_string(),
        "sound/floater/fltidle1.wav".to_string(),
        "sound/floater/fltpain1.wav".to_string(),
        "sound/floater/fltpain2.wav".to_string(),
        "sound/floater/fltsght1.wav".to_string(),
        "sound/floater/fltsrch1.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_floater() -> MonsterCreature {
    creature(vec![
        "sound/floater/fltatck1.wav".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/explode/rskin.pcx".to_string(),
        "models/objects/explode/skin2.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/float/gibs/base.md2".to_string(),
        "models/monsters/float/gibs/base.pcx".to_string(),
        "models/monsters/float/gibs/gun.md2".to_string(),
        "models/monsters/float/gibs/gun.pcx".to_string(),
        "models/monsters/float/gibs/jar.md2".to_string(),
        "models/monsters/float/gibs/jar.pcx".to_string(),
        "models/monsters/float/gibs/piece.md2".to_string(),
        "models/monsters/float/gibs/piece.pcx".to_string(),
        "models/monsters/float/pain.pcx".to_string(),
        "models/monsters/float/skin.pcx".to_string(),
        "models/monsters/float/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_metal/skin.pcx".to_string(),
        "models/objects/gibs/sm_metal/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/skinb.pcx".to_string(),
        "models/objects/laser/sking.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/floater/fltatck2.wav".to_string(),
        "sound/floater/fltatck3.wav".to_string(),
        "sound/floater/fltdeth1.wav".to_string(),
        "sound/floater/fltidle1.wav".to_string(),
        "sound/floater/fltpain1.wav".to_string(),
        "sound/floater/fltpain2.wav".to_string(),
        "sound/floater/fltsght1.wav".to_string(),
        "sound/floater/fltsrch1.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
    ])
}

fn classic_hover() -> MonsterCreature {
    creature(vec![
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/monsters/hover/pain.pcx".to_string(),
        "models/monsters/hover/skin.pcx".to_string(),
        "models/monsters/hover/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/hover/hovatck1.wav".to_string(),
        "sound/hover/hovdeth1.wav".to_string(),
        "sound/hover/hovdeth2.wav".to_string(),
        "sound/hover/hovidle1.wav".to_string(),
        "sound/hover/hovpain1.wav".to_string(),
        "sound/hover/hovpain2.wav".to_string(),
        "sound/hover/hovsght1.wav".to_string(),
        "sound/hover/hovsrch1.wav".to_string(),
        "sound/hover/hovsrch2.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
    ])
}

fn rerelease_hover() -> MonsterCreature {
    creature(vec![
        "sound/weapons/rocklx1a.wav".to_string(),
        "sound/hover/hovatck1.wav".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/objects/explode/tris.md2".to_string(),
        "models/objects/explode/skin.pcx".to_string(),
        "models/objects/explode/rskin.pcx".to_string(),
        "models/objects/explode/skin2.pcx".to_string(),
        "models/monsters/hover/gibs/chest.md2".to_string(),
        "models/monsters/hover/gibs/chest.pcx".to_string(),
        "models/monsters/hover/gibs/chestr.pcx".to_string(),
        "models/monsters/hover/gibs/foot.md2".to_string(),
        "models/monsters/hover/gibs/foot.pcx".to_string(),
        "models/monsters/hover/gibs/footr.pcx".to_string(),
        "models/monsters/hover/gibs/head.md2".to_string(),
        "models/monsters/hover/gibs/head.pcx".to_string(),
        "models/monsters/hover/gibs/headr.pcx".to_string(),
        "models/monsters/hover/gibs/ring.md2".to_string(),
        "models/monsters/hover/gibs/ring.pcx".to_string(),
        "models/monsters/hover/gibs/ringr.pcx".to_string(),
        "models/monsters/hover/pain.pcx".to_string(),
        "models/monsters/hover/rpain.pcx".to_string(),
        "models/monsters/hover/rskin.pcx".to_string(),
        "models/monsters/hover/skin.pcx".to_string(),
        "models/monsters/hover/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/sm_metal/skin.pcx".to_string(),
        "models/objects/gibs/sm_metal/tris.md2".to_string(),
        "models/objects/laser/skin.pcx".to_string(),
        "models/objects/laser/skinb.pcx".to_string(),
        "models/objects/laser/sking.pcx".to_string(),
        "models/objects/laser/tris.md2".to_string(),
        "sound/hover/hovdeth1.wav".to_string(),
        "sound/hover/hovdeth2.wav".to_string(),
        "sound/hover/hovidle1.wav".to_string(),
        "sound/hover/hovpain1.wav".to_string(),
        "sound/hover/hovpain2.wav".to_string(),
        "sound/hover/hovsght1.wav".to_string(),
        "sound/hover/hovsrch1.wav".to_string(),
        "sound/hover/hovsrch2.wav".to_string(),
        "sound/misc/lasfly.wav".to_string(),
    ])
}

fn classic_mutant() -> MonsterCreature {
    creature(vec![
        "models/monsters/mutant/pain.pcx".to_string(),
        "models/monsters/mutant/skin.pcx".to_string(),
        "models/monsters/mutant/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/mutant/mutatck1.wav".to_string(),
        "sound/mutant/mutatck2.wav".to_string(),
        "sound/mutant/mutatck3.wav".to_string(),
        "sound/mutant/mutdeth1.wav".to_string(),
        "sound/mutant/mutidle1.wav".to_string(),
        "sound/mutant/mutpain1.wav".to_string(),
        "sound/mutant/mutpain2.wav".to_string(),
        "sound/mutant/mutsght1.wav".to_string(),
        "sound/mutant/mutsrch1.wav".to_string(),
        "sound/mutant/step1.wav".to_string(),
        "sound/mutant/step2.wav".to_string(),
        "sound/mutant/step3.wav".to_string(),
        "sound/mutant/thud1.wav".to_string(),
    ])
}

fn rerelease_mutant() -> MonsterCreature {
    creature(vec![
        "models/monsters/mutant/gibs/chest.md2".to_string(),
        "models/monsters/mutant/gibs/chest.pcx".to_string(),
        "models/monsters/mutant/gibs/foot.md2".to_string(),
        "models/monsters/mutant/gibs/foot.pcx".to_string(),
        "models/monsters/mutant/gibs/hand.md2".to_string(),
        "models/monsters/mutant/gibs/hand.pcx".to_string(),
        "models/monsters/mutant/gibs/head.md2".to_string(),
        "models/monsters/mutant/gibs/head.pcx".to_string(),
        "models/monsters/mutant/pain.pcx".to_string(),
        "models/monsters/mutant/skin.pcx".to_string(),
        "models/monsters/mutant/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/mutant/mutatck1.wav".to_string(),
        "sound/mutant/mutatck2.wav".to_string(),
        "sound/mutant/mutatck3.wav".to_string(),
        "sound/mutant/mutdeth1.wav".to_string(),
        "sound/mutant/mutidle1.wav".to_string(),
        "sound/mutant/mutpain1.wav".to_string(),
        "sound/mutant/mutpain2.wav".to_string(),
        "sound/mutant/mutsght1.wav".to_string(),
        "sound/mutant/mutsrch1.wav".to_string(),
        "sound/mutant/step1.wav".to_string(),
        "sound/mutant/step2.wav".to_string(),
        "sound/mutant/step3.wav".to_string(),
        "sound/mutant/thud1.wav".to_string(),
    ])
}

fn classic_chick() -> MonsterCreature {
    creature(vec![
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/monsters/bitch/pain.pcx".to_string(),
        "models/monsters/bitch/skin.pcx".to_string(),
        "models/monsters/bitch/tris.md2".to_string(),
        "models/objects/debris2/skin.pcx".to_string(),
        "models/objects/debris2/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/head2/player.pcx".to_string(),
        "models/objects/gibs/head2/skin.pcx".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/rocket/skin.pcx".to_string(),
        "models/objects/rocket/tris.md2".to_string(),
        "sound/chick/chkatck1.wav".to_string(),
        "sound/chick/chkatck2.wav".to_string(),
        "sound/chick/chkatck3.wav".to_string(),
        "sound/chick/chkatck4.wav".to_string(),
        "sound/chick/chkatck5.wav".to_string(),
        "sound/chick/chkdeth1.wav".to_string(),
        "sound/chick/chkdeth2.wav".to_string(),
        "sound/chick/chkfall1.wav".to_string(),
        "sound/chick/chkidle1.wav".to_string(),
        "sound/chick/chkidle2.wav".to_string(),
        "sound/chick/chkpain1.wav".to_string(),
        "sound/chick/chkpain2.wav".to_string(),
        "sound/chick/chkpain3.wav".to_string(),
        "sound/chick/chksght1.wav".to_string(),
        "sound/chick/chksrch1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/weapons/rockfly.wav".to_string(),
    ])
}

fn rerelease_chick() -> MonsterCreature {
    creature(vec![
        "models/monsters/bitch/bi_pain.pcx".to_string(),
        "models/monsters/bitch/bi_sk3.pcx".to_string(),
        "models/monsters/bitch/gibs/arm.md2".to_string(),
        "models/monsters/bitch/gibs/arm.pcx".to_string(),
        "models/monsters/bitch/gibs/arm_bi.pcx".to_string(),
        "models/monsters/bitch/gibs/chest.md2".to_string(),
        "models/monsters/bitch/gibs/chest.pcx".to_string(),
        "models/monsters/bitch/gibs/chest_bi.pcx".to_string(),
        "models/monsters/bitch/gibs/foot.md2".to_string(),
        "models/monsters/bitch/gibs/foot.pcx".to_string(),
        "models/monsters/bitch/gibs/foot_bi.pcx".to_string(),
        "models/monsters/bitch/gibs/head.md2".to_string(),
        "models/monsters/bitch/gibs/head.pcx".to_string(),
        "models/monsters/bitch/gibs/head_bi.pcx".to_string(),
        "models/monsters/bitch/gibs/tube.md2".to_string(),
        "models/monsters/bitch/gibs/tube.pcx".to_string(),
        "models/monsters/bitch/gibs/tube_bi.pcx".to_string(),
        "models/monsters/bitch/pain.pcx".to_string(),
        "models/monsters/bitch/skin.pcx".to_string(),
        "models/monsters/bitch/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/r_explode/skin1.pcx".to_string(),
        "models/objects/r_explode/skin2.pcx".to_string(),
        "models/objects/r_explode/skin3.pcx".to_string(),
        "models/objects/r_explode/skin4.pcx".to_string(),
        "models/objects/r_explode/skin5.pcx".to_string(),
        "models/objects/r_explode/skin6.pcx".to_string(),
        "models/objects/r_explode/skin7.pcx".to_string(),
        "models/objects/r_explode/tris.md2".to_string(),
        "models/objects/rocket/skin.pcx".to_string(),
        "models/objects/rocket/tris.md2".to_string(),
        "sound/chick/chkatck1.wav".to_string(),
        "sound/chick/chkatck2.wav".to_string(),
        "sound/chick/chkatck3.wav".to_string(),
        "sound/chick/chkatck5.wav".to_string(),
        "sound/chick/chkdeth1.wav".to_string(),
        "sound/chick/chkdeth2.wav".to_string(),
        "sound/chick/chkidle1.wav".to_string(),
        "sound/chick/chkidle2.wav".to_string(),
        "sound/chick/chkpain1.wav".to_string(),
        "sound/chick/chkpain2.wav".to_string(),
        "sound/chick/chkpain3.wav".to_string(),
        "sound/chick/chksght1.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/weapons/rockfly.wav".to_string(),
    ])
}

fn rerelease_berserk() -> MonsterCreature {
    creature(vec![
        "models/monsters/berserk/gibs/chest.md2".to_string(),
        "models/monsters/berserk/gibs/chest.pcx".to_string(),
        "models/monsters/berserk/gibs/hammer.md2".to_string(),
        "models/monsters/berserk/gibs/hammer.pcx".to_string(),
        "models/monsters/berserk/gibs/head.md2".to_string(),
        "models/monsters/berserk/gibs/head.pcx".to_string(),
        "models/monsters/berserk/gibs/thigh.md2".to_string(),
        "models/monsters/berserk/gibs/thigh.pcx".to_string(),
        "models/monsters/berserk/pain.pcx".to_string(),
        "models/monsters/berserk/skin.pcx".to_string(),
        "models/monsters/berserk/tris.md2".to_string(),
        "models/objects/gibs/bone/skin.pcx".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/gear/skin.pcx".to_string(),
        "models/objects/gibs/gear/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/skin.pcx".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "sound/berserk/attack.wav".to_string(),
        "sound/berserk/berdeth2.wav".to_string(),
        "sound/berserk/beridle1.wav".to_string(),
        "sound/berserk/berpain2.wav".to_string(),
        "sound/berserk/bersrch1.wav".to_string(),
        "sound/berserk/jump.wav".to_string(),
        "sound/berserk/sight.wav".to_string(),
        "sound/misc/udeath.wav".to_string(),
        "sound/mutant/thud1.wav".to_string(),
        "sound/world/explod2.wav".to_string(),
    ])
}

fn environment() -> Vec<String> {
    vec![
        "sound/infantry/inflies1.wav".to_string(),
        "sound/misc/fhit3.wav".to_string(),
        "sound/player/watr_in.wav".to_string(),
        "sound/player/watr_out.wav".to_string(),
        "sound/player/lava1.wav".to_string(),
        "sound/player/lava2.wav".to_string(),
    ]
}

fn with_environment(base: Vec<String>) -> MonsterCreature {
    let mut resources = base;
    resources.extend(environment());
    MonsterCreature { resources }
}

fn classic_creatures() -> Vec<(String, MonsterCreature)> {
    vec![
        ("monster_brain".to_string(), classic_brain()),
        ("monster_flipper".to_string(), classic_flipper()),
        (
            "monster_infantry".to_string(),
            with_environment(classic_infantry().resources),
        ),
        (
            "monster_berserk".to_string(),
            with_environment(classic_berserk().resources),
        ),
        ("monster_soldier".to_string(), classic_soldier()),
        ("monster_gladiator".to_string(), classic_gladiator()),
        ("monster_gunner".to_string(), classic_gunner()),
        ("monster_parasite".to_string(), classic_parasite()),
        ("monster_flyer".to_string(), classic_flyer()),
        ("monster_floater".to_string(), classic_floater()),
        ("monster_hover".to_string(), classic_hover()),
        ("monster_mutant".to_string(), classic_mutant()),
        ("monster_chick".to_string(), classic_chick()),
        ("monster_tank".to_string(), classic_tank()),
        ("monster_soldier_light".to_string(), classic_soldier()),
        ("monster_soldier_ss".to_string(), classic_soldier()),
        ("monster_tank_commander".to_string(), classic_tank()),
    ]
}

fn rerelease_creatures() -> Vec<(String, MonsterCreature)> {
    vec![
        (
            "monster_infantry".to_string(),
            with_environment(rerelease_infantry().resources),
        ),
        ("monster_brain".to_string(), rerelease_brain()),
        ("monster_flipper".to_string(), rerelease_flipper()),
        ("monster_soldier".to_string(), rerelease_soldier()),
        ("monster_tank".to_string(), rerelease_tank()),
        ("monster_gladiator".to_string(), rerelease_gladiator()),
        ("monster_gunner".to_string(), rerelease_gunner()),
        ("monster_parasite".to_string(), rerelease_parasite()),
        ("monster_flyer".to_string(), rerelease_flyer()),
        ("monster_floater".to_string(), rerelease_floater()),
        ("monster_hover".to_string(), rerelease_hover()),
        ("monster_mutant".to_string(), rerelease_mutant()),
        ("monster_chick".to_string(), rerelease_chick()),
        ("monster_soldier_light".to_string(), rerelease_soldier()),
        ("monster_soldier_ss".to_string(), rerelease_soldier()),
        ("monster_berserk".to_string(), rerelease_berserk()),
        ("monster_tank_commander".to_string(), rerelease_tank()),
    ]
}

/// `q2RereleaseCreatures` (content/monsters/q2-rerelease.ts).
/// Delegates to the existing rerelease creature table.
pub fn q2_rerelease_creatures() -> Vec<(String, MonsterCreature)> {
    rerelease_creatures()
}

/// `q2MonsterSources`: classic and rerelease base sources (before expansion overlays).
pub fn q2_monster_sources() -> Vec<MonsterSourceDefinition> {
    vec![
        MonsterSourceDefinition {
            provider: "q2:monsters/classic/baseq2".to_string(),
            family: "q2".to_string(),
            edition: "classic".to_string(),
            program: "baseq2".to_string(),
            creatures: classic_creatures(),
        },
        MonsterSourceDefinition {
            provider: "q2:monsters/rerelease/baseq2".to_string(),
            family: "q2".to_string(),
            edition: "rerelease".to_string(),
            program: "baseq2".to_string(),
            creatures: rerelease_creatures(),
        },
    ]
}

// --- Expansion precache tables ---
fn shared_callbacks() -> Vec<String> {
    vec![
        "sound/misc/udeath.wav".to_string(),
        "sound/infantry/inflies1.wav".to_string(),
        "sound/misc/fhit3.wav".to_string(),
        "sound/player/watr_in.wav".to_string(),
        "sound/player/watr_out.wav".to_string(),
        "sound/player/lava1.wav".to_string(),
        "sound/player/lava2.wav".to_string(),
        "models/objects/gibs/bone/tris.md2".to_string(),
        "models/objects/gibs/sm_meat/tris.md2".to_string(),
        "models/objects/gibs/head2/tris.md2".to_string(),
    ]
}

fn shared_precache(classname: &str) -> Vec<String> {
    match classname {
        "monster_medic" => vec![
            "models/monsters/medic/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/medic/idle.wav".to_string(),
            "sound/medic/medatck1.wav".to_string(),
            "sound/medic/medatck2.wav".to_string(),
            "sound/medic/medatck3.wav".to_string(),
            "sound/medic/medatck4.wav".to_string(),
            "sound/medic/medatck5.wav".to_string(),
            "sound/medic/meddeth1.wav".to_string(),
            "sound/medic/medpain1.wav".to_string(),
            "sound/medic/medpain2.wav".to_string(),
            "sound/medic/medsght1.wav".to_string(),
            "sound/medic/medsrch1.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        "monster_supertank" => vec![
            "models/monsters/boss1/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/bosstank/btkdeth1.wav".to_string(),
            "sound/bosstank/btkengn1.wav".to_string(),
            "sound/bosstank/btkpain1.wav".to_string(),
            "sound/bosstank/btkpain2.wav".to_string(),
            "sound/bosstank/btkpain3.wav".to_string(),
            "sound/bosstank/btkunqv1.wav".to_string(),
            "sound/bosstank/btkunqv2.wav".to_string(),
        ],
        "monster_boss2" => vec![
            "models/monsters/boss2/tris.md2".to_string(),
            "sound/bosshovr/bhvdeth1.wav".to_string(),
            "sound/bosshovr/bhvengn1.wav".to_string(),
            "sound/bosshovr/bhvpain1.wav".to_string(),
            "sound/bosshovr/bhvpain2.wav".to_string(),
            "sound/bosshovr/bhvpain3.wav".to_string(),
            "sound/bosshovr/bhvunqv1.wav".to_string(),
        ],
        "monster_jorg" => vec![
            "models/monsters/boss3/jorg/tris.md2".to_string(),
            "models/monsters/boss3/rider/tris.md2".to_string(),
            "sound/boss3/bs3atck1.wav".to_string(),
            "sound/boss3/bs3atck2.wav".to_string(),
            "sound/boss3/bs3deth1.wav".to_string(),
            "sound/boss3/bs3idle1.wav".to_string(),
            "sound/boss3/bs3pain1.wav".to_string(),
            "sound/boss3/bs3pain2.wav".to_string(),
            "sound/boss3/bs3pain3.wav".to_string(),
            "sound/boss3/bs3srch1.wav".to_string(),
            "sound/boss3/bs3srch2.wav".to_string(),
            "sound/boss3/bs3srch3.wav".to_string(),
            "sound/boss3/d_hit.wav".to_string(),
            "sound/boss3/step1.wav".to_string(),
            "sound/boss3/step2.wav".to_string(),
            "sound/boss3/w_loop.wav".to_string(),
            "sound/boss3/xfire.wav".to_string(),
        ],
        "monster_makron" => vec![
            "models/monsters/boss3/rider/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/makron/bfg_fire.wav".to_string(),
            "sound/makron/bhit.wav".to_string(),
            "sound/makron/brain1.wav".to_string(),
            "sound/makron/death.wav".to_string(),
            "sound/makron/pain1.wav".to_string(),
            "sound/makron/pain2.wav".to_string(),
            "sound/makron/pain3.wav".to_string(),
            "sound/makron/popup.wav".to_string(),
            "sound/makron/rail_up.wav".to_string(),
            "sound/makron/spine.wav".to_string(),
            "sound/makron/step1.wav".to_string(),
            "sound/makron/step2.wav".to_string(),
            "sound/makron/voice.wav".to_string(),
            "sound/makron/voice3.wav".to_string(),
            "sound/makron/voice4.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        "monster_gekk" => vec![
            "models/monsters/gekk/tris.md2".to_string(),
            "models/objects/gekkgib/arm/tris.md2".to_string(),
            "models/objects/gekkgib/claw/tris.md2".to_string(),
            "models/objects/gekkgib/head/tris.md2".to_string(),
            "models/objects/gekkgib/leg/tris.md2".to_string(),
            "models/objects/gekkgib/pelvis/tris.md2".to_string(),
            "models/objects/gekkgib/torso/tris.md2".to_string(),
            "models/objects/loogy/tris.md2".to_string(),
            "sound/gek/gek_high.wav".to_string(),
            "sound/gek/gek_low.wav".to_string(),
            "sound/gek/gek_mid.wav".to_string(),
            "sound/gek/gk_atck1.wav".to_string(),
            "sound/gek/gk_atck2.wav".to_string(),
            "sound/gek/gk_atck3.wav".to_string(),
            "sound/gek/gk_deth1.wav".to_string(),
            "sound/gek/gk_idle1.wav".to_string(),
            "sound/gek/gk_pain1.wav".to_string(),
            "sound/gek/gk_sght1.wav".to_string(),
            "sound/gek/gk_step1.wav".to_string(),
            "sound/gek/gk_step2.wav".to_string(),
            "sound/gek/gk_step3.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/mutant/thud1.wav".to_string(),
        ],
        "monster_fixbot" => vec![
            "models/monsters/fixbot/tris.md2".to_string(),
            "sound/flyer/flydeth1.wav".to_string(),
            "sound/flyer/flypain1.wav".to_string(),
            "sound/misc/welder1.wav".to_string(),
            "sound/misc/welder2.wav".to_string(),
            "sound/misc/welder3.wav".to_string(),
        ],
        "monster_gladb" => vec![
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/gladiator/glddeth2.wav".to_string(),
            "sound/gladiator/gldidle1.wav".to_string(),
            "sound/gladiator/gldpain2.wav".to_string(),
            "sound/gladiator/gldsrch1.wav".to_string(),
            "sound/gladiator/melee1.wav".to_string(),
            "sound/gladiator/melee2.wav".to_string(),
            "sound/gladiator/melee3.wav".to_string(),
            "sound/gladiator/pain.wav".to_string(),
            "sound/gladiator/sight.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/weapons/plasshot.wav".to_string(),
        ],
        "monster_boss5" => vec![
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/bosstank/btkdeth1.wav".to_string(),
            "sound/bosstank/btkengn1.wav".to_string(),
            "sound/bosstank/btkpain1.wav".to_string(),
            "sound/bosstank/btkpain2.wav".to_string(),
            "sound/bosstank/btkpain3.wav".to_string(),
            "sound/bosstank/btkunqv1.wav".to_string(),
            "sound/bosstank/btkunqv2.wav".to_string(),
        ],
        "monster_chick_heat" => vec![
            "models/monsters/bitch/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/chick/chkatck1.wav".to_string(),
            "sound/chick/chkatck2.wav".to_string(),
            "sound/chick/chkatck3.wav".to_string(),
            "sound/chick/chkatck4.wav".to_string(),
            "sound/chick/chkatck5.wav".to_string(),
            "sound/chick/chkdeth1.wav".to_string(),
            "sound/chick/chkdeth2.wav".to_string(),
            "sound/chick/chkfall1.wav".to_string(),
            "sound/chick/chkidle1.wav".to_string(),
            "sound/chick/chkidle2.wav".to_string(),
            "sound/chick/chkpain1.wav".to_string(),
            "sound/chick/chkpain2.wav".to_string(),
            "sound/chick/chkpain3.wav".to_string(),
            "sound/chick/chksght1.wav".to_string(),
            "sound/chick/chksrch1.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        "monster_stalker" => vec![
            "models/monsters/stalker/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/stalker/death.wav".to_string(),
            "sound/stalker/idle.wav".to_string(),
            "sound/stalker/melee1.wav".to_string(),
            "sound/stalker/melee2.wav".to_string(),
            "sound/stalker/pain.wav".to_string(),
            "sound/stalker/sight.wav".to_string(),
        ],
        "monster_kamikaze" => vec![
            "models/monsters/flyer/tris.md2".to_string(),
            "sound/flyer/flyatck1.wav".to_string(),
            "sound/flyer/flyatck2.wav".to_string(),
            "sound/flyer/flyatck3.wav".to_string(),
            "sound/flyer/flydeth1.wav".to_string(),
            "sound/flyer/flyidle1.wav".to_string(),
            "sound/flyer/flypain1.wav".to_string(),
            "sound/flyer/flypain2.wav".to_string(),
            "sound/flyer/flysght1.wav".to_string(),
            "sound/flyer/flysrch1.wav".to_string(),
        ],
        "monster_daedalus" => vec![
            "models/monsters/hover/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/daedalus/daeddeth1.wav".to_string(),
            "sound/daedalus/daeddeth2.wav".to_string(),
            "sound/daedalus/daedidle1.wav".to_string(),
            "sound/daedalus/daedpain1.wav".to_string(),
            "sound/daedalus/daedpain2.wav".to_string(),
            "sound/daedalus/daedsght1.wav".to_string(),
            "sound/daedalus/daedsrch1.wav".to_string(),
            "sound/daedalus/daedsrch2.wav".to_string(),
            "sound/hover/hovatck1.wav".to_string(),
            "sound/hover/hovdeth1.wav".to_string(),
            "sound/hover/hovdeth2.wav".to_string(),
            "sound/hover/hovidle1.wav".to_string(),
            "sound/hover/hovpain1.wav".to_string(),
            "sound/hover/hovpain2.wav".to_string(),
            "sound/hover/hovsght1.wav".to_string(),
            "sound/hover/hovsrch1.wav".to_string(),
            "sound/hover/hovsrch2.wav".to_string(),
            "sound/tank/tnkatck3.wav".to_string(),
        ],
        "monster_turret" => vec![
            "models/monsters/turret/tris.md2".to_string(),
            "models/monsters/turretbase/tris.md2".to_string(),
            "models/objects/debris1/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "models/objects/rocket/tris.md2".to_string(),
            "sound/chick/chkatck2.wav".to_string(),
            "sound/infantry/infatck1.wav".to_string(),
            "sound/misc/lasfly.wav".to_string(),
            "sound/soldier/solatck2.wav".to_string(),
            "sound/weapons/rockfly.wav".to_string(),
        ],
        "monster_carrier" => vec![
            "models/monsters/carrier/tris.md2".to_string(),
            "models/monsters/flyer/tris.md2".to_string(),
            "models/objects/debris2/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "models/objects/grenade/tris.md2".to_string(),
            "models/objects/rocket/tris.md2".to_string(),
            "sound/bosshovr/bhvengn1.wav".to_string(),
            "sound/carrier/death.wav".to_string(),
            "sound/carrier/pain_lg.wav".to_string(),
            "sound/carrier/pain_md.wav".to_string(),
            "sound/carrier/pain_sm.wav".to_string(),
            "sound/carrier/sight.wav".to_string(),
            "sound/flyer/flyatck1.wav".to_string(),
            "sound/flyer/flyatck2.wav".to_string(),
            "sound/flyer/flyatck3.wav".to_string(),
            "sound/flyer/flydeth1.wav".to_string(),
            "sound/flyer/flyidle1.wav".to_string(),
            "sound/flyer/flypain1.wav".to_string(),
            "sound/flyer/flypain2.wav".to_string(),
            "sound/flyer/flysght1.wav".to_string(),
            "sound/flyer/flysrch1.wav".to_string(),
            "sound/gladiator/railgun.wav".to_string(),
            "sound/gunner/gunatck3.wav".to_string(),
            "sound/infantry/infatck1.wav".to_string(),
            "sound/medic_commander/monsterspawn1.wav".to_string(),
            "sound/tank/rocket.wav".to_string(),
            "sound/weapons/grenlb1b.wav".to_string(),
            "sound/weapons/rockfly.wav".to_string(),
        ],
        "monster_medic_commander" => vec![
            "models/monsters/medic/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/medic/idle.wav".to_string(),
            "sound/medic/medatck1.wav".to_string(),
            "sound/medic/medatck2.wav".to_string(),
            "sound/medic/medatck3.wav".to_string(),
            "sound/medic/medatck4.wav".to_string(),
            "sound/medic/medatck5.wav".to_string(),
            "sound/medic/meddeth1.wav".to_string(),
            "sound/medic/medpain1.wav".to_string(),
            "sound/medic/medpain2.wav".to_string(),
            "sound/medic/medsght1.wav".to_string(),
            "sound/medic/medsrch1.wav".to_string(),
            "sound/medic_commander/medatck2c.wav".to_string(),
            "sound/medic_commander/medatck3a.wav".to_string(),
            "sound/medic_commander/medatck4a.wav".to_string(),
            "sound/medic_commander/medatck5a.wav".to_string(),
            "sound/medic_commander/meddeth.wav".to_string(),
            "sound/medic_commander/medidle.wav".to_string(),
            "sound/medic_commander/medpain1.wav".to_string(),
            "sound/medic_commander/medpain2.wav".to_string(),
            "sound/medic_commander/medsght.wav".to_string(),
            "sound/medic_commander/medsrch.wav".to_string(),
            "sound/medic_commander/monsterspawn1.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/tank/tnkatck3.wav".to_string(),
        ],
        "monster_widow" => vec![
            "models/monsters/blackwidow/gib1/tris.md2".to_string(),
            "models/monsters/blackwidow/gib2/tris.md2".to_string(),
            "models/monsters/blackwidow/gib3/tris.md2".to_string(),
            "models/monsters/blackwidow/gib4/tris.md2".to_string(),
            "models/monsters/blackwidow/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib1/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib2/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib3/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib4/tris.md2".to_string(),
            "models/monsters/legs/tris.md2".to_string(),
            "models/monsters/stalker/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/gladiator/railgun.wav".to_string(),
            "sound/misc/bigtele.wav".to_string(),
            "sound/misc/bwidowbeamout.wav".to_string(),
            "sound/stalker/death.wav".to_string(),
            "sound/stalker/idle.wav".to_string(),
            "sound/stalker/melee1.wav".to_string(),
            "sound/stalker/melee2.wav".to_string(),
            "sound/stalker/pain.wav".to_string(),
            "sound/stalker/sight.wav".to_string(),
            "sound/tank/tnkatck3.wav".to_string(),
            "sound/widow/bw1pain1.wav".to_string(),
            "sound/widow/bw1pain2.wav".to_string(),
            "sound/widow/bw1pain3.wav".to_string(),
            "sound/widow/bwstep2.wav".to_string(),
            "sound/widow/bwstep3.wav".to_string(),
            "sound/widow/laugh.wav".to_string(),
        ],
        "monster_widow2" => vec![
            "models/monsters/blackwidow/gib1/tris.md2".to_string(),
            "models/monsters/blackwidow/gib2/tris.md2".to_string(),
            "models/monsters/blackwidow/gib3/tris.md2".to_string(),
            "models/monsters/blackwidow/gib4/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib1/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib2/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib3/tris.md2".to_string(),
            "models/monsters/blackwidow2/gib4/tris.md2".to_string(),
            "models/monsters/blackwidow2/tris.md2".to_string(),
            "models/monsters/stalker/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/chest/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "models/proj/disintegrator/tris.md2".to_string(),
            "sound/bosshovr/bhvunqv1.wav".to_string(),
            "sound/brain/brnatck3.wav".to_string(),
            "sound/infantry/melee2.wav".to_string(),
            "sound/misc/fhit3.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/parasite/paratck1.wav".to_string(),
            "sound/parasite/pardeth1.wav".to_string(),
            "sound/parasite/parpain1.wav".to_string(),
            "sound/parasite/parpain2.wav".to_string(),
            "sound/parasite/parsght1.wav".to_string(),
            "sound/tank/tnkatck3.wav".to_string(),
            "sound/weapons/disint2.wav".to_string(),
            "sound/weapons/disrupt.wav".to_string(),
            "sound/widow/bw2pain1.wav".to_string(),
            "sound/widow/bw2pain2.wav".to_string(),
            "sound/widow/bw2pain3.wav".to_string(),
            "sound/widow/death.wav".to_string(),
        ],
        _ => Vec::new(),
    }
}

fn classic_precache(classname: &str) -> Vec<String> {
    match classname {
        "monster_medic" => vec!["models/objects/gibs/head2/tris.md2".to_string()],
        "monster_supertank" => vec![
            "models/objects/gibs/chest/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
        ],
        "monster_fixbot" => vec!["sound/misc/lasfly.wav".to_string()],
        "monster_gladb" => vec![
            "models/monsters/gladb/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
        ],
        "monster_boss5" => vec![
            "models/monsters/boss5/tris.md2".to_string(),
            "models/objects/gibs/chest/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
        ],
        "monster_chick_heat" => vec!["models/objects/gibs/head2/tris.md2".to_string()],
        "monster_stalker" => vec![
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
            "models/proj/laser2/tris.md2".to_string(),
        ],
        "monster_daedalus" => vec![
            "models/objects/gibs/bone/tris.md2".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        "monster_turret" => vec!["sound/world/dr_short.wav".to_string()],
        "monster_carrier" => vec![
            "models/items/spawngro/tris.md2".to_string(),
            "models/items/spawngro2/tris.md2".to_string(),
        ],
        "monster_medic_commander" => vec![
            "models/items/spawngro/tris.md2".to_string(),
            "models/items/spawngro2/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
        ],
        "monster_widow" => vec![
            "models/items/spawngro2/tris.md2".to_string(),
            "models/proj/laser2/tris.md2".to_string(),
            "sound/bosshovr/bhvunqv1.wav".to_string(),
        ],
        "monster_widow2" => vec![
            "models/items/spawngro2/tris.md2".to_string(),
            "models/proj/laser2/tris.md2".to_string(),
        ],
        _ => Vec::new(),
    }
}

fn rerelease_precache(classname: &str) -> Vec<String> {
    match classname {
        "monster_medic" => vec![
            "models/items/spawngro3/tris.md2".to_string(),
            "models/monsters/medic/gibs/chest.md2".to_string(),
            "models/monsters/medic/gibs/gun.md2".to_string(),
            "models/monsters/medic/gibs/head.md2".to_string(),
            "models/monsters/medic/gibs/hook.md2".to_string(),
            "models/monsters/medic/gibs/leg.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/medic_commander/medatck2c.wav".to_string(),
            "sound/medic_commander/medatck3a.wav".to_string(),
            "sound/medic_commander/medatck4a.wav".to_string(),
            "sound/medic_commander/medatck5a.wav".to_string(),
            "sound/medic_commander/meddeth.wav".to_string(),
            "sound/medic_commander/medidle.wav".to_string(),
            "sound/medic_commander/medpain1.wav".to_string(),
            "sound/medic_commander/medpain2.wav".to_string(),
            "sound/medic_commander/medsght.wav".to_string(),
            "sound/medic_commander/medsrch.wav".to_string(),
            "sound/medic_commander/monsterspawn1.wav".to_string(),
            "sound/tank/tnkatck3.wav".to_string(),
        ],
        "monster_supertank" => vec![
            "models/monsters/boss1/gibs/cgun.md2".to_string(),
            "models/monsters/boss1/gibs/chest.md2".to_string(),
            "models/monsters/boss1/gibs/core.md2".to_string(),
            "models/monsters/boss1/gibs/head.md2".to_string(),
            "models/monsters/boss1/gibs/ltread.md2".to_string(),
            "models/monsters/boss1/gibs/rgun.md2".to_string(),
            "models/monsters/boss1/gibs/rtread.md2".to_string(),
            "models/monsters/boss1/gibs/tube.md2".to_string(),
            "models/objects/rocket/tris.md2".to_string(),
            "sound/gunner/gunatck3.wav".to_string(),
            "sound/infantry/infatck1.wav".to_string(),
            "sound/tank/rocket.wav".to_string(),
            "sound/weapons/railgr1a.wav".to_string(),
            "sound/weapons/rockfly.wav".to_string(),
        ],
        "monster_boss2" => vec![
            "models/monsters/boss2/gibs/chaingun.md2".to_string(),
            "models/monsters/boss2/gibs/chest.md2".to_string(),
            "models/monsters/boss2/gibs/cpu.md2".to_string(),
            "models/monsters/boss2/gibs/engine.md2".to_string(),
            "models/monsters/boss2/gibs/head.md2".to_string(),
            "models/monsters/boss2/gibs/larm.md2".to_string(),
            "models/monsters/boss2/gibs/rarm.md2".to_string(),
            "models/monsters/boss2/gibs/rocket.md2".to_string(),
            "models/monsters/boss2/gibs/spine.md2".to_string(),
            "models/monsters/boss2/gibs/wing.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/flyer/flyatck3.wav".to_string(),
            "sound/infantry/infatck1.wav".to_string(),
            "sound/tank/rocket.wav".to_string(),
        ],
        "monster_jorg" => vec![
            "models/monsters/boss3/jorg/gibs/chest.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/foot.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/gun.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/head.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/spike.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/spine.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/thigh.md2".to_string(),
            "models/monsters/boss3/jorg/gibs/tube.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/boss3/bs3atck1_end.wav".to_string(),
            "sound/boss3/bs3atck1_loop.wav".to_string(),
            "sound/makron/bfg_fire.wav".to_string(),
        ],
        "monster_gekk" => vec![
            "sound/gek/gk_atck4.wav".to_string(),
            "sound/gek/loogie_hit.wav".to_string(),
        ],
        "monster_gladb" => vec![
            "models/monsters/gladiatr/gibs/chest.md2".to_string(),
            "models/monsters/gladiatr/gibs/head.md2".to_string(),
            "models/monsters/gladiatr/gibs/larm.md2".to_string(),
            "models/monsters/gladiatr/gibs/rarm.md2".to_string(),
            "models/monsters/gladiatr/gibs/thigh.md2".to_string(),
            "models/monsters/gladiatr/tris.md2".to_string(),
            "sound/gladiator/death.wav".to_string(),
            "sound/gladiator/railgun.wav".to_string(),
            "sound/weapons/phaloop.wav".to_string(),
            "sound/weapons/rg_hum.wav".to_string(),
        ],
        "monster_boss5" => vec![
            "models/monsters/boss1/gibs/cgun.md2".to_string(),
            "models/monsters/boss1/gibs/chest.md2".to_string(),
            "models/monsters/boss1/gibs/core.md2".to_string(),
            "models/monsters/boss1/gibs/head.md2".to_string(),
            "models/monsters/boss1/gibs/ltread.md2".to_string(),
            "models/monsters/boss1/gibs/rgun.md2".to_string(),
            "models/monsters/boss1/gibs/rtread.md2".to_string(),
            "models/monsters/boss1/gibs/tube.md2".to_string(),
            "models/monsters/boss1/tris.md2".to_string(),
            "models/objects/rocket/tris.md2".to_string(),
            "sound/gunner/gunatck3.wav".to_string(),
            "sound/infantry/infatck1.wav".to_string(),
            "sound/tank/rocket.wav".to_string(),
            "sound/weapons/railgr1a.wav".to_string(),
            "sound/weapons/rockfly.wav".to_string(),
        ],
        "monster_chick_heat" => vec![
            "models/monsters/bitch/gibs/arm.md2".to_string(),
            "models/monsters/bitch/gibs/chest.md2".to_string(),
            "models/monsters/bitch/gibs/foot.md2".to_string(),
            "models/monsters/bitch/gibs/head.md2".to_string(),
            "models/monsters/bitch/gibs/tube.md2".to_string(),
            "sound/weapons/railgr1a.wav".to_string(),
        ],
        "monster_soldier_ripper" => vec![
            "models/monsters/soldier/gibs/arm.md2".to_string(),
            "models/monsters/soldier/gibs/chest.md2".to_string(),
            "models/monsters/soldier/gibs/gun.md2".to_string(),
            "models/monsters/soldier/gibs/head.md2".to_string(),
            "models/monsters/soldier/tris.md2".to_string(),
            "models/objects/boomrang/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/bone2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "sound/infantry/infatck3.wav".to_string(),
            "sound/misc/lasfly.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/soldier/solatck1.wav".to_string(),
            "sound/soldier/solatck2.wav".to_string(),
            "sound/soldier/solatck3.wav".to_string(),
            "sound/soldier/soldeth1.wav".to_string(),
            "sound/soldier/soldeth2.wav".to_string(),
            "sound/soldier/soldeth3.wav".to_string(),
            "sound/soldier/solidle1.wav".to_string(),
            "sound/soldier/solpain1.wav".to_string(),
            "sound/soldier/solpain2.wav".to_string(),
            "sound/soldier/solpain3.wav".to_string(),
            "sound/soldier/solsght1.wav".to_string(),
            "sound/soldier/solsrch1.wav".to_string(),
            "sound/weapons/hyprbd1a.wav".to_string(),
            "sound/weapons/hyprbl1a.wav".to_string(),
        ],
        "monster_soldier_hypergun" => vec![
            "models/monsters/soldier/gibs/arm.md2".to_string(),
            "models/monsters/soldier/gibs/chest.md2".to_string(),
            "models/monsters/soldier/gibs/gun.md2".to_string(),
            "models/monsters/soldier/gibs/head.md2".to_string(),
            "models/monsters/soldier/tris.md2".to_string(),
            "models/objects/boomrang/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/bone2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "sound/infantry/infatck3.wav".to_string(),
            "sound/misc/lasfly.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/soldier/solatck1.wav".to_string(),
            "sound/soldier/solatck2.wav".to_string(),
            "sound/soldier/solatck3.wav".to_string(),
            "sound/soldier/soldeth1.wav".to_string(),
            "sound/soldier/soldeth2.wav".to_string(),
            "sound/soldier/soldeth3.wav".to_string(),
            "sound/soldier/solidle1.wav".to_string(),
            "sound/soldier/solpain1.wav".to_string(),
            "sound/soldier/solpain2.wav".to_string(),
            "sound/soldier/solpain3.wav".to_string(),
            "sound/soldier/solsght1.wav".to_string(),
            "sound/soldier/solsrch1.wav".to_string(),
            "sound/weapons/hyprbd1a.wav".to_string(),
            "sound/weapons/hyprbl1a.wav".to_string(),
        ],
        "monster_soldier_lasergun" => vec![
            "models/monsters/soldier/gibs/arm.md2".to_string(),
            "models/monsters/soldier/gibs/chest.md2".to_string(),
            "models/monsters/soldier/gibs/gun.md2".to_string(),
            "models/monsters/soldier/gibs/head.md2".to_string(),
            "models/monsters/soldier/tris.md2".to_string(),
            "models/objects/boomrang/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/bone2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "sound/infantry/infatck3.wav".to_string(),
            "sound/misc/lasfly.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/soldier/solatck1.wav".to_string(),
            "sound/soldier/solatck2.wav".to_string(),
            "sound/soldier/solatck3.wav".to_string(),
            "sound/soldier/soldeth1.wav".to_string(),
            "sound/soldier/soldeth2.wav".to_string(),
            "sound/soldier/soldeth3.wav".to_string(),
            "sound/soldier/solidle1.wav".to_string(),
            "sound/soldier/solpain1.wav".to_string(),
            "sound/soldier/solpain2.wav".to_string(),
            "sound/soldier/solpain3.wav".to_string(),
            "sound/soldier/solsght1.wav".to_string(),
            "sound/soldier/solsrch1.wav".to_string(),
            "sound/weapons/hyprbd1a.wav".to_string(),
            "sound/weapons/hyprbl1a.wav".to_string(),
        ],
        "monster_stalker" => vec![
            "models/monsters/stalker/gibs/bodya.md2".to_string(),
            "models/monsters/stalker/gibs/bodyb.md2".to_string(),
            "models/monsters/stalker/gibs/claw.md2".to_string(),
            "models/monsters/stalker/gibs/foot.md2".to_string(),
            "models/monsters/stalker/gibs/head.md2".to_string(),
            "models/monsters/stalker/gibs/leg.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
        ],
        "monster_kamikaze" => vec![
            "models/monsters/flyer/gibs/base.md2".to_string(),
            "models/monsters/flyer/gibs/gun.md2".to_string(),
            "models/monsters/flyer/gibs/head.md2".to_string(),
            "models/monsters/flyer/gibs/wing.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
        ],
        "monster_daedalus" => vec![
            "models/monsters/hover/gibs/chest.md2".to_string(),
            "models/monsters/hover/gibs/foot.md2".to_string(),
            "models/monsters/hover/gibs/head.md2".to_string(),
            "models/monsters/hover/gibs/ring.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
        ],
        "monster_turret" => vec![
            "sound/turret/moved.wav".to_string(),
            "sound/turret/moving.wav".to_string(),
            "sound/weapons/chngnu1a.wav".to_string(),
        ],
        "monster_carrier" => vec![
            "models/items/spawngro3/tris.md2".to_string(),
            "models/monsters/carrier/gibs/base.md2".to_string(),
            "models/monsters/carrier/gibs/chest.md2".to_string(),
            "models/monsters/carrier/gibs/gl.md2".to_string(),
            "models/monsters/carrier/gibs/head.md2".to_string(),
            "models/monsters/carrier/gibs/lcg.md2".to_string(),
            "models/monsters/carrier/gibs/lwing.md2".to_string(),
            "models/monsters/carrier/gibs/rcg.md2".to_string(),
            "models/monsters/carrier/gibs/rwing.md2".to_string(),
            "models/monsters/carrier/gibs/spawner.md2".to_string(),
            "models/monsters/carrier/gibs/thigh.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/weapons/chngnd1a.wav".to_string(),
            "sound/weapons/chngnl1a.wav".to_string(),
            "sound/weapons/chngnu1a.wav".to_string(),
        ],
        "monster_medic_commander" => vec![
            "models/items/spawngro3/tris.md2".to_string(),
            "models/monsters/medic/gibs/chest.md2".to_string(),
            "models/monsters/medic/gibs/gun.md2".to_string(),
            "models/monsters/medic/gibs/head.md2".to_string(),
            "models/monsters/medic/gibs/hook.md2".to_string(),
            "models/monsters/medic/gibs/leg.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
        ],
        "monster_widow" => vec![
            "models/items/spawngro3/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "sound/widow/bwstep1.wav".to_string(),
        ],
        "monster_widow2" => vec![
            "models/items/spawngro3/tris.md2".to_string(),
            "models/objects/laser/tris.md2".to_string(),
            "sound/widow/bwstep1.wav".to_string(),
        ],
        "monster_arachnid" => vec![
            "models/monsters/arachnid/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/arachnid/death.wav".to_string(),
            "sound/arachnid/pain.wav".to_string(),
            "sound/arachnid/sight.wav".to_string(),
            "sound/gladiator/melee2.wav".to_string(),
            "sound/gladiator/melee3.wav".to_string(),
            "sound/gladiator/railgun.wav".to_string(),
            "sound/insane/insane11.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        "monster_guardian" => vec![
            "models/monsters/guardian/gib1.md2".to_string(),
            "models/monsters/guardian/gib2.md2".to_string(),
            "models/monsters/guardian/gib3.md2".to_string(),
            "models/monsters/guardian/gib4.md2".to_string(),
            "models/monsters/guardian/gib5.md2".to_string(),
            "models/monsters/guardian/gib6.md2".to_string(),
            "models/monsters/guardian/gib7.md2".to_string(),
            "models/monsters/guardian/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/objects/gibs/sm_metal/tris.md2".to_string(),
            "sound/weapons/hyprbl1a.wav".to_string(),
            "sound/weapons/hyprbu1a.wav".to_string(),
            "sound/weapons/laser2.wav".to_string(),
            "sound/zortemp/step.wav".to_string(),
        ],
        "monster_shambler" => vec![
            "models/monsters/shambler/tris.md2".to_string(),
            "models/objects/gibs/chest/tris.md2".to_string(),
            "models/objects/gibs/head2/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "models/proj/lightning/tris.md2".to_string(),
            "sound/misc/udeath.wav".to_string(),
            "sound/shambler/melee1.wav".to_string(),
            "sound/shambler/melee2.wav".to_string(),
            "sound/shambler/sattck1.wav".to_string(),
            "sound/shambler/sboom.wav".to_string(),
            "sound/shambler/sdeath.wav".to_string(),
            "sound/shambler/shurt2.wav".to_string(),
            "sound/shambler/sidle.wav".to_string(),
            "sound/shambler/smack.wav".to_string(),
            "sound/shambler/ssight.wav".to_string(),
        ],
        "monster_guncmdr" => vec![
            "models/monsters/gunner/gibs/chest.md2".to_string(),
            "models/monsters/gunner/gibs/foot.md2".to_string(),
            "models/monsters/gunner/gibs/garm.md2".to_string(),
            "models/monsters/gunner/gibs/gun.md2".to_string(),
            "models/monsters/gunner/gibs/head.md2".to_string(),
            "models/monsters/gunner/tris.md2".to_string(),
            "models/objects/gibs/bone/tris.md2".to_string(),
            "models/objects/gibs/gear/tris.md2".to_string(),
            "models/objects/gibs/sm_meat/tris.md2".to_string(),
            "sound/guncmdr/gcdratck1.wav".to_string(),
            "sound/guncmdr/gcdratck2.wav".to_string(),
            "sound/guncmdr/gcdratck3.wav".to_string(),
            "sound/guncmdr/gcdrdeath1.wav".to_string(),
            "sound/guncmdr/gcdridle1.wav".to_string(),
            "sound/guncmdr/gcdrpain1.wav".to_string(),
            "sound/guncmdr/gcdrpain2.wav".to_string(),
            "sound/guncmdr/gcdrsrch1.wav".to_string(),
            "sound/guncmdr/sight1.wav".to_string(),
            "sound/misc/udeath.wav".to_string(),
        ],
        _ => Vec::new(),
    }
}

/// `precached`: add shared + edition precaches with conditional extras.
pub fn precached(
    creatures: Vec<(String, MonsterCreature)>,
    edition: &str,
) -> Vec<(String, MonsterCreature)> {
    let mut result: Vec<(String, MonsterCreature)> = Vec::new();
    for (classname, creature) in creatures {
        let mut resources: Vec<String> = Vec::new();
        for resource in creature
            .resources
            .iter()
            .chain(shared_callbacks().iter())
            .chain(shared_precache(&classname).iter())
            .chain(
                (if edition == "classic" {
                    classic_precache(&classname)
                } else {
                    rerelease_precache(&classname)
                })
                .iter(),
            )
        {
            if !resources.contains(resource) {
                resources.push(resource.clone());
            }
        }
        for step in 1..=4 {
            if edition == "rerelease"
                && (classname == "monster_medic" || classname == "monster_medic_commander")
            {
                let step = format!("sound/player/step{step}.wav");
                if !resources.contains(&step) {
                    resources.push(step);
                }
            }
        }
        if classname == "monster_turret"
            && !resources.contains(&"sound/world/dr_short.wav".to_string())
        {
            resources.push("sound/world/dr_short.wav".to_string());
        }
        if classname == "monster_makron" && !resources.contains(&"sprites/s_bfg1.sp2".to_string()) {
            resources.push("sprites/s_bfg1.sp2".to_string());
        }
        if resources.contains(&"models/objects/laser/tris.md2".to_string())
            && !resources.contains(&"sound/misc/lasfly.wav".to_string())
        {
            resources.push("sound/misc/lasfly.wav".to_string());
        }
        if resources.contains(&"models/objects/rocket/tris.md2".to_string()) {
            for resource in [
                "sound/weapons/rockfly.wav",
                "models/objects/debris2/tris.md2",
            ] {
                if !resources.contains(&resource.to_string()) {
                    resources.push(resource.to_string());
                }
            }
        }
        if resources.contains(&"models/objects/grenade/tris.md2".to_string())
            && !resources.contains(&"sound/weapons/grenlb1b.wav".to_string())
        {
            resources.push("sound/weapons/grenlb1b.wav".to_string());
        }
        if resources.contains(&"sprites/s_bfg1.sp2".to_string()) {
            for resource in [
                "sprites/s_bfg3.sp2",
                "sound/weapons/bfg__l1a.wav",
                "sound/weapons/bfg__x1b.wav",
            ] {
                if !resources.contains(&resource.to_string()) {
                    resources.push(resource.to_string());
                }
            }
        }
        result.push((classname, MonsterCreature { resources }));
    }
    // Dependency closure for selected classes.
    let ordinary = q2_monster_sources();
    let base: Vec<(String, MonsterCreature)> = if edition == "classic" {
        ordinary[0].creatures.clone()
    } else {
        ordinary[1].creatures.clone()
    };
    let available: Vec<(String, MonsterCreature)> =
        base.into_iter().chain(result.iter().cloned()).collect();
    for (classname, dependencies) in [
        ("monster_jorg", vec!["monster_makron".to_string()]),
        ("monster_carrier", vec!["monster_flyer".to_string()]),
        ("monster_widow", vec!["monster_stalker".to_string()]),
        ("monster_widow2", vec!["monster_stalker".to_string()]),
        (
            "monster_medic_commander",
            vec![
                "monster_soldier_light".to_string(),
                "monster_soldier".to_string(),
                "monster_soldier_ss".to_string(),
                "monster_infantry".to_string(),
                "monster_gunner".to_string(),
                "monster_medic".to_string(),
                "monster_gladiator".to_string(),
            ],
        ),
    ] {
        if let Some(entry) = result.iter_mut().find(|(name, _)| name == classname) {
            for dependency in dependencies {
                if let Some(dep) = available.iter().find(|(name, _)| name == &dependency) {
                    for resource in dep.1.resources.clone() {
                        if !entry.1.resources.contains(&resource) {
                            entry.1.resources.push(resource);
                        }
                    }
                }
            }
        }
    }
    result
}

fn model_creature(resources: Vec<String>) -> MonsterCreature {
    MonsterCreature { resources }
}

fn base_additional() -> Vec<(String, MonsterCreature)> {
    vec![
        (
            "monster_medic".to_string(),
            model_creature(vec!["models/monsters/medic/tris.md2".to_string()]),
        ),
        (
            "monster_supertank".to_string(),
            model_creature(vec!["models/monsters/boss1/tris.md2".to_string()]),
        ),
        (
            "monster_boss2".to_string(),
            model_creature(vec!["models/monsters/boss2/tris.md2".to_string()]),
        ),
        (
            "monster_jorg".to_string(),
            model_creature(vec![
                "models/monsters/boss3/rider/tris.md2".to_string(),
                "models/monsters/boss3/jorg/tris.md2".to_string(),
                "sprites/s_bfg1.sp2".to_string(),
            ]),
        ),
        (
            "monster_makron".to_string(),
            model_creature(vec!["models/monsters/boss3/rider/tris.md2".to_string()]),
        ),
    ]
}

fn xatrix_extra() -> Vec<(String, MonsterCreature)> {
    vec![
        (
            "monster_gekk".to_string(),
            model_creature(vec![
                "models/monsters/gekk/tris.md2".to_string(),
                "models/objects/loogy/tris.md2".to_string(),
            ]),
        ),
        (
            "monster_fixbot".to_string(),
            model_creature(vec!["models/monsters/fixbot/tris.md2".to_string()]),
        ),
        (
            "monster_gladb".to_string(),
            model_creature(vec![
                "models/monsters/gladb/tris.md2".to_string(),
                "sprites/s_photon.sp2".to_string(),
            ]),
        ),
        (
            "monster_boss5".to_string(),
            model_creature(vec!["models/monsters/boss5/tris.md2".to_string()]),
        ),
        (
            "monster_chick_heat".to_string(),
            model_creature(vec!["models/monsters/bitch/tris.md2".to_string()]),
        ),
        (
            "monster_soldier_ripper".to_string(),
            model_creature(vec![
                "models/monsters/soldierh/tris.md2".to_string(),
                "models/objects/boomrang/tris.md2".to_string(),
            ]),
        ),
        (
            "monster_soldier_hypergun".to_string(),
            model_creature(vec!["models/monsters/soldierh/tris.md2".to_string()]),
        ),
        (
            "monster_soldier_lasergun".to_string(),
            model_creature(vec!["models/monsters/soldierh/tris.md2".to_string()]),
        ),
    ]
}

fn rogue_extra() -> Vec<(String, MonsterCreature)> {
    vec![
        (
            "monster_stalker".to_string(),
            model_creature(vec!["models/monsters/stalker/tris.md2".to_string()]),
        ),
        (
            "monster_kamikaze".to_string(),
            model_creature(vec!["models/monsters/flyer/tris.md2".to_string()]),
        ),
        (
            "monster_daedalus".to_string(),
            model_creature(vec!["models/monsters/hover/tris.md2".to_string()]),
        ),
        (
            "monster_turret".to_string(),
            model_creature(vec!["models/monsters/turret/tris.md2".to_string()]),
        ),
        (
            "monster_carrier".to_string(),
            model_creature(vec![
                "models/monsters/carrier/tris.md2".to_string(),
                "models/monsters/flyer/tris.md2".to_string(),
                "models/objects/grenade/tris.md2".to_string(),
            ]),
        ),
        (
            "monster_medic_commander".to_string(),
            model_creature(vec!["models/monsters/medic/tris.md2".to_string()]),
        ),
        (
            "monster_widow".to_string(),
            model_creature(vec![
                "models/monsters/blackwidow/tris.md2".to_string(),
                "models/monsters/stalker/tris.md2".to_string(),
            ]),
        ),
        (
            "monster_widow2".to_string(),
            model_creature(vec![
                "models/monsters/blackwidow2/tris.md2".to_string(),
                "models/monsters/stalker/tris.md2".to_string(),
                "models/proj/disintegrator/tris.md2".to_string(),
            ]),
        ),
    ]
}

fn rerelease_extra() -> Vec<(String, MonsterCreature)> {
    vec![
        (
            "monster_arachnid".to_string(),
            model_creature(vec!["models/monsters/arachnid/tris.md2".to_string()]),
        ),
        (
            "monster_guardian".to_string(),
            model_creature(vec!["models/monsters/guardian/tris.md2".to_string()]),
        ),
        (
            "monster_shambler".to_string(),
            model_creature(vec!["models/monsters/shambler/tris.md2".to_string()]),
        ),
        (
            "monster_guncmdr".to_string(),
            model_creature(vec![
                "models/monsters/gunner/tris.md2".to_string(),
                "models/objects/grenade/tris.md2".to_string(),
            ]),
        ),
    ]
    .into_iter()
    .chain([
        (
            "monster_gladb".to_string(),
            model_creature(vec![
                "models/monsters/gladiatr/tris.md2".to_string(),
                "sprites/s_photon.sp2".to_string(),
            ]),
        ),
        (
            "monster_boss5".to_string(),
            model_creature(vec![
                "models/monsters/boss1/tris.md2".to_string(),
                "models/objects/rocket/tris.md2".to_string(),
            ]),
        ),
    ])
    .collect()
}

/// `q2ExpandedClassicCreatures`.
pub fn q2_expanded_classic_creatures() -> Vec<(String, MonsterCreature)> {
    precached(base_additional(), "classic")
}

/// `q2ExpandedBaseCreatures`: rerelease with xatrix-minus-soldiers + rogue + rerelease extras.
pub fn q2_expanded_base_creatures() -> Vec<(String, MonsterCreature)> {
    let mut combined = base_additional();
    combined.extend(xatrix_extra().into_iter().filter(|(name, _)| {
        ![
            "monster_soldier_ripper",
            "monster_soldier_hypergun",
            "monster_soldier_lasergun",
        ]
        .contains(&name.as_str())
    }));
    combined.extend(rogue_extra());
    combined.extend(rerelease_extra());
    precached(combined, "rerelease")
}

fn overlay(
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

/// `q2ExpansionSources`: classic xatrix/rogue (precached) + rerelease xatrix/rogue/mg2.
pub fn q2_expansion_sources() -> Vec<MonsterSourceDefinition> {
    let sources = q2_monster_sources();
    let classic = sources[0].creatures.clone();
    let rerelease = sources[1].creatures.clone();
    let mut classic_combined = classic.clone();
    classic_combined.extend(base_additional());
    classic_combined.extend(xatrix_extra());
    let classic_rogue = {
        let mut combined = classic.clone();
        combined.extend(base_additional());
        combined.extend(rogue_extra());
        combined
    };
    vec![
        MonsterSourceDefinition {
            provider: "q2:monsters/classic/xatrix".to_string(),
            family: "q2".to_string(),
            edition: "classic".to_string(),
            program: "xatrix".to_string(),
            creatures: precached(classic_combined, "classic"),
        },
        MonsterSourceDefinition {
            provider: "q2:monsters/classic/rogue".to_string(),
            family: "q2".to_string(),
            edition: "classic".to_string(),
            program: "rogue".to_string(),
            creatures: precached(classic_rogue, "classic"),
        },
        MonsterSourceDefinition {
            provider: "q2:monsters/rerelease/xatrix".to_string(),
            family: "q2".to_string(),
            edition: "rerelease".to_string(),
            program: "xatrix".to_string(),
            creatures: overlay(rerelease.clone(), q2_expanded_base_creatures()),
        },
        MonsterSourceDefinition {
            provider: "q2:monsters/rerelease/rogue".to_string(),
            family: "q2".to_string(),
            edition: "rerelease".to_string(),
            program: "rogue".to_string(),
            creatures: overlay(rerelease.clone(), q2_expanded_base_creatures()),
        },
        MonsterSourceDefinition {
            provider: "q2:monsters/rerelease/mg2".to_string(),
            family: "q2".to_string(),
            edition: "rerelease".to_string(),
            program: "mg2".to_string(),
            creatures: overlay(rerelease.clone(), q2_expanded_base_creatures()),
        },
    ]
}

/// `monsterSources`: q1 + q2 base (with expansion overlays) + q1 expansions
/// + q1 addons + q2 expansions.
pub fn monster_sources() -> Vec<MonsterSourceDefinition> {
    let mut all = q1_monster_sources();
    let mut q2_sources = q2_monster_sources();
    for source in &mut q2_sources {
        let expanded = if source.edition == "rerelease" {
            q2_expanded_base_creatures()
        } else {
            q2_expanded_classic_creatures()
        };
        source.creatures = overlay(source.creatures.clone(), expanded);
    }
    all.extend(q2_sources);
    all.extend(q1_expansion_monster_sources());
    all.extend(q1_addon_monster_sources());
    all.extend(q2_expansion_sources());
    all
}
