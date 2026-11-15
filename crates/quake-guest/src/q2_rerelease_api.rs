// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease game/cgame API tables.
//! Pure data of `src/compat/q2/rerelease/api.ts`: function order and
//! source widths from `rerelease/game.h`, plus the signature builder.
//! Parameter/result shapes are compact storage tags evaluated against
//! the rerelease ABI (windows-x86-64, 8-byte pointers).

/// Scalar storage tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Pointer,
    Int32,
    Uint32,
    Uint64,
    Float32,
    Uint8,
    Int16,
    Uint16,
}

/// Value shape: scalar or named aggregate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Scalar(Scalar),
    Trace,
    Rectangle,
    Vec2,
}

/// Call signature: parameters plus result (None = void).
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub parameters: Vec<Shape>,
    pub result: Option<Shape>,
    pub variadic: bool,
}

/// Signature with the rerelease ABI.
pub fn signature(parameters: Vec<Shape>, result: Option<Shape>) -> Signature {
    Signature { parameters, result, variadic: false }
}

/// Named API entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: &'static str,
    pub signature: Signature,
}

use Shape::Scalar as S;
const P: Shape = S(Scalar::Pointer);
const I: Shape = S(Scalar::Int32);
const U: Shape = S(Scalar::Uint32);
const Q: Shape = S(Scalar::Uint64);
const F: Shape = S(Scalar::Float32);
const B: Shape = S(Scalar::Uint8);
const H: Shape = S(Scalar::Int16);
const UH: Shape = S(Scalar::Uint16);
const T: Shape = Shape::Trace;
const R: Shape = Shape::Rectangle;
const V2: Shape = Shape::Vec2;

fn entry(name: &'static str, parameters: Vec<Shape>, result: Option<Shape>) -> Entry {
    Entry { name, signature: signature(parameters, result) }
}

/// Game imports (game.h function order).
pub fn game_imports() -> Vec<Entry> {
    vec![
        entry("Broadcast_Print", vec![I, P], None),
        entry("Com_Print", vec![P], None),
        entry("Client_Print", vec![P, I, P], None),
        entry("Center_Print", vec![P, P], None),
        entry("sound", vec![P, B, I, F, F, F], None),
        entry("positioned_sound", vec![P, P, B, I, F, F, F], None),
        entry("local_sound", vec![P, P, P, B, I, F, F, F, U], None),
        entry("configstring", vec![I, P], None),
        entry("get_configstring", vec![I], Some(P)),
        entry("Com_Error", vec![P], None),
        entry("modelindex", vec![P], Some(I)),
        entry("soundindex", vec![P], Some(I)),
        entry("imageindex", vec![P], Some(I)),
        entry("setmodel", vec![P, P], None),
        entry("trace", vec![P, P, P, P, P, U], Some(T)),
        entry("clip", vec![P, P, P, P, P, U], Some(T)),
        entry("pointcontents", vec![P], Some(U)),
        entry("inPVS", vec![P, P, B], Some(B)),
        entry("inPHS", vec![P, P, B], Some(B)),
        entry("SetAreaPortalState", vec![I, B], None),
        entry("AreasConnected", vec![I, I], Some(B)),
        entry("linkentity", vec![P], None),
        entry("unlinkentity", vec![P], None),
        entry("BoxEdicts", vec![P, P, P, Q, I, P, P], Some(Q)),
        entry("multicast", vec![P, I, B], None),
        entry("unicast", vec![P, B, U], None),
        entry("WriteChar", vec![I], None),
        entry("WriteByte", vec![I], None),
        entry("WriteShort", vec![I], None),
        entry("WriteLong", vec![I], None),
        entry("WriteFloat", vec![F], None),
        entry("WriteString", vec![P], None),
        entry("WritePosition", vec![P], None),
        entry("WriteDir", vec![P], None),
        entry("WriteAngle", vec![F], None),
        entry("WriteEntity", vec![P], None),
        entry("TagMalloc", vec![Q, I], Some(P)),
        entry("TagFree", vec![P], None),
        entry("FreeTags", vec![I], None),
        entry("cvar", vec![P, P, U], Some(P)),
        entry("cvar_set", vec![P, P], Some(P)),
        entry("cvar_forceset", vec![P, P], Some(P)),
        entry("argc", vec![], Some(I)),
        entry("argv", vec![I], Some(P)),
        entry("args", vec![], Some(P)),
        entry("AddCommandString", vec![P], None),
        entry("DebugGraph", vec![F, I], None),
        entry("GetExtension", vec![P], Some(P)),
        entry("Bot_RegisterEdict", vec![P], None),
        entry("Bot_UnRegisterEdict", vec![P], None),
        entry("Bot_MoveToPoint", vec![P, P, F], Some(I)),
        entry("Bot_FollowActor", vec![P, P], Some(I)),
        entry("GetPathToGoal", vec![P, P], Some(B)),
        entry("Loc_Print", vec![P, I, P, P, Q], None),
        entry("Draw_Line", vec![P, P, P, F, B], None),
        entry("Draw_Point", vec![P, F, P, F, B], None),
        entry("Draw_Circle", vec![P, F, P, F, B], None),
        entry("Draw_Bounds", vec![P, P, P, F, B], None),
        entry("Draw_Sphere", vec![P, F, P, F, B], None),
        entry("Draw_OrientedWorldText", vec![P, P, P, F, F, B], None),
        entry("Draw_StaticWorldText", vec![P, P, P, P, F, F, B], None),
        entry("Draw_Cylinder", vec![P, F, F, P, F, B], None),
        entry("Draw_Ray", vec![P, P, F, F, P, F, B], None),
        entry("Draw_Arrow", vec![P, P, F, P, P, F, B], None),
        entry("ReportMatchDetails_Multicast", vec![B], None),
        entry("ServerFrame", vec![], Some(U)),
        entry("SendToClipBoard", vec![P], None),
        entry("Info_ValueForKey", vec![P, P, P, Q], Some(Q)),
        entry("Info_RemoveKey", vec![P, P], Some(B)),
        entry("Info_SetValueForKey", vec![P, P, P], Some(B)),
    ]
}

/// Game exports.
pub fn game_exports() -> Vec<Entry> {
    vec![
        entry("PreInit", vec![], None),
        entry("Init", vec![], None),
        entry("Shutdown", vec![], None),
        entry("SpawnEntities", vec![P, P, P], None),
        entry("WriteGameJson", vec![B, P], Some(P)),
        entry("ReadGameJson", vec![P], None),
        entry("WriteLevelJson", vec![B, P], Some(P)),
        entry("ReadLevelJson", vec![P], None),
        entry("CanSave", vec![], Some(B)),
        entry("ClientChooseSlot", vec![P, P, B, P, Q, B], Some(P)),
        entry("ClientConnect", vec![P, P, P, B], Some(B)),
        entry("ClientBegin", vec![P], None),
        entry("ClientUserinfoChanged", vec![P, P], None),
        entry("ClientDisconnect", vec![P], None),
        entry("ClientCommand", vec![P], None),
        entry("ClientThink", vec![P, P], None),
        entry("RunFrame", vec![B], None),
        entry("PrepFrame", vec![], None),
        entry("ServerCommand", vec![], None),
        entry("Pmove", vec![P], None),
        entry("GetExtension", vec![P], Some(P)),
        entry("Bot_SetWeapon", vec![P, I, B], None),
        entry("Bot_TriggerEdict", vec![P, P], None),
        entry("Bot_UseItem", vec![P, I], None),
        entry("Bot_GetItemID", vec![P], Some(I)),
        entry("Edict_ForceLookAtPoint", vec![P, P], None),
        entry("Bot_PickedUpItem", vec![P, P], Some(B)),
        entry("Entity_IsVisibleToPlayer", vec![P, P], Some(B)),
        entry("GetShadowLightData", vec![I], Some(P)),
    ]
}

/// Cgame imports.
pub fn cgame_imports() -> Vec<Entry> {
    vec![
        entry("Com_Print", vec![P], None),
        entry("get_configstring", vec![I], Some(P)),
        entry("Com_Error", vec![P], None),
        entry("TagMalloc", vec![Q, I], Some(P)),
        entry("TagFree", vec![P], None),
        entry("FreeTags", vec![I], None),
        entry("cvar", vec![P, P, U], Some(P)),
        entry("cvar_set", vec![P, P], Some(P)),
        entry("cvar_forceset", vec![P, P], Some(P)),
        entry("AddCommandString", vec![P], None),
        entry("GetExtension", vec![P], Some(P)),
        entry("CL_FrameValid", vec![], Some(B)),
        entry("CL_FrameTime", vec![], Some(F)),
        entry("CL_ClientTime", vec![], Some(Q)),
        entry("CL_ClientRealTime", vec![], Some(Q)),
        entry("CL_ServerFrame", vec![], Some(I)),
        entry("CL_ServerProtocol", vec![], Some(I)),
        entry("CL_GetClientName", vec![I], Some(P)),
        entry("CL_GetClientPic", vec![I], Some(P)),
        entry("CL_GetClientDogtag", vec![I], Some(P)),
        entry("CL_GetKeyBinding", vec![P], Some(P)),
        entry("Draw_RegisterPic", vec![P], Some(B)),
        entry("Draw_GetPicSize", vec![P, P, P], None),
        entry("SCR_DrawChar", vec![I, I, I, I, B], None),
        entry("SCR_DrawPic", vec![I, I, I, I, P], None),
        entry("SCR_DrawColorPic", vec![I, I, I, I, P, P], None),
        entry("SCR_SetAltTypeface", vec![B], None),
        entry("SCR_DrawFontString", vec![P, I, I, I, P, B, I], None),
        entry("SCR_MeasureFontString", vec![P, I], Some(V2)),
        entry("SCR_FontLineHeight", vec![I], Some(F)),
        entry("CL_GetTextInput", vec![P, P], Some(B)),
        entry("CL_GetWarnAmmoCount", vec![I], Some(I)),
        entry("Localize", vec![P, P, Q], Some(P)),
        entry("SCR_DrawBind", vec![I, P, P, I, I, I], Some(I)),
        entry("CL_InAutoDemoLoop", vec![], Some(B)),
    ]
}

/// Cgame exports.
pub fn cgame_exports() -> Vec<Entry> {
    vec![
        entry("Init", vec![], None),
        entry("Shutdown", vec![], None),
        entry("DrawHUD", vec![I, P, R, R, I, I, P], None),
        entry("TouchPics", vec![], None),
        entry("LayoutFlags", vec![P], Some(H)),
        entry("GetActiveWeaponWheelWeapon", vec![P], Some(I)),
        entry("GetOwnedWeaponWheelWeapons", vec![P], Some(U)),
        entry("GetWeaponWheelAmmoCount", vec![P, I], Some(H)),
        entry("GetPowerupWheelCount", vec![P, I], Some(H)),
        entry("GetHitMarkerDamage", vec![P], Some(H)),
        entry("Pmove", vec![P], None),
        entry("ParseConfigString", vec![I, P], None),
        entry("ParseCenterPrint", vec![P, I, B], None),
        entry("ClearNotify", vec![I], None),
        entry("ClearCenterprint", vec![I], None),
        entry("NotifyMessage", vec![I, P, B], None),
        entry("GetMonsterFlashOffset", vec![UH, P], None),
        entry("GetExtension", vec![P], Some(P)),
    ]
}

/// `getApiSignature`: `(pointer) -> pointer`.
pub fn get_api_signature() -> Signature {
    signature(vec![P], Some(P))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_sizes_match_game_h() {
        // Order is part of the ABI; count the source tables exactly.
        assert_eq!(game_imports().len(), 70);
        assert_eq!(game_exports().len(), 29);
        assert_eq!(cgame_imports().len(), 35);
        assert_eq!(cgame_exports().len(), 18);
    }

    #[test]
    fn names_are_unique_per_table() {
        for table in [game_imports(), game_exports(), cgame_imports(), cgame_exports()] {
            let unique: std::collections::HashSet<_> = table.iter().map(|item| item.name).collect();
            assert_eq!(unique.len(), table.len());
        }
    }

    #[test]
    fn signatures_carry_abi_shapes() {
        let imports = game_imports();
        let trace = imports.iter().find(|item| item.name == "trace").unwrap();
        assert_eq!(trace.signature.parameters.len(), 6);
        assert_eq!(trace.signature.result, Some(T));
        assert!(!trace.signature.variadic);
        let argc = imports.iter().find(|item| item.name == "argc").unwrap();
        assert!(argc.signature.parameters.is_empty());
        assert_eq!(argc.signature.result, Some(I));
        assert_eq!(get_api_signature(), signature(vec![P], Some(P)));
    }

    #[test]
    fn hud_and_rectangle_aggregates() {
        let exports = cgame_exports();
        let hud = exports.iter().find(|item| item.name == "DrawHUD").unwrap();
        assert_eq!(hud.signature.parameters.len(), 7);
        assert_eq!(hud.signature.parameters[2], R);
        let fonts = cgame_imports();
        let measure = fonts.iter().find(|item| item.name == "SCR_MeasureFontString").unwrap();
        assert_eq!(measure.signature.result, Some(V2));
    }
}
