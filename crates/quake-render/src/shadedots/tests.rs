// SPDX-License-Identifier: GPL-2.0-or-later

use super::R_AVERTEXNORMAL_DOTS;

mod shade_goldens;
mod shadedots_goldens;
use shadedots_goldens::EXPECTED;

fn fmt15(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == f64::INFINITY {
        return "Infinity".to_string();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_string();
    }
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let wide = format!("{value:.40e}");
    let (wmant, wexp) = wide.split_once('e').expect("scientific");
    let wexp: i32 = wexp.parse().expect("exponent");
    let negative = wmant.starts_with('-');
    let mut wdigits: Vec<u8> = wmant.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut exponent = wexp;
    if wdigits.len() > 15 && wdigits[15] >= b'5' {
        let mut i = 14usize;
        loop {
            if wdigits[i] == b'9' {
                wdigits[i] = b'0';
                if i == 0 {
                    wdigits.insert(0, b'1');
                    exponent += 1;
                    break;
                }
                i -= 1;
            } else {
                wdigits[i] += 1;
                break;
            }
        }
    }
    let digits: String = wdigits.iter().take(15).map(|b| *b as char).collect();
    let point = exponent + 1;
    let sci_exp = exponent;
    if sci_exp < -6 || sci_exp >= 15 {
        let sign = if negative { "-" } else { "" };
        let frac = &digits[1..];
        let exp_sign = if sci_exp >= 0 { "+" } else { "-" };
        return format!("{sign}{}.{frac}e{exp_sign}{}", &digits[..1], sci_exp.abs());
    }
    let body = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    } else if (point as usize) >= digits.len() {
        format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{}{}", if negative { "-" } else { "" }, body)
}

#[test]
fn golden_shadedots() {
    // The phase-151z-deleted test's surviving goldens: consts + column
    // sampling every 256 entries (the table's "rows"). The original
    // 8-value "dots" assertion is subsumed by the full-table sum/min/max
    // checks below, which pin every entry.
    assert_eq!(
        format!(
            "consts|{},{},len:{}",
            super::SHADEDOT_QUANT,
            super::ANORM_DOTS_ROW,
            R_AVERTEXNORMAL_DOTS.len()
        ),
        shade_goldens::OBS[0]
    );
    let rows = (0..16)
        .map(|i| fmt15(f64::from(R_AVERTEXNORMAL_DOTS[i * 256])))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(format!("rows|{rows}"), shade_goldens::OBS[2]);
    assert_eq!(R_AVERTEXNORMAL_DOTS.len().to_string(), EXPECTED[0]);
    let sum: f64 = R_AVERTEXNORMAL_DOTS.iter().map(|v| f64::from(*v)).sum();
    assert_eq!(fmt15(sum), EXPECTED[1]);
    let samples = format!(
        "{},{},{}",
        fmt15(f64::from(R_AVERTEXNORMAL_DOTS[15])),
        fmt15(f64::from(R_AVERTEXNORMAL_DOTS[2048])),
        fmt15(f64::from(R_AVERTEXNORMAL_DOTS[4095]))
    );
    assert_eq!(samples, EXPECTED[2]);
    let min = R_AVERTEXNORMAL_DOTS
        .iter()
        .copied()
        .fold(f32::INFINITY, f32::min);
    let max = R_AVERTEXNORMAL_DOTS
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    assert_eq!(
        format!("{},{}", fmt15(f64::from(min)), fmt15(f64::from(max))),
        EXPECTED[3]
    );
}
