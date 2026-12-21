mod behavior;
mod game;
mod heap_array;
mod imgui_platform;
mod layout;
mod particle;
mod post_process;
mod sandbox;
mod toolbar;
mod ui;

use crate::layout::{
    in_play_area, play_area, sandbox_viewport, toolbar_height_px, toolbar_layout, Rect, TOOL_COUNT,
};
use crate::particle::ParticleType;
use crate::post_process::PostProcess;
use crate::sandbox::{SANDBOX_HEIGHT, SANDBOX_WIDTH};
use crate::ui::UI;
use game::Game;
use pixels::wgpu::BlendState;
use pixels::{Pixels, PixelsBuilder, SurfaceTexture};
use puffin::profile_scope;
use std::time::Instant;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Event, MouseButton, VirtualKeyCode, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowBuilder};

fn main() {
    // Leave half the CPU threads free, so the simulation does not starve the rest of the
    // system (drivers in particular). RAYON_NUM_THREADS overrides this.
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
            .expect("Failed to set up the simulation thread pool");
    }

    // Setup game
    let mut game = Game::new();
    let mut last_update = Instant::now();

    // Setup windowing
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Sandbox")
        .with_inner_size(LogicalSize::new(
            SANDBOX_WIDTH as f64,
            SANDBOX_HEIGHT as f64 + toolbar_layout(1440.0, TOOL_COUNT).height as f64,
        ))
        .with_min_inner_size(LogicalSize::new(
            480.0,
            270.0 + toolbar_layout(480.0, TOOL_COUNT).height as f64,
        ))
        .build(&event_loop)
        .expect("Failed to create a window");

    // Setup rendering
    let surface_size = window.inner_size();
    let surface_texture = SurfaceTexture::new(surface_size.width, surface_size.height, &window);
    let mut pixels =
        PixelsBuilder::new(SANDBOX_WIDTH as u32, SANDBOX_HEIGHT as u32, surface_texture)
            .blend_state(BlendState::REPLACE)
            .build()
            .expect("Failed to setup rendering");
    let mut ui = UI::new(&window, pixels.device(), pixels.queue());
    let mut post_process = PostProcess::new(
        pixels.device(),
        pixels.texture(),
        play_area_px(&window, &ui),
    );

    // Handle events
    event_loop.run(move |event, _, control_flow| {
        match &event {
            Event::NewEvents(_) => {
                let now = Instant::now();
                let time_since_last_frame = last_update.elapsed();
                game.frame_time += time_since_last_frame;
                ui.start_of_frame(time_since_last_frame);
                last_update = now;
            }

            Event::WindowEvent { event, .. } => match event {
                // Window events
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                WindowEvent::Resized(_) => {
                    relayout(&window, &mut pixels, &mut post_process, &ui);
                    game.last_window_resize = Some(Instant::now());
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    ui.set_scale_factor(*scale_factor, pixels.device(), pixels.queue());
                    relayout(&window, &mut pixels, &mut post_process, &ui);
                }

                // Mouse events
                WindowEvent::CursorMoved { position, .. } => game.handle_cursor_move(*position),
                WindowEvent::MouseInput { button, state, .. } => {
                    // A stroke starts only on a press inside the play area that the UI does
                    // not claim, so clicks on the toolbar never paint; releasing anywhere ends it
                    if *button == MouseButton::Left {
                        game.should_place_particles = *state == ElementState::Pressed
                            && !ui.ui_wants_mouse_input()
                            && in_play_area(
                                (game.cursor_position.x, game.cursor_position.y),
                                play_area_px(&window, &ui),
                            );
                    }
                }

                // Keyboard events
                WindowEvent::ModifiersChanged(modifiers) => {
                    game.x_axis_locked = if modifiers.shift() {
                        Some(game.cursor_position.x)
                    } else {
                        None
                    };
                    game.y_axis_locked = if modifiers.ctrl() {
                        Some(game.cursor_position.y)
                    } else {
                        None
                    };
                }
                WindowEvent::KeyboardInput { input, .. } => {
                    if input.state == ElementState::Pressed {
                        handle_key_press(
                            &input.virtual_keycode,
                            &window,
                            control_flow,
                            &mut game,
                            &mut ui,
                        );
                        if input.virtual_keycode == Some(VirtualKeyCode::Key1) {
                            relayout(&window, &mut pixels, &mut post_process, &ui);
                        }
                    }
                }

                _ => {}
            },

            Event::MainEventsCleared => {
                // Update game state
                if game.handle_window_resize(&window, ui.toolbar_visible()) {
                    relayout(&window, &mut pixels, &mut post_process, &ui);
                }
                game.place_queued_particles(current_viewport(&window, &ui));
                game.update();

                // Prepare render
                ui.prepare_render(&window);
                window.request_redraw();
            }

            // Render
            Event::RedrawRequested(_) => {
                profile_scope!("render");
                game.sandbox.render(pixels.get_frame());

                profile_scope!("render_gpu");
                let _ = pixels.render_with(|encoder, surface_texture, context| {
                    post_process.render(encoder, surface_texture);

                    ui.render(
                        &mut game.sandbox,
                        &mut game.selected_particle,
                        &mut game.brush_size,
                        &mut game.is_paused,
                        &window,
                        &context.device,
                        &context.queue,
                        encoder,
                        surface_texture,
                    );

                    Ok(())
                });
            }

            _ => {}
        }

        ui.handle_event(&window, &event);
    });
}

/// The size in physical pixels of the area above the toolbar.
fn play_area_px(window: &Window, ui: &UI) -> (u32, u32) {
    let size = window.inner_size();
    let toolbar = toolbar_height_px(size.width, window.scale_factor(), ui.toolbar_visible());
    play_area((size.width, size.height), toolbar)
}

/// Where the sandbox is drawn in the window, in physical pixels.
fn current_viewport(window: &Window, ui: &UI) -> Rect {
    sandbox_viewport(play_area_px(window, ui))
}

/// Resize the surface and the post-process textures to the current window and toolbar.
fn relayout(window: &Window, pixels: &mut Pixels, post_process: &mut PostProcess, ui: &UI) {
    let size = window.inner_size();
    pixels.resize_surface(size.width, size.height);
    post_process.resize(pixels.device(), play_area_px(window, ui));
}

fn handle_key_press(
    keycode: &Option<VirtualKeyCode>,
    window: &Window,
    control_flow: &mut ControlFlow,
    game: &mut Game,
    ui: &mut UI,
) {
    match keycode {
        // Misc controls
        Some(VirtualKeyCode::Escape) => *control_flow = ControlFlow::Exit,
        Some(VirtualKeyCode::Return) => {
            let fullscreen = match window.fullscreen() {
                Some(_) => None,
                None => Some(Fullscreen::Borderless(window.current_monitor())),
            };
            window.set_fullscreen(fullscreen);
        }
        Some(VirtualKeyCode::Back) => ui.request_empty_sandbox(),
        Some(VirtualKeyCode::Space) => game.is_paused = !game.is_paused,
        Some(VirtualKeyCode::Period) if game.is_paused => {
            game.should_update_once = true;
        }
        Some(VirtualKeyCode::Equals) => {
            if game.brush_size < 10 {
                game.brush_size += 1
            }
        }
        Some(VirtualKeyCode::Minus) => {
            if game.brush_size > 1 {
                game.brush_size -= 1
            }
        }
        Some(VirtualKeyCode::Key1) => ui.toggle_display_ui(),
        Some(VirtualKeyCode::Key2) => ui.toggle_display_fps(),
        Some(VirtualKeyCode::Key3) => ui.toggle_display_profiler(),

        // Particle selection controls
        Some(VirtualKeyCode::D) => {
            game.selected_particle = None;
        }
        Some(VirtualKeyCode::S) => {
            game.selected_particle = Some(ParticleType::Sand);
        }
        Some(VirtualKeyCode::W) => {
            game.selected_particle = Some(ParticleType::Water);
        }
        Some(VirtualKeyCode::A) => {
            game.selected_particle = Some(ParticleType::Acid);
        }
        Some(VirtualKeyCode::I) => {
            game.selected_particle = Some(ParticleType::Iridium);
        }
        Some(VirtualKeyCode::R) => {
            game.selected_particle = Some(ParticleType::Replicator);
        }
        Some(VirtualKeyCode::P) => {
            game.selected_particle = Some(ParticleType::Plant);
        }
        Some(VirtualKeyCode::C) => {
            game.selected_particle = Some(ParticleType::Cryotheum);
        }
        Some(VirtualKeyCode::U) => {
            game.selected_particle = Some(ParticleType::Unstable);
        }
        Some(VirtualKeyCode::E) => {
            game.selected_particle = Some(ParticleType::Electricity);
        }
        Some(VirtualKeyCode::L) => {
            game.selected_particle = Some(ParticleType::Life);
        }
        Some(VirtualKeyCode::F) => {
            game.selected_particle = Some(ParticleType::Fire);
        }
        Some(VirtualKeyCode::M) => {
            game.selected_particle = Some(ParticleType::Mirror);
        }
        Some(VirtualKeyCode::G) => {
            game.selected_particle = Some(ParticleType::Glitch);
        }
        _ => {}
    }
}
