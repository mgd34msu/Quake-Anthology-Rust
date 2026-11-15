// SPDX-License-Identifier: GPL-2.0-or-later
#![allow(dead_code)]

pub const EXPECTED: &[&str] = &[
    "paths|[\"models/test.md3\",\"models/test_1.md3\",\"models/test_2.md3\"]",
    "paths-nodot|[\"models/test\",\"models/test_1.md3\",\"models/test_2.md3\"]",
    "all-good|lod=3:order=2,1,0:bytes=2112|slots=loaded,loaded,loaded|names=models/test.md3;models/test_1.md3;models/test_2.md3|alias=-,-,-",
    "all-good@0|models/test",
    "all-good@1|models/test",
    "all-good@2|models/test",
    "only0|lod=1:order=0:bytes=704|slots=loaded,missing,missing|names=models/test.md3;models/test_1.md3;models/test_2.md3|alias=-,-,-",
    "only0@0|models/test",
    "only0@1|null",
    "only0@2|null",
    "good+bad1|null",
    "bad0|null",
    "short1|null",
    "good2+bad1|lod=2:order=2,1:bytes=704|slots=alias,invalid,loaded|names=models/test.md3;models/test_1.md3;models/test_2.md3|alias=1,-,-",
    "good2+bad1@0|null",
    "good2+bad1@1|null",
    "good2+bad1@2|models/test",
    "wrong2|null",
];
