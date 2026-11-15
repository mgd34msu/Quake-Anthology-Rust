// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("mem-getters", "44100/2/4/0"),
    ("mem-read1", "1,2,3,4|2|2|true"),
    ("mem-read2", "5,6,7,8|2|4"),
    ("mem-read-eof", "true"),
    ("mem-seek", "1|3,4"),
    ("mem-seek-end", "4|true"),
    ("mem-read0", "ERR:RangeError:Invalid PCM frame request"),
    ("mem-read-neg", "ERR:RangeError:Invalid PCM frame request"),
    ("mem-read-frac", "ERR:RangeError:Invalid PCM frame request"),
    ("mem-seek-neg", "ERR:RangeError:PCM seek outside stream"),
    ("mem-seek-over", "ERR:RangeError:PCM seek outside stream"),
    ("mem-seek-frac", "ERR:RangeError:PCM seek outside stream"),
    ("mem-close", "ERR:Error:PCM stream closed"),
    ("mem-seek-closed", "ERR:Error:PCM stream closed"),
    ("raw-fresh", "false/0/0"),
    ("raw-mix-empty", "0,0,0,0,0,0"),
    ("raw-mix0", ""),
    ("raw-mix-neg", "ERR:RangeError:length cannot be negative"),
    ("raw-queued", "true/2/0"),
    ("raw-mix2", "1000,-1000,2000,-2000"),
    ("raw-pos2", "2/0"),
    ("raw-mix-over", "0,0,0,0,0,0|2"),
    ("raw-mono", "4000,4000"),
    ("raw-gain", "4000,-4000"),
    ("raw-paused", "0,0,0,0|1"),
    ("raw-unpaused", "0,0"),
    ("raw-u8", "0,32512,-32768,256"),
    ("raw-err-rate0", "ERR:RangeError:Invalid streamed PCM"),
    ("raw-err-rate-frac", "ERR:RangeError:Invalid streamed PCM"),
    ("raw-err-src-neg", "ERR:RangeError:Invalid streamed PCM"),
    ("raw-err-src-frac", "ERR:RangeError:Invalid streamed PCM"),
    ("raw-err-odd", "ERR:RangeError:Invalid streamed PCM"),
    (
        "raw-err-format",
        "ERR:Error:PCM stream format changed without reset",
    ),
    (
        "raw-err-gap",
        "ERR:Error:PCM source discontinuity: expected 1, received 5",
    ),
    (
        "raw-err-overlap",
        "ERR:Error:PCM source discontinuity: expected 1, received 0",
    ),
    ("raw-reset-ok", "100/1"),
    ("raw-empty-chunk", "100/1|10,20"),
    ("raw-refill", "500,-500,700,-700,0,0|calls=3|2"),
    ("raw-refill-null", "0,0,0,0"),
    ("raw-half-mix", "-500,-500,-500,-500|2"),
    ("raw-rate-swap", "22050/2/98"),
    ("raw-rate-phase", "2/98/-480,-480,-480,-480"),
    ("raw-rate-bad", "ok"),
    ("raw-cp-roundtrip", "true/1/1/22,-22"),
    ("raw-cp-rate", "48000/1/22,-22"),
    ("raw-cp-badrate", "ERR:RangeError:Invalid PCM output rate"),
    ("raw-v-ok", "ok"),
    (
        "raw-v-notrecord",
        "ERR:SaveFormatError:raw-pcm: expected a record",
    ),
    (
        "raw-v-rate-str",
        "ERR:SaveFormatError:raw-pcm.outputRate: expected a number",
    ),
    (
        "raw-v-input-neg",
        "ERR:SaveFormatError:raw-pcm.inputRate: expected an integer in range",
    ),
    (
        "raw-v-channels3",
        "ERR:SaveFormatError:raw-pcm.channels: expected 1 or 2",
    ),
    (
        "raw-v-origin-inf",
        "ERR:SaveFormatError:raw-pcm.origin: expected a finite number",
    ),
    (
        "raw-v-origin-neg",
        "ERR:SaveFormatError:raw-pcm: invalid PCM cursor",
    ),
    (
        "raw-v-output-neg",
        "ERR:SaveFormatError:raw-pcm.outputFrames: expected an integer in range",
    ),
    (
        "raw-v-end-neg",
        "ERR:SaveFormatError:raw-pcm.end: expected an integer in range",
    ),
    (
        "raw-v-paused-str",
        "ERR:SaveFormatError:raw-pcm.paused: expected a boolean",
    ),
    (
        "raw-v-seg-notarr",
        "ERR:SaveFormatError:raw-pcm.segments: expected an array",
    ),
    (
        "raw-v-seg-begin-neg",
        "ERR:SaveFormatError:raw-pcm.segments[0].begin: expected an integer in range",
    ),
    (
        "raw-v-seg-end-lt-begin",
        "ERR:SaveFormatError:raw-pcm.segments[0].end: expected an integer in range",
    ),
    (
        "raw-v-seg-sample-big",
        "ERR:SaveFormatError:raw-pcm.segments[0].samples[3]: sample exceeds signed PCM",
    ),
    (
        "raw-v-seg-sample-frac",
        "ERR:SaveFormatError:raw-pcm.segments[0].samples[3]: expected an integer in range",
    ),
    (
        "raw-v-seg-extent",
        "ERR:SaveFormatError:raw-pcm.segments[0]: invalid PCM segment extent",
    ),
    (
        "raw-v-seg-empty",
        "ERR:SaveFormatError:raw-pcm.segments[0]: invalid PCM segment extent",
    ),
    (
        "raw-v-seg-gap",
        "ERR:SaveFormatError:raw-pcm: discontinuous PCM segments",
    ),
    (
        "raw-v-seg-end-bad",
        "ERR:SaveFormatError:raw-pcm: invalid PCM cursor",
    ),
    ("raw-v-cursor-early", "ok"),
    (
        "raw-v-rate0-segs",
        "ERR:SaveFormatError:raw-pcm: invalid PCM cursor",
    ),
    ("raw-v-empty-ok", "ok"),
];
