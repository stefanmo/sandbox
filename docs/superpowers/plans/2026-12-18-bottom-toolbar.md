# Bottom Toolbar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the particle selector and controls into a toolbar strip at the bottom of the window, with large symbol buttons, and render the sandbox only in the area above it.

**Architecture:** A new pure module `layout.rs` computes the toolbar layout (with wrapping), the play area, the sandbox viewport inside it, cursor→cell mapping and window snapping. `PostProcess` gains its own nearest-neighbour scaling pass (replacing the `pixels` `ScalingRenderer` call) and renders into play-area-sized textures, then composites into the top of the surface with a viewport. `ui.rs` draws the toolbar; `toolbar.rs` holds the tool table, the button widget and the code-drawn symbols.

**Tech Stack:** Rust, wgpu 0.13 (via `pixels::wgpu`), imgui 0.8 / imgui-wgpu 0.20, winit 0.27.

**Spec:** `docs/superpowers/specs/2026-12-18-bottom-toolbar-design.md`

## Global Constraints

- No new dependencies.
- The sandbox frame's alpha is a material flag (0 = glow, 0<a<255 = Glitch, 255 = normal); the scaling pass copies RGBA unchanged with the existing `Nearest` sampler.
- Bindings in `post_process.wgsl` stay in sync with the bind group layouts in `post_process.rs`.
- Surface/render format stays `Bgra8UnormSrgb`; the `pixels` texture is `Rgba8UnormSrgb`.
- imgui works in logical pixels; GPU passes, cursor positions and window sizes are physical. Convert with `window.scale_factor()`; toolbar height is rounded to whole physical pixels.
- Sizes (logical px): button 76×92, gap 6, toolbar padding 8, controls block 200 wide × 92 tall.
- Toolbar background colour: `[20, 20, 20]` (`#141414`); button background `#1e1e1e`, hovered `#252525`, selected `#2a2a2a`; selected outline in the tool's own colour (Delete: `[224, 80, 80]`).
- Window snapping keeps today's rule: snap only when both play-area ratios are within 20% of an integer.
- Code stays `cargo fmt`-clean. Verification is `cargo test`, `cargo check` and running the game (`cargo run`).
- Commits follow Conventional Commits, subject ≤ 72 chars, no trailing punctuation; end each with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Clicking a gap or the empty background of the toolbar must not paint into the bottom row of the sandbox: the toolbar imgui window must span the whole strip so `want_capture_mouse` is true everywhere in it (Task 3, manual check).
2. Dragging a stroke from the play area down over the toolbar keeps painting along the bottom edge (clamped), as today at the window edge (Task 1 test `window_to_cell_clamps`, Task 2 manual check).
3. Fractional HiDPI (1.25, 1.5): toolbar height, play area and cursor mapping must agree to the pixel (Task 1 test `toolbar_height_px_hidpi`; Task 2 manual check with `WINIT_X11_SCALE_FACTOR=1.5`).
4. Toggling the UI with `1` must immediately resize the play area to the full window and back, with no stretched or stale frame (Task 2 relayout path; Task 3 manual check).
5. Pressing Backspace while the Empty Sandbox popup is already open, or with the game already paused, must not lose the "was paused" state: closing the popup restores exactly the pause state from before the first request (Task 4 manual check).

---

## File Structure

- Create `src/layout.rs`: pure layout maths and its unit tests. No wgpu/imgui types.
- Create `src/toolbar.rs`: the tool table (type, name, key), `tool_button` widget, `draw_symbol`.
- Modify `src/post_process.rs`, `post_process.wgsl`: scaling pass, play-area-sized textures, viewport composite, clear colour.
- Modify `src/main.rs`: window sizes, relayout on resize/scale/toggle, render wiring, Backspace.
- Modify `src/game.rs`: cursor mapping and snapping via `layout.rs`.
- Modify `src/ui.rs`: toolbar window replaces the selector/second-row/toggle windows; empty-sandbox request flag.
- Docs: `CLAUDE.md`, `README.md`, `todo.md`.

---

### Task 1: Layout maths

**Files:**
- Create: `src/layout.rs` (with `#[cfg(test)] mod tests`)
- Modify: `src/main.rs` (add `mod layout;`)

**Interfaces:**
- Produces (all in `crate::layout`):
  - `pub const BUTTON_SIZE: [f32; 2] = [76.0, 92.0]; pub const GAP: f32 = 6.0; pub const PADDING: f32 = 8.0; pub const CONTROLS_SIZE: [f32; 2] = [200.0, 92.0];`
  - `pub struct ToolbarLayout { pub height: f32, pub tools: Vec<[f32; 2]>, pub controls: [f32; 2] }` — logical px, positions relative to the toolbar's top-left.
  - `pub fn toolbar_layout(width: f32, tool_count: usize) -> ToolbarLayout`
  - `pub fn toolbar_height_px(window_width_px: u32, scale_factor: f64, visible: bool) -> u32` — uses `toolbar_layout(width_px / scale, TOOL_COUNT)`; `0` when not visible.
  - `pub const TOOL_COUNT: usize = 14;`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct Rect { pub x: u32, pub y: u32, pub width: u32, pub height: u32 }`
  - `pub fn play_area(window_px: (u32, u32), toolbar_height_px: u32) -> (u32, u32)` — `(w, h.saturating_sub(tb))`, each at least 1.
  - `pub fn sandbox_viewport(play_area: (u32, u32)) -> Rect`
  - `pub fn window_to_cell(pos: (f64, f64), viewport: Rect) -> (usize, usize)`
  - `pub fn snap_window_size(window_px: (u32, u32), scale_factor: f64, toolbar_visible: bool) -> Option<(u32, u32)>`

Wrapping algorithm (flow layout, the one non-obvious piece):

```
avail = width - 2*PADDING
per_row = max(1, floor((avail + GAP) / (BUTTON_W + GAP)))
tool i -> row i / per_row, col i % per_row; x = PADDING + col*(BUTTON_W+GAP), y = PADDING + row*(BUTTON_H+GAP)
last_row_used = (tools in last row)*(BUTTON_W+GAP) - GAP
controls go on the last tool row, right-aligned (x = width - PADDING - CONTROLS_W),
  if last_row_used + GAP + CONTROLS_W <= avail; otherwise on a new row at the same x
  (or x = PADDING if the controls alone are wider than avail)
height = 2*PADDING + rows*BUTTON_H + (rows-1)*GAP
```

`sandbox_viewport`: `s = min(w/480, h/270)`; if `s >= 1` use `floor(s)`; size = `round(480*s) × round(270*s)`, centred (integer division of the leftover).

`snap_window_size`: `tb = toolbar_height_px(w, scale, visible)`, play = `play_area`, ratios against 480/270; if both fractions are < 0.2 or > 0.8, new width `rw*480`, new height `rh*270 + toolbar_height_px(rw*480, …)`; return `None` when out of tolerance or already equal to the input.

- [ ] **Step 1: Write the failing tests** in `src/layout.rs`:

```rust
#[test] fn one_row_at_default_width() {
    let l = toolbar_layout(1440.0, 14);
    assert_eq!(l.height, 108.0);
    assert_eq!(l.tools[0], [8.0, 8.0]);
    assert_eq!(l.tools[13], [1074.0, 8.0]);
    assert_eq!(l.controls, [1232.0, 8.0]);
}
#[test] fn wraps_to_two_rows_at_960() {
    let l = toolbar_layout(960.0, 14);
    assert_eq!(l.height, 206.0);
    assert_eq!(l.tools[10], [828.0, 8.0]);
    assert_eq!(l.tools[11], [8.0, 106.0]);
    assert_eq!(l.controls, [752.0, 106.0]);
}
#[test] fn controls_get_own_row_at_480() {
    let l = toolbar_layout(480.0, 14);
    assert_eq!(l.height, 402.0);
    assert_eq!(l.tools[13], [254.0, 204.0]);
    assert_eq!(l.controls, [272.0, 302.0]);
}
#[test] fn toolbar_height_px_hidpi() {
    assert_eq!(toolbar_height_px(2160, 1.5, true), 162);
    assert_eq!(toolbar_height_px(1800, 1.25, true), 135);
    assert_eq!(toolbar_height_px(1440, 1.0, false), 0);
}
#[test] fn play_area_subtracts_toolbar() {
    assert_eq!(play_area((1440, 918), 108), (1440, 810));
}
#[test] fn viewport_integer_scale_centred() {
    assert_eq!(sandbox_viewport((1440, 810)), Rect { x: 0, y: 0, width: 1440, height: 810 });
    assert_eq!(sandbox_viewport((1000, 700)), Rect { x: 20, y: 80, width: 960, height: 540 });
}
#[test] fn viewport_fits_below_1x() {
    assert_eq!(sandbox_viewport((400, 200)), Rect { x: 22, y: 0, width: 356, height: 200 });
}
#[test] fn window_to_cell_maps_through_viewport() {
    let v = Rect { x: 20, y: 80, width: 960, height: 540 };
    assert_eq!(window_to_cell((25.0, 85.0), v), (2, 2));
    assert_eq!(window_to_cell((979.0, 619.0), v), (479, 269));
}
#[test] fn window_to_cell_clamps() {
    let v = Rect { x: 20, y: 80, width: 960, height: 540 };
    assert_eq!(window_to_cell((0.0, 0.0), v), (0, 0));
    assert_eq!(window_to_cell((-50.0, 5000.0), v), (0, 269));
    assert_eq!(window_to_cell((5000.0, 700.0), v), (479, 269));
}
#[test] fn snaps_play_area_and_adds_toolbar() {
    assert_eq!(snap_window_size((1445, 925), 1.0, true), Some((1440, 918)));
    assert_eq!(snap_window_size((1440, 918), 1.0, true), None);
    assert_eq!(snap_window_size((1700, 918), 1.0, true), None);
    assert_eq!(snap_window_size((1445, 815), 1.0, false), Some((1440, 810)));
}
```

- [ ] **Step 2: Run** `cargo test layout` — Expected: FAIL to compile (functions not defined).
- [ ] **Step 3: Implement** the interfaces above in `src/layout.rs`; add `mod layout;` to `main.rs`. Allow `dead_code` on the module until Task 2 uses it only if `cargo check` warns.
- [ ] **Step 4: Run** `cargo test layout` — Expected: all 10 tests PASS. `cargo fmt --check` clean.
- [ ] **Step 5: Commit**

```bash
git add src/layout.rs src/main.rs
git commit -m "refactor: add layout maths for a toolbar below the play area"
```

---

### Task 2: Render the sandbox into the play area

After this task the sandbox renders only above a (still empty) dark strip; the old floating UI still draws on top and is replaced in Task 3.

**Files:**
- Modify: `post_process.wgsl` (new entry point `scale_main`), `src/post_process.rs`, `src/main.rs`, `src/game.rs`, `CLAUDE.md` (frame flow + rendering sections)

**Interfaces:**
- Consumes: `layout::{toolbar_height_px, play_area, sandbox_viewport, window_to_cell, snap_window_size, Rect, toolbar_layout, TOOL_COUNT}`.
- Produces:
  - `PostProcess::new(device: &Device, pixels_texture: &Texture, play_area: (u32, u32)) -> Self`
  - `PostProcess::resize(&mut self, device: &Device, play_area: (u32, u32))`
  - `PostProcess::render(&self, encoder: &mut CommandEncoder, render_texture: &TextureView)` — now runs scale → copy glowing → blur V → blur H → final.
  - `UI::toolbar_visible(&self) -> bool` (returns `should_display_ui`).
  - `fn current_viewport(window: &Window, ui: &UI) -> layout::Rect` and `fn relayout(window: &Window, pixels: &mut Pixels, post_process: &mut PostProcess, ui: &UI)` in `main.rs`.
  - `Game::place_queued_particles(&mut self, viewport: layout::Rect)` (replaces the `&Pixels` parameter).
  - `Game::handle_window_resize(&mut self, window: &Window, toolbar_visible: bool) -> bool` — returns `true` when it changed the window size (caller then calls `relayout`).

Decisions:
- `scale_main` samples `input_texture` (binding 1, layout 1) at `texture_coordinates` and returns it unchanged. Its pass targets `texture1` (play-area size), clears to black, and calls `pass.set_viewport` to `sandbox_viewport(play_area)` so the fullscreen triangle lands in the centred, scaled rect. Bind group built once from `pixels_texture.create_view(&Default::default())` (the `pixels` texture never changes size). Pipeline target format `Bgra8UnormSrgb` like the others.
- `texture1..3` and the texture-size uniform are play-area-sized.
- The final pass clears the surface to the toolbar colour `[20,20,20]` (as linear `Color` for the sRGB target: `20/255` converted sRGB→linear ≈ `0.00699`), and sets viewport and scissor to `(0, 0, play_w, play_h)`.
- `main.rs` stops calling `context.scaling_renderer.render`; `pixels.resize_surface` still gets the full window size.
- `relayout` is called on `Resized`, `ScaleFactorChanged`, after a snap, and after key `1` toggles the UI.
- Window creation: inner size `LogicalSize(1440, 810 + toolbar_layout(1440.0, TOOL_COUNT).height)`; min inner size `LogicalSize(480, 270 + toolbar_layout(480.0, TOOL_COUNT).height)`.
- Shift/Ctrl axis locks keep working as today (they lock physical cursor coordinates before mapping).

- [ ] **Step 1: Add `scale_main` to `post_process.wgsl` and the scale pass to `post_process.rs`**; change `new`/`resize`/`render` to the signatures above.
- [ ] **Step 2: Wire `main.rs` and `game.rs`** per the decisions above (`current_viewport`, `relayout`, window sizes, `place_queued_particles(viewport)`, `handle_window_resize` via `snap_window_size`). Delete the now-unused `pixels.window_pos_to_pixel`/`clamp_pixel_pos` calls.
- [ ] **Step 3: Run** `cargo test && cargo check` — Expected: tests pass, no warnings from changed code.
- [ ] **Step 4: Run the game** `cargo run` and check:
  - window opens at 1440×918 logical; sand area fills the top 1440×810, a dark 108 px strip below;
  - painting lands exactly under the cursor at the four corners of the play area;
  - glowing particles (Fire, Electricity) bloom and Glitch shows its RGB split;
  - resize to ~1000 wide: sandbox shows 2× centred with black borders; strip height follows the wrap (206 px at 960 wide);
  - dragging a stroke from the sand down into the strip paints along the bottom row;
  - key `1` makes the play area fill the whole window and back;
  - `WINIT_X11_SCALE_FACTOR=1.5 cargo run` (under X11/XWayland): painting still lands under the cursor.
- [ ] **Step 5: Update `CLAUDE.md`**: frame flow step 3 and the Rendering section (our scale pass replaces the `pixels` scaling pass; five passes; textures are play-area-sized; final pass draws into the top region).
- [ ] **Step 6: Commit**

```bash
git add post_process.wgsl src/post_process.rs src/main.rs src/game.rs CLAUDE.md
git commit -m "feat: keep the sand area clear of the menu"
```

---

### Task 3: Toolbar with symbol buttons

**Files:**
- Create: `src/toolbar.rs`
- Modify: `src/ui.rs`, `src/main.rs` (`mod toolbar;`), `README.md`, `CLAUDE.md` (*Adding a particle type* step 5), `todo.md`

**Interfaces:**
- Consumes: `layout::{toolbar_layout, ToolbarLayout, BUTTON_SIZE, CONTROLS_SIZE, TOOL_COUNT}`, `ui::{ptype_ui_color}`.
- Produces:
  - `pub const TOOLS: [(Option<ParticleType>, &str, &str); TOOL_COUNT]` in `toolbar.rs` — (type, name, key) in today's order: Delete D, Sand S, Water W, Acid A, Iridium I, Replicator R, Plant P, Cryotheum C, Unstable U, Electricity E, Life L, Fire F, Mirror M, Glitch G.
  - `pub fn tool_button(ui: &Ui, index: usize, pos: [f32; 2], selected: bool) -> bool` — clicked.
  - `pub fn draw_symbol(draw_list: &DrawListMut, ptype: Option<ParticleType>, origin: [f32; 2], size: f32)` — shapes designed on a 24×24 grid, scaled by `size / 24`.
  - `pub fn symbol_color(ptype: Option<ParticleType>) -> [f32; 4]` — `ptype_ui_color` as floats, Delete `[224, 80, 80]`.

Decisions:
- One imgui window `toolbar_window` at `[0, window_logical_h - layout.height]`, size `[window_logical_w, layout.height]`, no title/move/resize/scrollbar, `draw_background(false)` (the strip colour comes from the final-pass clear). It spans the full strip so clicks anywhere on it are captured.
- `tool_button`: `ui.invisible_button` of `BUTTON_SIZE`, then via `ui.get_window_draw_list()`: rounded background (radius 10, colours from Global Constraints), outline (2 px, tool colour) when selected, symbol 40×40 centred horizontally with top at +16, name centred at +66 in `#cfcfcf`, key letter top-right (+5 from right, +4 from top) in `#777` inside a 1 px `#444` rounded box.
- `draw_symbol`: imgui 0.8 has no polyline/convex fill; draw filled polygons as triangle fans with `add_triangle(..).filled(true)`, strokes with `add_line(..).thickness(2 * scale)`, plus `add_circle`/`add_rect`. Shapes follow the mockup (`.superpowers/brainstorm/2636777-1797582278/content/button-style.html`, option B, whose inline SVGs use the same 24-unit grid and are the source shapes). Glitch is multicolour: magenta `#ff00ff`, cyan `#00ffff`, and the tool colour bars.
- Controls block at `layout.controls`, 200×92: row 1 "Brush" + `Slider::new("##brush", 1, 10)` + key hints `-` `=`; row 2 "Pause" checkbox-style toggle labelled with key `Space`, and "Empty" button with key `Backspace`. Keep the existing style colours for the slider/buttons.
- Remove `toggle_ui_window`, `particle_selection_window`, `second_row_window` and the hardcoded `1416`. Keep the empty-sandbox popup behaviour unchanged here (Task 4 reworks it). FPS window moves to `y = window_logical_h - toolbar_height_logical - 26`.

- [ ] **Step 1: Create `toolbar.rs`** with `TOOLS`, `symbol_color`, `draw_symbol`, `tool_button`; add a unit test that `TOOLS` names/keys match the list above and that every `Some` type in it has a non-panicking `ptype_ui_color`.
- [ ] **Step 2: Run** `cargo test toolbar` — Expected: PASS.
- [ ] **Step 3: Replace the old windows in `UI::render`** with the toolbar window per the decisions above.
- [ ] **Step 4: Run the game** and check against mockup B: 14 buttons with symbols, names and keys; selected tool outlined in its colour; clicking a button selects it; clicking a gap or the strip background places nothing; at 960 wide the toolbar wraps to two rows with controls on the right of row 2; at minimum width controls get their own row; brush slider, Pause and Empty work; key `1` hides and restores the toolbar.
- [ ] **Step 5: Docs.** `README.md`: remove the "Toggle UI" checkbox mention if present and describe the toolbar. `CLAUDE.md` *Adding a particle type* step 5: replace the `particle_selector_button`/`1416` note with "add an entry to `TOOLS` and a symbol in `draw_symbol` (`toolbar.rs`), bump `TOOL_COUNT`". `todo.md`: delete "The UI bounding box extends a bit too far to the right".
- [ ] **Step 6: Commit**

```bash
git add src/toolbar.rs src/ui.rs src/main.rs README.md CLAUDE.md todo.md
git commit -m "feat: replace the tool menu with a toolbar of large buttons"
```

---

### Task 4: Backspace asks before emptying

**Files:**
- Modify: `src/ui.rs`, `src/main.rs`, `README.md` (Backspace control description)

**Interfaces:**
- Produces: `UI::request_empty_sandbox(&mut self)` — sets `empty_requested: bool`.

Decisions:
- Both the Empty button and Backspace set `empty_requested`. In `UI::render`, at root level (outside the toolbar window, so it works while the toolbar is hidden): if `empty_requested` and the popup is not already open, set `was_paused_before_popup = *game_paused`, pause, `open_popup("empty_sandbox_popup")`; clear the flag. The `popup_modal` is also built at root level. Yes/No restore `was_paused_before_popup` as today.
- `handle_key_press` Backspace calls `ui.request_empty_sandbox()` instead of `game.sandbox.empty_out()`.

- [ ] **Step 1: Implement** the flag, the root-level popup, and the key change.
- [ ] **Step 2: Run** `cargo check`, then the game: Backspace opens the popup and pauses; No restores the previous pause state; Yes empties; Backspace twice while open, then No, restores the original pause state; works with the toolbar hidden; the Empty button behaves the same.
- [ ] **Step 3: Update `README.md`** so Backspace reads as "Empty the sandbox (asks first)".
- [ ] **Step 4: Commit**

```bash
git add src/ui.rs src/main.rs README.md
git commit -m "feat: ask before emptying the sandbox with Backspace"
```
