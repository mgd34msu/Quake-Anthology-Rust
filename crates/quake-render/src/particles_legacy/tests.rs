// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};

mod leg_goldens;
use leg_goldens::EXPECTED;

fn fmt15(v: f64) -> String {
    if v == 0.0 {
        // JS Number.toPrecision(15) prints -0 without a sign.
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
fn v3(v: Vec3) -> String {
    format!("{},{},{}", n(v.x as f64), n(v.y as f64), n(v.z as f64))
}
fn v4(v: Vec4) -> String {
    format!(
        "{},{},{},{}",
        n(v.x as f64),
        n(v.y as f64),
        n(v.z as f64),
        n(v.w as f64)
    )
}
fn v2(v: Vec2) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}

fn dump(geometry: &EntityGeometry) -> String {
    format!(
        "v={}|i={}",
        geometry
            .vertices
            .iter()
            .map(|v| format!(
                "{}:{}:{}:{}",
                v3(v.position),
                v3(v.normal),
                v2(v.tex_coord),
                v4(v.color)
            ))
            .collect::<Vec<_>>()
            .join(";"),
        geometry
            .indices
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn axis() -> Axis {
    Axis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

fn dump_image(image: &RenderImage) -> String {
    let RenderImage::Rgba8 {
        levels,
        border_color,
    } = image
    else {
        panic!()
    };
    let level = &levels[0];
    let alpha: u64 = level
        .pixels
        .iter()
        .skip(3)
        .step_by(4)
        .map(|b| *b as u64)
        .sum();
    format!(
        "{}:alpha-sum={}:white={},{},{}:border={}",
        format!("rgba8:{}x{}", level.width, level.height),
        alpha,
        level.pixels[0],
        level.pixels[1],
        level.pixels[2],
        v4(*border_color)
    )
}

#[test]
fn golden_beam() {
    let g = q2_beam_geometry(
        Vec3::default(),
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 10.0,
        },
        4.0,
        Vec4 {
            x: 5.0,
            y: 6.0,
            z: 7.0,
            w: 8.0,
        },
    );
    assert_eq!(format!("q2beam|{}", dump(&g)), EXPECTED[0]);
    let g = q2_beam_geometry(
        Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        4.0,
        Vec4 {
            x: 5.0,
            y: 6.0,
            z: 7.0,
            w: 8.0,
        },
    );
    assert_eq!(format!("q2beam0|{}", dump(&g)), EXPECTED[1]);
}

#[test]
fn golden_images() {
    assert_eq!(
        format!("img-q1|{}", dump_image(&legacy_particle_image(true))),
        EXPECTED[2]
    );
    assert_eq!(
        format!("img-q2|{}", dump_image(&legacy_particle_image(false))),
        EXPECTED[3]
    );
}

#[test]
fn golden_q1_particles() {
    for (i, (label, kind)) in [
        ("static", Q1ParticleType::Static),
        ("fire", Q1ParticleType::Fire),
        ("explode", Q1ParticleType::Explode),
        ("explode2", Q1ParticleType::Explode2),
        ("blob", Q1ParticleType::Blob),
        ("blob2", Q1ParticleType::Blob2),
        ("gravity", Q1ParticleType::Gravity),
        ("slow-gravity", Q1ParticleType::SlowGravity),
    ]
    .iter()
    .enumerate()
    {
        let r = advance_q1_particle(
            &Q1ParticleState {
                origin: Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                velocity: Vec3 {
                    x: 10.0,
                    y: 20.0,
                    z: 30.0,
                },
                color: 200,
                ramp: 2.0,
                die: 100.0,
                kind: *kind,
            },
            0.5,
            100.0,
        );
        assert_eq!(
            format!(
                "q1p-{label}|{}|{}|c={}:ramp={}:die={}",
                v3(r.origin),
                v3(r.velocity),
                r.color,
                n(r.ramp),
                r.die
            ),
            EXPECTED[4 + i]
        );
    }
    let r = advance_q1_particle(
        &Q1ParticleState {
            origin: Default::default(),
            velocity: Default::default(),
            color: 200,
            ramp: 5.9,
            die: 100.0,
            kind: Q1ParticleType::Fire,
        },
        0.5,
        100.0,
    );
    assert_eq!(
        format!("q1p-fireout|{}:{}:{}", r.die, r.color, n(r.ramp)),
        EXPECTED[12]
    );
}

#[test]
fn golden_q2_particles() {
    let p = Q2ParticleState {
        spawn_milliseconds: 1000.0,
        origin: Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        velocity: Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
        acceleration: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        color: 77,
        alpha: 0.5,
        alpha_velocity: -0.1,
    };
    let s = sample_q2_particle(&p, 3000.0).unwrap();
    let SceneParticle::Indexed {
        palette_index,
        alpha,
        size,
        origin,
    } = s
    else {
        panic!()
    };
    assert_eq!(
        format!(
            "q2p|{}:{}:{}:{}",
            palette_index,
            n(alpha),
            n(size),
            v3(origin)
        ),
        EXPECTED[13]
    );
    assert_eq!(
        format!(
            "q2p-dead|{}",
            if sample_q2_particle(&Q2ParticleState { alpha: 0.05, ..p }, 3000.0).is_some() {
                "some"
            } else {
                "null"
            }
        ),
        EXPECTED[14]
    );
    let z = sample_q2_particle(
        &Q2ParticleState {
            alpha_velocity: -10000.0,
            ..p
        },
        3000.0,
    )
    .unwrap();
    let SceneParticle::Indexed { alpha, origin, .. } = z else {
        panic!()
    };
    assert_eq!(
        format!("q2p-zero|{}:{}", n(alpha), v3(origin)),
        EXPECTED[15]
    );
}

#[test]
fn golden_prepare() {
    let ax = axis();
    let pal = |i: i64| Vec3 {
        x: i as f32,
        y: (i * 2) as f32,
        z: (i * 3) as f32,
    };
    let particles = vec![
        SceneParticle::Indexed {
            origin: Vec3 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            palette_index: 5,
            alpha: 0.5,
            size: 2.0,
        },
        SceneParticle::Rgba {
            origin: Vec3 {
                x: 5.0,
                y: 5.0,
                z: 5.0,
            },
            color: Vec4 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
                w: 0.4,
            },
            size: 3.0,
            rotation: 45.0,
        },
    ];
    let g = prepare_particle_geometry(&particles, Default::default(), &ax, false, &pal);
    assert_eq!(format!("pg-q2|{}", dump(&g)), EXPECTED[16]);
    let far = vec![SceneParticle::Indexed {
        origin: Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        },
        palette_index: 3,
        alpha: 0.25,
        size: 1.0,
    }];
    let g = prepare_particle_geometry(&far, Default::default(), &ax, true, &pal);
    assert_eq!(format!("pg-q1-far|{}", dump(&g)), EXPECTED[17]);
}
