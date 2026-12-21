//! The dock's horizontal layout, CSS px from the pill's left outer edge. A tiny flex row: children placed end to
//! end with their margins (logical: « before » = toward the reading start), then mirrored for right-to-left
//! languages, so Start sits at the reading start and apps flow in reading order. Same boxes as the WebView dock:
//! `.lb-pill` (1 px border, `padding: var(--lb-padding) var(--lb-padding-x)`), `.lb-winbtn` (square tile,
//! `margin-inline-end: var(--lb-gap)`), app slots `calc(var(--lb-icon) + 12px)` 2 px apart, `.lb-apps-sep`
//! (`mx-[calc(var(--lb-gap)+2px)]`), `.lb-desktop-strip` (14 px, `margin-inline-start: 2px`).

use super::theme::Size;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Start,
    App(usize),
    /// « No apps » placeholder.
    Empty,
    Separator,
    /// « Show desktop » strip at the far end.
    Desktop,
    /// A widget tile, by index in the dock's widget list.
    Widget(usize),
}

/// One entry of the strip between Start and « Show desktop », in stored layout order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Strip {
    /// The app icons (`PinnedRunningApps`): this many apps, then the separator.
    Apps(usize),
    /// Widget `index`, `w` CSS px wide (0 = not shown, e.g. USB with no drive).
    Widget(usize, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub node: Node,
    pub x: f32,
    pub w: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout {
    /// Outer width of the pill.
    pub width: f32,
    pub items: Vec<Placed>,
}

impl DockLayout {
    pub fn get(&self, node: Node) -> Option<Placed> {
        self.items.iter().copied().find(|p| p.node == node)
    }

    /// App slots `(left, width)` in screen order (left to right whatever the language).
    pub fn slots(&self) -> Vec<(usize, f32, f32)> {
        let mut s: Vec<(usize, f32, f32)> = self.items.iter().filter_map(|p| if let Node::App(i) = p.node { Some((i, p.x, p.w)) } else { None }).collect();
        s.sort_by(|a, b| a.1.total_cmp(&b.1));
        s
    }
}

struct Child {
    node: Node,
    w: f32,
    before: f32,
    after: f32,
}

fn row(children: &[Child], inset: f32, rtl: bool) -> DockLayout {
    let mut x = inset;
    let mut items = Vec::with_capacity(children.len());
    for c in children {
        x += c.before;
        items.push(Placed { node: c.node, x, w: c.w });
        x += c.w + c.after;
    }
    let width = x + inset;
    if rtl {
        for p in &mut items {
            p.x = width - p.x - p.w;
        }
    }
    DockLayout { width, items }
}

/// Square Start tile edge (`.lb-winbtn`): bar height minus twice the padding and the 2 px of border.
pub fn start_tile(size: &Size) -> f32 {
    size.height - 2.0 * size.padding - 2.0
}

pub fn slot_width(size: &Size) -> f32 {
    size.icon + 12.0
}

pub const SLOT_GAP: f32 = 2.0;
pub const DESKTOP_W: f32 = 14.0;

/// `start_ratio`: the Start button's width in tiles (1..4, `startButtonWidth`); `strip`: the layout entries;
/// `empty_w`: width of the « No apps » text, used when the app strip has no apps. Strip entries are `--lb-gap` apart;
/// the app strip ends with its separator (`.lb-apps-sep`, `mx-[calc(var(--lb-gap)+2px)]`).
pub fn dock(size: &Size, start_ratio: f32, start_slot: usize, strip: &[Strip], empty_w: f32, rtl: bool) -> DockLayout {
    let start_w = start_tile(size) * start_ratio.clamp(1.0, lucent_core::storage::settings::MAX_START_WIDTH as f32);
    // The Start button goes before strip entry `start_slot` (past the end: last, before Show desktop).
    let slot = start_slot.min(strip.len());
    let mut children = Vec::new();
    if slot == 0 {
        children.push(Child { node: Node::Start, w: start_w, before: 0.0, after: size.gap });
    }
    let mut first = true;
    for (n, entry) in strip.iter().enumerate() {
        if n == slot && slot > 0 {
            children.push(Child { node: Node::Start, w: start_w, before: if first { 0.0 } else { size.gap }, after: 0.0 });
            first = false;
        }
        let lead = if first { 0.0 } else { size.gap };
        match *entry {
            Strip::Apps(apps) => {
                first = false;
                if apps == 0 {
                    children.push(Child { node: Node::Empty, w: empty_w + 16.0, before: lead, after: 0.0 });
                }
                for i in 0..apps {
                    let before = if i == 0 && apps > 0 { lead } else { 0.0 };
                    children.push(Child { node: Node::App(i), w: slot_width(size), before, after: if i + 1 < apps { SLOT_GAP } else { 0.0 } });
                }
                children.push(Child { node: Node::Separator, w: 1.0, before: size.gap + 2.0, after: size.gap + 2.0 });
            }
            Strip::Widget(k, w) if w > 0.0 => {
                first = false;
                children.push(Child { node: Node::Widget(k), w, before: lead, after: 0.0 });
            }
            Strip::Widget(..) => {}
        }
    }
    if slot > 0 && slot == strip.len() {
        children.push(Child { node: Node::Start, w: start_w, before: if first { 0.0 } else { size.gap }, after: 0.0 });
    }
    children.push(Child { node: Node::Desktop, w: DESKTOP_W, before: 2.0, after: 0.0 });
    row(&children, 1.0 + size.pad_x, rtl)
}

/// Sola OS, full-width bar: Start and the apps stay centred on the screen, everything after the apps (widgets, clock,
/// Show desktop) goes to the far edge, like the Windows 11 taskbar. Positions keep counting from the centre of `width`,
/// so only `x` moves. Returns false (row untouched) when both groups do not fit side by side.
pub fn spread(l: &mut DockLayout, bar_w: f32, gap: f32, rtl: bool) -> bool {
    let Some(sep) = l.items.iter().position(|p| p.node == Node::Separator) else { return false };
    let ends = |s: &[Placed]| (s.iter().map(|p| p.x).fold(f32::MAX, f32::min), s.iter().map(|p| p.x + p.w).fold(f32::MIN, f32::max));
    let (main, far) = l.items.split_at(sep + 1);
    if far.is_empty() {
        return false;
    }
    let ((ml, mr), (fl, fr)) = (ends(&main[..sep]), ends(far));
    if ml > mr {
        return false;
    }
    let (centre, inset) = (l.width / 2.0, if rtl { fl } else { l.width - fr });
    // The far group against its edge, then the apps: centred, or pushed just enough to leave it room.
    let far_dx = if rtl { centre - bar_w / 2.0 + inset - fl } else { centre + bar_w / 2.0 - inset - fr };
    let room = 3.0 * gap;
    let mut main_dx = centre - (ml + mr) / 2.0;
    if rtl {
        main_dx = main_dx.max(fr + far_dx + room - ml);
        if mr + main_dx > centre + bar_w / 2.0 - inset { return false; }
    } else {
        main_dx = main_dx.min(fl + far_dx - room - mr);
        if ml + main_dx < centre - bar_w / 2.0 + inset { return false; }
    }
    for (i, p) in l.items.iter_mut().enumerate() {
        p.x += if i <= sep { main_dx } else { far_dx };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_far_group_goes_to_the_edge_and_the_apps_stay_centred() {
        let s = crate::ui::theme::size("medium");
        for rtl in [false, true] {
            let row = dock(&s, 1.0, 0, &[Strip::Apps(4), Strip::Widget(0, 100.0), Strip::Widget(1, 86.0)], 0.0, rtl);
            let mut l = row.clone();
            assert!(spread(&mut l, 1920.0, 6.0, rtl));
            let c = l.width / 2.0;
            let (a, b) = (l.get(Node::Start).unwrap(), l.get(Node::App(3)).unwrap());
            assert!(((a.x + a.w / 2.0 + b.x + b.w / 2.0) / 2.0 - c).abs() < 4.0);
            let d = l.get(Node::Desktop).unwrap();
            assert_eq!(if rtl { c - d.x } else { d.x + d.w - c }, 960.0 - 11.0);
            // A narrow bar pushes the apps aside, a very narrow one keeps the plain row.
            let mut n = row.clone();
            assert!(spread(&mut n, row.width + 60.0, 6.0, rtl));
            let mut t = row.clone();
            assert!(!spread(&mut t, row.width - 40.0, 6.0, rtl));
            assert_eq!(t, row);
        }
    }
    use crate::ui::theme::size;

    #[test]
    fn the_start_button_can_sit_after_any_entry() {
        let s = size("medium");
        let strip = [Strip::Apps(2), Strip::Widget(0, 60.0)];
        let x = |slot| dock(&s, 1.0, slot, &strip, 0.0, false).get(Node::Start).map(|p| p.x).unwrap();
        let app0 = |slot| dock(&s, 1.0, slot, &strip, 0.0, false).get(Node::App(0)).map(|p| p.x).unwrap();
        let w0 = |slot| dock(&s, 1.0, slot, &strip, 0.0, false).get(Node::Widget(0)).map(|p| p.x).unwrap();
        assert!(x(0) < app0(0));
        assert!(app0(1) < x(1) && x(1) < w0(1));
        assert!(w0(2) < x(2));
        // Past the end: last, and the width never changes.
        assert_eq!(x(9), x(2));
        assert_eq!(dock(&s, 1.0, 0, &strip, 0.0, false).width, dock(&s, 1.0, 2, &strip, 0.0, false).width);
    }

    #[test]
    fn the_bar_matches_the_webview_boxes() {
        let s = size("medium");
        let l = dock(&s, 1.0, 0, &[Strip::Apps(3)], 0.0, false);
        // 1 + 10 | 36 + 6 | 3 x 42 + 2 x 2 | 8 + 1 + 8 | 2 + 14 | 10 + 1
        assert_eq!(l.width, 11.0 + 42.0 + 130.0 + 17.0 + 16.0 + 11.0);
        assert_eq!(l.get(Node::Start), Some(Placed { node: Node::Start, x: 11.0, w: 36.0 }));
        assert_eq!(l.get(Node::App(0)).map(|p| p.x), Some(53.0));
        assert_eq!(l.get(Node::App(1)).map(|p| p.x), Some(97.0));
        assert_eq!(l.get(Node::Desktop).map(|p| p.x + p.w), Some(l.width - 11.0));
        // A stretched Start button pushes the rest along.
        assert_eq!(dock(&s, 2.5, 0, &[Strip::Apps(3)], 0.0, false).width, l.width + 54.0);
        // Widgets follow the separator, a gap apart; a hidden one (0 px) takes no room.
        let w = dock(&s, 1.0, 0, &[Strip::Apps(3), Strip::Widget(0, 100.0), Strip::Widget(1, 0.0), Strip::Widget(2, 36.0)], 0.0, false);
        let sep = l.get(Node::Separator).unwrap();
        assert_eq!(w.get(Node::Widget(0)).map(|p| p.x), Some(sep.x + 1.0 + 8.0 + 6.0));
        assert_eq!(w.get(Node::Widget(1)), None);
        assert_eq!(w.get(Node::Widget(2)).map(|p| p.x), Some(sep.x + 1.0 + 8.0 + 6.0 + 100.0 + 6.0));
        assert_eq!(w.width, l.width + 6.0 + 100.0 + 6.0 + 36.0);
    }

    #[test]
    fn right_to_left_mirrors_the_whole_row() {
        let s = size("medium");
        let (ltr, rtl) = (dock(&s, 1.0, 0, &[Strip::Apps(2), Strip::Widget(0, 80.0)], 0.0, false), dock(&s, 1.0, 0, &[Strip::Apps(2), Strip::Widget(0, 80.0)], 0.0, true));
        assert_eq!(ltr.width, rtl.width);
        for (a, b) in ltr.items.iter().zip(&rtl.items) {
            assert_eq!(a.node, b.node);
            assert_eq!(b.x, ltr.width - a.x - a.w);
        }
        // Start at the right end, apps flowing leftward: app 0 right of app 1.
        let start = rtl.get(Node::Start).unwrap();
        assert_eq!(start.x + start.w, rtl.width - 11.0);
        assert!(rtl.get(Node::App(0)).unwrap().x > rtl.get(Node::App(1)).unwrap().x);
        assert_eq!(rtl.slots().iter().map(|s| s.0).collect::<Vec<_>>(), [1, 0]);
        // No apps: the placeholder takes the strip.
        assert!(dock(&s, 1.0, 0, &[Strip::Apps(0)], 50.0, false).get(Node::Empty).is_some_and(|p| p.w == 66.0));
    }
}
