// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 finale/obituary text kernels.
//! Port of `src/content/q1/base/messages.ts` (`classicObituaryText`,
//! `classicMonsterObituaries`) and `src/content/q1/base/finales.ts`
//! (`q1FinaleText`).

/// Classic obituary format table.
pub const OBITUARIES: [(&str, &str); 37] = [
    ("$qc_telefragged", "{0} was telefragged by {1}\n"),
    ("$qc_satans_power", "Satan's power deflects {0}'s telefrag\n"),
    ("$qc_discharge_water", "{0} discharges into the water.\n"),
    ("$qc_discharge_slime", "{0} discharges into the water.\n"),
    ("$qc_discharge_lava", "{0} discharges into the water.\n"),
    ("$qc_suicide_pin", "{0} tries to put the pin back in\n"),
    ("$qc_suicide_bored", "{0} becomes bored with life\n"),
    ("$qc_suicide_loaded", "{0} becomes bored with life\n"),
    ("$qc_ff_teammate", "{0} mows down a teammate\n"),
    ("$qc_ff_glasses", "{0} checks his glasses\n"),
    ("$qc_ff_otherteam", "{0} gets a frag for the other team\n"),
    ("$qc_ff_friend", "{0} loses another friend\n"),
    ("$qc_death_ax", "{0} was ax-murdered by {1}\n"),
    ("$qc_death_sg", "{0} chewed on {1}'s boomstick\n"),
    ("$qc_death_dbl", "{0} ate 2 loads of {1}'s buckshot\n"),
    ("$qc_death_nail", "{0} was nailed by {1}\n"),
    ("$qc_death_sng", "{0} was punctured by {1}\n"),
    ("$qc_death_gl1", "{0} was gibbed by {1}'s grenade\n"),
    ("$qc_death_gl2", "{0} eats {1}'s pineapple\n"),
    ("$qc_death_rl2", "{0} was gibbed by {1}'s rocket\n"),
    ("$qc_death_rl3", "{0} rides {1}'s rocket\n"),
    ("$qc_death_lg1", "{0} accepts {1}'s discharge\n"),
    ("$qc_death_lg2", "{0} accepts {1}'s shaft\n"),
    ("$qc_death_drown1", "{0} sleeps with the fishes\n"),
    ("$qc_death_drown2", "{0} sucks it down\n"),
    ("$qc_death_slime1", "{0} gulped a load of slime\n"),
    ("$qc_death_slime2", "{0} can't exist on slime alone\n"),
    ("$qc_death_lava1", "{0} burst into flames\n"),
    ("$qc_death_lava2", "{0} turned into hot slag\n"),
    ("$qc_death_lava3", "{0} visits the Volcano God\n"),
    ("$qc_death_squish", "{0} was squished\n"),
    ("$qc_death_hook1", "{0} was hooked by {1}\n"),
    ("$qc_death_hook2", "{0} was hooked by {1}\n"),
    ("$qc_ks_changed_teams", "{0} changed teams\n"),
    ("$qc_ks_tried_change_teams", "{0} tried to change teams\n"),
    ("$qc_death_fall", "{0} fell to his death\n"),
    ("$qc_death_died", "{0} died\n"),
];

/// Monster obituary suffixes.
pub const MONSTER_OBITUARIES: [(&str, &str); 16] = [
    ("monster_army", " was shot by a Grunt\n"),
    ("monster_demon1", " was eviscerated by a Fiend\n"),
    ("monster_dog", " was mauled by a Rottweiler\n"),
    ("monster_dragon", " was fried by a Dragon\n"),
    ("monster_enforcer", " was blasted by an Enforcer\n"),
    ("monster_fish", " was fed to the Rotfish\n"),
    ("monster_hell_knight", " was slain by a Death Knight\n"),
    ("monster_knight", " was slashed by a Knight\n"),
    ("monster_ogre", " was destroyed by an Ogre\n"),
    ("monster_oldone", " became one with Shub-Niggurath\n"),
    ("monster_shalrath", " was exploded by a Vore\n"),
    ("monster_shambler", " was smashed by a Shambler\n"),
    ("monster_tarbaby", " was slimed by a Spawn\n"),
    ("monster_vomit", " was vomited on by a Vomitus\n"),
    ("monster_wizard", " was scragged by a Scrag\n"),
    ("monster_zombie", " joins the Zombies\n"),
];

/// `classicObituaryText`: table lookup with `{N}` substitution; unknown
/// keys pass through; missing arguments substitute empty.
pub fn obituary_text(key: &str, args: &[&str]) -> String {
    let format = OBITUARIES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
        .unwrap_or(key);
    substitute(format, args)
}

fn substitute(format: &str, args: &[&str]) -> String {
    let mut result = String::new();
    let mut rest = format;
    while let Some(open) = rest.find('{') {
        result.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if after[..close].chars().all(|c| c.is_ascii_digit()) && !after[..close].is_empty() => {
                let index: usize = after[..close].parse().unwrap_or(usize::MAX);
                result.push_str(args.get(index).copied().unwrap_or(""));
                rest = &after[close + 1..];
            }
            _ => {
                result.push('{');
                rest = after;
            }
        }
    }
    result.push_str(rest);
    result
}

fn finale(key: &str) -> Option<&'static str> {
    match key {
        "$qc_finale_e1_shareware" => Some(
            "As the corpse of the monstrous entity\nChthon sinks back into the lava whence\nit rose, you grip the Rune of Earth\nMagic tightly. Now that you have\nconquered the Dimension of the Doomed,\nrealm of Earth Magic, you are ready to\ncomplete your task in the other three\nhaunted lands of Quake. Or are you? If\nyou don't register Quake, you'll never\nknow what awaits you in the Realm of\nBlack Magic, the Netherworld, and the\nElder World!",
        ),
        "$qc_finale_e1" => Some(
            "As the corpse of the monstrous entity\nChthon sinks back into the lava whence\nit rose, you grip the Rune of Earth\nMagic tightly. Now that you have\nconquered the Dimension of the Doomed,\nrealm of Earth Magic, you are ready to\ncomplete your task. A Rune of magic\npower lies at the end of each haunted\nland of Quake. Go forth, seek the\ntotality of the four Runes!",
        ),
        "$qc_finale_e2" => Some(
            "The Rune of Black Magic throbs evilly in\nyour hand and whispers dark thoughts\ninto your brain. You learn the inmost\nlore of the Hell-Mother; Shub-Niggurath!\nYou now know that she is behind all the\nterrible plotting which has led to so\nmuch death and horror. But she is not\ninviolate! Armed with this Rune, you\nrealize that once all four Runes are\ncombined, the gate to Shub-Niggurath's\nPit will open, and you can face the\nWitch-Goddess herself in her frightful\notherworld cathedral.",
        ),
        "$qc_finale_e3" => Some(
            "The charred viscera of diabolic horrors\nbubble viscously as you seize the Rune\nof Hell Magic. Its heat scorches your\nhand, and its terrible secrets blight\nyour mind. Gathering the shreds of your\ncourage, you shake the devil's shackles\nfrom your soul, and become ever more\nhard and determined to destroy the\nhideous creatures whose mere existence\nthreatens the souls and psyches of all\nthe population of Earth.",
        ),
        "$qc_finale_e4" => Some(
            "Despite the awful might of the Elder\nWorld, you have achieved the Rune of\nElder Magic, capstone of all types of\narcane wisdom. Beyond good and evil,\nbeyond life and death, the Rune\npulsates, heavy with import. Patient and\npotent, the Elder Being Shub-Niggurath\nweaves her dire plans to clear off all\nlife from the Earth, and bring her own\nfoul offspring to our world! For all the\ndwellers in these nightmare dimensions\nare her descendants! Once all Runes of\nmagic power are united, the energy\nbehind them will blast open the Gateway\nto Shub-Niggurath, and you can travel\nthere to foil the Hell-Mother's plots\nin person.",
        ),
        "$qc_finale_all_runes" => Some(
            "Now, you have all four Runes. You sense\ntremendous invisible forces moving to\nunseal ancient barriers. Shub-Niggurath\nhad hoped to use the Runes Herself to\nclear off the Earth, but now instead,\nyou will use them to enter her home and\nconfront her as an avatar of avenging\nEarth-life. If you defeat her, you will\nbe remembered forever as the savior of\nthe planet. If she conquers, it will be\nas if you had never been born.",
        ),
        "$qc_finale_end" => Some(
            "Congratulations and well done! You have\nbeaten the hideous Shub-Niggurath, and\nher hundreds of ugly changelings and\nmonsters. You have proven that your\nskill and your cunning are greater than\nall the powers of Quake. You are the\nmaster now. Id Software salutes you.",
        ),
        _ => None,
    }
}

/// Finale text: classic resolves the key table; rerelease passes through.
pub fn finale_text(classic: bool, key: &str) -> String {
    if classic {
        finale(key).unwrap_or(key).to_string()
    } else {
        key.to_string()
    }
}

/// `q1FinaleText`
pub fn q1_finale_text(edition: &str, key: &str) -> String {
    finale_text(edition == "classic", key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obituary_table_substitutes() {
        assert_eq!(obituary_text("$qc_death_ax", &["Alice", "Bob"]), "Alice was ax-murdered by Bob\n");
        assert_eq!(obituary_text("$qc_death_died", &["Alice"]), "Alice died\n");
        assert_eq!(obituary_text("$qc_death_ax", &["Alice"]), "Alice was ax-murdered by \n");
        assert_eq!(obituary_text("$unknown", &[]), "$unknown");
        assert_eq!(OBITUARIES.len(), 37);
        assert_eq!(MONSTER_OBITUARIES.len(), 16);
    }

    #[test]
    fn finale_text_resolves_classic() {
        assert!(finale_text(true, "$qc_finale_end").starts_with("Congratulations"));
        assert_eq!(finale_text(false, "$qc_finale_end"), "$qc_finale_end");
        assert_eq!(q1_finale_text("classic", "$qc_finale_e1").contains("Chthon"), true);
        assert_eq!(q1_finale_text("rerelease", "$qc_finale_e1"), "$qc_finale_e1");
    }
}
