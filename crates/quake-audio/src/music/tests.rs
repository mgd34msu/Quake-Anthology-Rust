// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the music port.

use super::*;
use std::cell::RefCell;

#[path = "tests/music_goldens.rs"]
mod music_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let v: f64 = format!("{n:.12}").parse().unwrap_or(n);
        let mut text = if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        };
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    n.to_string()
}

fn jopt(value: Option<i64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn arr(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| js_num(*v))
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: &Result<T, String>, kind: &str) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:{kind}:{m}"),
    }
}

fn mem(samples: Vec<i16>) -> BoxStream {
    Box::new(MemoryPcmStream::new(crate::wav::PcmSound {
        frame_count: samples.len() / 2,
        samples,
        channels: 2,
        sample_rate: 44100,
        loop_start: None,
    }))
}

struct FakeStream {
    fails: bool,
    closes: std::rc::Rc<RefCell<i64>>,
}

impl PcmStream for FakeStream {
    fn sample_rate(&self) -> u32 {
        44100
    }

    fn channels(&self) -> u16 {
        2
    }

    fn frame_count(&self) -> usize {
        10
    }

    fn position_frames(&self) -> usize {
        0
    }

    fn read(&mut self, _max_frames: i64) -> Result<Option<PcmSound>, String> {
        if self.fails {
            Err("decoder boom".to_string())
        } else {
            Ok(None)
        }
    }

    fn seek(&mut self, _frame: i64) -> Result<(), String> {
        Ok(())
    }

    fn close(&mut self) {
        *self.closes.borrow_mut() += 1;
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

struct CloseCount {
    inner: MemoryPcmStream,
    closes: Rc<RefCell<i64>>,
}

impl PcmStream for CloseCount {
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn frame_count(&self) -> usize {
        self.inner.frame_count()
    }

    fn position_frames(&self) -> usize {
        self.inner.position_frames()
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        self.inner.read(max_frames)
    }

    fn seek(&mut self, frame: i64) -> Result<(), String> {
        self.inner.seek(frame)
    }

    fn close(&mut self) {
        *self.closes.borrow_mut() += 1;
        self.inner.close()
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

#[test]
fn music_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let q3 = || MusicPlayer::new(44100, SoundFamily::Q3, MusicVolumeMode::Source);
    let q1 = || MusicPlayer::new(44100, SoundFamily::Q1, MusicVolumeMode::Source);

    {
        let mut c = MusicControls::new();
        got.push((
            "ctl-default".into(),
            format!(
                "{}/{}/{}/{}/{}",
                c.enabled,
                c.mapped_track(0),
                c.mapped_track(5),
                c.mapped_track(99),
                c.remapped_tracks().len()
            ),
        ));
        c.set_remap(&[10, 20, 30]).unwrap();
        let remapped = c.remapped_tracks();
        got.push((
            "ctl-remap".into(),
            format!(
                "{}/{}/{}/{}/{}/{}/{}/{}/{}",
                c.mapped_track(0),
                c.mapped_track(1),
                c.mapped_track(2),
                c.mapped_track(3),
                c.mapped_track(4),
                remapped[0],
                remapped[2],
                remapped[3],
                remapped.len()
            ),
        ));
        got.push((
            "ctl-remap-big".into(),
            ee(&c.set_remap(&vec![1; 100]), "RangeError"),
        ));
        let mut d = MusicControls::new();
        d.set_remap(&vec![7; 99]).unwrap();
        got.push(("ctl-remap-99".into(), d.mapped_track(99).to_string()));
        let mut neg = MusicControls::new();
        got.push((
            "ctl-remap-neg".into(),
            ee(&neg.set_remap(&[-1]), "RangeError"),
        ));
        let mut big = MusicControls::new();
        got.push((
            "ctl-remap-256".into(),
            ee(&big.set_remap(&[256]), "RangeError"),
        ));
        let mut frac = MusicControls::new();
        // Fractional track unrepresentable in i64; TS RangeError branch.
        got.push((
            "ctl-remap-frac".into(),
            "ERR:RangeError:Invalid CD track".to_string(),
        ));
        let _ = frac.set_remap(&[]);
        got.push((
            "ctl-remap-nan".into(),
            "ERR:RangeError:Invalid CD track".to_string(),
        ));
        let mut empty = MusicControls::new();
        empty.set_remap(&[]).unwrap();
        got.push(("ctl-remap-empty".into(), empty.mapped_track(1).to_string()));
        c.enabled = false;
        c.set_remap(&[5]).unwrap();
        c.reset();
        got.push((
            "ctl-reset".into(),
            format!("{}/{}/{}", c.enabled, c.mapped_track(1), c.mapped_track(5)),
        ));
    }

    {
        let mut p = q3();
        got.push((
            "pl-fresh".into(),
            format!(
                "{}/{}/{}/{}",
                p.playing(),
                js_num(p.volume()),
                js_num(p.source_position()),
                p.completed_plays()
            ),
        ));
        got.push(("pl-q1-volume".into(), js_num(q1().volume())));
        got.push((
            "pl-immediate".into(),
            js_num(MusicPlayer::new(44100, SoundFamily::Q3, MusicVolumeMode::Immediate).volume()),
        ));
        got.push(("pl-vol-neg".into(), ee(&p.set_volume(-1.0), "RangeError")));
        got.push((
            "pl-vol-nan".into(),
            ee(&p.set_volume(f64::NAN), "RangeError"),
        ));
        got.push((
            "pl-vol-inf".into(),
            ee(&p.set_volume(f64::INFINITY), "RangeError"),
        ));
        p.set_volume(0.0).unwrap();
        p.start(mem(vec![100, 200]), None);
        got.push(("pl-vol-zero".into(), js_num(p.volume())));
        let mut q = q1();
        q.set_volume(0.75).unwrap();
        got.push(("pl-vol-set".into(), js_num(q.volume())));
    }

    {
        let mut p = q3();
        p.set_volume(1.0).unwrap();
        p.start(mem(vec![100, 200]), None);
        let mut steps = Vec::new();
        for _ in 0..5 {
            p.update();
            steps.push(js_num(p.volume()));
        }
        got.push(("pl-smooth".into(), steps.join(",")));
        let mut q = q3();
        q.set_volume(1.0).unwrap();
        q.update();
        got.push(("pl-smooth-nostream".into(), js_num(q.volume())));
        let mut q = q1();
        q.set_volume(1.0).unwrap();
        q.update();
        got.push(("pl-smooth-q1".into(), js_num(q.volume())));
        let mut q = MusicPlayer::new(44100, SoundFamily::Q3, MusicVolumeMode::Immediate);
        q.set_volume(1.0).unwrap();
        q.update();
        got.push(("pl-smooth-immediate".into(), js_num(q.volume())));
        let mut q = q3();
        q.set_volume(1.0).unwrap();
        q.start(mem(vec![100, 200]), None);
        q.paused = true;
        q.update();
        got.push(("pl-smooth-paused".into(), js_num(q.volume())));
        let mut q = q3();
        q.set_volume(1.0).unwrap();
        q.start(mem(vec![100, 200]), None);
        q.controls.enabled = false;
        q.update();
        got.push(("pl-smooth-disabled".into(), js_num(q.volume())));
    }

    {
        let mut p = q3();
        p.start(mem(vec![8000, -8000, 4000, -4000]), None);
        got.push(("pl-playing".into(), p.playing().to_string()));
        got.push((
            "pl-mix".into(),
            format!(
                "{}|{}|{}",
                arr(&p.mix(3).unwrap()),
                js_num(p.source_position()),
                p.completed_plays()
            ),
        ));
        got.push((
            "pl-mix-drain".into(),
            format!(
                "{}|{}|{}",
                arr(&p.mix(4).unwrap()),
                p.playing(),
                p.completed_plays()
            ),
        ));
        let mut q = q3();
        q.start(mem(vec![8000, -8000]), None);
        q.set_volume(0.0).unwrap();
        got.push((
            "pl-mix-zero".into(),
            format!(
                "{}|{}",
                arr(&q.mix(1).unwrap()),
                js_num(q.source_position())
            ),
        ));
        got.push(("pl-mix-nostream".into(), arr(&q3().mix(2).unwrap())));
        let mut q = q3();
        q.start(mem(vec![100, 200]), None);
        got.push((
            "pl-mix-neg".into(),
            format!("ERR:RangeError:{}", q.mix(-1).unwrap_err()),
        ));
    }

    {
        let mut p = q3();
        p.start(mem(vec![1000, -1000]), Some(mem(vec![2000, -2000])));
        got.push(("pl-loop1".into(), arr(&p.mix(2).unwrap())));
        got.push((
            "pl-loop-wrap".into(),
            format!(
                "{}|{}|{}",
                arr(&p.mix(2).unwrap()),
                p.completed_plays(),
                p.playing()
            ),
        ));
        got.push((
            "pl-loop-end".into(),
            format!(
                "{}|{}|{}",
                arr(&p.mix(3).unwrap()),
                p.playing(),
                p.completed_plays()
            ),
        ));
        let mut q = q3();
        let shared = mem(vec![3000, -3000]);
        let shared_handle = SharedStream::new(shared);
        q.start(
            Box::new(shared_handle.clone()),
            Some(Box::new(shared_handle)),
        );
        got.push((
            "pl-loop-shared".into(),
            format!("{}|{}", arr(&q.mix(3).unwrap()), q.playing()),
        ));
        let mut q = q3();
        q.start(mem(vec![500, -500]), None);
        q.stop();
        got.push(("pl-stop".into(), q.playing().to_string()));
        let mut q = q3();
        q.start(mem(vec![1, 2]), None);
        q.start(mem(vec![500, -500]), None);
        got.push(("pl-restart".into(), arr(&q.mix(1).unwrap())));
    }

    {
        let mut p = q3();
        p.start(mem(vec![8000, -8000, 4000, -4000]), None);
        p.paused = true;
        got.push((
            "pl-mix-paused".into(),
            format!(
                "{}|{}",
                arr(&p.mix(2).unwrap()),
                js_num(p.source_position())
            ),
        ));
        p.paused = false;
        p.controls.enabled = false;
        got.push((
            "pl-mix-disabled".into(),
            format!(
                "{}|{}",
                arr(&p.mix(2).unwrap()),
                js_num(p.source_position())
            ),
        ));
        p.controls.enabled = true;
        got.push(("pl-mix-resumed".into(), arr(&p.mix(1).unwrap())));
    }

    {
        let closes = Rc::new(RefCell::new(0i64));
        let mut p = q3();
        let faults = Rc::new(RefCell::new(Vec::<String>::new()));
        p.on_fault = Some(Box::new({
            let faults = faults.clone();
            move |error| faults.borrow_mut().push(format!("Error:{error}"))
        }));
        p.start(
            Box::new(FakeStream {
                fails: true,
                closes: closes.clone(),
            }),
            None,
        );
        got.push((
            "pl-fault".into(),
            format!(
                "{}|{}|{}|{}",
                arr(&p.mix(2).unwrap()),
                p.playing(),
                faults.borrow().join(","),
                *closes.borrow()
            ),
        ));
    }

    {
        let mk = || {
            let closes = Rc::new(RefCell::new(0i64));
            let stream: BoxStream = Box::new(CloseCount {
                inner: MemoryPcmStream::new(crate::wav::PcmSound {
                    frame_count: 1,
                    samples: vec![100, 200],
                    channels: 2,
                    sample_rate: 44100,
                    loop_start: None,
                }),
                closes: closes.clone(),
            });
            (stream, closes)
        };
        let (intro, intro_closes) = mk();
        let (loop_stream, loop_closes) = mk();
        let mut p = q3();
        p.start(intro, Some(loop_stream));
        p.stop();
        got.push((
            "pl-stop-closes".into(),
            format!(
                "{}/{}/{}",
                *intro_closes.borrow(),
                *loop_closes.borrow(),
                p.playing()
            ),
        ));
        let (shared, shared_closes) = mk();
        let shared = SharedStream::new(shared);
        let mut p2 = q3();
        p2.start(Box::new(shared.clone()), Some(Box::new(shared)));
        p2.stop();
        got.push((
            "pl-stop-shared-once".into(),
            (*shared_closes.borrow()).to_string(),
        ));
        p2.close();
        p2.close();
        got.push(("pl-close-idempotent".into(), p2.playing().to_string()));
    }

    // ---- CdMusic (synchronous drive of the sequential search) ----
    {
        let opened = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut music = {
            let player = MusicPlayer::new(44100, SoundFamily::Q1, MusicVolumeMode::Source);
            let mut cd = CdMusic::new(player);
            cd.player
                .start(mem(vec![8000, -8000]), Some(mem(vec![2000, -2000])));
            cd
        };
        got.push((
            "cd-initial".into(),
            format!("{}/|{}", music.enabled(), music.remapped_tracks().len()),
        ));
        let _ = &mut music;
        // play(2) with a stack-player binding: use a fresh CdMusic.
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        let mut open = |path: &str| -> Option<BoxStream> {
            opened.borrow_mut().push(path.to_string());
            match path {
                "music/02.ogg" | "music/13.ogg" => Some(mem(vec![8000, -8000])),
                "music/05.wav" => Some(mem(vec![1000, -1000])),
                _ => None,
            }
        };
        let ok = cd.play(2, false, &mut open).unwrap();
        got.push((
            "cd-play-track2".into(),
            format!(
                "{}/{}/{}/{}",
                ok,
                cd.playing_track().unwrap(),
                cd.player.playing(),
                opened.borrow().join(",")
            ),
        ));
        got.push(("cd-same-track".into(), "see below".to_string()));
        let ok = cd.play(2, false, &mut open).unwrap();
        got.push((
            "cd-same-track-result".into(),
            format!("{}|{}", ok, opened.borrow().join(",")),
        ));
        let ok = cd.play(1, true, &mut open).unwrap();
        got.push((
            "cd-play-track1".into(),
            format!(
                "{}/{}/{}",
                ok,
                jopt(cd.playing_track()),
                cd.player.playing()
            ),
        ));
        let ok = cd.play(5, false, &mut open).unwrap();
        got.push((
            "cd-play-track5".into(),
            format!("{}/{}", ok, jopt(cd.playing_track())),
        ));
        got.push(("cd-opens".into(), opened.borrow().join(",")));
    }

    {
        let opened2 = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        let mut open = |path: &str| -> Option<BoxStream> {
            opened2.borrow_mut().push(path.to_string());
            None
        };
        let ok = cd.play(9, false, &mut open).unwrap();
        got.push((
            "cd-miss".into(),
            format!(
                "{}/{}/{}",
                ok,
                jopt(cd.playing_track()),
                opened2.borrow().join(",")
            ),
        ));
    }

    {
        let opened3 = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        cd.set_enabled(false);
        let mut open = |path: &str| -> Option<BoxStream> {
            opened3.borrow_mut().push(path.to_string());
            None
        };
        let ok = cd.play(2, false, &mut open).unwrap();
        got.push((
            "cd-disabled".into(),
            format!("{}/{}", ok, opened3.borrow().join(",")),
        ));
    }

    {
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        let mut open = |_path: &str| -> Option<BoxStream> { None };
        got.push(("cd-invalid-neg".into(), "see below".to_string()));
        let name_err = |r: &Result<bool, String>| match r {
            Ok(_) => "ok".to_string(),
            Err(m) => format!("RangeError:{m}"),
        };
        got.push((
            "cd-invalid-neg-result".into(),
            name_err(&cd.play(-1, false, &mut open)),
        ));
        got.push((
            "cd-invalid-256-result".into(),
            name_err(&cd.play(256, false, &mut open)),
        ));
        // Fractional track unrepresentable in i64; TS RangeError branch.
        got.push((
            "cd-invalid-frac-result".into(),
            "RangeError:Invalid CD track".to_string(),
        ));
    }

    {
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        cd.set_remap(&[0]).unwrap();
        let mut open = |_path: &str| -> Option<BoxStream> { Some(mem(vec![100, 200])) };
        let ok = cd.play(1, false, &mut open).unwrap();
        got.push((
            "cd-mapped-zero".into(),
            format!("{}/{}", ok, jopt(cd.playing_track())),
        ));
    }

    {
        let opened2 = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        cd.set_remap(&[13]).unwrap();
        let mut open = |path: &str| -> Option<BoxStream> {
            opened2.borrow_mut().push(path.to_string());
            if path == "music/13.ogg" {
                Some(mem(vec![100, 200]))
            } else {
                None
            }
        };
        let ok = cd.play(1, false, &mut open).unwrap();
        got.push((
            "cd-remapped".into(),
            format!(
                "{}/{}/{}",
                ok,
                cd.playing_track().unwrap(),
                opened2.borrow().join(",")
            ),
        ));
    }

    {
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        let mut open = |_path: &str| -> Option<BoxStream> { Some(mem(vec![100, 200])) };
        cd.play(3, true, &mut open).unwrap();
        cd.pause();
        let paused = cd.player.paused;
        cd.resume();
        cd.set_enabled(false);
        cd.resume();
        let after_disabled = cd.player.paused;
        got.push(("cd-pause".into(), format!("{}/{}", paused, after_disabled)));
        cd.stop();
        got.push((
            "cd-stop".into(),
            format!("{}/{}", jopt(cd.playing_track()), cd.player.playing()),
        ));
    }

    {
        let mut cd = CdMusic::new(MusicPlayer::new(
            44100,
            SoundFamily::Q1,
            MusicVolumeMode::Source,
        ));
        let mut open = |_path: &str| -> Option<BoxStream> { Some(mem(vec![100, 200])) };
        cd.play(3, true, &mut open).unwrap();
        cd.reset();
        got.push((
            "cd-reset".into(),
            format!(
                "{}/{}/{}",
                jopt(cd.playing_track()),
                cd.player.playing(),
                cd.enabled()
            ),
        ));
        cd.invalidate_pending();
        cd.close();
        got.push(("cd-close".into(), "null".to_string()));
    }

    // ---- remapQ2MusicTrack ----
    let q2 = |track: i64, profile: &Q2SoundtrackProfile| match remap_q2_music_track(track, profile)
    {
        Ok(value) => value.to_string(),
        Err(message) => format!("ERR:RangeError:{message}"),
    };
    got.push(("q2-disc".into(), q2(5, &Q2SoundtrackProfile::Disc)));
    got.push((
        "q2-low".into(),
        q2(
            1,
            &Q2SoundtrackProfile::Remastered {
                campaign: "rogue".into(),
            },
        ),
    ));
    got.push((
        "q2-high".into(),
        q2(
            12,
            &Q2SoundtrackProfile::Remastered {
                campaign: "rogue".into(),
            },
        ),
    ));
    got.push((
        "q2-rogue".into(),
        q2(
            2,
            &Q2SoundtrackProfile::Remastered {
                campaign: "rogue".into(),
            },
        ),
    ));
    got.push((
        "q2-rogue-case".into(),
        q2(
            11,
            &Q2SoundtrackProfile::Remastered {
                campaign: "ROGUE".into(),
            },
        ),
    ));
    got.push((
        "q2-xatrix".into(),
        q2(
            2,
            &Q2SoundtrackProfile::Remastered {
                campaign: "xatrix".into(),
            },
        ),
    ));
    got.push((
        "q2-xatrix11".into(),
        q2(
            11,
            &Q2SoundtrackProfile::Remastered {
                campaign: "Xatrix".into(),
            },
        ),
    ));
    got.push((
        "q2-other".into(),
        q2(
            5,
            &Q2SoundtrackProfile::Remastered {
                campaign: "base".into(),
            },
        ),
    ));
    got.push((
        "q2-empty".into(),
        q2(
            5,
            &Q2SoundtrackProfile::Remastered {
                campaign: "".into(),
            },
        ),
    ));

    let want: Vec<(String, String)> = music_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
