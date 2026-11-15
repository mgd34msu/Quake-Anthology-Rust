// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared checkpoint readers.
//! Pure core of `src/persistence/shared.ts` (`readDigest` through
//! `readOrdering`): digests, times/vectors/bounds, frame context,
//! clock/arithmetic/numeric profiles, randomness, and ordering.

use serde_json::Value;

use quake_contracts::content::is_content_digest;
use quake_contracts::identity::ProviderId;
use quake_contracts::numeric::{
    ArithmeticProfile, FloatToIntProfile, NumericProfile, RandomState,
};
use quake_contracts::time::{
    ClockProfile, FrameContext, FrameOrdering, FramePhase, SourceTime,
};

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

fn root<'a>(value: &'a Value, path: &str) -> SaveReader<'a> {
    SaveReader::with_path(value, path)
}

/// `readDigest`.
pub fn read_digest(value: &Value) -> Result<String, SaveFormatError> {
    let text = value.as_str().ok_or_else(|| SaveFormatError {
        path: "digest".to_string(),
        message: "expected a string".to_string(),
    })?;
    if !is_content_digest(text) {
        return Err(SaveFormatError {
            path: "digest".to_string(),
            message: "expected a SHA-256 content digest".to_string(),
        });
    }
    Ok(text.to_string())
}

/// `readTime`.
pub fn read_time(reader: &SaveReader<'_>) -> Result<SourceTime, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["seconds", "milliseconds"])?;
    let value = reader.field("value")?.finite()?;
    Ok(if kind == "seconds" {
        SourceTime::Seconds(value)
    } else {
        SourceTime::Milliseconds(value)
    })
}

/// `readVector`.
pub fn read_vector(reader: &SaveReader<'_>) -> Result<(f64, f64, f64), SaveFormatError> {
    Ok((
        reader.field("x")?.number()?,
        reader.field("y")?.number()?,
        reader.field("z")?.number()?,
    ))
}

/// `readBounds`.
pub fn read_bounds(reader: &SaveReader<'_>) -> Result<[(f64, f64, f64); 2], SaveFormatError> {
    Ok([read_vector(&reader.field("min")?)?, read_vector(&reader.field("max")?)?])
}

/// `readFrame`.
pub fn read_frame(reader: &SaveReader<'_>) -> Result<FrameContext, SaveFormatError> {
    let phase = reader.field("phase")?.choice(&[
        "frame-entry",
        "client-command",
        "entity-prethink",
        "entity-physics",
        "entity-think",
        "client-end-frame",
        "frame-exit",
    ])?;
    Ok(FrameContext {
        frame: reader.field("frame")?.integer(0)? as u64,
        time: read_time(&reader.field("time")?)?,
        elapsed: read_time(&reader.field("elapsed")?)?,
        phase: match phase.as_str() {
            "frame-entry" => FramePhase::FrameEntry,
            "client-command" => FramePhase::ClientCommand,
            "entity-prethink" => FramePhase::EntityPrethink,
            "entity-physics" => FramePhase::EntityPhysics,
            "entity-think" => FramePhase::EntityThink,
            "client-end-frame" => FramePhase::ClientEndFrame,
            _ => FramePhase::FrameExit,
        },
    })
}

/// `readClock`.
pub fn read_clock(reader: &SaveReader<'_>) -> Result<ClockProfile, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1-netquake", "q1-quakeworld", "q2-classic", "q2-rerelease", "q3"])?;
    match kind.as_str() {
        "q1-netquake" => Ok(ClockProfile::Q1Netquake {
            minimum_frame_seconds: reader.field("minimumFrameSeconds")?.finite()?,
            maximum_frame_seconds: reader.field("maximumFrameSeconds")?.finite()?,
            fixed_frame_seconds: reader.field("fixedFrameSeconds")?.nullable(|value| value.finite())?,
        }),
        "q1-quakeworld" => Ok(ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds: reader.field("maximumCommandMilliseconds")?.finite()? as u32,
        }),
        "q2-classic" => {
            let frame_reader = reader.field("frameMilliseconds")?;
            if frame_reader.number()? != 100.0 {
                return frame_reader.fail("expected 100");
            }
            Ok(ClockProfile::Q2Classic {
                frame_milliseconds: 100,
            })
        }
        "q2-rerelease" => {
            reader.field("preparation")?.literal_string("before-frame")?;
            Ok(ClockProfile::Q2Rerelease {
                frame_milliseconds: reader.field("frameMilliseconds")?.finite()? as u32,
            })
        }
        _ => {
            let command_reader = reader.field("maximumCommandMilliseconds")?;
            if command_reader.number()? != 200.0 {
                return command_reader.fail("expected 200");
            }
            Ok(ClockProfile::Q3 {
                server_frame_milliseconds: reader.field("serverFrameMilliseconds")?.finite()? as u32,
                fixed_movement_milliseconds: reader.field("fixedMovementMilliseconds")?.nullable(|value| value.finite())?.map(|v| v as u32),
                maximum_command_milliseconds: 200,
            })
        }
    }
}

/// `readArithmetic`.
pub fn read_arithmetic(reader: &SaveReader<'_>) -> Result<ArithmeticProfile, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["binary32", "donor-binary64", "x87", "sse"])?;
    match kind.as_str() {
        "binary32" => {
            reader.field("round")?.literal_string("each-operation")?;
            Ok(ArithmeticProfile::Binary32)
        }
        "donor-binary64" => Ok(ArithmeticProfile::DonorBinary64 {
            source: reader.field("source")?.choice(&["q1-ts", "q2-ts"])?,
        }),
        "x87" => {
            let precision_bits = reader.field("precisionBits")?.choice_i64(&[24, 53, 64])? as u32;
            reader
                .field("rounding")?
                .choice(&["nearest-even", "toward-zero", "toward-positive", "toward-negative"])?;
            Ok(ArithmeticProfile::X87 { precision_bits })
        }
        _ => {
            let sse = ArithmeticProfile::Sse {
                flush_to_zero: reader.field("flushToZero")?.boolean()?,
                denormals_are_zero: reader.field("denormalsAreZero")?.boolean()?,
            };
            reader
                .field("rounding")?
                .choice(&["nearest-even", "toward-zero", "toward-positive", "toward-negative"])?;
            Ok(sse)
        }
    }
}

/// `readNumeric`.
pub fn read_numeric(reader: &SaveReader<'_>) -> Result<NumericProfile, SaveFormatError> {
    reader.field("scalarStorage")?.literal_string("binary32")?;
    reader.field("integerOverflow")?.literal_string("wrap32")?;
    let float_to_int = match reader.field("floatToInt")?.choice(&["qvm-indefinite", "x86-indefinite", "checked-c-truncation"])?.as_str() {
        "qvm-indefinite" => FloatToIntProfile::QvmIndefinite,
        "x86-indefinite" => FloatToIntProfile::X86Indefinite,
        _ => FloatToIntProfile::CheckedCTruncation,
    };
    Ok(NumericProfile {
        id: namespaced(&reader.field("id")?)?,
        arithmetic: read_arithmetic(&reader.field("arithmetic")?)?,
        float_to_int,
    })
}

/// `readRandom`.
pub fn read_random(reader: &SaveReader<'_>) -> Result<RandomState, SaveFormatError> {
    let draws = reader.field("draws")?.integer(0)? as u64;
    let kind = reader.field("kind")?.choice(&["q3-lcg", "msvcrt-rand", "glibc-random", "q2-rerelease-mt19937", "guest"])?;
    match kind.as_str() {
        "q3-lcg" => Ok(RandomState::Q3Lcg {
            seed: reader.field("seed")?.integer(-9_007_199_254_740_991)? as i32,
            draws,
        }),
        "msvcrt-rand" => Ok(RandomState::MsvcrtRand {
            seed: reader.field("seed")?.integer(-9_007_199_254_740_991)? as u32,
            draws,
        }),
        "glibc-random" => Ok(RandomState::GlibcRandom {
            words: reader
                .field("words")?
                .list(|entry| entry.integer(-9_007_199_254_740_991))?
                .iter()
                .map(|v| *v as u32)
                .collect(),
            front: reader.field("front")?.integer(0)? as usize,
            rear: reader.field("rear")?.integer(0)? as usize,
            draws,
        }),
        "q2-rerelease-mt19937" => {
            let words = reader.field("words")?.list(|entry| entry.integer(0))?;
            if words.len() != 624 {
                return Err(SaveFormatError {
                    path: "random.words".to_string(),
                    message: "expected 624 MT19937 words".to_string(),
                });
            }
            if words.iter().any(|word| *word < 0 || *word > 4294967295) {
                return Err(SaveFormatError {
                    path: "random.words".to_string(),
                    message: "expected a uint32 MT19937 word".to_string(),
                });
            }
            let index = reader.field("index")?.integer(0)?;
            if index > 624 {
                return Err(SaveFormatError {
                    path: "random.index".to_string(),
                    message: "expected MT19937 index 0 through 624".to_string(),
                });
            }
            reader.field("distribution")?.literal_string("msvc-2022-17.6")?;
            Ok(RandomState::Q2RereleaseMt19937 {
                words: words.iter().map(|v| *v as u32).collect(),
                index: index as usize,
                draws,
            })
        }
        _ => Ok(RandomState::Guest {
            module: reader.field("module")?.string()?,
            bytes: reader.field("bytes")?.bytes()?.to_vec(),
            draws,
        }),
    }
}

/// `readOrdering`.
pub fn read_ordering(reader: &SaveReader<'_>) -> Result<FrameOrdering, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["native", "mixed"])?;
    match kind.as_str() {
        "native" => {
            reader.field("traversal")?.literal_string("source-slot-order")?;
            Ok(FrameOrdering::Native {
                clock: read_clock(&reader.field("clock")?)?,
            })
        }
        _ => {
            reader.field("entityOrder")?.literal_string("source-slot-order")?;
            reader.field("ties")?.literal_string("provider-entity-invocation")?;
            Ok(FrameOrdering::Mixed {
                providers: reader.field("providers")?.list(|entry| {
                    let raw = namespaced(&entry)?;
                    Ok::<ProviderId, SaveFormatError>(raw)
                })?,
            })
        }
    }
}

#[cfg(test)]
mod save_profiles_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn digest_and_vector() {
        let digest = "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9";
        assert_eq!(read_digest(&json!(digest)).unwrap(), digest);
        assert!(read_digest(&json!("sha256:zzzz")).is_err());
        let vector = json!({"x": 1.0, "y": 2.0, "z": 3.0});
        let reader = root(&vector, "v");
        assert_eq!(read_vector(&reader).unwrap(), (1.0, 2.0, 3.0));
    }

    #[test]
    fn clocks() {
        let netquake = json!({"kind": "q1-netquake", "minimumFrameSeconds": 0.001, "maximumFrameSeconds": 0.1, "fixedFrameSeconds": null});
        assert!(matches!(read_clock(&root(&netquake, "c")), Ok(ClockProfile::Q1Netquake { .. })));
        let classic = json!({"kind": "q2-classic", "frameMilliseconds": 100});
        assert!(matches!(read_clock(&root(&classic, "c")), Ok(ClockProfile::Q2Classic { frame_milliseconds: 100 })));
        let q3 = json!({"kind": "q3", "serverFrameMilliseconds": 50, "fixedMovementMilliseconds": null, "maximumCommandMilliseconds": 200});
        assert!(matches!(read_clock(&root(&q3, "c")), Ok(ClockProfile::Q3 { maximum_command_milliseconds: 200, .. })));
    }

    #[test]
    fn randomness() {
        let mt = json!({"kind": "q2-rerelease-mt19937", "distribution": "msvc-2022-17.6", "words": vec![0; 624], "index": 624, "draws": 0});
        let parsed = read_random(&root(&mt, "r")).unwrap();
        assert!(matches!(parsed, RandomState::Q2RereleaseMt19937 { index: 624, .. }));
        let short = json!({"kind": "q2-rerelease-mt19937", "distribution": "msvc-2022-17.6", "words": vec![0; 100], "index": 0, "draws": 0});
        assert!(read_random(&root(&short, "r")).is_err());
    }

    #[test]
    fn arithmetic_requires_precision_and_rounding() {
        let x87 = json!({"kind": "x87", "precisionBits": 53, "rounding": "nearest-even"});
        assert!(matches!(
            read_arithmetic(&root(&x87, "a")),
            Ok(ArithmeticProfile::X87 { precision_bits: 53 })
        ));
        let missing_rounding = json!({"kind": "x87", "precisionBits": 53});
        assert!(read_arithmetic(&root(&missing_rounding, "a")).is_err());
        let bad_precision = json!({"kind": "x87", "precisionBits": 32, "rounding": "nearest-even"});
        assert!(read_arithmetic(&root(&bad_precision, "a")).is_err());
        let sse = json!({"kind": "sse", "flushToZero": true, "denormalsAreZero": false, "rounding": "toward-zero"});
        assert!(matches!(
            read_arithmetic(&root(&sse, "a")),
            Ok(ArithmeticProfile::Sse { .. })
        ));
        let sse_no_rounding = json!({"kind": "sse", "flushToZero": true, "denormalsAreZero": false});
        assert!(read_arithmetic(&root(&sse_no_rounding, "a")).is_err());
        let sse_bad_rounding = json!({"kind": "sse", "flushToZero": true, "denormalsAreZero": false, "rounding": "up"});
        assert!(read_arithmetic(&root(&sse_bad_rounding, "a")).is_err());
    }

    #[test]
    fn negative_seeds_are_accepted() {
        let lcg = json!({"kind": "q3-lcg", "seed": -5, "draws": 0});
        assert!(matches!(
            read_random(&root(&lcg, "r")),
            Ok(RandomState::Q3Lcg { seed: -5, .. })
        ));
        let msvc = json!({"kind": "msvcrt-rand", "seed": -1, "draws": 0});
        assert!(matches!(
            read_random(&root(&msvc, "r")),
            Ok(RandomState::MsvcrtRand { seed: u32::MAX, .. })
        ));
        let glibc = json!({"kind": "glibc-random", "words": [-1, 7], "front": 0, "rear": 1, "draws": 2});
        assert!(matches!(
            read_random(&root(&glibc, "r")),
            Ok(RandomState::GlibcRandom { words, .. }) if words == vec![u32::MAX, 7]
        ));
    }

    #[test]
    fn classic_clock_accepts_float_literal() {
        let float_classic = json!({"kind": "q2-classic", "frameMilliseconds": 100.0});
        assert!(matches!(
            read_clock(&root(&float_classic, "c")),
            Ok(ClockProfile::Q2Classic { frame_milliseconds: 100 })
        ));
        let float_q3 = json!({"kind": "q3", "serverFrameMilliseconds": 50, "fixedMovementMilliseconds": null, "maximumCommandMilliseconds": 200.0});
        assert!(matches!(
            read_clock(&root(&float_q3, "c")),
            Ok(ClockProfile::Q3 { maximum_command_milliseconds: 200, .. })
        ));
        let wrong = json!({"kind": "q2-classic", "frameMilliseconds": 100.5});
        assert!(read_clock(&root(&wrong, "c")).is_err());
        assert!(read_digest(&json!(5)).is_err());
    }
}
