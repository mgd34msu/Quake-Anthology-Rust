// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod draw2d_goldens;
use draw2d_goldens::EXPECTED;

fn fmt15(v: f64) -> String {
    if v == 0.0 {
        return "0.00000000000000".to_string();
    }
    let neg = v < 0.0;
    let a = v.abs();
    let s = format!("{a:.40e}");
    let (mant, exp_s) = s.split_once('e').unwrap();
    let exp: i32 = exp_s.parse().unwrap();
    let digits: Vec<u8> = mant
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    let keep = 15;
    let mut k: Vec<u8> = digits.iter().take(keep).map(|d| *d).collect();
    let next = digits.get(keep).copied().unwrap_or(0);
    let rest_nonzero = digits.iter().skip(keep + 1).any(|d| *d != 0);
    if next > 5
        || (next == 5 && rest_nonzero)
        || (next == 5 && !rest_nonzero && k.last().map(|l| l % 2 == 0).unwrap_or(false))
    {
        let mut carry = 1i32;
        for p in (0..k.len()).rev() {
            let d = k[p] as i32 + carry;
            k[p] = (d % 10) as u8;
            carry = d / 10;
        }
        if carry > 0 {
            k.insert(0, carry as u8);
        }
    }
    let use_exp = exp >= 15 || exp < -6;
    let mut s2 = String::new();
    if neg {
        s2.push('-');
    }
    if use_exp {
        s2.push(char::from_digit(k[0] as u32, 10).unwrap());
        s2.push('.');
        for d in &k[1..] {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
        s2.push('e');
        s2.push_str(&format!("{}{}", if exp < 0 { "-" } else { "+" }, exp.abs()));
    } else if exp >= 0 {
        let e = exp as usize;
        let int_digits = e + 1;
        for i in 0..int_digits {
            s2.push(if i < k.len() {
                char::from_digit(k[i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
        s2.push('.');
        for i in 0..(15 - int_digits) {
            s2.push(if int_digits + i < k.len() {
                char::from_digit(k[int_digits + i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
    } else {
        s2.push_str("0.");
        for _ in 0..(-exp - 1) {
            s2.push('0');
        }
        for d in &k {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
    }
    s2
}

fn n(v: f64) -> String {
    fmt15(v)
}
fn r(v: &Rect) -> String {
    format!("{},{},{},{}", n(v.x), n(v.y), n(v.width), n(v.height))
}

#[test]
fn golden_scales() {
    let target = Rect {
        x: 10.0,
        y: 20.0,
        width: 320.0,
        height: 240.0,
    };
    for (i, (label, space)) in [
        ("pixels", CoordinateSpace::Pixels),
        ("stretch-640", CoordinateSpace::Stretch640),
        ("base-ui-640", CoordinateSpace::BaseUi640),
        ("team-ui-640", CoordinateSpace::TeamUi640),
    ]
    .iter()
    .enumerate()
    {
        let d = Draw2D::new(target, *space);
        let adj = d.adjust(&Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        });
        assert_eq!(
            format!(
                "{label}|sx={}:sy={}:bias={}:adj={}",
                n(d.scale_x()),
                n(d.scale_y()),
                n(d.bias_x()),
                r(&adj)
            ),
            EXPECTED[i]
        );
    }
    let wide = Draw2D::new(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        CoordinateSpace::BaseUi640,
    );
    assert_eq!(
        format!(
            "wide-scale|{}:{}:{}",
            n(wide.scale_x()),
            n(wide.scale_y()),
            n(wide.bias_x())
        ),
        EXPECTED[4]
    );
}

#[test]
fn golden_clip() {
    let target = Rect {
        x: 10.0,
        y: 20.0,
        width: 320.0,
        height: 240.0,
    };
    let clip = clip_picture(
        &Rect {
            x: -10.0,
            y: 5.0,
            width: 100.0,
            height: 40.0,
        },
        &TextureRect {
            s: 0.0,
            t: 0.0,
            s2: 1.0,
            t2: 1.0,
        },
        &target,
    );
    let Some((rect, uv)) = clip else { panic!() };
    assert_eq!(
        format!(
            "clip|{}:{},{},{},{}",
            r(&rect),
            n(uv.s),
            n(uv.t),
            n(uv.s2),
            n(uv.t2)
        ),
        EXPECTED[5]
    );
    assert!(clip_picture(
        &Rect {
            x: 1000.0,
            y: 0.0,
            width: 10.0,
            height: 10.0
        },
        &TextureRect {
            s: 0.0,
            t: 0.0,
            s2: 1.0,
            t2: 1.0
        },
        &target
    )
    .is_none());
    assert!(clip_picture(
        &Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 5.0
        },
        &TextureRect {
            s: 0.0,
            t: 0.0,
            s2: 1.0,
            t2: 1.0
        },
        &target
    )
    .is_none());
}

#[test]
fn sink_sequence() {
    let mut d = Draw2D::new(
        Rect {
            x: 10.0,
            y: 20.0,
            width: 320.0,
            height: 240.0,
        },
        CoordinateSpace::Pixels,
    );
    let pic = ImagePicture {
        name: "x".to_string(),
        ordinal: 7,
    };
    d.set_color(Some(quake_contracts::math::Vec4 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    }));
    d.draw_pic(
        &Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        },
        &pic,
    );
    assert_eq!(d.commands.len(), 2);
    let EmittedCommand::SetColor { .. } = d.commands[0] else {
        panic!()
    };
    let EmittedCommand::StretchPic { rect, .. } = &d.commands[1] else {
        panic!()
    };
    assert_eq!(
        r(rect),
        "10.0000000000000,20.0000000000000,10.0000000000000,10.0000000000000"
    );
    d.set_color(None);
    let d2 = &d.commands[2];
    let EmittedCommand::SetColor { color } = d2 else {
        panic!()
    };
    assert_eq!((*color).x, 1.0);
    // Off-screen draws are clipped to nothing.
    let mut d = Draw2D::new(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        },
        CoordinateSpace::Pixels,
    );
    d.draw_pic(
        &Rect {
            x: 100.0,
            y: 100.0,
            width: 5.0,
            height: 5.0,
        },
        &pic,
    );
    assert!(d.commands.is_empty());
}
