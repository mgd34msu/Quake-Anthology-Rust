// Golden vectors from the TS trigonometric oracle (bun, /tmp/trig_golden.ts); coefficients are decimal BigInt strings.

fn trig_cases() -> Vec<(&'static str, bool, Option<BinaryResult>)> {
    vec![
        ("one", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("15522399902203605025"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("one", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("9966818358784711826"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("two", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("16773576919535988477"), exponent: -64, denormal: false }, flags: 32, rounded_up: false })),
        ("two", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("15353108381737952546"), exponent: -65, denormal: false }, flags: 32, rounded_up: true })),
        ("ten", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("10035418203271369423"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("ten", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("15478137756409460997"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("half", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("17687680426064183108"), exponent: -65, denormal: false }, flags: 32, rounded_up: true })),
        ("half", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("16188540922742078702"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("negOne", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("15522399902203605025"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("negOne", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("9966818358784711826"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("denormalMin", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("1"), exponent: -16445, denormal: true }, flags: 50, rounded_up: false })),
        ("denormalMin", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("18446744073709551616"), exponent: -64, denormal: false }, flags: 34, rounded_up: true })),
        ("zeroPos", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("0"), exponent: -16445, denormal: false }, flags: 0, rounded_up: false })),
        ("zeroPos", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("1"), exponent: 0, denormal: false }, flags: 0, rounded_up: false })),
        ("zeroNeg", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("0"), exponent: -16445, denormal: false }, flags: 0, rounded_up: false })),
        ("zeroNeg", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("1"), exponent: 0, denormal: false }, flags: 0, rounded_up: false })),
        ("infPos", false, Some(BinaryResult { value: BinaryValue::Nan { sign: 1, payload: big_hex("4611686018427387904"), signaling: false }, flags: 1, rounded_up: false })),
        ("infPos", true, Some(BinaryResult { value: BinaryValue::Nan { sign: 1, payload: big_hex("4611686018427387904"), signaling: false }, flags: 1, rounded_up: false })),
        ("four", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("13960541945290126215"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
        ("four", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("12057596589483886115"), exponent: -64, denormal: false }, flags: 32, rounded_up: false })),
        ("oneHalf", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("18400534732693329651"), exponent: -64, denormal: false }, flags: 32, rounded_up: false })),
        ("oneHalf", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("10438968445235968543"), exponent: -67, denormal: false }, flags: 32, rounded_up: false })),
        ("three", false, Some(BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("10412818689440799353"), exponent: -66, denormal: false }, flags: 32, rounded_up: true })),
        ("three", true, Some(BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("18262138219681190664"), exponent: -64, denormal: false }, flags: 32, rounded_up: true })),
    ]
}

fn atan_cases() -> Vec<(&'static str, &'static str, BinaryResult)> {
    vec![
        ("one", "one", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("14488038916154245685"), exponent: -64, denormal: false }, flags: 32, rounded_up: true }),
        ("one", "two", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("17105577567250447173"), exponent: -65, denormal: false }, flags: 32, rounded_up: false }),
        ("two", "half", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("12228509565043860690"), exponent: -63, denormal: false }, flags: 32, rounded_up: false }),
        ("two", "negOne", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("9382216653983428739"), exponent: -62, denormal: false }, flags: 32, rounded_up: false }),
        ("zeroPos", "one", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("0"), exponent: 0, denormal: false }, flags: 0, rounded_up: false }),
        ("one", "zeroPos", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("14488038916154245685"), exponent: -63, denormal: false }, flags: 32, rounded_up: true }),
        ("infPos", "one", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("14488038916154245685"), exponent: -63, denormal: false }, flags: 32, rounded_up: true }),
        ("one", "infPos", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("0"), exponent: 0, denormal: false }, flags: 0, rounded_up: false }),
        ("negOne", "one", BinaryResult { value: BinaryValue::Finite { sign: 1, coefficient: big_hex("14488038916154245685"), exponent: -64, denormal: false }, flags: 32, rounded_up: true }),
        ("one", "oneHalf", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("10846733542316878697"), exponent: -64, denormal: false }, flags: 32, rounded_up: false }),
        ("one", "threeQuarters", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("17105577567250447173"), exponent: -64, denormal: false }, flags: 32, rounded_up: false }),
        ("three", "four", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("11870500265058044196"), exponent: -64, denormal: false }, flags: 32, rounded_up: false }),
        ("four", "three", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("17105577567250447173"), exponent: -64, denormal: false }, flags: 32, rounded_up: false }),
        ("one", "two", BinaryResult { value: BinaryValue::Finite { sign: 0, coefficient: big_hex("17105577567250447173"), exponent: -65, denormal: false }, flags: 32, rounded_up: false }),
    ]
}
