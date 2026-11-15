// Generated from /tmp/modcmd2_out.json by /tmp/gen_modcmd2.py.
// TS oracle: /tmp/modcmd2_golden.ts (mods selection + readModCommand).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSelObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ModSelCase {
    pub name: &'static str,
    pub obs: &'static [ModSelObs],
}

pub const MODSEL_CASES: &[&ModSelCase] = &[
    &ModSelCase { name: "selection-key", obs: &[ModSelObs { key: "badSecondPart", value: "{\"error\":Mod selection requires a package and an authored component ID}" }, ModSelObs { key: "dots", value: "{\"value\":a.b_c+d-e/x.y_z/w:q-r}" }, ModSelObs { key: "emptyId", value: "{\"error\":Mod selection requires a package and an authored component ID}" }, ModSelObs { key: "emptyProduct", value: "{\"error\":Mod selection requires a package and an authored component ID}" }, ModSelObs { key: "leadingSlash", value: "{\"error\":Mod selection must be PRODUCT/COMPONENT_ID}" }, ModSelObs { key: "nested", value: "{\"value\":{\"product\":prod, \"id\":a/b}}" }, ModSelObs { key: "noSlash", value: "{\"error\":Mod selection must be PRODUCT/COMPONENT_ID}" }, ModSelObs { key: "plain", value: "{\"value\":products/component}" }, ModSelObs { key: "slashInProduct", value: "{\"error\":Mod selection requires a package and an authored component ID}" }, ModSelObs { key: "spaceId", value: "{\"error\":Mod selection requires a package and an authored component ID}" }] },
    &ModSelCase { name: "instance-provider", obs: &[ModSelObs { key: "nested", value: "{\"value\":mod:prod%2Fa%2Fb}" }, ModSelObs { key: "plain", value: "{\"value\":mod:products%2Fcomponent}" }, ModSelObs { key: "unicode", value: "{\"error\":Mod selection requires a package and an authored component ID}" }] },
    &ModSelCase { name: "read-mod-command", obs: &[ModSelObs { key: "badSelection", value: "{\"error\":Mod selection must be PRODUCT/COMPONENT_ID}" }, ModSelObs { key: "basic", value: "{\"value\":{\"selection\":{\"product\":products, \"id\":component}, \"text\":do_thing 1}}" }, ModSelObs { key: "extraSpaces", value: "{\"value\":{\"selection\":{\"product\":products, \"id\":component}, \"text\":do thing}}" }, ModSelObs { key: "missingSelection", value: "{\"error\":modcmd PRODUCT/COMPONENT_ID <command>}" }, ModSelObs { key: "missingText", value: "{\"error\":modcmd PRODUCT/COMPONENT_ID <command>}" }, ModSelObs { key: "quoted", value: "{\"value\":{\"selection\":{\"product\":products, \"id\":component}, \"text\":\"say hello\"}}" }] },
];
