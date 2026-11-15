// NEEDS-LIB-REGISTRATION: pub mod app_frontend_finale; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Frontend finale overlay session.
//!
//! Live port of `src/app/bootstrap/finale.ts` (`SourceFinale`) over the
//! existing finale and presentation-owner kernels in `scores`
//! (`finale_stage_valid`, `finale_banner`, `finale_reveal_remaining`,
//! `finale_start_y`, `same_presentation_owner`).
//!
//! Host remainders are trait seams with fail-closed errors: the Q1
//! palette/`gfx/finale.lmp` provider plus `decodeQpic`/`indexedRenderImage`
//! registration, `Q1MessageLocalization`, and the `Draw2D`/`SeatText`
//! layout host stay with their owners. This module owns the live state
//! (owner-scoped activation, banner cache, message reveal, revision
//! guards) real behaviorally; a missing banner deactivates the overlay
//! without failing the game, like TS.

use std::collections::HashMap;

use quake_contracts::presentation::PresentationOwner;
use quake_contracts::session::{
    Q1Event, Q1IntermissionResult, SimulationPresentation, SimulationPresentationEvent,
};

use crate::scores::{
    finale_banner, finale_reveal_remaining, finale_stage_valid, finale_start_y,
    same_presentation_owner,
};

/// Prepared banner assets (`FinaleAssets` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct FinaleBanner {
    pub width: u64,
    pub height: u64,
    pub image: String,
}

/// Assets seam: loads (and registers) the source `gfx/finale.lmp`
/// banner for a content id.
pub trait FinaleAssetsHost {
    fn load_banner(&mut self, content: &str) -> Result<FinaleBanner, String>;
    fn warn_once(&mut self, key: &str, message: &str);
}

/// Localization seam (`Q1MessageLocalization` in TS). The default
/// identity mapping lives in the host; this module never invents text.
pub trait FinaleMessagesHost {
    fn resolve(&mut self, content: &str, source_text: &str) -> String;
}

/// `Draw2D` + `SeatTextPresentation` seam in TS.
pub trait FinaleDrawSink {
    fn width(&self) -> f64;
    fn height(&self) -> f64;
    fn measure(&self, text: &str, scale: f64) -> f64;
    fn draw_pic(&mut self, banner: &FinaleBanner, x: f64, y: f64, width: f64, height: f64);
    fn draw_text(&mut self, text: &str, scale: f64, x: f64, y: f64, max_glyphs: i64);
}

struct FinaleState {
    owner: Option<PresentationOwner>,
    content: String,
    source_text: String,
    started: f64,
    banner: bool,
}

/// `SourceFinale` in TS: the source game controls stages and input
/// gating; each seat reveals its own text.
pub struct SourceFinale<A, M>
where
    A: FinaleAssetsHost,
    M: FinaleMessagesHost,
{
    assets: A,
    messages: M,
    state: Option<FinaleState>,
    loaded: HashMap<String, FinaleBanner>,
    prepared: Option<FinaleBanner>,
    message: String,
    revision: u64,
}

impl<A, M> SourceFinale<A, M>
where
    A: FinaleAssetsHost,
    M: FinaleMessagesHost,
{
    pub fn new(assets: A, messages: M) -> Self {
        Self {
            assets,
            messages,
            state: None,
            loaded: HashMap::new(),
            prepared: None,
            message: String::new(),
            revision: 0,
        }
    }

    pub fn active(&self) -> bool {
        self.state.is_some()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// `receive` in TS: owner retirement clears, `q1-level` finale
    /// always banners, `q1` finale banners at stage 4.
    pub fn receive(&mut self, events: &[SimulationPresentation]) {
        for source in events {
            match &source.event {
                SimulationPresentationEvent::PresentationOwner { event } => {
                    let (owner, retired) = match event {
                        quake_contracts::session::PresentationOwnerEvent::Retired { owner } => {
                            (owner.clone(), true)
                        }
                        quake_contracts::session::PresentationOwnerEvent::Refreshed { owner } => {
                            (owner.clone(), false)
                        }
                    };
                    let mine = self.state.as_ref().and_then(|state| state.owner.clone());
                    let matches = same_presentation_owner(
                        mine.as_ref()
                            .map(|owner| (owner.provider.as_str(), owner.generation)),
                        Some((owner.provider.as_str(), owner.generation)),
                    );
                    if matches {
                        self.revision += 1;
                        if retired {
                            self.state = None;
                            self.prepared = None;
                            self.message.clear();
                        }
                    }
                }
                SimulationPresentationEvent::Q1Level { event } => {
                    if let Q1IntermissionResult::Finale { text, .. } = event {
                        self.state = Some(FinaleState {
                            owner: source.owner.clone(),
                            content: source.content.clone(),
                            source_text: text.clone(),
                            started: source.seconds,
                            banner: true,
                        });
                    }
                }
                SimulationPresentationEvent::Q1 { event } => {
                    if let Q1Event::Finale { text, stage } = event {
                        if finale_stage_valid(*stage) {
                            self.state = Some(FinaleState {
                                owner: source.owner.clone(),
                                content: source.content.clone(),
                                source_text: text.clone(),
                                started: source.seconds,
                                banner: finale_banner(*stage),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn load(&mut self, content: &str) -> Result<FinaleBanner, String> {
        if let Some(banner) = self.loaded.get(content) {
            return Ok(banner.clone());
        }
        let banner = self.assets.load_banner(content)?;
        self.loaded.insert(content.to_string(), banner.clone());
        Ok(banner)
    }

    /// `prepare` in TS: banner first (decoration: failure warns once
    /// and deactivates), then localized text under revision guards.
    pub fn prepare(&mut self) {
        let Some(state) = &self.state else {
            return;
        };
        let revision = self.revision;
        let content = state.content.clone();
        let prepared = match self.load(&content) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.assets.warn_once(
                    &format!("finale:{content}"),
                    &format!("Finale unavailable: {error}\n"),
                );
                if self
                    .state
                    .as_ref()
                    .is_some_and(|state| state.content == content)
                {
                    self.state = None;
                }
                return;
            }
        };
        let source_text = self
            .state
            .as_ref()
            .map(|state| state.source_text.clone())
            .unwrap_or_default();
        let message = self.messages.resolve(&content, &source_text);
        if self.revision != revision
            || self
                .state
                .as_ref()
                .is_none_or(|state| state.content != content)
        {
            return;
        }
        self.prepared = Some(prepared);
        self.message = message;
    }

    /// `draw` in TS: centered banner at 16 units, then 40-column lines
    /// of center-string reveal (8 chars per second since the start).
    pub fn draw(&mut self, draw: &mut dyn FinaleDrawSink, seconds: f64) {
        let Some(state) = &self.state else {
            return;
        };
        let Some(banner) = self.prepared.clone() else {
            return;
        };
        let scale = (draw.width() / 320.0).min(draw.height() / 200.0);
        let height = draw.height() / scale;
        if state.banner {
            let x = (draw.width() - banner.width as f64 * scale) / 2.0;
            draw.draw_pic(
                &banner,
                x,
                16.0 * scale,
                banner.width as f64 * scale,
                banner.height as f64 * scale,
            );
        }
        let lines: Vec<String> = self
            .message
            .split('\n')
            .map(|line| line.to_string())
            .collect();
        let mut y = finale_start_y(lines.len(), height) * scale;
        let mut remaining = finale_reveal_remaining(seconds, state.started);
        for source_line in &lines {
            let line: String = source_line.chars().take(40).collect();
            let width = draw.measure(&line, scale);
            let x = ((draw.width() - width) / 2.0).trunc();
            draw.draw_text(&line, scale, x, y, remaining);
            remaining -= line.len() as i64;
            if remaining <= 0 {
                break;
            }
            y += 8.0 * scale;
        }
    }
}

#[cfg(test)]
mod tests_finale {
    use super::*;
    use quake_contracts::presentation::PresentationOwner;

    struct Assets {
        banner: Result<FinaleBanner, String>,
        warns: Vec<String>,
    }

    impl FinaleAssetsHost for Assets {
        fn load_banner(&mut self, _content: &str) -> Result<FinaleBanner, String> {
            self.banner.clone()
        }
        fn warn_once(&mut self, _key: &str, message: &str) {
            self.warns.push(message.to_string());
        }
    }

    struct Messages;

    impl FinaleMessagesHost for Messages {
        fn resolve(&mut self, _content: &str, source_text: &str) -> String {
            source_text.to_string()
        }
    }

    struct Sink {
        texts: Vec<(String, i64)>,
        pics: usize,
    }

    impl FinaleDrawSink for Sink {
        fn width(&self) -> f64 {
            320.0
        }
        fn height(&self) -> f64 {
            200.0
        }
        fn measure(&self, text: &str, scale: f64) -> f64 {
            text.len() as f64 * scale
        }
        fn draw_pic(&mut self, _banner: &FinaleBanner, _x: f64, _y: f64, _w: f64, _h: f64) {
            self.pics += 1;
        }
        fn draw_text(&mut self, text: &str, _scale: f64, _x: f64, _y: f64, max_glyphs: i64) {
            self.texts.push((text.to_string(), max_glyphs));
        }
    }

    fn presentation(event: SimulationPresentationEvent) -> SimulationPresentation {
        SimulationPresentation {
            sequence: 0,
            content: "q1:base".to_string(),
            seconds: 1.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event,
        }
    }

    fn finale_text(text: &str, stage: i64) -> SimulationPresentation {
        presentation(SimulationPresentationEvent::Q1 {
            event: Q1Event::Finale {
                text: text.to_string(),
                stage,
            },
        })
    }

    #[test]
    fn stage_gates_activation() {
        let assets = Assets {
            banner: Ok(FinaleBanner {
                width: 100,
                height: 20,
                image: "img".to_string(),
            }),
            warns: Vec::new(),
        };
        let mut finale = SourceFinale::new(assets, Messages);
        finale.receive(&[finale_text("hello", 5)]);
        assert!(!finale.active());
        finale.receive(&[finale_text("hello", 3)]);
        assert!(finale.active());
        finale.prepare();
        assert_eq!(finale.message(), "hello");
    }

    #[test]
    fn banner_failure_deactivates() {
        let assets = Assets {
            banner: Err("no palette".to_string()),
            warns: Vec::new(),
        };
        let mut finale = SourceFinale::new(assets, Messages);
        finale.receive(&[finale_text("hello", 4)]);
        finale.prepare();
        assert!(!finale.active());
        assert_eq!(finale.assets.warns.len(), 1);
        assert!(finale.assets.warns[0].contains("no palette"));
    }

    #[test]
    fn draw_reveals_center_string() {
        let assets = Assets {
            banner: Ok(FinaleBanner {
                width: 100,
                height: 20,
                image: "img".to_string(),
            }),
            warns: Vec::new(),
        };
        let mut finale = SourceFinale::new(assets, Messages);
        finale.receive(&[finale_text("short\nline", 4)]);
        finale.prepare();
        let mut sink = Sink {
            texts: Vec::new(),
            pics: 0,
        };
        finale.draw(&mut sink, 1.0);
        assert_eq!(sink.pics, 1);
        // TS: remaining = max(0,trunc(8*(1.0-1.0)))+1 =1, so one 40-char line with maxGlyphs 1, then break
        assert_eq!(sink.texts.len(), 1);
        assert_eq!(sink.texts[0].1, 1);
    }

    #[test]
    fn owner_retirement_clears() {
        let assets = Assets {
            banner: Ok(FinaleBanner {
                width: 100,
                height: 20,
                image: "img".to_string(),
            }),
            warns: Vec::new(),
        };
        let mut finale = SourceFinale::new(assets, Messages);
        let mut event = finale_text("bye", 4);
        event.owner = Some(PresentationOwner {
            provider: "p".to_string(),
            generation: 1,
        });
        finale.receive(&[event]);
        assert!(finale.active());
        finale.prepare();
        let retired = presentation(SimulationPresentationEvent::PresentationOwner {
            event: quake_contracts::session::PresentationOwnerEvent::Retired {
                owner: PresentationOwner {
                    provider: "p".to_string(),
                    generation: 1,
                },
            },
        });
        let mut retired = retired;
        retired.owner = Some(PresentationOwner {
            provider: "p".to_string(),
            generation: 1,
        });
        finale.receive(&[retired]);
        assert!(!finale.active());
    }
}
