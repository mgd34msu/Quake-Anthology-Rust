// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the debug-graph port.

use super::*;
#[path = "tests/debug_graph_goldens.rs"]
mod debug_graph_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let mut text = format!("{n}");
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    let s = format!("{n:e}");
    if let Some(pos) = s.find('e') {
        let (mant, exp) = s.split_at(pos);
        let exp = &exp[1..];
        if exp.starts_with('-') {
            format!("{mant}e{exp}")
        } else {
            format!("{mant}e+{exp}")
        }
    } else {
        s
    }
}

fn color_text(color: &DebugColor) -> String {
    format!(
        "{{\"x\":{},\"y\":{},\"z\":{},\"w\":{}}}",
        js_num(color.x),
        js_num(color.y),
        js_num(color.z),
        js_num(color.w)
    )
}

fn bars_text(bars: &[DebugGraphBar]) -> String {
    bars.iter()
        .map(|bar| {
            format!(
                "{},{},{},{}:{}",
                js_num(bar.rect.x),
                js_num(bar.rect.y),
                js_num(bar.rect.width),
                js_num(bar.rect.height),
                bar.color
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn bars_empty_text(bars: &[DebugGraphBar]) -> String {
    if bars.is_empty() {
        return "[]".to_string();
    }
    bars_text(bars)
}

fn settings(
    debuggraph: f64,
    timegraph: f64,
    netgraph: f64,
    height: f64,
    scale: f64,
    shift: f64,
) -> DebugGraphSettings {
    DebugGraphSettings {
        debuggraph,
        timegraph,
        netgraph,
        height,
        scale,
        shift,
    }
}

#[test]
fn debug_graph_oracle() {
    let mut palette = vec![0u8; 768];
    for (i, value) in palette.iter_mut().enumerate() {
        *value = ((i * 37) % 256) as u8;
    }
    let mut observed: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: String| {
        observed.push((name.to_string(), value));
    };

    push(
        "color-0",
        color_text(&debug_graph_color(&palette, 0).unwrap()),
    );
    push(
        "color-5",
        color_text(&debug_graph_color(&palette, 5).unwrap()),
    );
    push(
        "color-wrap",
        color_text(&debug_graph_color(&palette, 300).unwrap()),
    );
    push(
        "color-neg",
        color_text(&debug_graph_color(&palette, -1).unwrap()),
    );
    push(
        "color-short",
        match debug_graph_color(&[0u8; 3], 5) {
            Ok(_) => "ok".to_string(),
            Err(error) => format!("Error:{error}"),
        },
    );

    let rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 6.0,
        height: 18.0,
    };
    let mut graph = SourceDebugGraph::new();
    graph.add(10.0, 1);
    graph.add(20.5, 2);
    graph.add(-5.0, 3);
    push(
        "bars",
        bars_text(&graph.bars(rect, &settings(1.0, 0.0, 0.0, 18.0, 1.0, 0.0))),
    );
    push(
        "bars-off",
        bars_empty_text(&graph.bars(rect, &settings(0.0, 0.0, 0.0, 18.0, 1.0, 0.0))),
    );
    push(
        "bars-badheight",
        bars_empty_text(&graph.bars(rect, &settings(1.0, 0.0, 0.0, 0.0, 1.0, 0.0))),
    );
    push(
        "bars-nanheight",
        bars_empty_text(&graph.bars(rect, &settings(1.0, 0.0, 0.0, f64::NAN, 1.0, 0.0))),
    );
    push(
        "bars-neg",
        bars_text(&graph.bars(rect, &settings(1.0, 0.0, 0.0, 18.0, -2.0, 5.0))),
    );

    let mut net = SourceDebugGraph::new();
    net.add_network(2, 1, 100.0, &settings(1.0, 0.0, 0.0, 18.0, 1.0, 0.0));
    push(
        "net",
        bars_text(&net.bars(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 6.0,
                height: 40.0,
            },
            &settings(1.0, 0.0, 1.0, 40.0, 1.0, 0.0),
        )),
    );
    let mut net2 = SourceDebugGraph::new();
    net2.add_network(5, 5, 100.0, &settings(2.0, 0.0, 0.0, 40.0, 1.0, 0.0));
    push(
        "net-applied",
        bars_text(&net2.bars(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 40.0,
            },
            &settings(0.0, 0.0, 1.0, 40.0, 1.0, 0.0),
        )),
    );

    let mut tall = SourceDebugGraph::new();
    tall.add(400.0, 9);
    push(
        "bars-tall",
        bars_text(&tall.bars(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 3.0,
                height: 10.0,
            },
            &settings(0.0, 1.0, 0.0, 10.0, 2.0, 0.0),
        )),
    );

    let mut frame = SourceDebugGraph::new();
    frame.add_frame(0.5, &settings(0.0, 1.0, 0.0, 20.0, 1.0, 0.0));
    frame.add_frame(0.5, &settings(0.0, 0.0, 0.0, 20.0, 1.0, 0.0));
    push(
        "frame",
        bars_text(&frame.bars(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 20.0,
            },
            &settings(0.0, 1.0, 0.0, 20.0, 1.0, 0.0),
        )),
    );

    assert_eq!(observed.len(), debug_graph_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(debug_graph_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
