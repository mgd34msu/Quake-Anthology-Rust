// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations from `bun /tmp/material_golden.ts` against the real
//! name utilities and evaluators in the TS tree (JS shortest-round-trip
//! numbers). Plain `Error` messages drop their constructor prefix.

#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("strip", "\"a/b\",\"noext\",\"x\",\"a\""),
    ("norm", "a/b,mixed"),
    ("hash", "775,365,0"),
    ("same", "true,false,false,true"),
    ("wave-sin-0", "0.5"),
    ("wave-sin-0.25", "0.7499997019767761"),
    ("wave-sin-0.5", "0.49923229217529297"),
    ("wave-square-0", "0.75"),
    ("wave-square-0.5", "0.25"),
    ("wave-sawtooth-0.25", "0.5625"),
    ("wave-inversesawtooth-0.25", "0.6875"),
    ("wave-triangle-0", "0.5"),
    ("wave-triangle-0.25", "0.75"),
    ("wave-triangle-0.5", "0.5"),
    ("wave-triangle-0.75", "0.25"),
    ("wave-none", "EvalWaveForm does not support GF_NONE"),
    (
        "wave-noise",
        "Noise waveforms require the renderer's seeded R_NoiseGet4f context; EvalWaveForm does not support GF_NOISE",
    ),
    ("tc-texture", "{\"x\":0.25,\"y\":0.75}"),
    ("tc-lightmap-missing", "Lightmap tcGen requires lightmap coordinates"),
    ("tc-lightmap", "{\"x\":0.125,\"y\":0.875}"),
    ("tc-vector", "{\"x\":1,\"y\":2}"),
    ("tc-env", "{\"x\":0.5,\"y\":0.00033164024353027344}"),
    ("tc-scale", "{\"x\":0.5,\"y\":2.25}"),
    ("tc-scroll", "{\"x\":0.75,\"y\":1.5}"),
    ("tc-rotate", "{\"x\":0.7499973177909851,\"y\":0.7499973773956299}"),
    ("tc-transform", "{\"x\":0.6000000238418579,\"y\":2.450000047683716}"),
    ("tc-entitytranslate", "entityTranslate requires entity shaderTexCoord"),
    ("tc-entitytranslate-ok", "{\"x\":0.5,\"y\":0.875}"),
    ("tc-stretch", "{\"x\":0.16666653752326965,\"y\":0.833333432674408}"),
    ("tc-turb", "{\"x\":0.25245651602745056,\"y\":0.7512283325195312}"),
];
