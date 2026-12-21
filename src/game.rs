use crate::layout::{snap_window_size, window_to_cell, Rect};
use crate::particle::{Particle, ParticleType};
use crate::sandbox::{Sandbox, SANDBOX_HEIGHT, SANDBOX_WIDTH};
use std::time::{Duration, Instant};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::Window;

const TARGET_TIME_PER_UPDATE: Duration = Duration::from_nanos(16666670);
/// Sandbox ticks per update. A particle moves at most about one cell per tick, so this sets
/// how fast things move on screen. It also speeds up every timer kept in ticks (Fire burning
/// out, Unstable's fuse, ...).
const TICKS_PER_UPDATE: usize = 3;

pub struct Game {
    pub sandbox: Sandbox,

    // Update timing info
    pub frame_time: Duration,
    pub is_paused: bool,
    pub should_update_once: bool,

    // Particle placement info
    pub selected_particle: Option<ParticleType>,
    pub brush_size: u8,
    pub x_axis_locked: Option<f64>,
    pub y_axis_locked: Option<f64>,
    pub should_place_particles: bool,
    pub cursor_position: PhysicalPosition<f64>,
    pub previous_cursor_position: PhysicalPosition<f64>,
    pub particle_placement_queue: Vec<(PhysicalPosition<f64>, PhysicalPosition<f64>)>,

    pub last_window_resize: Option<Instant>,
}

impl Game {
    pub fn new() -> Self {
        Self {
            sandbox: Sandbox::new(),

            frame_time: Duration::from_secs(0),
            is_paused: false,
            should_update_once: false,

            selected_particle: Some(ParticleType::Sand),
            brush_size: 3,
            x_axis_locked: None,
            y_axis_locked: None,
            should_place_particles: false,
            cursor_position: PhysicalPosition::new(0.0, 0.0),
            previous_cursor_position: PhysicalPosition::new(0.0, 0.0),
            particle_placement_queue: Vec::new(),

            last_window_resize: None,
        }
    }

    pub fn update(&mut self) {
        while self.frame_time >= TARGET_TIME_PER_UPDATE {
            if !self.is_paused || self.should_update_once {
                self.should_update_once = false;
                for _ in 0..TICKS_PER_UPDATE {
                    self.sandbox.update();
                }
            }
            self.frame_time -= TARGET_TIME_PER_UPDATE;
        }
    }

    pub fn handle_cursor_move(&mut self, new_cursor_position: PhysicalPosition<f64>) {
        self.previous_cursor_position = self.cursor_position;
        self.cursor_position = new_cursor_position;

        if self.should_place_particles {
            self.particle_placement_queue
                .push((self.previous_cursor_position, self.cursor_position));
        }
    }

    /// Place particles in a straight line from previous_cursor_position to cursor_position
    /// In addition, use data cached from WindowEvent::CursorMoved to ensure all gestures are properly captured
    pub fn place_queued_particles(&mut self, viewport: Rect) {
        // Queue current position if should_place_particles
        if self.should_place_particles {
            self.particle_placement_queue
                .push((self.previous_cursor_position, self.cursor_position));
        }
        // Place each particle
        for (p1, mut p2) in self.particle_placement_queue.drain(..) {
            // Adjust coordinates
            if let Some(locked_x) = self.x_axis_locked {
                if self.selected_particle != Some(ParticleType::Electricity) {
                    p2.x = locked_x;
                }
            }
            if let Some(locked_y) = self.y_axis_locked {
                if self.selected_particle != Some(ParticleType::Electricity) {
                    p2.y = locked_y;
                }
            }
            let (p1x, p1y) = window_to_cell((p1.x, p1.y), viewport);
            let (p2x, p2y) = window_to_cell((p2.x, p2.y), viewport);

            // Don't place multiple Electricity vertically
            let brush_size_x = self.brush_size as usize;
            let brush_size_y = if self.selected_particle == Some(ParticleType::Electricity) {
                1
            } else {
                self.brush_size as usize
            };

            // Place particles (Bresenham's line algorithm)
            let (mut p1x, mut p1y) = (p1x as isize, p1y as isize);
            let (p2x, p2y) = (p2x as isize, p2y as isize);
            let dx = (p2x - p1x).abs();
            let sx = if p1x < p2x { 1 } else { -1 };
            let dy = -(p2y - p1y).abs();
            let sy = if p1y < p2y { 1 } else { -1 };
            let mut err = dx + dy;
            loop {
                let (x, y) = (p1x as usize, p1y as usize);
                for x in x..(x + brush_size_x) {
                    for y in y..(y + brush_size_y) {
                        if x < SANDBOX_WIDTH && y < SANDBOX_HEIGHT {
                            match self.selected_particle {
                                Some(selected_particle) => {
                                    if self.sandbox[x][y].is_none() {
                                        self.sandbox[x][y] = Some(Particle::new(
                                            selected_particle,
                                            &mut self.sandbox.rng,
                                        ));
                                    }
                                }
                                None => self.sandbox[x][y] = None,
                            }
                        }
                    }
                }

                if p1x == p2x && p1y == p2y {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    p1x += sx;
                }
                if e2 <= dx {
                    err += dx;
                    p1y += sy;
                }
            }
        }
    }

    /// Once the window has stopped resizing, snap the play area to a multiple of the sandbox
    /// size. Returns whether the window size was changed.
    pub fn handle_window_resize(&mut self, window: &Window, toolbar_visible: bool) -> bool {
        match self.last_window_resize {
            Some(last_window_resize)
                if last_window_resize.elapsed() >= Duration::from_millis(50) =>
            {
                self.last_window_resize = None;
                let size = window.inner_size();
                match snap_window_size(
                    (size.width, size.height),
                    window.scale_factor(),
                    toolbar_visible,
                ) {
                    Some((width, height)) => {
                        window.set_inner_size(PhysicalSize::new(width, height));
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }
}
