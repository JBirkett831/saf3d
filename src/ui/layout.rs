//! Where the beads and pills sit inside the drop: tools down the left inner
//! edge, objects down the right, the scene bead at the top middle. Nothing
//! goes in a corner (the drop clips them).

use crate::editor::Tool;
use crate::ui::scene::FRAME;

/// A tool or object bead's radius (logical px).
pub const BEAD_R: f32 = 15.0;
/// Room between a bead's centre and the drop's edge, beyond its radius.
const MARGIN: f32 = 8.0;
/// Preferred distance between bead centres.
const SPACING: f32 = 2.0 * BEAD_R + 10.0;
/// How far round the side (from level) tools may go, in degrees.
const TOOL_SPAN: f32 = 65.0;
const OBJECT_SPAN: f32 = 60.0;

/// The oval bead centres run along: inside the drop's frame by a bead.
fn track(win: (f32, f32)) -> (f32, f32, f32, f32) {
    let inset = BEAD_R + MARGIN;
    (
        win.0 / 2.0,
        win.1 / 2.0,
        (FRAME * win.0 / 2.0 - inset).max(1.0),
        (FRAME * win.1 / 2.0 - inset).max(1.0),
    )
}

/// A point on the track, `deg` above level, on the left (`side` -1) or
/// right (+1).
fn on_track(win: (f32, f32), side: f32, deg: f32) -> (f32, f32) {
    let (cx, cy, rx, ry) = track(win);
    let t = deg.to_radians();
    (cx + side * rx * t.cos(), cy - ry * t.sin())
}

/// `n` points spaced evenly by distance along one side, centred on level,
/// never past `span` degrees; top first.
fn column(win: (f32, f32), side: f32, n: usize, span: f32) -> Vec<(f32, f32)> {
    if n == 0 {
        return Vec::new();
    }
    // Arc length from level up to each angle, in tenth-degree steps.
    let steps = (span * 10.0) as usize;
    let mut len = vec![0.0f32; steps + 1];
    for i in 1..=steps {
        let (a, b) = (
            on_track(win, side, (i - 1) as f32 / 10.0),
            on_track(win, side, i as f32 / 10.0),
        );
        len[i] = len[i - 1] + ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    }
    let half = len[steps];
    let gap = if n > 1 {
        SPACING.min(2.0 * half / (n - 1) as f32)
    } else {
        0.0
    };
    let angle_at = |d: f32| {
        let i = len.partition_point(|&l| l < d.abs()).min(steps);
        d.signum() * i as f32 / 10.0
    };
    (0..n)
        .map(|k| {
            let d = ((n - 1) as f32 / 2.0 - k as f32) * gap;
            on_track(win, side, angle_at(d))
        })
        .collect()
}

/// How many beads fit in a column of `span` degrees.
fn room(win: (f32, f32), span: f32) -> usize {
    let (top, mid) = (on_track(win, 1.0, span), on_track(win, 1.0, 0.0));
    // Roughly: the arc is longer than the chord; count by chord, safely.
    let chord = ((top.0 - mid.0).powi(2) + (top.1 - mid.1).powi(2)).sqrt();
    ((2.0 * chord / SPACING) as usize + 1).max(3)
}

/// Each tool's bead, top first, down the left inner edge.
pub fn tool_beads(win: (f32, f32)) -> Vec<(Tool, (f32, f32))> {
    Tool::ALL
        .iter()
        .copied()
        .zip(column(win, -1.0, Tool::ALL.len(), TOOL_SPAN))
        .collect()
}

/// The object column: which objects show (index into the scene's objects,
/// newest first) and how many are out of sight.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectSlots {
    pub beads: Vec<(usize, (f32, f32))>,
    pub hidden: usize,
}

/// Object beads down the right inner edge for `n` objects. When they don't
/// all fit, the window holds the `selected` one (an index) so it never
/// scrolls out of sight.
pub fn object_beads(win: (f32, f32), n: usize, selected: Option<usize>) -> ObjectSlots {
    let k = room(win, OBJECT_SPAN).min(n);
    // Position in newest-first order.
    let at = selected.filter(|s| *s < n).map_or(0, |s| n - 1 - s);
    let first = if at < k { 0 } else { at + 1 - k };
    let pts = column(win, 1.0, k, OBJECT_SPAN);
    ObjectSlots {
        beads: pts
            .into_iter()
            .enumerate()
            .map(|(j, p)| (n - 1 - (first + j), p))
            .collect(),
        hidden: n - k,
    }
}

/// The scene bead (the scene's menu): top middle.
pub fn scene_bead(win: (f32, f32)) -> (f32, f32) {
    let (cx, cy, _, ry) = track(win);
    (cx, cy - ry)
}

fn corners_inside(c: (f32, f32), size: (f32, f32), win: (f32, f32)) -> bool {
    let (rx, ry) = (FRAME * win.0 / 2.0, FRAME * win.1 / 2.0);
    [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .iter()
        .all(|(sx, sy)| {
            let (dx, dy) = (
                c.0 + sx * size.0 / 2.0 - win.0 / 2.0,
                c.1 + sy * size.1 / 2.0 - win.1 / 2.0,
            );
            (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.0
        })
}

/// Centre for a pill of `size` at the bottom of the drop: as low as it goes
/// with all four corners inside.
pub fn bottom_pill(win: (f32, f32), size: (f32, f32)) -> (f32, f32) {
    let mut c = (win.0 / 2.0, win.1 / 2.0 + FRAME * win.1 / 2.0 * 0.9);
    while c.1 > win.1 / 2.0 && !corners_inside(c, size, win) {
        c.1 -= 2.0;
    }
    c
}

/// Centre for a pill of `size` opening from the bead at `anchor` toward
/// the middle, nudged inward until it's wholly inside the drop.
pub fn pill_at(anchor: (f32, f32), size: (f32, f32), win: (f32, f32)) -> (f32, f32) {
    let mid = (win.0 / 2.0, win.1 / 2.0);
    let side = if anchor.0 <= mid.0 { 1.0 } else { -1.0 };
    pull_inside(
        (anchor.0 + side * (BEAD_R + 12.0 + size.0 / 2.0), anchor.1),
        size,
        win,
    )
}

/// Where a pill of `size` opens with its left side just right of `edge`,
/// centred on its height, pulled toward the middle until it's inside the oval.
pub fn pill_right_of(edge: (f32, f32), size: (f32, f32), win: (f32, f32)) -> (f32, f32) {
    pull_inside((edge.0 + 6.0 + size.0 / 2.0, edge.1), size, win)
}

/// `c`, or nearer the middle until a pill of `size` there is inside the oval.
fn pull_inside(mut c: (f32, f32), size: (f32, f32), win: (f32, f32)) -> (f32, f32) {
    let mid = (win.0 / 2.0, win.1 / 2.0);
    for _ in 0..60 {
        if corners_inside(c, size, win) {
            return c;
        }
        c = (c.0 + (mid.0 - c.0) * 0.06, c.1 + (mid.1 - c.1) * 0.06);
    }
    mid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::scene::FRAME;

    const WINS: [(f32, f32); 5] = [
        (400.0, 300.0),
        (800.0, 600.0),
        (1600.0, 1000.0),
        (500.0, 800.0),
        (300.0, 300.0),
    ];

    fn inside(p: (f32, f32), r: f32, win: (f32, f32)) -> bool {
        let (rx, ry) = (FRAME * win.0 / 2.0 - r, FRAME * win.1 / 2.0 - r);
        let (dx, dy) = (p.0 - win.0 / 2.0, p.1 - win.1 / 2.0);
        (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.0
    }

    fn all(win: (f32, f32), n: usize) -> Vec<(f32, f32)> {
        let mut v: Vec<_> = tool_beads(win).into_iter().map(|(_, p)| p).collect();
        v.extend(object_beads(win, n, None).beads.iter().map(|(_, p)| *p));
        v.push(scene_bead(win));
        v
    }

    #[test]
    fn tool_names_in_order() {
        let beads = tool_beads((800.0, 600.0));
        let names: Vec<_> = beads.iter().map(|(t, _)| (t.name(), t.key())).collect();
        assert_eq!(
            names,
            [
                ("Select", 'v'),
                ("Turn", 'r'),
                ("Size", 's'),
                ("Add", 'a'),
                ("Terrain", 't'),
                ("Camera", 'c'),
                ("Sky", 'k')
            ]
        );
        let ys: Vec<_> = beads.iter().map(|(_, p)| p.1).collect();
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "top to bottom");
    }

    #[test]
    fn beads_inside_oval_at_sizes() {
        for win in WINS {
            for p in all(win, 3) {
                assert!(inside(p, BEAD_R + 4.0, win), "{p:?} in {win:?}");
            }
        }
    }

    #[test]
    fn no_bead_in_corners() {
        for win in WINS {
            for p in all(win, 5) {
                let near_x = p.0 < 0.15 * win.0 || p.0 > 0.85 * win.0;
                let near_y = p.1 < 0.15 * win.1 || p.1 > 0.85 * win.1;
                assert!(!(near_x && near_y), "{p:?} in a corner of {win:?}");
            }
        }
    }

    #[test]
    fn beads_do_not_overlap() {
        for win in WINS {
            let v = all(win, 4);
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                    assert!(d >= 2.0 * BEAD_R + 2.0, "{a:?} {b:?} in {win:?}");
                }
            }
            // A full column still doesn't overlap.
            let v = all(win, 60);
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                    assert!(d >= 2.0 * BEAD_R + 2.0, "{a:?} {b:?} in {win:?} (60)");
                }
            }
        }
    }

    #[test]
    fn tools_left_objects_right() {
        let win = (800.0, 600.0);
        assert!(tool_beads(win).iter().all(|(_, p)| p.0 < win.0 / 2.0));
        let l = object_beads(win, 3, None);
        assert!(l.beads.iter().all(|(_, p)| p.0 > win.0 / 2.0));
        let t = scene_bead(win);
        assert!((t.0 - 400.0).abs() < 1.0 && t.1 < 150.0);
    }

    #[test]
    fn newest_object_on_top() {
        let l = object_beads((800.0, 600.0), 3, None);
        let y = |i: usize| l.beads.iter().find(|(j, _)| *j == i).unwrap().1.1;
        assert!(y(2) < y(1) && y(1) < y(0));
        assert_eq!(l.hidden, 0);
    }

    #[test]
    fn many_objects_keep_the_selected_in_view() {
        let win = (800.0, 600.0);
        let l = object_beads(win, 40, None);
        assert!(l.beads.len() < 40);
        assert_eq!(l.beads[0].0, 39, "newest first");
        assert_eq!(l.hidden, 40 - l.beads.len());
        for sel in [0, 5, 20, 39] {
            let l = object_beads(win, 40, Some(sel));
            assert!(l.beads.iter().any(|(i, _)| *i == sel), "{sel} in view");
        }
        assert_eq!(object_beads(win, 0, None).beads.len(), 0);
    }

    #[test]
    fn pill_corners_inside_oval() {
        for win in WINS {
            for (_, b) in tool_beads(win) {
                for size in [(160.0, 40.0), (240.0, 120.0)] {
                    let c = pill_at(b, size, win);
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let p = (c.0 + sx * size.0 / 2.0, c.1 + sy * size.1 / 2.0);
                        assert!(
                            inside(p, 0.0, win),
                            "pill {c:?} {size:?} corner {p:?} in {win:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn bottom_pill_is_low_and_inside() {
        for win in WINS {
            let c = bottom_pill(win, (150.0, 34.0));
            assert!(c.1 > win.1 * 0.6, "{c:?} in {win:?}");
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let p = (c.0 + sx * 75.0, c.1 + sy * 17.0);
                assert!(inside(p, 0.0, win), "{p:?} in {win:?}");
            }
        }
    }

    #[test]
    fn pill_sits_beside_its_bead() {
        let win = (800.0, 600.0);
        let (_, b) = tool_beads(win)[3];
        let c = pill_at(b, (160.0, 40.0), win);
        assert!(c.0 > b.0, "tool pills open toward the middle");
        assert!((c.1 - b.1).abs() < 60.0);
    }
}
