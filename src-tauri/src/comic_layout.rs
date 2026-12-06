//! Drawing geometry shared by the comic preview and exports.

use std::{f64::consts::TAU, fmt::Write};

use crate::domain::{ComicBubble, ComicBubbleStyle, ComicPanel, ComicPanelShape};

pub(crate) fn panel_outline(panel: &ComicPanel) -> [(f64, f64); 4] {
    use ComicPanelShape::*;
    let points = panel.corners.unwrap_or_else(|| {
        let mut points = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        match panel.shape {
            Some(SlantEnd) => points[2][1] = 0.8,
            Some(SlantStart) => points[0][1] = 0.2,
            None => (),
        }
        points
    });
    let r = &panel.rect;
    points.map(|[x, y]| (r.x + x * r.width, r.y + y * r.height))
}

pub(crate) fn valid_panel_corners(panel: &ComicPanel) -> bool {
    let Some(points) = &panel.corners else { return true };
    points.iter().flatten().all(|n| (0.0..=1.0).contains(n))
        && {
            // Require a convex clockwise quadrilateral (with screen coordinates).
            (0..4).all(|i| {
                let [ax, ay] = points[i];
                let [bx, by] = points[(i + 1) % 4];
                let [cx, cy] = points[(i + 2) % 4];
                (bx - ax) * (cy - by) - (by - ay) * (cx - bx) > 0.000001
            })
        }
}

pub(crate) fn panels_overlap(first: &ComicPanel, second: &ComicPanel) -> bool {
    let a = panel_outline(first);
    let b = panel_outline(second);
    // Convex outlines do not overlap if any edge normal separates their projections.
    let outlines = [&a, &b];
    outlines.iter().all(|points| {
        (0..4).all(|i| {
            let (x, y) = points[i];
            let (nx, ny) = points[(i + 1) % 4];
            let (dx, dy) = (nx - x, ny - y);
            let length = dx.hypot(dy);
            let range = |points: &[(f64, f64); 4]| {
                points
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (x, y)| {
                        let projection = (dy * x - dx * y) / length;
                        (lo.min(projection), hi.max(projection))
                    })
            };
            let (al, ah) = range(&a);
            let (bl, bh) = range(&b);
            ah.min(bh) - al.max(bl) > 0.001
        })
    })
}

fn style(bubble: &ComicBubble) -> Option<ComicBubbleStyle> {
    use ComicBubbleStyle::*;
    bubble.style.or(match bubble.kind.as_str() {
        "speech" => Some(Oval),
        "thought" => Some(Whisper),
        "narration" => Some(Box),
        _ => None,
    })
}

pub(crate) fn lettering_inset(bubble: &ComicBubble) -> f64 {
    use ComicBubbleStyle::*;
    match style(bubble) {
        Some(Oval | Whisper) => 0.72,
        Some(Burst | Cloud) => 0.64,
        Some(Rounded) => 0.9,
        Some(Box) | None => 1.0,
    }
}

pub(crate) fn bubble_outline(svg: &mut String, bubble: &ComicBubble) {
    use crate::comic::{PAGE_HEIGHT, PAGE_WIDTH};
    use ComicBubbleStyle::*;
    let Some(style) = style(bubble) else { return };
    let r = &bubble.rect;
    let (x, y, w, h) = (
        r.x * PAGE_WIDTH,
        r.y * PAGE_HEIGHT,
        r.width * PAGE_WIDTH,
        r.height * PAGE_HEIGHT,
    );
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (tx, ty) = (bubble.tail_x * PAGE_WIDTH, bubble.tail_y * PAGE_HEIGHT);
    let dash = if style == Whisper {
        r#" stroke-dasharray="5 4""#
    } else {
        ""
    };
    let paint =
        format!(r#"fill="white" stroke="black" stroke-width="2" stroke-linejoin="round"{dash}"#);
    if bubble.kind == "speech" {
        let (dx, dy) = (tx - cx, ty - cy);
        let len = dx.hypot(dy).max(1.0);
        let half = 12.0f64.min(w.min(h) * 0.15);
        let (px, py) = (-dy / len * half, dx / len * half);
        let _ = write!(
            svg,
            r#"<path d="M {} {} L {tx} {ty} L {} {} Z" {paint}/>"#,
            cx + px,
            cy + py,
            cx - px,
            cy - py
        );
    } else if bubble.kind == "thought" && style == Cloud {
        for (fraction, radius) in [(0.76, 6), (0.94, 3)] {
            let (x, y) = (cx + (tx - cx) * fraction, cy + (ty - cy) * fraction);
            let _ = write!(svg, r#"<circle cx="{x}" cy="{y}" r="{radius}" {paint}/>"#);
        }
    }
    match style {
        Box | Rounded => {
            let radius = if style == Rounded {
                w.min(h) * 0.22
            } else {
                0.0
            };
            let _ = write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" {paint}/>"#
            );
        }
        Oval | Whisper => {
            let _ = write!(
                svg,
                r#"<ellipse cx="{cx}" cy="{cy}" rx="{}" ry="{}" {paint}/>"#,
                w / 2.0,
                h / 2.0
            );
        }
        Burst | Cloud => {
            let point = |angle: f64, radius: f64| {
                (
                    cx + angle.cos() * radius * w / 2.0,
                    cy + angle.sin() * radius * h / 2.0,
                )
            };
            let mut path = String::new();
            if style == Burst {
                for i in 0..24 {
                    let radius = if i % 2 == 0 { 1.0 } else { 0.78 };
                    let (px, py) = point(TAU * i as f64 / 24.0, radius);
                    let _ = write!(path, "{} {px} {py} ", if i == 0 { 'M' } else { 'L' });
                }
            } else {
                let step = TAU / 10.0;
                let (px, py) = point(0.0, 0.85);
                let _ = write!(path, "M {px} {py} ");
                for i in 0..10 {
                    let (qx, qy) = point(step * (i as f64 + 0.5), 1.18);
                    let (px, py) = point(step * (i + 1) as f64, 0.85);
                    let _ = write!(path, "Q {qx} {qy} {px} {py} ");
                }
            }
            let _ = write!(svg, r#"<path d="{path}Z" {paint}/>"#);
        }
    }
}
