// NEEDS-LIB-REGISTRATION: add `pub mod net_recorded_source;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
 // SPDX-License-Identifier: GPL-2.0-or-later
//! Recorded remote source: one rendered-frame lifecycle over the
//! four demo families plus timedemo.
//! Port of `src/app/bootstrap/network/recorded-source.ts`
//! (`RecordedRemoteSource`, `DemoTiming`, `demoTimingText`).
//!
//! Construction is typed per family (the TS "Recording and remote
//! presentation families differ" throw is unrepresentable here).
//! Playback reuses the `net_demo` inputs over the
//! `NetQuakeDemoReader` / `QuakeWorldDemoReader` / dm2/MVD /
//! `DemoReader` kernels; the cvar registry, completion callback and
//! presentation sampling are the host seams (genuinely host-shaped
//! in TS).

use std::cell::RefCell;
use std::rc::Rc;

use quake_network::q2_channel::Q2ChannelProtocol;
use quake_network::q2_server_messages::Q2ServerMessageOptions;
use quake_network::q3_client_clock::Q3ClockOptions;
use quake_network::q3_demo::{DemoReader, DemoEndKind};

use crate::app_session_demo::DemoCompletion;
use crate::net_demo::{
    Q1DemoEnd, Q1DemoFrame, Q1DemoProgress, Q2DemoAdvance, Q3DemoFrame, Q3DemoHost, Q3DemoPhase,
    NetQuakeDemoInput, Q1DemoRemote, Q2DemoPlayback, Q3DemoPlayback, QwDemoRemote,
    QuakeWorldDemoInput,
};
use crate::net_q2_client::Q2ReceiverHost;

pub use crate::scores::demo_timing_text;

/// `DemoTiming` from `recorded-source.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DemoTiming {
    pub frames: i64,
    pub elapsed_milliseconds: f64,
}

/// Rendered-frame phase of the recorded source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedPhase {
    Loading,
    Active,
    Closed,
}

/// Cvar reader (`CvarRegistry.variableValue` seam).
pub trait RecordedCvars {
    fn variable_value(&self, name: &str) -> f64;
}

/// Q2 recorded-view seam: receiver host plus demo sampling
/// (`Q2RemotePresentation.sampleDemo`).
pub trait RecordedQ2Remote: Q2ReceiverHost {
    fn sample_demo(&mut self, milliseconds: f64);
}

/// Q3 recorded-view seam: demo host plus presentation sampling
/// (`Q3RemotePresentation.samplePresentation`).
pub trait RecordedQ3Host: Q3DemoHost {
    fn sample_presentation(&mut self, real_time: i32);
}

impl<T: Q2ReceiverHost> Q2ReceiverHost for Rc<RefCell<T>> {
    fn server_data(&mut self, server_count: i32) {
        self.borrow_mut().server_data(server_count);
    }

    fn game_state(&mut self, state: crate::net_q2_client::Q2ApplicationGameState) {
        self.borrow_mut().game_state(state);
    }

    fn records(&mut self, records: &[quake_network::q2_server_messages::Q2ServerRecord]) {
        self.borrow_mut().records(records);
    }

    fn disconnected(&mut self, reason: &str) {
        self.borrow_mut().disconnected(reason);
    }

    fn print(&self, text: &str) {
        self.borrow().print(text);
    }
}

impl<T: Q3DemoHost> Q3DemoHost for Rc<RefCell<T>> {
    fn gamestate(&mut self, generation: i32) -> Result<(), String> {
        self.borrow_mut().gamestate(generation)
    }

    fn snapshot(&mut self, server_time: i32, flags: i32) {
        self.borrow_mut().snapshot(server_time, flags);
    }

    fn downloading(&self) -> bool {
        self.borrow().downloading()
    }
}

/// One playback input over the four demo families.
enum Playback<'a, R1, Rq, R2, R3>
where
    R1: Q1DemoRemote,
    Rq: QwDemoRemote,
    R3: Q3DemoHost,
{
    Q1(NetQuakeDemoInput<'a, R1>),
    Qw(QuakeWorldDemoInput<'a, Rq>),
    Q2 {
        input: Q2DemoPlayback,
        host: Rc<RefCell<R2>>,
    },
    Q3 {
        input: Q3DemoPlayback<DemoReader<'a>, Rc<RefCell<R3>>>,
        host: Rc<RefCell<R3>>,
    },
}

/// One rendered-frame advance over the protocol readers and
/// presentation clocks (`RecordedRemoteSource`).
pub struct RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C>
where
    R1: Q1DemoRemote,
    Rq: QwDemoRemote,
    R2: RecordedQ2Remote,
    R3: RecordedQ3Host,
{
    playback: Playback<'a, R1, Rq, R2, R3>,
    milliseconds: Option<f64>,
    phase: RecordedPhase,
    terminal: Option<DemoCompletion>,
    reported: bool,
    paused: bool,
    previous_real_time: Option<i32>,
    paused_milliseconds: i32,
    benchmark_start: Option<i32>,
    benchmark_frames: i64,
    result_timing: Option<DemoTiming>,
    timedemo: bool,
    cvars: F,
    complete: C,
}

#[cfg(test)]
mod recorded_source_tests {
    use super::*;
    use crate::net_demo::QwDemoPrediction;
    use quake_network::q1_demo::{write_net_quake_demo_header, write_net_quake_demo_record, NetQuakeDemoRecord};
    use quake_network::q2_demo::write_q2_demo_record;
    use quake_network::q2_server_messages::Q2ServerRecord;
    use crate::net_q2_client::Q2ApplicationGameState;
    use quake_network::q3_demo::DemoMessage;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct MockRemote {
        sampled: Vec<f64>,
        ready: bool,
    }

    impl Q1DemoRemote for MockRemote {
        fn receive(&mut self, _messages: &[quake_network::q1_decoder::NetQuakeMessage], _now_ms: f64) -> Result<(), String> { Ok(()) }
        fn set_demo_view_angles(&mut self, _angles: [f64; 3], _fresh: bool) {}
        fn sample_demo(&mut self, seconds: f64) { self.sampled.push(seconds); }
        fn recorded_seconds(&self) -> f64 { 0.0 }
        fn ready(&self) -> bool { self.ready }
    }

    struct MockPrediction;

    impl QwDemoPrediction for MockPrediction {
        fn sent(&mut self, _sequence: i32, _command: &quake_network::q1_demo::QwDemoCommand, _now_ms: f64) {}
        fn acknowledged(&mut self, _sequence: i32, _now_ms: f64) {}
    }

    struct MockQwRemote {
        sampled: Vec<f64>,
        prediction: MockPrediction,
    }

    impl QwDemoRemote for MockQwRemote {
        fn prediction(&mut self) -> &mut dyn QwDemoPrediction { &mut self.prediction }
        fn set_demo_view_angles(&mut self, _angles: [f64; 3], _fresh: bool) {}
        fn server_data(&mut self, _data: &quake_network::qw_server_data::QwServerData) -> Result<(), String> { Ok(()) }
        fn game_state(&mut self, _data: &quake_network::qw_server_data::QwServerData, _models: &[String], _sounds: &[String]) -> Result<(), String> { Ok(()) }
        fn receive(&mut self, _messages: &[crate::net_demo::QwdMessage], _now_ms: f64) -> Result<(), String> { Ok(()) }
        fn sample_demo(&mut self, seconds: f64) { self.sampled.push(seconds); }
        fn sample_presentation(&mut self, _now_ms: f64) {}
        fn ready(&self) -> bool { true }
    }

    struct MockQ2Remote {
        sampled: Vec<f64>,
    }

    impl Q2ReceiverHost for MockQ2Remote {
        fn server_data(&mut self, _server_count: i32) {}
        fn game_state(&mut self, _state: Q2ApplicationGameState) {}
        fn records(&mut self, _records: &[Q2ServerRecord]) {}
        fn disconnected(&mut self, _reason: &str) {}
        fn print(&self, _text: &str) {}
    }

    impl RecordedQ2Remote for MockQ2Remote {
        fn sample_demo(&mut self, milliseconds: f64) { self.sampled.push(milliseconds); }
    }

    struct MockQ3Host {
        samples: Vec<i32>,
    }

    impl Q3DemoHost for MockQ3Host {
        fn gamestate(&mut self, _generation: i32) -> Result<(), String> { Ok(()) }
        fn snapshot(&mut self, _server_time: i32, _flags: i32) {}
        fn downloading(&self) -> bool { false }
    }

    impl RecordedQ3Host for MockQ3Host {
        fn sample_presentation(&mut self, real_time: i32) { self.samples.push(real_time); }
    }

    struct MockCvars {
        timedemo: f64,
    }

    impl RecordedCvars for MockCvars {
        fn variable_value(&self, name: &str) -> f64 {
            match name {
                "timedemo" => self.timedemo,
                _ => 0.0,
            }
        }
    }

    type CompleteLog = Rc<RefCell<Vec<(DemoCompletion, Option<DemoTiming>)>>>;

    fn complete_log() -> (CompleteLog, impl Fn(DemoCompletion, Option<DemoTiming>)) {
        let log: CompleteLog = Rc::new(RefCell::new(Vec::new()));
        let clone = log.clone();
        (log, move |reason, timing| clone.borrow_mut().push((reason, timing)))
    }

    #[test]
    fn q1_eof_completes_once() {
        let bytes = write_net_quake_demo_header(-1);
        let (log, complete) = complete_log();
        let remote = MockRemote { sampled: Vec::new(), ready: false };
        let mut source = RecordedRemoteSource::<'_, MockRemote, MockQwRemote, MockQ2Remote, MockQ3Host, MockCvars, _>::q1(&bytes, remote, false, MockCvars { timedemo: 0.0 }, complete).unwrap();
        assert_eq!(source.phase(), RecordedPhase::Loading);
        source.advance(16.0, 0, 1000);
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0].0, DemoCompletion::Eof);
        assert_eq!(source.phase(), RecordedPhase::Closed);
        // Further advances are no-ops.
        source.advance(16.0, 1, 1016);
        assert_eq!(log.borrow().len(), 1);
        assert!(source.select_player(3).is_err());
    }

    #[test]
    fn pause_blocks_advance() {
        let bytes = write_net_quake_demo_header(-1);
        let (log, complete) = complete_log();
        let remote = MockRemote { sampled: Vec::new(), ready: false };
        let mut source = RecordedRemoteSource::<'_, MockRemote, MockQwRemote, MockQ2Remote, MockQ3Host, MockCvars, _>::q1(&bytes, remote, false, MockCvars { timedemo: 0.0 }, complete).unwrap();
        source.set_paused(true);
        assert!(source.is_paused());
        source.advance(16.0, 0, 1000);
        assert!(log.borrow().is_empty());
        assert_eq!(source.phase(), RecordedPhase::Loading);
        source.set_paused(false);
        source.advance(16.0, 0, 2000);
        assert_eq!(log.borrow().len(), 1);
    }

    #[test]
    fn truncated_trailing_record_ends_playback() {
        // A record with an oversize size field errors in the reader
        // and ends the source as truncated (like Q3 partials).
        let mut bytes = write_net_quake_demo_header(-1);
        bytes.extend_from_slice(&(1_000_000i32).to_le_bytes());
        let (log, complete) = complete_log();
        let remote = MockRemote { sampled: Vec::new(), ready: false };
        let mut source = RecordedRemoteSource::<'_, MockRemote, MockQwRemote, MockQ2Remote, MockQ3Host, MockCvars, _>::q1(&bytes, remote, false, MockCvars { timedemo: 0.0 }, complete).unwrap();
        source.advance(16.0, 0, 1000);
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0].0, DemoCompletion::Truncated);
    }

    #[test]
    fn q2_and_q3_eof_complete() {
        let dm2 = write_q2_demo_record(&[6u8]);
        let (log, complete) = complete_log();
        let remote = MockQ2Remote { sampled: Vec::new() };
        let protocol = Q2ChannelProtocol::classic();
        let options = Q2ServerMessageOptions::new(544, 4).unwrap();
        let mut source = RecordedRemoteSource::<'_, MockRemote, MockQwRemote, MockQ2Remote, MockQ3Host, MockCvars, _>::q2(&dm2, remote, protocol, options, false, MockCvars { timedemo: 0.0 }, complete).unwrap();
        assert!(source.select_player(99).is_err());
        // First advance delivers the recorded frame; the stream
        // ends on the next frame.
        source.advance(16.0, 0, 100);
        source.advance(16.0, 1, 116);
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0].0, DemoCompletion::Eof);
        assert_eq!(source.phase(), RecordedPhase::Closed);

        let q3_bytes = quake_network::q3_demo::encode_demo(&[DemoMessage { sequence: 1, payload: vec![0u8; 4] }]).unwrap();
        let (log3, complete3) = complete_log();
        let host = MockQ3Host { samples: Vec::new() };
        let mut source3 = RecordedRemoteSource::<'_, MockRemote, MockQwRemote, MockQ2Remote, MockQ3Host, MockCvars, _>::q3(&q3_bytes, host, false, MockCvars { timedemo: 0.0 }, complete3).unwrap();
        assert!(source3.select_player(1).is_err());
        source3.advance(16.0, 0, 100);
        source3.advance(16.0, 1, 116);
        source3.advance(16.0, 2, 132);
        source3.advance(16.0, 3, 148);
        assert_eq!(log3.borrow().len(), 1);
        assert_eq!(source3.phase(), RecordedPhase::Closed);
    }

    #[test]
    fn timing_text_matches_scores_kernel() {
        assert_eq!(
            demo_timing_text(120, 2000.0),
            "120 frames, 2.000 seconds: 60.0 fps\n"
        );
    }
}

/// Recorded-resource family (`DemoResource.kind` in
/// `recorded-source.ts`): the `RecordedRemoteSource` constructor
/// requires the recording kind to match the remote presentation
/// family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedResourceKind {
    Q1,
    Qw,
    Q2,
    Q3,
}

/// Family gate (`"Recording and remote presentation families
/// differ"` throw in `recorded-source.ts`): untyped composition
/// callers check here; the per-family constructors below make a
/// mismatch unrepresentable.
pub fn check_recorded_family(
    kind: RecordedResourceKind,
    remote: RecordedResourceKind,
) -> Result<(), String> {
    if kind == remote {
        Ok(())
    } else {
        Err("Recording and remote presentation families differ".to_string())
    }
}

/// Q2 playback preflight: the TS constructor reads the Q2
/// playback header (MVD gamestate) before building
/// `Q2DemoPlayback`, so a header-less MVD fails here rather than
/// mid-playback.
pub fn q2_playback_header(bytes: &[u8]) -> Result<crate::net_demo::Q2PlaybackHeader, String> {
    crate::net_demo::read_q2_playback_header(bytes)
}

/// Whether a Q2 recording is an MVD needing the MVD presentation
/// (source BSP visibility + viewer binding), mirroring the TS
/// `readQ2PlaybackHeader(...).kind === "mvd"` branch.
pub fn q2_needs_mvd_presentation(bytes: &[u8]) -> Result<bool, String> {
    Ok(matches!(
        q2_playback_header(bytes)?,
        crate::net_demo::Q2PlaybackHeader::Mvd { .. }
    ))
}

impl<'a, R1, Rq, R2, R3, F, C> RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C>
where
    R1: Q1DemoRemote,
    Rq: QwDemoRemote,
    R2: RecordedQ2Remote,
    R3: RecordedQ3Host,
    F: RecordedCvars,
    C: Fn(DemoCompletion, Option<DemoTiming>),
{
    /// Q1 (`.dem`) source.
    pub fn q1(
        bytes: &'a [u8],
        remote: R1,
        timedemo: bool,
        cvars: F,
        complete: C,
    ) -> Result<Self, String> {
        Ok(Self {
            playback: Playback::Q1(NetQuakeDemoInput::new(bytes, remote)?),
            milliseconds: None,
            phase: RecordedPhase::Loading,
            terminal: None,
            reported: false,
            paused: false,
            previous_real_time: None,
            paused_milliseconds: 0,
            benchmark_start: None,
            benchmark_frames: 0,
            result_timing: None,
            timedemo,
            cvars,
            complete,
        })
    }

    /// QW (`.qwd`) source.
    pub fn qw(
        bytes: &'a [u8],
        remote: Rq,
        timedemo: bool,
        cvars: F,
        complete: C,
    ) -> Result<Self, String> {
        Ok(Self {
            playback: Playback::Qw(QuakeWorldDemoInput::new(bytes, remote)?),
            milliseconds: None,
            phase: RecordedPhase::Loading,
            terminal: None,
            reported: false,
            paused: false,
            previous_real_time: None,
            paused_milliseconds: 0,
            benchmark_start: None,
            benchmark_frames: 0,
            result_timing: None,
            timedemo,
            cvars,
            complete,
        })
    }

    /// Q2 (`.dm2` / `.mvd`) source.
    pub fn q2(
        bytes: &[u8],
        remote: R2,
        protocol: Q2ChannelProtocol,
        options: Q2ServerMessageOptions,
        timedemo: bool,
        cvars: F,
        complete: C,
    ) -> Result<Self, String> {
        Ok(Self {
            playback: Playback::Q2 {
                input: Q2DemoPlayback::new(bytes, protocol, options)?,
                host: Rc::new(RefCell::new(remote)),
            },
            milliseconds: None,
            phase: RecordedPhase::Loading,
            terminal: None,
            reported: false,
            paused: false,
            previous_real_time: None,
            paused_milliseconds: 0,
            benchmark_start: None,
            benchmark_frames: 0,
            result_timing: None,
            timedemo,
            cvars,
            complete,
        })
    }

    /// Q3 (`.dm_NN`) source.
    pub fn q3(
        bytes: &'a [u8],
        remote: R3,
        timedemo: bool,
        cvars: F,
        complete: C,
    ) -> Result<Self, String> {
        let host = Rc::new(RefCell::new(remote));
        Ok(Self {
            playback: Playback::Q3 {
                input: Q3DemoPlayback::new(DemoReader::new(bytes), host.clone()),
                host,
            },
            milliseconds: None,
            phase: RecordedPhase::Loading,
            terminal: None,
            reported: false,
            paused: false,
            previous_real_time: None,
            paused_milliseconds: 0,
            benchmark_start: None,
            benchmark_frames: 0,
            result_timing: None,
            timedemo,
            cvars,
            complete,
        })
    }

    /// `phase` getter.
    pub fn phase(&self) -> RecordedPhase {
        self.phase
    }

    /// `timing` getter.
    pub fn timing(&self) -> Option<DemoTiming> {
        self.result_timing
    }

    /// `isPaused` getter.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// `setPaused`.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// `selectPlayer`: Q2 multiview view selection.
    pub fn select_player(&mut self, clientnum: i32) -> Result<(), String> {
        match &mut self.playback {
            Playback::Q2 { input, .. } => input.select_player(clientnum as i64),
            _ => Err("View selection requires a multiview Q2 recording".to_string()),
        }
    }

    /// `close`.
    pub fn close(&mut self) {
        self.phase = RecordedPhase::Closed;
        match &mut self.playback {
            Playback::Q1(input) => input.close(),
            Playback::Qw(input) => input.close(),
            Playback::Q2 { input, .. } => input.close(),
            Playback::Q3 { input, .. } => input.close(),
        }
    }

    /// `advance`: one rendered-frame advance.
    pub fn advance(&mut self, milliseconds: f64, frame: i64, real_time: i32) {
        if self.phase == RecordedPhase::Closed {
            return;
        }
        if self.paused {
            if let Some(previous) = self.previous_real_time {
                self.paused_milliseconds += (real_time - previous).max(0);
            }
        }
        self.previous_real_time = Some(real_time);
        if self.paused {
            return;
        }
        let real_time = (real_time - self.paused_milliseconds) as f64;
        let timedemo = self.timedemo || self.cvars.variable_value("timedemo") != 0.0;
        let real_time_i32 = real_time as i32;
        let step = self.step(milliseconds, frame, real_time_i32);
        // Readers throw on a short or malformed trailing record; a
        // partial recording ends playback like a Q3 truncation.
        if let Err(_) = step {
            self.terminal = Some(DemoCompletion::Truncated);
        }
        if timedemo && !matches!(self.playback, Playback::Q3 { .. }) {
            if self.terminal.is_none() && self.phase == RecordedPhase::Active {
                if self.benchmark_start.is_none() {
                    self.benchmark_start = Some(real_time_i32);
                } else {
                    self.benchmark_frames += 1;
                }
            } else if self.terminal.is_some() {
                // `Some`-check folded below (benchmark_start taken).
                if let Some(start) = self.benchmark_start {
                    self.result_timing = Some(DemoTiming {
                        frames: self.benchmark_frames,
                        elapsed_milliseconds: (real_time_i32 - start).max(0) as f64,
                    });
                }
            }
        }
        if self.terminal.is_some() && !self.reported {
            self.reported = true;
            self.phase = RecordedPhase::Closed;
            let terminal = self.terminal.expect("terminal checked above");
            (self.complete)(terminal, self.result_timing);
        }
    }

    fn step(&mut self, milliseconds: f64, frame: i64, real_time: i32) -> Result<(), String> {
        let timedemo = self.timedemo || self.cvars.variable_value("timedemo") != 0.0;
        match &mut self.playback {
            Playback::Q1(input) => {
                let progress = input.advance(&Q1DemoFrame {
                    elapsed_seconds: milliseconds / 1000.0,
                    frame,
                    timedemo,
                })?;
                self.apply_q1_progress(progress);
                Ok(())
            }
            Playback::Qw(input) => {
                let progress = input.advance(&Q1DemoFrame {
                    elapsed_seconds: milliseconds / 1000.0,
                    frame,
                    timedemo,
                })?;
                self.apply_q1_progress(progress);
                Ok(())
            }
            Playback::Q2 { input, host } => {
                let target = self.milliseconds.map_or(0.0, |value| value + milliseconds);
                let result = if timedemo {
                    let mut host = host.clone();
                    input.next_frame(&mut host)?
                } else {
                    let mut host = host.clone();
                    input.advance(target, &mut host)?
                };
                match result {
                    Q2DemoAdvance::Frame { time_ms } => {
                        self.milliseconds = Some(
                            if self.milliseconds.is_none()
                                || timedemo
                                || time_ms < target
                            {
                                time_ms
                            } else {
                                target
                            },
                        );
                        let sampled = self.milliseconds.expect("set above");
                        host.borrow_mut().sample_demo(sampled);
                        self.phase = RecordedPhase::Active;
                    }
                    Q2DemoAdvance::Eof => self.terminal = Some(DemoCompletion::Eof),
                    Q2DemoAdvance::Disconnected => {
                        self.terminal = Some(DemoCompletion::Disconnected)
                    }
                    Q2DemoAdvance::Closed => self.terminal = Some(DemoCompletion::Closed),
                }
                Ok(())
            }
            Playback::Q3 { input, host } => {
                let options = Q3ClockOptions {
                    paused: false,
                    time_nudge: self.cvars.variable_value("cl_timeNudge") as i32,
                    timescale: self.cvars.variable_value("timescale") as i32,
                    demo: true,
                    freeze_demo: self.cvars.variable_value("cl_freezeDemo") != 0.0,
                    timedemo,
                };
                let result = input.advance_frame(real_time, &options)?;
                match result {
                    Q3DemoFrame::Pending => {
                        self.phase = match input.phase() {
                            Q3DemoPhase::Active => RecordedPhase::Active,
                            _ => RecordedPhase::Loading,
                        };
                    }
                    Q3DemoFrame::Frame { .. } => {
                        host.borrow_mut().sample_presentation(real_time);
                        self.phase = RecordedPhase::Active;
                    }
                    Q3DemoFrame::End { end, timing } => {
                        self.terminal = Some(match end {
                            DemoEndKind::TruncatedHeader | DemoEndKind::TruncatedPayload => {
                                DemoCompletion::Truncated
                            }
                            DemoEndKind::Terminator => DemoCompletion::Terminator,
                            DemoEndKind::Eof => DemoCompletion::Eof,
                        });
                        self.result_timing = timing.map(|(frames, elapsed)| DemoTiming {
                            frames: frames as i64,
                            elapsed_milliseconds: elapsed as f64,
                        });
                    }
                }
                Ok(())
            }
        }
    }

    fn apply_q1_progress(&mut self, progress: Q1DemoProgress) {
        match progress {
            Q1DemoProgress::Loading { .. } => self.phase = RecordedPhase::Loading,
            Q1DemoProgress::Active { .. } => self.phase = RecordedPhase::Active,
            Q1DemoProgress::Ended { reason, .. } => {
                self.terminal = Some(match reason {
                    Q1DemoEnd::RecordedDisconnect => DemoCompletion::Disconnected,
                    Q1DemoEnd::Eof => DemoCompletion::Eof,
                    Q1DemoEnd::Closed => DemoCompletion::Closed,
                });
            }
        }
    }
}
