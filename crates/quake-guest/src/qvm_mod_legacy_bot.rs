// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy QVM game imports.
//! Port of `src/compat/qvm/legacy-bot-abi.ts`
//! (`decodeLegacyQvmGameImport`): Q3 1.16n/1.17 `g_public.h`
//! symbolic imports; SDK wrappers and `botlib.h` define the
//! argument ABI. Codes 0..=45 decode through the modern
//! `QvmGameImport` table; the legacy botlib ranges decode through
//! the 1.16n table below (note the EA range numbering differs
//! from the modern enum: legacy 406..=426 map to modern
//! EA_GESTURE(404)..EA_RESET_INPUT(423) by member, not by word).

/// Modern QVM game import names indexed by word (0..=45).
pub const MODERN_IMPORTS: [&str; 46] = [
    "G_PRINT",
    "G_ERROR",
    "G_MILLISECONDS",
    "G_CVAR_REGISTER",
    "G_CVAR_UPDATE",
    "G_CVAR_SET",
    "G_CVAR_VARIABLE_INTEGER_VALUE",
    "G_CVAR_VARIABLE_STRING_BUFFER",
    "G_ARGC",
    "G_ARGV",
    "G_FS_FOPEN_FILE",
    "G_FS_READ",
    "G_FS_WRITE",
    "G_FS_FCLOSE_FILE",
    "G_SEND_CONSOLE_COMMAND",
    "G_LOCATE_GAME_DATA",
    "G_DROP_CLIENT",
    "G_SEND_SERVER_COMMAND",
    "G_SET_CONFIGSTRING",
    "G_GET_CONFIGSTRING",
    "G_GET_USERINFO",
    "G_SET_USERINFO",
    "G_GET_SERVERINFO",
    "G_SET_BRUSH_MODEL",
    "G_TRACE",
    "G_POINT_CONTENTS",
    "G_IN_PVS",
    "G_IN_PVS_IGNORE_PORTALS",
    "G_ADJUST_AREA_PORTAL_STATE",
    "G_AREAS_CONNECTED",
    "G_LINKENTITY",
    "G_UNLINKENTITY",
    "G_ENTITIES_IN_BOX",
    "G_ENTITY_CONTACT",
    "G_BOT_ALLOCATE_CLIENT",
    "G_BOT_FREE_CLIENT",
    "G_GET_USERCMD",
    "G_GET_ENTITY_TOKEN",
    "G_FS_GETFILELIST",
    "G_DEBUG_POLYGON_CREATE",
    "G_DEBUG_POLYGON_DELETE",
    "G_REAL_TIME",
    "G_SNAPVECTOR",
    "G_TRACECAPSULE",
    "G_ENTITY_CONTACTCAPSULE",
    "G_FS_SEEK",
];

/// Legacy botlib table: legacy code -> modern member value.
pub const LEGACY_BOT_IMPORTS: &[(i32, i32)] = &[
    (200, 200), // BOTLIB_SETUP
    (201, 201),
    (202, 202),
    (203, 203),
    (204, 204),
    (205, 205),
    (206, 206),
    (207, 207),
    (208, 208),
    (209, 209),
    (210, 210),
    (211, 211),
    (303, 303), // BOTLIB_AAS_ENTITY_INFO
    (304, 304),
    (305, 305),
    (306, 306),
    (307, 307),
    (308, 308),
    (309, 309),
    (310, 310),
    (311, 311),
    (312, 312),
    (313, 313),
    (314, 314),
    (315, 315),
    (316, 316),
    (317, 317),
    (318, 318),
    (400, 400), // BOTLIB_EA_SAY
    (401, 401),
    (406, 404), // BOTLIB_EA_GESTURE (legacy numbering)
    (407, 402), // BOTLIB_EA_COMMAND
    (408, 416), // BOTLIB_EA_SELECT_WEAPON
    (409, 405), // BOTLIB_EA_TALK
    (410, 406), // BOTLIB_EA_ATTACK
    (411, 407), // BOTLIB_EA_USE
    (412, 408), // BOTLIB_EA_RESPAWN
    (413, 417), // BOTLIB_EA_JUMP
    (414, 418), // BOTLIB_EA_DELAYED_JUMP
    (415, 409), // BOTLIB_EA_CROUCH
    (416, 410),
    (417, 411),
    (418, 412),
    (419, 413),
    (420, 414),
    (421, 415),
    (422, 419),
    (423, 420),
    (424, 421),
    (425, 422),
    (426, 423),
    (500, 500), // BOTLIB_AI_LOAD_CHARACTER
    (501, 501),
    (502, 502),
    (503, 503),
    (504, 504),
    (505, 505),
    (506, 506),
    (507, 507),
    (508, 508),
    (509, 509),
    (510, 510),
    (511, 511),
    (512, 512),
    (513, 513),
    (514, 514),
    (515, 515),
    (516, 516),
    (517, 517),
    (518, 518),
    (519, 519),
    (520, 520),
    (521, 521),
    (522, 522),
    (523, 523),
    (524, 524),
    (525, 525),
    (526, 526),
    (527, 527),
    (528, 528),
    (529, 529),
    (530, 530),
    (531, 531),
    (532, 532),
    (533, 533),
    (534, 534),
    (535, 535),
    (536, 536),
    (537, 537),
    (538, 538),
    (539, 539),
    (540, 540),
    (541, 541),
    (542, 542),
    (543, 543),
    (544, 544),
    (545, 545),
    (546, 546),
    (547, 547),
    (548, 548),
    (549, 549),
    (550, 550),
    (551, 551),
    (552, 552),
    (553, 553),
    (554, 554),
    (555, 555),
    (556, 556),
    (557, 557),
    (558, 558),
    (559, 559),
    (560, 560),
    (561, 561),
    (562, 562),
    (563, 563),
    (564, 564),
    (565, 565),
    (566, 566),
    (567, 567),
    (568, 568),
    (569, 569),
    (570, 570),
    (571, 571),
    (572, 572),
];

/// `decodeLegacyQvmGameImport`: the modern word where the legacy
/// table renumbers the member, else the word itself.
pub fn decode_legacy_qvm_game_import(code: i32) -> Option<i32> {
    if (0..=40).contains(&code) {
        // G_PRINT..G_DEBUG_POLYGON_DELETE decode through the
        // modern enum directly.
        return Some(code);
    }
    LEGACY_BOT_IMPORTS
        .iter()
        .find(|&&(legacy, _)| legacy == code)
        .map(|&(_, member)| member)
}

/// Whether the code names the `G_PRINT` trap (code 0).
pub fn is_print(code: i32) -> bool {
    decode_legacy_qvm_game_import(code) == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modern_words_decode_directly() {
        assert_eq!(decode_legacy_qvm_game_import(0), Some(0));
        assert_eq!(decode_legacy_qvm_game_import(24), Some(24));
        assert_eq!(decode_legacy_qvm_game_import(40), Some(40));
        assert_eq!(MODERN_IMPORTS[24], "G_TRACE");
        assert_eq!(decode_legacy_qvm_game_import(41), None);
        assert_eq!(decode_legacy_qvm_game_import(-1), None);
    }

    #[test]
    fn legacy_botlib_ranges_map_by_member() {
        assert_eq!(decode_legacy_qvm_game_import(200), Some(200));
        assert_eq!(decode_legacy_qvm_game_import(211), Some(211));
        assert_eq!(decode_legacy_qvm_game_import(212), None);
        assert_eq!(decode_legacy_qvm_game_import(303), Some(303));
        // EA renumbering: legacy gesture word 406 is modern 404.
        assert_eq!(decode_legacy_qvm_game_import(406), Some(404));
        assert_eq!(decode_legacy_qvm_game_import(407), Some(402));
        assert_eq!(decode_legacy_qvm_game_import(408), Some(416));
        assert_eq!(decode_legacy_qvm_game_import(426), Some(423));
        assert_eq!(decode_legacy_qvm_game_import(402), None);
        assert_eq!(decode_legacy_qvm_game_import(500), Some(500));
        assert_eq!(decode_legacy_qvm_game_import(572), Some(572));
        assert_eq!(decode_legacy_qvm_game_import(573), None);
        // Every legacy entry maps to a distinct modern member.
        let members: Vec<i32> = LEGACY_BOT_IMPORTS.iter().map(|&(_, member)| member).collect();
        let mut deduped = members.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(members.len(), deduped.len());
    }
}
