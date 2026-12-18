//! The toolbar's tool buttons: which tools there are, and how each button and its symbol
//! are drawn. Symbols are designed on a 24×24 grid and scaled to the size asked for.

use crate::layout::{BUTTON_SIZE, TOOL_COUNT};
use crate::particle::ParticleType;
use crate::ui::ptype_ui_color;
use imgui::{sys, DrawListMut, ImColor32, Ui};

/// Every tool in toolbar order: its particle type (`None` is the delete tool), its name,
/// and the key that selects it (see `handle_key_press` in `main.rs`).
pub const TOOLS: [(Option<ParticleType>, &str, &str); TOOL_COUNT] = [
    (None, "Delete", "D"),
    (Some(ParticleType::Sand), "Sand", "S"),
    (Some(ParticleType::Water), "Water", "W"),
    (Some(ParticleType::Acid), "Acid", "A"),
    (Some(ParticleType::Iridium), "Iridium", "I"),
    (Some(ParticleType::Replicator), "Replicator", "R"),
    (Some(ParticleType::Plant), "Plant", "P"),
    (Some(ParticleType::Cryotheum), "Cryotheum", "C"),
    (Some(ParticleType::Unstable), "Unstable", "U"),
    (Some(ParticleType::Electricity), "Electricity", "E"),
    (Some(ParticleType::Life), "Life", "L"),
    (Some(ParticleType::Fire), "Fire", "F"),
    (Some(ParticleType::Mirror), "Mirror", "M"),
    (Some(ParticleType::Glitch), "Glitch", "G"),
];

const BACKGROUND: [f32; 4] = rgb(0x1e, 0x1e, 0x1e);
const BACKGROUND_HOVERED: [f32; 4] = rgb(0x25, 0x25, 0x25);
const BACKGROUND_SELECTED: [f32; 4] = rgb(0x2a, 0x2a, 0x2a);
const NAME: [f32; 4] = rgb(0xcf, 0xcf, 0xcf);
const KEY: [f32; 4] = rgb(0x77, 0x77, 0x77);
const KEY_BORDER: [f32; 4] = rgb(0x44, 0x44, 0x44);
const SYMBOL_SIZE: f32 = 40.0;

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The colour a tool's symbol and selection outline are drawn in.
pub fn symbol_color(ptype: Option<ParticleType>) -> [f32; 4] {
    match ptype {
        None => rgb(224, 80, 80),
        Some(_) => {
            let [r, g, b] = ptype_ui_color(ptype);
            rgb(r, g, b)
        }
    }
}

/// Draw the button for `TOOLS[index]` at `pos` (window coordinates). Returns whether it was
/// clicked.
pub fn tool_button(ui: &Ui, index: usize, pos: [f32; 2], selected: bool) -> bool {
    let (ptype, name, key) = TOOLS[index];
    ui.set_cursor_pos(pos);
    let clicked = ui.invisible_button(format!("##tool{}", index), BUTTON_SIZE);
    let hovered = ui.is_item_hovered();
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let color = symbol_color(ptype);

    let draw_list = ui.get_window_draw_list();
    let background = if selected {
        BACKGROUND_SELECTED
    } else if hovered {
        BACKGROUND_HOVERED
    } else {
        BACKGROUND
    };
    draw_list
        .add_rect(min, max, background)
        .filled(true)
        .rounding(10.0)
        .build();
    if selected {
        draw_list
            .add_rect(
                [min[0] + 1.0, min[1] + 1.0],
                [max[0] - 1.0, max[1] - 1.0],
                color,
            )
            .rounding(10.0)
            .thickness(2.0)
            .build();
    }

    let symbol_origin = [min[0] + (BUTTON_SIZE[0] - SYMBOL_SIZE) / 2.0, min[1] + 16.0];
    draw_symbol(&draw_list, ptype, symbol_origin, SYMBOL_SIZE);

    let name_size = ui.calc_text_size(name);
    draw_list.add_text(
        [
            min[0] + (BUTTON_SIZE[0] - name_size[0]) / 2.0,
            min[1] + 66.0,
        ],
        NAME,
        name,
    );

    let key_size = ui.calc_text_size(key);
    let key_min = [max[0] - 5.0 - key_size[0] - 6.0, min[1] + 4.0];
    let key_max = [max[0] - 5.0, key_min[1] + key_size[1] + 2.0];
    draw_list
        .add_rect(key_min, key_max, KEY_BORDER)
        .rounding(3.0)
        .build();
    draw_list.add_text([key_min[0] + 3.0, key_min[1] + 1.0], KEY, key);

    clicked
}

/// Draws shapes given in 24×24 grid units, scaled and offset into the button.
struct Pen<'a> {
    draw_list: &'a DrawListMut<'a>,
    origin: [f32; 2],
    scale: f32,
}

impl<'a> Pen<'a> {
    fn at(&self, (x, y): (f32, f32)) -> [f32; 2] {
        [
            self.origin[0] + x * self.scale,
            self.origin[1] + y * self.scale,
        ]
    }

    /// An open polyline.
    fn stroke(&self, points: &[(f32, f32)], color: [f32; 4], thickness: f32) {
        for pair in points.windows(2) {
            self.draw_list
                .add_line(self.at(pair[0]), self.at(pair[1]), color)
                .thickness(thickness * self.scale)
                .build();
        }
    }

    /// A closed polyline.
    fn outline(&self, points: &[(f32, f32)], color: [f32; 4], thickness: f32) {
        self.stroke(points, color, thickness);
        self.stroke(&[points[points.len() - 1], points[0]], color, thickness);
    }

    /// A filled convex polygon. imgui-rs 0.8 has no polygon fill, so this calls Dear ImGui's
    /// path API on the current window's draw list, which is the list `draw_list` wraps.
    /// One anti-aliased polygon avoids the seams a fan of separate triangles shows.
    fn fill(&self, points: &[(f32, f32)], color: [f32; 4]) {
        let color = ImColor32::from(color).to_bits();
        // SAFETY: called inside a window while `self.draw_list` (the same window draw list)
        // is alive, so the pointer is valid and nothing else is drawing into it.
        unsafe {
            let draw_list = sys::igGetWindowDrawList();
            for &point in points {
                let [x, y] = self.at(point);
                sys::ImDrawList_PathLineTo(draw_list, sys::ImVec2 { x, y });
            }
            sys::ImDrawList_PathFillConvex(draw_list, color);
        }
    }

    fn rect(&self, min: (f32, f32), max: (f32, f32), color: [f32; 4], thickness: Option<f32>) {
        let rect = self.draw_list.add_rect(self.at(min), self.at(max), color);
        match thickness {
            Some(thickness) => rect.thickness(thickness * self.scale).build(),
            None => rect.filled(true).build(),
        }
    }

    fn circle(&self, center: (f32, f32), radius: f32, color: [f32; 4]) {
        self.draw_list
            .add_circle(self.at(center), radius * self.scale, color)
            .filled(true)
            .build();
    }
}

// Filled shapes, in 24×24 grid units. `Pen::fill` needs each one convex and clockwise on
// screen (y down), which Dear ImGui's anti-aliasing assumes.
const SAND_PILE: &[(f32, f32)] = &[
    (3.0, 20.0),
    (7.0, 13.0),
    (12.0, 9.5),
    (17.0, 13.0),
    (21.0, 20.0),
];
const WATER_TIP: &[(f32, f32)] = &[(12.0, 3.0), (18.0, 12.0), (6.0, 12.0)];
const ACID_LIQUID: &[(f32, f32)] = &[
    (7.0, 15.0),
    (17.0, 15.0),
    (19.0, 19.5),
    (18.0, 20.5),
    (6.0, 20.5),
    (5.0, 19.5),
];
const LEAF_LEFT: &[(f32, f32)] = &[
    (12.0, 13.0),
    (8.0, 12.5),
    (5.5, 9.5),
    (5.0, 5.0),
    (9.0, 6.0),
    (11.5, 9.0),
];
const LEAF_RIGHT: &[(f32, f32)] = &[
    (12.0, 11.0),
    (12.5, 7.5),
    (15.0, 4.5),
    (19.0, 4.0),
    (18.5, 8.0),
    (16.0, 10.5),
];
const BOLT_TOP: &[(f32, f32)] = &[(13.0, 2.0), (12.0, 10.0), (11.0, 14.0), (4.0, 14.0)];
const BOLT_BOTTOM: &[(f32, f32)] = &[(12.0, 10.0), (19.0, 10.0), (10.0, 22.0), (11.0, 14.0)];
const FLAME: &[(f32, f32)] = &[
    (12.0, 2.0),
    (15.5, 6.5),
    (18.0, 11.0),
    (18.0, 15.0),
    (16.0, 19.0),
    (12.0, 21.0),
    (8.0, 19.0),
    (6.0, 15.0),
    (6.5, 11.5),
    (8.5, 7.5),
];
const FLAME_CORE: &[(f32, f32)] = &[
    (12.0, 10.0),
    (14.5, 14.0),
    (14.0, 17.5),
    (12.0, 19.0),
    (10.0, 17.5),
    (9.5, 14.0),
];

/// Draw the symbol for `ptype` in a `size`×`size` square with its top-left at `origin`.
pub fn draw_symbol(
    draw_list: &DrawListMut,
    ptype: Option<ParticleType>,
    origin: [f32; 2],
    size: f32,
) {
    let pen = Pen {
        draw_list,
        origin,
        scale: size / 24.0,
    };
    let c = symbol_color(ptype);
    match ptype {
        // Trash can
        None => {
            pen.stroke(&[(5.0, 7.0), (19.0, 7.0)], c, 2.0);
            pen.stroke(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)], c, 2.0);
            pen.stroke(
                &[(7.0, 7.0), (8.0, 20.0), (16.0, 20.0), (17.0, 7.0)],
                c,
                2.0,
            );
        }
        // A pile with grains falling onto it
        Some(ParticleType::Sand) => {
            pen.fill(SAND_PILE, c);
            pen.circle((12.0, 5.0), 1.3, c);
            pen.circle((8.5, 2.5), 1.0, c);
        }
        // Drop
        Some(ParticleType::Water) => {
            pen.circle((12.0, 15.0), 7.0, c);
            pen.fill(WATER_TIP, c);
        }
        // Flask with liquid in it
        Some(ParticleType::Acid) => {
            pen.stroke(&[(9.0, 3.0), (15.0, 3.0)], c, 2.0);
            pen.outline(
                &[
                    (10.0, 3.0),
                    (10.0, 9.0),
                    (4.5, 19.5),
                    (6.0, 21.0),
                    (18.0, 21.0),
                    (19.5, 19.5),
                    (14.0, 9.0),
                    (14.0, 3.0),
                ],
                c,
                2.0,
            );
            pen.fill(ACID_LIQUID, c);
        }
        // Reinforced block
        Some(ParticleType::Iridium) => {
            pen.rect((4.0, 4.0), (20.0, 20.0), c, Some(2.5));
            pen.stroke(&[(4.0, 12.0), (20.0, 12.0)], c, 1.5);
            pen.stroke(&[(12.0, 4.0), (12.0, 20.0)], c, 1.5);
        }
        // A square and its copy
        Some(ParticleType::Replicator) => {
            pen.rect((3.0, 3.0), (14.0, 14.0), c, Some(2.0));
            pen.rect((10.0, 10.0), (21.0, 21.0), c, None);
        }
        // Sprout
        Some(ParticleType::Plant) => {
            pen.stroke(&[(12.0, 21.0), (12.0, 10.0)], c, 2.0);
            pen.fill(LEAF_LEFT, c);
            pen.fill(LEAF_RIGHT, c);
        }
        // Snowflake
        Some(ParticleType::Cryotheum) => {
            pen.stroke(&[(12.0, 2.0), (12.0, 22.0)], c, 2.0);
            pen.stroke(&[(3.3, 7.0), (20.7, 17.0)], c, 2.0);
            pen.stroke(&[(3.3, 17.0), (20.7, 7.0)], c, 2.0);
            pen.stroke(&[(9.0, 4.0), (12.0, 7.0), (15.0, 4.0)], c, 2.0);
            pen.stroke(&[(9.0, 20.0), (12.0, 17.0), (15.0, 20.0)], c, 2.0);
        }
        // Burst around a core
        Some(ParticleType::Unstable) => {
            pen.outline(
                &[
                    (12.0, 2.0),
                    (15.0, 8.0),
                    (21.0, 9.0),
                    (17.0, 14.0),
                    (19.0, 21.0),
                    (12.0, 17.0),
                    (5.0, 21.0),
                    (7.0, 14.0),
                    (3.0, 9.0),
                    (9.0, 8.0),
                ],
                c,
                2.0,
            );
            pen.circle((12.0, 12.0), 2.5, c);
        }
        // Bolt, as two convex halves (fill only takes convex polygons)
        Some(ParticleType::Electricity) => {
            pen.fill(BOLT_TOP, c);
            pen.fill(BOLT_BOTTOM, c);
            // Cover the anti-aliased seam where the halves meet
            pen.stroke(&[(12.0, 10.0), (11.0, 14.0)], c, 1.0);
        }
        // A Game of Life glider
        Some(ParticleType::Life) => {
            for (x, y) in [
                (9.0, 3.0),
                (15.0, 9.0),
                (3.0, 15.0),
                (9.0, 15.0),
                (15.0, 15.0),
            ] {
                pen.rect((x, y), (x + 5.5, y + 5.5), c, None);
            }
        }
        // Flame with a bright core
        Some(ParticleType::Fire) => {
            pen.fill(FLAME, c);
            pen.fill(FLAME_CORE, rgb(255, 220, 120));
        }
        // Diagonal mirror and a reflected ray
        Some(ParticleType::Mirror) => {
            pen.stroke(&[(4.0, 20.0), (20.0, 4.0)], c, 3.0);
            pen.stroke(&[(2.0, 7.0), (17.0, 7.0), (17.0, 22.0)], c, 1.5);
        }
        // Colour-split bars
        Some(ParticleType::Glitch) => {
            pen.rect((3.0, 5.0), (15.0, 9.0), rgb(255, 0, 255), None);
            pen.rect((7.0, 10.0), (21.0, 14.0), rgb(0, 255, 255), None);
            pen.rect((4.0, 15.0), (13.0, 19.0), c, None);
        }
        Some(
            ParticleType::Glass
            | ParticleType::SuperLife
            | ParticleType::Blood
            | ParticleType::Smoke
            | ParticleType::Steam,
        ) => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_match_key_bindings_in_order() {
        let names: Vec<&str> = TOOLS.iter().map(|t| t.1).collect();
        let keys: Vec<&str> = TOOLS.iter().map(|t| t.2).collect();
        assert_eq!(
            names,
            [
                "Delete",
                "Sand",
                "Water",
                "Acid",
                "Iridium",
                "Replicator",
                "Plant",
                "Cryotheum",
                "Unstable",
                "Electricity",
                "Life",
                "Fire",
                "Mirror",
                "Glitch"
            ]
        );
        assert_eq!(
            keys,
            ["D", "S", "W", "A", "I", "R", "P", "C", "U", "E", "L", "F", "M", "G"]
        );
        assert!(TOOLS[0].0 == None);
        assert!(TOOLS[13].0 == Some(ParticleType::Glitch));
    }

    #[test]
    fn filled_shapes_are_convex_and_clockwise() {
        let shapes = [
            ("SAND_PILE", SAND_PILE),
            ("WATER_TIP", WATER_TIP),
            ("ACID_LIQUID", ACID_LIQUID),
            ("LEAF_LEFT", LEAF_LEFT),
            ("LEAF_RIGHT", LEAF_RIGHT),
            ("BOLT_TOP", BOLT_TOP),
            ("BOLT_BOTTOM", BOLT_BOTTOM),
            ("FLAME", FLAME),
            ("FLAME_CORE", FLAME_CORE),
        ];
        let bad: Vec<&str> = shapes
            .iter()
            .filter(|(_, points)| {
                (0..points.len()).any(|i| {
                    let (a, b, c) = (
                        points[i],
                        points[(i + 1) % points.len()],
                        points[(i + 2) % points.len()],
                    );
                    // With y pointing down, a clockwise turn has a positive cross product
                    (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) <= 0.0
                })
            })
            .map(|(name, _)| *name)
            .collect();
        assert!(bad.is_empty(), "not convex and clockwise: {:?}", bad);
    }

    #[test]
    fn every_tool_has_a_symbol_colour() {
        for (ptype, _, _) in TOOLS {
            assert_eq!(symbol_color(ptype)[3], 1.0);
        }
        assert_eq!(
            symbol_color(None),
            [224.0 / 255.0, 80.0 / 255.0, 80.0 / 255.0, 1.0]
        );
    }
}
