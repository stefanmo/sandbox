# Bottom toolbar: design

## Intent

The particle selector today is a row of flat coloured pills floating over the top of the
play area, with a second row (Paused, Empty Sandbox, Brush Size) under it. Two problems,
in the owner's words: the buttons are "fugly", and they sit over the play area.

The goal is a toolbar in its own strip at the bottom of the window, with large buttons:
a large symbol, the tool's name under it, and the keyboard key that selects it. The play
area sits entirely above the strip and nothing is drawn over the sand.

## Goals

- A toolbar strip at the bottom of the window; the sandbox renders only in the area above it.
- One button per tool (Delete plus the 13 placeable particles, in today's order). Each button:
  - dark background (style "B" from the mockups),
  - a large symbol drawn in the particle's colour (`ptype_ui_color`; Delete uses a red),
  - the tool's name under the symbol,
  - the key letter in the top-right corner (D, S, W, A, I, R, P, C, U, E, L, F, M, G,
    as bound in `handle_key_press` in `main.rs`),
  - when selected: an outline in the tool's own colour and a slightly lighter background.
- Brush size, Pause and Empty Sandbox move into the right end of the toolbar, each showing
  its key (`-`/`=`, Space, Backspace). Empty Sandbox keeps its confirmation popup.
- When the window is too narrow for one row, the toolbar **wraps onto more rows**; the
  toolbar gets taller and the play area gets shorter.

## Non-goals

- No change to the simulation, the particle set, or the key bindings, except that
  Backspace now asks for confirmation (see Decided).
- No new art pipeline: no image files, no SVGs, no icon font.
- No replacement of imgui (it is on the todo list, but not here).

## Anti-goals

- Anything drawn over the play area other than the FPS counter and the profiler (debug tools).
- Blurry sand: the play area keeps today's integer-scaled, nearest-neighbour look.
- Tools hidden off-screen at small window sizes (that is why the toolbar wraps, not scrolls).

## Approaches considered

### Giving the play area its own space

1. **Own scaling pass in `post_process.rs` (chosen).** Replace the `pixels` `ScalingRenderer`
   call with a new pass that samples the `pixels` texture (`context.texture`, public) and
   draws it into a play-area-sized `texture1`. The other post-process textures become
   play-area-sized too, and the final pass draws into the top region of the surface.
2. **Patch the `pixels` fork** so its `ScalingRenderer::resize` (`pub(crate)` today) can
   target a sub-rectangle. Rejected: `pixels` is a git dependency on someone else's fork;
   carrying our own patch on it is ongoing maintenance.

There is no third reasonable option: letting the sandbox fill the window and drawing the
toolbar over it is what we are getting rid of.

### Drawing the symbols

1. Icon font (e.g. Lucide) merged into the imgui font atlas: least work, crisp, but
   one-colour and limited to existing symbols.
2. **Draw the symbols in code with imgui's draw list (chosen by the owner).** No new
   files or dependencies, full control over each shape, and multicolour where useful
   (Glitch). Most work of the three.
3. SVGs rasterised to imgui textures at startup: custom multicolour art, but a new
   dependency, texture plumbing in `imgui-wgpu`, and 14 SVGs to draw.

## Decided

- **Style B**: dark buttons, symbols tinted in the particle colour, outline in own colour
  when selected. The reference mockup is
  `.superpowers/brainstorm/2636777-1797582278/content/button-style.html` (option B). Its
  symbols are a starting point: drop for Water, flame for Fire, bolt for Electricity,
  leaf/sprout for Plant, snowflake for Cryotheum, flask for Acid, pile for Sand,
  trash can for Delete, overlapping squares for Replicator, a glider-style block
  pattern for Life, a diagonal mirror for Mirror, offset RGB bars for Glitch, a
  reinforced block for Iridium, a burst for Unstable.
- **Symbols are drawn in code** via imgui's `DrawListMut` (lines, polylines, filled
  convex polygons, circles, rects), scaled from a fixed design grid to the button's
  symbol size.
- **Wrap**, not scroll or shrink, when the window is narrow.
- Brush size, Pause and Empty Sandbox live in the toolbar.
- **Backspace asks before emptying**, like the button: both open the same confirmation
  popup (pausing the game while it is open, restoring the paused state after). The key
  handler sets a request flag the UI reads to open the popup.

## Proposed by Claude (owner may correct)

- **Toggle UI (key `1`)** hides the whole toolbar and gives the play area the full
  window. The on-screen "Toggle UI" checkbox goes away; the key stays.
- **FPS counter** stays where it is, over the bottom-left of the play area (now just above
  the toolbar). The profiler window is unchanged.
- **Default window size** grows by the toolbar height, so the play area stays exactly 3×
  (1440×810 logical) by default.
- **Window snapping** (`Game::handle_window_resize`) snaps the *play area* (window minus
  toolbar) to integer multiples of 480×270, recomputing the toolbar height for the new
  width before snapping.
- **Play area scaling** keeps today's `pixels` behaviour: the largest integer scale that
  fits, centred, black around it; non-integer only when the area is smaller than 1×.
- **Mouse mapping**: replace `pixels.window_pos_to_pixel`/`clamp_pixel_pos` with our own
  mapping from window position to sandbox cell using the play-area rectangle. A drag that
  leaves the play area clamps to the nearest edge cell, as today. Clicks that start on the
  toolbar do not place particles (imgui already reports `want_capture_mouse` there).

- **Snapping rule** is unchanged: snap only when within 20% of an integer multiple.
- **Toolbar height** is rounded to whole physical pixels at fractional scale factors.
- **Toolbar background**: the strip is cleared to the toolbar's dark background colour
  behind the imgui window, so stale frames never show through.
- **Symbol colours** use the raw `ptype_ui_color` values even for dark materials, as the
  mockup does.

## Constraints

- wgpu 0.13 via `pixels::wgpu`; imgui 0.8 / imgui-wgpu 0.20. No new dependencies.
- The alpha channel of the sandbox frame is a material flag (0 = glow, mid = Glitch,
  255 = normal). The new scaling pass must copy it unchanged, with nearest filtering.
- `post_process.wgsl` holds every entry point and its bindings must stay in sync with the
  bind group layouts in `post_process.rs`.
- Surface format `Bgra8UnormSrgb` is hardcoded in `post_process.rs` and `ui.rs`.
- HiDPI: imgui works in logical pixels (font scaled by `1 / scale_factor`); the GPU
  passes and window snapping work in physical pixels. The toolbar height must be
  converted with the window's scale factor where the two meet.
- The toolbar height depends on the window width (wrapping) and is known only once imgui
  lays it out. The play-area rectangle for a frame should come from a layout computed
  from the window width (fixed button size, gaps and padding), not from last frame's
  imgui output, so the renderer, mouse mapping and snapping all agree.

## Docs to update

- `README.md` controls section if anything about the UI controls changes (Toggle UI
  checkbox removal), and `flatpak/screenshot.png` at release time.
- `CLAUDE.md`: the "selector's width `1416` is hardcoded in two places" note under
  *Adding a particle type* and the frame-flow description (scaling pass).
- `todo.md`: the known bug "The UI bounding box extends a bit too far to the right"
  should go away with this; remove it if it does.
- Commit as `feat:` with a player-facing description (it reaches the changelog).

## Left to the builder

- Exact sizes (button size, symbol size, gaps, padding, outline width, corner radius),
  within the look of mockup B: roughly 76×92 logical-pixel buttons, ~40 px symbols,
  6 px gaps.
- The exact shape of each symbol, keeping the list above as the intent.
- How the right-hand controls wrap: they may take their own row at narrow widths.
- The minimum window size, which must leave room for the toolbar at its narrowest
  wrapped layout plus at least a 1× play area.
- Code layout (e.g. a `toolbar.rs` module for layout maths and symbol drawing).
