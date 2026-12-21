use crate::heap_array::{create_background_array, create_cells_array};
use crate::particle::{Particle, ParticleType};
use flume::{bounded as bounded_queue, Receiver};
use puffin::profile_scope;
use rand::{Rng, SeedableRng};
use rand_pcg::Pcg64;
use rayon::prelude::*;
use simdnoise::NoiseBuilder;
use std::ops::{Index, IndexMut, Range};
use std::thread;
use std::time::Instant;

pub const SANDBOX_WIDTH: usize = 1440;
pub const SANDBOX_HEIGHT: usize = 810;

pub struct Sandbox {
    pub cells: Box<[[Option<Particle>; SANDBOX_HEIGHT]; SANDBOX_WIDTH]>,
    /// Scratch grid that `temperature_update` writes into before swapping it with `cells`.
    next_cells: Box<[[Option<Particle>; SANDBOX_HEIGHT]; SANDBOX_WIDTH]>,
    pub rng: Pcg64,
    update_counter: u8,
    /// Sweep columns right to left this tick. Alternates every tick, so neither side gets
    /// the advantage of moving into cells its neighbors have just vacated.
    reverse_sweep: bool,
    background: Box<[u8; SANDBOX_HEIGHT * SANDBOX_WIDTH * 3]>,
    noise_queue_receiver: Receiver<Vec<f32>>,
}

impl Sandbox {
    pub fn new() -> Self {
        // Generate background
        let mut background = create_background_array(30);
        let mut i = 0;
        for y in 0..SANDBOX_HEIGHT {
            for x in 0..SANDBOX_WIDTH {
                let x = x + 2;
                let y = y + 2;

                // Generate grid
                if x % 7 == 0 || y % 7 == 0 {
                    background[i] = 60;
                    background[i + 1] = 60;
                    background[i + 2] = 60;
                }
                if x % 21 == 0 || y % 21 == 0 {
                    background[i] = 70;
                    background[i + 1] = 70;
                    background[i + 2] = 70;
                }
                if x % 35 == 0 || y % 35 == 0 {
                    background[i] = 80;
                    background[i + 1] = 80;
                    background[i + 2] = 80;
                }

                // Apply stripes
                if y % 2 == 0 {
                    background[i] -= 5;
                    background[i + 1] -= 5;
                    background[i + 2] -= 5;
                }

                // Apply vignette
                let x = x as isize - (SANDBOX_WIDTH as isize / 2);
                let y = y as isize - (SANDBOX_HEIGHT as isize / 2);
                let m = ((x.abs() + y.abs()) as f64 / 60.0).round() as u8;
                background[i] -= m;
                background[i + 1] -= m;
                background[i + 2] -= m;

                i += 3;
            }
        }

        // Setup noise queue
        let (noise_queue_sender, noise_queue_receiver) = bounded_queue(10);
        thread::spawn(move || {
            let start_time = Instant::now();
            loop {
                let dt = start_time.elapsed().as_secs_f32() * 20.0;
                let noise = generate_noise(dt);
                if noise_queue_sender.send(noise).is_err() {
                    break;
                }
            }
        });

        Self {
            cells: create_cells_array(None),
            next_cells: create_cells_array(None),
            rng: Pcg64::new(0xcafef00dd15ea5e5, 0xa02bdbf7bb3c0a7ac28fa16a64abf96),
            update_counter: 1,
            reverse_sweep: false,
            background,
            noise_queue_receiver,
        }
    }

    pub fn empty_out(&mut self) {
        for list in self.cells.iter_mut() {
            for cell in list.iter_mut() {
                *cell = None;
            }
        }
        self.update_counter = 1;
    }

    pub fn update(&mut self) {
        profile_scope!("update");
        self.move_update();
        self.temperature_update();
        self.state_update();
    }

    /// Move particles
    fn move_update(&mut self) {
        profile_scope!("move_particles");

        self.update_counter = self.update_counter.checked_add(1).unwrap_or(1);
        let counter = self.update_counter;
        self.reverse_sweep = !self.reverse_sweep;
        let reverse = self.reverse_sweep;

        run_strips(&mut self.cells, &mut self.rng, reverse, |strip, columns| {
            for x in sweep(columns, reverse) {
                for y in 0..SANDBOX_HEIGHT {
                    if let Some(particle) = strip[x][y] {
                        if particle.last_update != counter {
                            let (new_x, new_y) = particle.move_particle(strip, x, y);
                            strip[new_x][new_y].as_mut().unwrap().last_update = counter;
                        }
                    }
                }
            }
        });
    }

    /// Transfer temperature between adjacent particles
    ///
    /// Every adjacent pair exchanges `temperature / (tc1 + tc2)` in each direction, using
    /// the temperatures from before the pass. Each cell sums its own exchanges into
    /// `next_cells`, so columns are independent and run in parallel; the grids then swap.
    fn temperature_update(&mut self) {
        profile_scope!("temperature_transfer");

        let cells = &self.cells;
        self.next_cells
            .par_iter_mut()
            .enumerate()
            .for_each(|(x, column)| {
                for y in 0..SANDBOX_HEIGHT {
                    column[y] = cells[x][y];
                    let Some(particle) = column[y].as_mut() else {
                        continue;
                    };
                    let thermal_conductivity = particle.thermal_conductivity();
                    let temperature = particle.temperature;
                    let mut exchange = |neighbor: &Option<Particle>| {
                        if let Some(neighbor) = neighbor {
                            let tc = thermal_conductivity + neighbor.thermal_conductivity(); // TODO: Overflow
                            particle.temperature -= temperature / tc;
                            particle.temperature += neighbor.temperature / tc;
                        }
                    };
                    if y != SANDBOX_HEIGHT - 1 {
                        exchange(&cells[x][y + 1]);
                    }
                    if x != SANDBOX_WIDTH - 1 {
                        exchange(&cells[x + 1][y]);
                    }
                    if y != 0 {
                        exchange(&cells[x][y - 1]);
                    }
                    if x != 0 {
                        exchange(&cells[x - 1][y]);
                    }
                }
            });
        std::mem::swap(&mut self.cells, &mut self.next_cells);
    }

    /// Perform particle interactions and state updates
    fn state_update(&mut self) {
        profile_scope!("update_particles");

        self.update_counter = self.update_counter.checked_add(1).unwrap_or(1);
        let counter = self.update_counter;
        let reverse = self.reverse_sweep;

        run_strips(&mut self.cells, &mut self.rng, reverse, |strip, columns| {
            for x in sweep(columns, reverse) {
                for y in 0..SANDBOX_HEIGHT {
                    if let Some(particle) = strip[x][y] {
                        if particle.last_update != counter {
                            particle.update(strip, x, y);
                        }
                    }
                }
            }
        });
    }

    pub fn render(&mut self, frame: &mut [u8]) {
        profile_scope!("render_cpu");

        let noise = self.noise_queue_receiver.recv().ok();

        let cells = &self.cells;
        let background = &self.background;
        frame
            .par_chunks_mut(SANDBOX_WIDTH * 4)
            .enumerate()
            .for_each(|(y, frame)| {
                for x in 0..SANDBOX_WIDTH {
                    let i = y * SANDBOX_WIDTH + x;
                    if let Some(particle) = &cells[x][y] {
                        // Base color
                        let base_color = particle.base_color();

                        // Tint blue/red based on temperature, except for Electricity
                        let mut r = 0;
                        let mut b = 0;
                        let mut g = 0;
                        if particle.ptype != ParticleType::Electricity {
                            if particle.temperature < 0 {
                                b = -particle.temperature;
                                g = -particle.temperature / 30;
                            } else {
                                r = particle.temperature;
                            }
                        }

                        // Add Fire hue and shade
                        if particle.ptype == ParticleType::Fire {
                            g += particle.extra_data1 as i16;
                            r -= (particle.extra_data2 / 3) as i16;
                            g -= (particle.extra_data2 / 3) as i16;
                            b -= (particle.extra_data2 / 3) as i16;
                        }

                        // Add foam on top of Water
                        if particle.ptype == ParticleType::Water && y > 2 && y < SANDBOX_HEIGHT - 1
                        {
                            if cells[x][y - 1].is_none()
                                && cells[x][y - 2].is_none()
                                && cells[x][y - 3].is_none()
                                && cells[x][y + 1].map(|p| p.ptype) == Some(ParticleType::Water)
                            {
                                r += 35;
                                g += 35;
                                b += 35;
                            }
                        }

                        // Darken/Lighten based on noise
                        let m = noise
                            .as_ref()
                            .map(|noise| {
                                let shimmer_intensity = particle.shimmer_intensity();
                                (noise[i] * shimmer_intensity as f32) as i16
                            })
                            .unwrap_or(0);

                        // Combine everything together
                        let r = base_color.0 as i16 + r + m + particle.color_offset as i16;
                        let g = base_color.1 as i16 + g + m + particle.color_offset as i16;
                        let b = base_color.2 as i16 + b + m + particle.color_offset as i16;
                        let color = (
                            clamp(r, 0, 255) as u8,
                            clamp(g, 0, 255) as u8,
                            clamp(b, 0, 255) as u8,
                        );

                        let frame_i = x * 4;
                        frame[frame_i] = color.0;
                        frame[frame_i + 1] = color.1;
                        frame[frame_i + 2] = color.2;
                        frame[frame_i + 3] = if particle.is_glowing() {
                            0
                        } else if particle.ptype == ParticleType::Glitch {
                            120
                        } else {
                            255
                        };
                    } else {
                        let frame_i = x * 4;
                        let background_i = i * 3;
                        frame[frame_i] = background[background_i];
                        frame[frame_i + 1] = background[background_i + 1];
                        frame[frame_i + 2] = background[background_i + 2];
                        frame[frame_i + 3] = 255;
                    }
                }
            });
    }
}

/// Shimmer noise for one frame, one value in -1..=1 per cell. Generated in row chunks in
/// parallel and scaled over the whole buffer, so it matches a single-call
/// `generate_scaled`.
fn generate_noise(dt: f32) -> Vec<f32> {
    const WIDTH: usize = SANDBOX_WIDTH * 2;
    const HEIGHT: usize = (SANDBOX_HEIGHT + 1) / 2;
    const ROWS_PER_CHUNK: usize = 16;
    let chunks: Vec<(Vec<f32>, f32, f32)> = (0..HEIGHT)
        .step_by(ROWS_PER_CHUNK)
        .collect::<Vec<_>>()
        .into_par_iter()
        .map(|row| {
            let rows = ROWS_PER_CHUNK.min(HEIGHT - row);
            NoiseBuilder::turbulence_2d_offset(dt, WIDTH, dt + row as f32, rows).generate()
        })
        .collect();
    let min = chunks.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max = chunks.iter().map(|c| c.2).fold(f32::NEG_INFINITY, f32::max);
    let scale = 2.0 / (max - min);
    let mut noise = Vec::with_capacity(WIDTH * HEIGHT);
    for (chunk, _, _) in chunks {
        noise.extend(chunk.into_iter().map(|v| (v - min) * scale - 1.0));
    }
    noise
}

/// The furthest a particle's move or update reaches sideways from its own column: Unstable
/// turns everything within 30 columns into Smoke. A behavior that reaches further must
/// raise this, or `Strip` panics.
pub const MAX_REACH: usize = 30;

/// The minimum strip width: strips updated at the same time are one strip apart, so with
/// a width of 2 * MAX_REACH no two of them ever reach the same column.
const STRIP_WIDTH: usize = 2 * MAX_REACH;

/// One worker's view of the grid during a parallel pass: it owns a strip of columns and may
/// touch the columns within MAX_REACH of it. Column-wide reach is unrestricted, because
/// several behaviors scan a whole column (Water, Mirror, dead Life).
pub struct Strip {
    cells: *mut [Option<Particle>; SANDBOX_HEIGHT],
    reach: Range<usize>,
    pub rng: Pcg64,
}

// Safety: strips that run at the same time have disjoint `reach`es (see `run_strips`), and
// every column access is checked against `reach`.
unsafe impl Send for Strip {}

impl Index<usize> for Strip {
    type Output = [Option<Particle>; SANDBOX_HEIGHT];

    fn index(&self, x: usize) -> &Self::Output {
        assert!(
            self.reach.contains(&x),
            "column {x} outside strip reach {:?}",
            self.reach
        );
        unsafe { &*self.cells.add(x) }
    }
}

impl IndexMut<usize> for Strip {
    fn index_mut(&mut self, x: usize) -> &mut Self::Output {
        assert!(
            self.reach.contains(&x),
            "column {x} outside strip reach {:?}",
            self.reach
        );
        unsafe { &mut *self.cells.add(x) }
    }
}

/// Run `f` over every strip of columns in two groups, each in parallel: every other strip
/// starting from the left edge, then the rest. With `reverse`, the groups start from the
/// right edge instead, mirroring the order. Each strip gets its own RNG, seeded from `rng`,
/// so a run stays deterministic.
fn run_strips(
    cells: &mut [[Option<Particle>; SANDBOX_HEIGHT]; SANDBOX_WIDTH],
    rng: &mut Pcg64,
    reverse: bool,
    f: impl Fn(&mut Strip, Range<usize>) + Sync,
) {
    let count = (SANDBOX_WIDTH / STRIP_WIDTH).max(1);
    let columns = |i: usize| i * SANDBOX_WIDTH / count..(i + 1) * SANDBOX_WIDTH / count;
    let ptr = cells.as_mut_ptr();
    let first = if reverse { (count - 1) % 2 } else { 0 };
    for parity in [first, 1 - first] {
        let mut jobs: Vec<(Strip, Range<usize>)> = (parity..count)
            .step_by(2)
            .map(|i| {
                let columns = columns(i);
                let strip = Strip {
                    cells: ptr,
                    reach: columns.start.saturating_sub(MAX_REACH)
                        ..(columns.end + MAX_REACH).min(SANDBOX_WIDTH),
                    rng: Pcg64::seed_from_u64(rng.gen()),
                };
                (strip, columns)
            })
            .collect();
        jobs.par_iter_mut()
            .for_each(|(strip, columns)| f(strip, columns.clone()));
    }
}

/// The columns of a strip, left to right, or right to left when `reverse`.
fn sweep(columns: Range<usize>, reverse: bool) -> impl Iterator<Item = usize> {
    (0..columns.len()).map(move |i| {
        if reverse {
            columns.end - 1 - i
        } else {
            columns.start + i
        }
    })
}

impl Index<usize> for Sandbox {
    type Output = [Option<Particle>; SANDBOX_HEIGHT];

    fn index(&self, index: usize) -> &Self::Output {
        &self.cells[index]
    }
}

impl IndexMut<usize> for Sandbox {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.cells[index]
    }
}

fn clamp(value: i16, min: i16, max: i16) -> i16 {
    assert!(min <= max);
    let mut x = value;
    if x < min {
        x = min;
    }
    if x > max {
        x = max;
    }
    x
}

#[cfg(test)]
mod tick_timing {
    use super::*;
    use crate::particle::{Particle, ParticleType};
    use rand::Rng;

    #[test]
    #[ignore]
    fn time_ticks() {
        for (label, fill) in [("empty", 0.0), ("40% sand+water", 0.4)] {
            let mut s = Sandbox::new();
            for x in 0..SANDBOX_WIDTH {
                for y in 0..(SANDBOX_HEIGHT as f64 * fill) as usize {
                    let t = if x % 2 == 0 {
                        ParticleType::Sand
                    } else {
                        ParticleType::Water
                    };
                    s.cells[x][SANDBOX_HEIGHT - 1 - y] = Some(Particle::new(t, &mut s.rng));
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
            let mut t = [0.0f64; 3];
            for _ in 0..60 {
                let a = std::time::Instant::now();
                s.move_update();
                let b = std::time::Instant::now();
                s.temperature_update();
                let c = std::time::Instant::now();
                s.state_update();
                let d = std::time::Instant::now();
                t[0] += (b - a).as_secs_f64();
                t[1] += (c - b).as_secs_f64();
                t[2] += (d - c).as_secs_f64();
            }
            let ms = |v: f64| v * 1000.0 / 60.0;
            println!(
                "{label}: move {:.2} / temp {:.2} / state {:.2} ms/tick",
                ms(t[0]),
                ms(t[1]),
                ms(t[2])
            );
        }
    }

    #[test]
    #[ignore]
    fn temperature_matches_sequential() {
        let mut s = Sandbox::new();
        let types = [
            ParticleType::Sand,
            ParticleType::Water,
            ParticleType::Glass,
            ParticleType::Fire,
            ParticleType::Plant,
        ];
        for x in 0..SANDBOX_WIDTH {
            for y in 0..SANDBOX_HEIGHT {
                if s.rng.gen_bool(0.7) {
                    let mut p = Particle::new(types[s.rng.gen_range(0..types.len())], &mut s.rng);
                    p.temperature = s.rng.gen_range(-300..300);
                    s.cells[x][y] = Some(p);
                }
            }
        }
        // The previous sequential algorithm
        let last = s.cells.clone();
        let mut expected = s.cells.clone();
        for x in 0..SANDBOX_WIDTH {
            for y in 0..SANDBOX_HEIGHT {
                if let Some(p1) = &last[x][y] {
                    let tc1 = p1.thermal_conductivity();
                    let t1 = p1.temperature;
                    let mut n = vec![];
                    if y != SANDBOX_HEIGHT - 1 {
                        n.push((x, y + 1));
                    }
                    if x != SANDBOX_WIDTH - 1 {
                        n.push((x + 1, y));
                    }
                    if y != 0 {
                        n.push((x, y - 1));
                    }
                    if x != 0 {
                        n.push((x - 1, y));
                    }
                    for (x2, y2) in n {
                        if let Some(p2) = expected[x2][y2] {
                            let t = t1 / (tc1 + p2.thermal_conductivity());
                            expected[x][y].as_mut().unwrap().temperature -= t;
                            expected[x2][y2].as_mut().unwrap().temperature += t;
                        }
                    }
                }
            }
        }
        s.temperature_update();
        for x in 0..SANDBOX_WIDTH {
            for y in 0..SANDBOX_HEIGHT {
                assert_eq!(
                    s.cells[x][y].map(|p| p.temperature),
                    expected[x][y].map(|p| p.temperature),
                    "at {x},{y}"
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn time_render() {
        let mut s = Sandbox::new();
        let mut frame = vec![0u8; SANDBOX_WIDTH * SANDBOX_HEIGHT * 4];
        s.render(&mut frame);
        let start = std::time::Instant::now();
        for _ in 0..30 {
            s.render(&mut frame);
        }
        println!(
            "render: {:.2} ms/frame",
            start.elapsed().as_secs_f64() * 1000.0 / 30.0
        );
    }

    #[test]
    #[ignore]
    fn drift() {
        for ptype in [ParticleType::Water, ParticleType::Sand] {
            let mut s = Sandbox::new();
            let mid = SANDBOX_WIDTH / 2;
            for x in mid - 50..mid + 50 {
                for y in SANDBOX_HEIGHT - 300..SANDBOX_HEIGHT {
                    s.cells[x][y] = Some(Particle::new(ptype, &mut s.rng));
                }
            }
            for _ in 0..600 {
                s.move_update();
                s.state_update();
            }
            let (mut left, mut right, mut sum) = (0u64, 0u64, 0u64);
            for x in 0..SANDBOX_WIDTH {
                for y in 0..SANDBOX_HEIGHT {
                    if s.cells[x][y].is_some() {
                        if x < mid {
                            left += 1
                        } else {
                            right += 1
                        }
                        sum += x as u64;
                    }
                }
            }
            let centre = sum as f64 / (left + right) as f64;
            println!(
                "{}: left {left} right {right}, centre of mass x {centre:.1} (started {})",
                if ptype == ParticleType::Water {
                    "water"
                } else {
                    "sand"
                },
                mid as f64 - 0.5
            );
        }
    }

    #[test]
    #[ignore]
    fn pour_drift() {
        for ptype in [ParticleType::Sand, ParticleType::Water] {
            let mut s = Sandbox::new();
            let mid = SANDBOX_WIDTH / 2;
            for _ in 0..3000 {
                for x in mid - 2..mid + 2 {
                    s.cells[x][0] = Some(Particle::new(ptype, &mut s.rng));
                }
                s.move_update();
                s.state_update();
            }
            let (mut left, mut right) = (0u64, 0u64);
            let (mut min_x, mut max_x) = (SANDBOX_WIDTH, 0);
            for x in 0..SANDBOX_WIDTH {
                for y in 0..SANDBOX_HEIGHT {
                    if s.cells[x][y].is_some() {
                        if x < mid {
                            left += 1
                        } else {
                            right += 1
                        }
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                    }
                }
            }
            println!(
                "pour {:?}: left {:.1}%, reaches {} left / {} right of centre",
                if ptype == ParticleType::Sand {
                    "sand"
                } else {
                    "water"
                },
                100.0 * left as f64 / (left + right) as f64,
                mid - min_x,
                max_x + 1 - mid
            );
        }
    }

    #[test]
    #[ignore]
    fn sand_sinks() {
        let mut s = Sandbox::new();
        let (x0, x1) = (600, 800);
        for x in x0..x1 {
            for y in SANDBOX_HEIGHT - 40..SANDBOX_HEIGHT {
                s.cells[x][y] = Some(Particle::new(ParticleType::Water, &mut s.rng));
            }
            for y in SANDBOX_HEIGHT - 80..SANDBOX_HEIGHT - 60 {
                s.cells[x][y] = Some(Particle::new(ParticleType::Sand, &mut s.rng));
            }
            // Iridium walls keep the pool in place
            for y in SANDBOX_HEIGHT - 100..SANDBOX_HEIGHT {
                s.cells[x0 - 1][y] = Some(Particle::new(ParticleType::Iridium, &mut s.rng));
                s.cells[x1][y] = Some(Particle::new(ParticleType::Iridium, &mut s.rng));
            }
        }
        for ticks in [60, 600] {
            for _ in 0..ticks / 2 {
                s.update();
            }
        }
        let (mut sand, mut wet, mut water) = (0, 0, 0);
        let mut sand_y = 0usize;
        let mut water_y = 0usize;
        for x in x0..x1 {
            for y in 0..SANDBOX_HEIGHT {
                match s.cells[x][y] {
                    Some(p) if p.ptype == ParticleType::Sand => {
                        sand += 1;
                        sand_y += SANDBOX_HEIGHT - y;
                        if p.extra_data1 == 1 {
                            wet += 1
                        }
                    }
                    Some(p) if p.ptype == ParticleType::Water => {
                        water += 1;
                        water_y += SANDBOX_HEIGHT - y;
                    }
                    _ => {}
                }
            }
        }
        println!(
            "sand {sand} ({wet} wet), avg height {:.1}; water {water}, avg height {:.1}",
            sand_y as f64 / sand as f64,
            water_y as f64 / water.max(1) as f64
        );
    }

    #[test]
    #[ignore]
    fn wetting_depth() {
        let mut s = Sandbox::new();
        let (x0, x1) = (600, 700);
        for x in x0..x1 {
            for y in SANDBOX_HEIGHT - 100..SANDBOX_HEIGHT {
                s.cells[x][y] = Some(Particle::new(ParticleType::Sand, &mut s.rng));
            }
            for y in SANDBOX_HEIGHT - 150..SANDBOX_HEIGHT - 100 {
                s.cells[x][y] = Some(Particle::new(ParticleType::Water, &mut s.rng));
            }
            for y in SANDBOX_HEIGHT - 170..SANDBOX_HEIGHT {
                s.cells[x0 - 1][y] = Some(Particle::new(ParticleType::Iridium, &mut s.rng));
                s.cells[x1][y] = Some(Particle::new(ParticleType::Iridium, &mut s.rng));
            }
        }
        for _ in 0..1800 {
            s.update();
        }
        let mut deepest = SANDBOX_HEIGHT;
        let mut top = SANDBOX_HEIGHT;
        let (mut wet, mut water) = (0, 0);
        for x in x0..x1 {
            for y in 0..SANDBOX_HEIGHT {
                match s.cells[x][y] {
                    Some(p) if p.ptype == ParticleType::Sand => {
                        top = top.min(y);
                        if p.extra_data1 == 1 {
                            wet += 1;
                            deepest = deepest.min(SANDBOX_HEIGHT - y);
                        }
                    }
                    Some(p) if p.ptype == ParticleType::Water => water += 1,
                    _ => {}
                }
            }
        }
        println!("sand bed 100 deep: {wet} wet, lowest wet sand {deepest} above floor, water left {water}");
    }

    #[test]
    #[ignore]
    fn wetting_cone() {
        let mut s = Sandbox::new();
        let top = SANDBOX_HEIGHT - 100;
        for x in 500..900 {
            for y in top..SANDBOX_HEIGHT {
                s.cells[x][y] = Some(Particle::new(ParticleType::Sand, &mut s.rng));
            }
        }
        for _ in 0..600 {
            for x in 695..705 {
                if s.cells[x][top - 1].is_none() {
                    s.cells[x][top - 1] = Some(Particle::new(ParticleType::Water, &mut s.rng));
                }
            }
            s.update();
        }
        for depth in [0, 5, 10, 15, 20, 25, 29, 30, 35] {
            let row: String = (650..750)
                .map(|x| match s.cells[x][top + depth] {
                    Some(p) if p.ptype == ParticleType::Sand && p.extra_data1 == 1 => '#',
                    Some(p) if p.ptype == ParticleType::Sand => '.',
                    Some(_) => '~',
                    None => ' ',
                })
                .collect();
            println!("depth {depth:2} |{row}|");
        }
    }
}
