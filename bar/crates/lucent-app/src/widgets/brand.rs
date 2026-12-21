//! Provider glyphs (`BrandGlyph` in components/ui.tsx: Lucent's own simple marks on a coloured tile) and the strokes
//! they and the charts are drawn with. Quads have no rotation, so a stroke is a row of overlapping round dots.

use lucent_render::{Quad, Rgba};

use super::ui::Ui;

/// A round-capped line from `a` to `b`, `w` px wide.
pub fn stroke(ui: &mut Ui, a: (f32, f32), b: (f32, f32), w: f32, color: Rgba) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    let step = (w * 0.45).max(0.6);
    let n = (len / step).ceil().max(1.0) as usize;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + dx * t, a.1 + dy * t);
        ui.quad(Quad::new(x - w / 2.0, y - w / 2.0, w, w, color).radius(w / 2.0));
    }
}

/// A polyline through `pts` (one stroke per segment).
pub fn polyline(ui: &mut Ui, pts: &[(f32, f32)], w: f32, color: Rgba) {
    for s in pts.windows(2) {
        stroke(ui, s[0], s[1], w, color);
    }
}

/// An arc of the circle `c`, `r` from `a0` to `a1` (degrees, clockwise from 12 o'clock).
pub fn arc(ui: &mut Ui, c: (f32, f32), r: f32, a0: f32, a1: f32, w: f32, color: Rgba) {
    let n = (((a1 - a0).abs().to_radians() * r) / (w * 0.45).max(0.6)).ceil().max(1.0) as usize;
    for i in 0..=n {
        let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
        let (x, y) = (c.0 + r * a.sin(), c.1 - r * a.cos());
        ui.quad(Quad::new(x - w / 2.0, y - w / 2.0, w, w, color).radius(w / 2.0));
    }
}

/// The Lucent capsule of an app-icon theme (`assets/capsules/<id>-capsule.png`, scripts/gen_obsidian.py): the Start button draws it centred over the theme's own tile, like SystemMenu.tsx.
pub fn capsule_png(theme: &str) -> Option<&'static [u8]> {
    macro_rules! png {
        ($id:literal) => {
            include_bytes!(concat!("../../assets/capsules/", $id, "-capsule.png")).as_slice()
        };
    }
    Some(match theme {
        "beige" => png!("beige"),
        "obsidian" => png!("obsidian"),
        "cobalt" => png!("cobalt"),
        "purple" => png!("purple"),
        "teal" => png!("teal"),
        "frost" => png!("frost"),
        "rose" => png!("rose"),
        "orange" => png!("orange"),
        "cerulean" => png!("cerulean"),
        "old-beige" => png!("old-beige"),
        "old-obsidian" => png!("old-obsidian"),
        "old-cobalt" => png!("old-cobalt"),
        "old-purple" => png!("old-purple"),
        "old-teal" => png!("old-teal"),
        "old-frost" => png!("old-frost"),
        "old-rose" => png!("old-rose"),
        "old-orange" => png!("old-orange"),
        "old-cerulean" => png!("old-cerulean"),
        // The glass button: the neutral capsule over the see-through tile, whose rim is a picture of its own.
        "black" | "liquid-glass" => png!("obsidian"),
        "glass-rim-0" => include_bytes!("../../assets/capsules/glass-rim-0.png"),
        "glass-rim-1" => include_bytes!("../../assets/capsules/glass-rim-1.png"),
        "glass-rim-2" => include_bytes!("../../assets/capsules/glass-rim-2.png"),
        "glass-rim-3" => include_bytes!("../../assets/capsules/glass-rim-3.png"),
        "glass-rim-4" => include_bytes!("../../assets/capsules/glass-rim-4.png"),
        _ => return None,
    })
}

/// The obsidian of an app-icon theme (`assets/stones/<id>.jpg`, one long slab): the Start button's tile. None for the old themes: a plain tile.
pub fn stone_image(theme: &str) -> Option<&'static [u8]> {
    macro_rules! jpg {
        ($id:literal) => {
            include_bytes!(concat!("../../assets/stones/", $id, ".jpg")).as_slice()
        };
    }
    Some(match theme {
        "beige" => jpg!("beige"),
        "obsidian" | "black" => jpg!("obsidian"),
        "cobalt" => jpg!("cobalt"),
        "purple" => jpg!("purple"),
        "teal" => jpg!("teal"),
        "frost" => jpg!("frost"),
        "rose" => jpg!("rose"),
        "orange" => jpg!("orange"),
        "cerulean" => jpg!("cerulean"),
        // Veins of light on nothing.
        "liquid-glass" => include_bytes!("../../assets/stones/liquid-glass.png"),
        _ => return None,
    })
}

/// `capsule_png` ids of the glass tile's rim (square, clear in the middle), corner radius 0.3 to 0.5 of its side in
/// equal steps (`RIM_RADII` in scripts/gen_obsidian.py).
pub const GLASS_RIMS: [&str; 5] = ["glass-rim-0", "glass-rim-1", "glass-rim-2", "glass-rim-3", "glass-rim-4"];

/// The icon-array key of a theme's Lucent capsule (`capsule_png`).
pub fn capsule_key(theme: &str) -> String {
    format!("lucent:{theme}")
}

