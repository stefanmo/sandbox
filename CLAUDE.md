# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

A falling-sand simulation game: a single Rust binary crate (~3k lines) that simulates a 480x270 particle grid on the CPU and renders it with `pixels`/`wgpu`, with an `imgui` UI on top. Fork of `JMS55/sandbox` (`upstream` remote).

## Commands

```sh
cargo run              # dev build; opt-level = 3 is set for dev, so it is playable
cargo run --release    # LTO build
cargo check
cargo fmt              # code is rustfmt-clean with default settings; keep it that way
```

- There are no tests, no lint config and no build CI. Verification means `cargo check` plus running the game. The only workflows lint commit messages and cut releases (see Commits and releases).
- A C++ compiler must be on `PATH`: `imgui-sys` compiles Dear ImGui from source. Without one the build fails at `imgui-sys` with "Failed to find tool. Is `c++` installed?" (Fedora: `gcc-c++`).
- Debug builds show the FPS counter by default (`cfg!(debug_assertions)`). In-game, `2` toggles FPS and `3` toggles the puffin profiler, which is the way to measure the `update`/`render` scopes.
- Flatpak: `flatpak/com.github.jms55.Sandbox.json` builds with `cargo --offline build --release` from the vendored crate list in `flatpak/crate-sources.json`. That list has to match `Cargo.lock`; it is currently stale (it still points at `parasyte/pixels`, while `Cargo.lock` pins the `JMS55/pixels` fork).

## Architecture

### Frame flow (`main.rs`)

The winit event loop owns `Game`, `Pixels`, `PostProcess` and `UI`:

1. `NewEvents`: add elapsed time to `game.frame_time`.
2. `MainEventsCleared`: `game.handle_window_resize` → `game.place_queued_particles` → `game.update`.
3. `RedrawRequested`: `sandbox.render` (CPU, into the `pixels` frame) → `PostProcess` (scaling and bloom) → `UI`.

The window is split into the play area and the toolbar strip below it (`layout.rs`, which also maps cursor positions to cells and snaps the window size). `relayout` in `main.rs` resizes the surface and the post-process textures; call it whenever the window size, scale factor or toolbar visibility changes.

`Game` (`game.rs`) holds input state and runs a fixed timestep: `update` steps the sandbox once per 1/60 s of accumulated `frame_time`. All tick counters in particle state are therefore in 60ths of a second. Brush strokes are queued per `CursorMoved` and rasterized as Bresenham lines between consecutive cursor positions.

### Simulation (`sandbox.rs`, `particle.rs`, `behavior.rs`)

- `Sandbox.cells` is `Box<[[Option<Particle>; HEIGHT]; WIDTH]>`, indexed **`sandbox[x][y]`** (column first, via `Index<usize>`). `y = 0` is the top row, so `y + 1` is down.
- `Sandbox::update` runs three full-grid passes per tick: `move_update` → `temperature_update` → `state_update`.
- `particle.rs` is data and dispatch: the `Particle` struct, the `ParticleType` enum, per-type property tables written as exhaustive `match`es (no wildcard arms), and `move_particle`/`update`, which dispatch by type to free functions in `behavior.rs`.
- `behavior.rs` holds the rules: shared movement archetypes (`move_solid`, `move_powder`, `move_liquid`, `move_gas`), special movers, and one `update_*` per type for interactions. Every function takes `(sandbox, x, y)`.
- `extra_data1`/`extra_data2` (`i8`) are per-type scratch state with no shared meaning (Sand: wet flag; Plant: growth left / growable; Fire: hue / ticks stationary; Life: fall counter / dead flag; ...). Read the type's `move_*`/`update_*` before reusing one.
- Temperature diffuses between 4-neighbours from a snapshot (`last_cells`). In `thermal_conductivity()` a higher value means *slower* transfer, and it must be > 1. Most state changes are temperature thresholds (Sand→Glass, Water↔Steam, Plant→Fire, ...).
- `sandbox.rng` is a fixed-seed `Pcg64`; all simulation randomness goes through it.

Invariants that are easy to break:

- `Particle` is `Copy`. `sandbox[x][y].unwrap()` yields a copy, so it is read-only; mutate through `sandbox[x][y].as_mut().unwrap()`. Assigning to a field of an unwrapped copy compiles and silently does nothing (`move_electricity` does this with `temp.unwrap().extra_data1 = ...`).
- A `move_*` function must return the particle's new position, and that cell must still be `Some`: `move_update` unwraps it to stamp `last_update`, which is what stops a particle that moved into a not-yet-visited cell from moving twice. A mover therefore cannot delete its own particle. Flag it instead and delete in `update_*` (Electricity uses `extra_data2 = -1`).
- `update_counter` is a `u8` that wraps to 1; 0 is reserved for "never updated" (new particles).

### Rendering (`sandbox.rs`, `post_process.rs`, `post_process.wgsl`)

- `Sandbox::render` composes each pixel on the CPU: `base_color` + temperature tint + noise shimmer + per-particle `color_offset`. The noise comes from a background thread over a bounded `flume` channel, and `render` blocks on `recv()`.
- **The alpha channel is a material flag for the shader, not transparency**: `0` = glowing (bloom source), strictly between 0 and 255 = Glitch (RGB split), `255` = normal. This is why `PixelsBuilder` uses `BlendState::REPLACE`.
- `PostProcess` runs five fullscreen passes over three play-area-sized textures: scale the `pixels` texture into tex1 (nearest, integer scale, centred via the viewport; this replaces the `pixels` scaling renderer, which is not called), copy glowing pixels (tex1→tex2), vertical blur (2→3), horizontal blur (3→2), final composite of tex1 + tex2 into the top-left play area of the surface. The final pass clears the rest of the surface to the toolbar colour. The UI then draws over the surface with `LoadOp::Load`. The textures and bind groups are rebuilt by `relayout`.
- `post_process.wgsl` is one module holding every entry point. Bindings 1 and 2 are declared twice with different types because the passes use different bind group layouts; keep the three layouts in `post_process.rs` in sync with it.
- The surface format `Bgra8UnormSrgb` is hardcoded in both `post_process.rs` and `ui.rs`.
- `post_process.wgsl` and `Inter-SemiBold.otf` live at the repo root and are embedded with `include_wgsl!`/`include_bytes!`.

### Other

- `heap_array.rs` allocates the grid arrays directly on the heap with `unsafe`, because `Box::new([...])` builds the ~1 MB array on the stack first. Its array types are tied to `SANDBOX_WIDTH`/`SANDBOX_HEIGHT`.
- `pixels` is a git dependency on a fork (`JMS55/pixels`, branch `main`). All wgpu types come from the `pixels::wgpu` re-export and are handed to `imgui-wgpu`, so `pixels`, `imgui-wgpu` and the `wgpu` entry in `Cargo.toml` have to resolve to a single wgpu version.
- `imgui_platform.rs` feeds winit events to imgui. It replaces `imgui-winit-support`, whose winit 0.27 releases need a newer imgui and wgpu. Do not go below winit 0.27 / smithay-client-toolkit 0.16.1: older versions show no window on current Wayland compositors.

## Adding a particle type

The compiler enforces most of this through the exhaustive matches; the starred steps it does not catch.

1. Add the `ParticleType` variant and fill in every `match` in `impl Particle` (`particle.rs`).
2. \* Add an arm to `Distribution<ParticleType> for Standard` and bump its `gen_range(0..18)`. Glitch uses this to spawn random types.
3. Add `update_*`/`move_*` functions in `behavior.rs` as needed.
4. `ui.rs`: `ptype_ui_color`; `toolbar.rs`: an arm in `draw_symbol`. Use `unreachable!()` for types the player cannot place (Glass, SuperLife, Blood, Smoke, Steam).
5. \* If placeable: an entry in `TOOLS` (`toolbar.rs`) and a bump of `TOOL_COUNT` (`layout.rs`), a key in `handle_key_press` (`main.rs`) matching the key in `TOOLS`, and the controls list in `README.md`.
6. \* Commit it as `feat:` so it reaches the changelog.

## Commits and releases

- Commit messages follow Conventional Commits: `type(scope): description`. Allowed types: `feat`, `fix`, `perf`, `refactor`, `docs`, `style`, `test`, `build`, `ci`, `chore`, `revert` (`committed.toml`). The `Commits` workflow checks every commit in a PR; when squash-merging, the PR title becomes the commit and must follow the same format. The check also enforces subject and body lines of at most 72 characters, no trailing punctuation on the subject, no WIP or fixup commits, and no merge commits inside a PR (rebase instead of merging master into it).
- The type decides the release: `feat` bumps minor, `fix` and `perf` bump patch, and `!` after the type or a `BREAKING CHANGE:` footer bumps major. Other types never trigger a release. The changelog lists only `feat`, `fix`, `perf` and `refactor` commits plus breaking changes of any type, so write those descriptions for players.
- release-plz (`release-plz.toml`, `.github/workflows/release-plz.yml`) keeps a release PR open with the version bump and changelog entry. Merging it tags `vX.Y.Z` and publishes the GitHub release. Do not bump `version` in `Cargo.toml` or edit released `CHANGELOG.md` entries by hand; hand-written notes go under `## [Unreleased]`.

## Project notes

`todo.md` holds the known bugs, the todo list and the release procedure (release-plz plus the manual Flatpak steps).
