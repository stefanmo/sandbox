use crate::particle::{Particle, ParticleType};
use crate::sandbox::{Strip, MAX_REACH, SANDBOX_HEIGHT, SANDBOX_WIDTH};
use rand::seq::SliceRandom;
use rand::Rng;
use std::ptr;

/// Returns a random available neighbor of (x, y) if any.
/// Searches x-1 and x+1 at a y-coordinate of y + y_offset
fn rand_available_neighbor(
    sandbox: &mut Strip,
    x: usize,
    y: usize,
    y_offset: isize,
) -> Option<(usize, usize)> {
    // Check whether the left and right paths to candidate cells are free
    let left_free = x != 0
        && (y_offset == 0 || sandbox[x - 1][(y as isize + y_offset) as usize].is_none())
        && sandbox[x - 1][y].is_none();
    let right_free = x != SANDBOX_WIDTH - 1
        && (y_offset == 0 || sandbox[x + 1][(y as isize + y_offset) as usize].is_none())
        && sandbox[x + 1][y].is_none();
    if left_free || right_free {
        // If both are free, pick one at random, else pick the free one
        let diagonal_x = if left_free && right_free {
            [x - 1, x + 1][sandbox.rng.gen_range(0..2)]
        } else if left_free {
            x - 1
        } else {
            x + 1
        };
        Some((diagonal_x, (y as isize + y_offset) as usize))
    } else {
        None
    }
}

pub fn move_solid(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    // Move 1 down if able
    if y != SANDBOX_HEIGHT - 1 {
        if sandbox[x][y + 1].is_none() {
            sandbox[x][y + 1] = sandbox[x][y].take();
            return (x, y + 1);
        }
    }
    (x, y)
}

pub fn move_powder(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    if y != SANDBOX_HEIGHT - 1 {
        // Move 1 down if able
        if sandbox[x][y + 1].is_none() {
            sandbox[x][y + 1] = sandbox[x][y].take();
            return (x, y + 1);
        }

        // Else, move 1 down and randomly left or right if able
        if let Some((new_x, new_y)) = rand_available_neighbor(sandbox, x, y, 1) {
            sandbox[new_x][new_y] = sandbox[x][y].take();
            return (new_x, new_y);
        }
    }
    (x, y)
}

/// How many cells a liquid can slide sideways in one tick. Must not exceed
/// `sandbox::MAX_REACH`.
pub const LIQUID_SPREAD: usize = 5;

pub fn move_liquid(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    if y != SANDBOX_HEIGHT - 1 {
        // Move 1 down if able
        if sandbox[x][y + 1].is_none() {
            sandbox[x][y + 1] = sandbox[x][y].take();
            return (x, y + 1);
        }
        // Else, move 1 down and randomly left or right if able
        if let Some((new_x, new_y)) = rand_available_neighbor(sandbox, x, y, 1) {
            sandbox[new_x][new_y] = sandbox[x][y].take();
            return (new_x, new_y);
        }
    }
    // Else, move randomly left or right if able, sliding up to LIQUID_SPREAD cells
    if let Some((mut new_x, new_y)) = rand_available_neighbor(sandbox, x, y, 0) {
        let step = new_x as isize - x as isize;
        for _ in 1..LIQUID_SPREAD {
            // Stop above a gap, so the liquid pours over ledges instead of across them
            if y != SANDBOX_HEIGHT - 1 && sandbox[new_x][y + 1].is_none() {
                break;
            }
            let next_x = new_x as isize + step;
            if !(0..SANDBOX_WIDTH as isize).contains(&next_x)
                || sandbox[next_x as usize][y].is_some()
            {
                break;
            }
            new_x = next_x as usize;
        }
        sandbox[new_x][new_y] = sandbox[x][y].take();
        return (new_x, new_y);
    }
    (x, y)
}

/// Chance, per cell of drop, that Water flowing sideways off a Sand column carries the
/// top grain down to the lower neighbouring column.
const SAND_CARRY_CHANCE_PER_CELL: f64 = 0.02;

/// The drop, in cells, beyond which the carry chance stops growing.
const MAX_CARRY_DROP: usize = 8;

pub fn move_water(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    let (new_x, new_y) = move_liquid(sandbox, x, y);

    // When flowing sideways off the top of a Sand column, sometimes carry its top grain
    // one column along, but only downhill: the taller the column stands above its
    // neighbour in the direction of flow, the likelier. This wears peaks down and fills
    // hollows, so flowing Water smooths a Sand bed. A grain is never lifted.
    if new_y == y && new_x != x && y != SANDBOX_HEIGHT - 1 {
        let below = sandbox[x][y + 1].map(|p| p.ptype);
        if below == Some(ParticleType::Sand) {
            let next_x = if new_x > x { x + 1 } else { x - 1 };
            // How far the neighbouring column's surface lies below the grain: count the
            // Water or empty cells beneath the grain's row
            let drop = (y + 1..SANDBOX_HEIGHT)
                .take(MAX_CARRY_DROP)
                .take_while(|&y2| {
                    sandbox[next_x][y2].map_or(true, |p| p.ptype == ParticleType::Water)
                })
                .count();
            if drop > 0
                && sandbox
                    .rng
                    .gen_bool(drop as f64 * SAND_CARRY_CHANCE_PER_CELL)
            {
                // Swap the grain with the Water or empty cell beside it; from there it
                // falls, or sinks through Water, onto the lower column
                unsafe { ptr::swap(&mut sandbox[x][y + 1], &mut sandbox[next_x][y + 1]) }
            }
        }
    }
    (new_x, new_y)
}

/// Chance per tick that Sand sinks one cell through the water below it.
const SAND_SINK_CHANCE: f64 = 0.5;

pub fn move_sand(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    // Dry Sand piles like a powder, wet Sand clumps and only falls straight down
    let new_position = if sandbox[x][y].unwrap().extra_data1 == 0 {
        move_powder(sandbox, x, y)
    } else {
        move_solid(sandbox, x, y)
    };
    if new_position != (x, y) {
        return new_position;
    }

    // Else sink through liquid Water below, swapping places with it. The Water then sits
    // above the Sand, where update_water soaks it into the Sand if the Sand is dry.
    if y != SANDBOX_HEIGHT - 1 {
        if let Some(below) = sandbox[x][y + 1] {
            if below.ptype == ParticleType::Water
                && below.temperature > -80
                && sandbox.rng.gen_bool(SAND_SINK_CHANCE)
            {
                unsafe { ptr::swap(&mut sandbox[x][y], &mut sandbox[x][y + 1]) }
                return (x, y + 1);
            }
        }
    }
    (x, y)
}

pub fn move_gas(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    if y != 0 && sandbox.rng.gen_bool(0.5) {
        // Move 1 up if able
        if sandbox[x][y - 1].is_none() {
            sandbox[x][y - 1] = sandbox[x][y].take();
            return (x, y - 1);
        }
        // Else, move 1 up and randomly left or right if able
        if let Some((new_x, new_y)) = rand_available_neighbor(sandbox, x, y, -1) {
            sandbox[new_x][new_y] = sandbox[x][y].take();
            return (new_x, new_y);
        }
    }
    // Else, move randomly left or right if able
    if let Some((new_x, new_y)) = rand_available_neighbor(sandbox, x, y, 0) {
        sandbox[new_x][new_y] = sandbox[x][y].take();
        return (new_x, new_y);
    }
    (x, y)
}

pub fn move_electricity(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    // Try switching with an adjacent water particle in the last direction moved.
    // A negative extra_data2 marks the particle for deletion, not a move countdown.
    if sandbox[x][y].unwrap().extra_data2 > 0 {
        sandbox[x][y].as_mut().unwrap().extra_data2 -= 1;
        let offset = match sandbox[x][y].unwrap().extra_data1 {
            0 => (1, 0),
            1 => (-1, 0),
            2 => (0, 1),
            3 => (0, -1),
            _ => unreachable!(),
        };
        let (x2, y2) = (x as isize + offset.0, y as isize + offset.1);
        if (0..(SANDBOX_WIDTH as isize)).contains(&x2)
            && (0..(SANDBOX_HEIGHT as isize)).contains(&y2)
        {
            let x2 = x2 as usize;
            let y2 = y2 as usize;
            if let Some(particle) = sandbox[x2][y2] {
                if particle.ptype == ParticleType::Water {
                    let temp = sandbox[x][y];
                    sandbox[x][y] = sandbox[x2][y2];
                    sandbox[x2][y2] = temp;
                    return (x2, y2);
                }
            }
        }
        return (x, y);
    }

    // Else try switching with an adjacent water particle in a random direction
    let mut offsets = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    offsets.shuffle(&mut sandbox.rng);
    for offset in &offsets {
        let (x2, y2) = (x as isize + offset.0, y as isize + offset.1);
        if (0..(SANDBOX_WIDTH as isize)).contains(&x2)
            && (0..(SANDBOX_HEIGHT as isize)).contains(&y2)
        {
            let x2 = x2 as usize;
            let y2 = y2 as usize;
            if let Some(particle) = sandbox[x2][y2] {
                if particle.ptype == ParticleType::Water {
                    let temp = sandbox[x][y];
                    temp.unwrap().extra_data1 = match offset {
                        (1, 0) => 0,
                        (-1, 0) => 1,
                        (0, 1) => 2,
                        (0, -1) => 3,
                        _ => unreachable!(),
                    };
                    temp.unwrap().extra_data2 = 100;
                    sandbox[x][y] = sandbox[x2][y2];
                    sandbox[x2][y2] = temp;
                    return (x2, y2);
                }
            }
        }
    }

    if y != SANDBOX_HEIGHT - 1 {
        match sandbox[x][y + 1] {
            None => {
                // Else move 1 down if able
                sandbox[x][y + 1] = sandbox[x][y].take();
                return (x, y + 1);
            }
            Some(particle) => {
                // Else mark for deletion if not above a Replicator
                if particle.ptype != ParticleType::Replicator {
                    sandbox[x][y].as_mut().unwrap().extra_data2 = -1;
                }
            }
        }
    } else {
        // Else mark for deletion if in the last row
        sandbox[x][y].as_mut().unwrap().extra_data2 = -1;
    }

    (x, y)
}

pub fn move_life(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    // Fall down if able
    if y != SANDBOX_HEIGHT - 1 {
        if sandbox[x][y + 1].is_none() {
            // And increase the falling counter by 1
            sandbox[x][y].as_mut().unwrap().extra_data1 = sandbox[x][y]
                .as_mut()
                .unwrap()
                .extra_data1
                .saturating_add(1);
            sandbox[x][y + 1] = sandbox[x][y].take();
            return (x, y + 1);
        }
    }

    // Kill the particle if the falling counter > 60, else reset it
    if sandbox[x][y].unwrap().extra_data1 > 60 {
        sandbox[x][y].as_mut().unwrap().extra_data2 = 1;
    } else {
        sandbox[x][y].as_mut().unwrap().extra_data1 = 0;
    }

    // And if still living
    if sandbox[x][y].unwrap().extra_data2 == 0 {
        let drop_is_short_enough = |x: usize, y: usize| -> bool {
            let mut y2 = y + 1;
            let mut drop_size = 0;
            while y2 < SANDBOX_HEIGHT {
                if sandbox[x][y2].is_none() {
                    drop_size += 1;
                } else {
                    break;
                }
                y2 += 1;
            }
            drop_size < 31
        };

        // Move left if able and the drop is short enough
        if x != 0 {
            if drop_is_short_enough(x - 1, y) {
                if sandbox[x - 1][y].is_none() {
                    sandbox[x - 1][y] = sandbox[x][y].take();
                    return (x - 1, y);
                }
            }
        }
        // Else move right if able and the drop is short enough
        if x != SANDBOX_WIDTH - 1 {
            if drop_is_short_enough(x + 1, y) {
                if sandbox[x + 1][y].is_none() {
                    sandbox[x + 1][y] = sandbox[x][y].take();
                    return (x + 1, y);
                }
            }
        }
    }

    (x, y)
}

pub fn move_super_life(sandbox: &mut Strip, mut x: usize, mut y: usize) -> (usize, usize) {
    // Switch with an adjacent Life particle
    let mut swapped = false;
    if !swapped && y != SANDBOX_HEIGHT - 1 {
        if let Some(particle) = &sandbox[x][y + 1] {
            if particle.ptype == ParticleType::Life {
                unsafe { ptr::swap(&mut sandbox[x][y + 1], &mut sandbox[x][y]) }
                y += 1;
                swapped = true;
            }
        }
    }
    if !swapped && x != SANDBOX_WIDTH - 1 {
        if let Some(particle) = &sandbox[x + 1][y] {
            if particle.ptype == ParticleType::Life {
                unsafe { ptr::swap(&mut sandbox[x + 1][y], &mut sandbox[x][y]) }
                x += 1;
                swapped = true;
            }
        }
    }
    if !swapped && y != 0 {
        if let Some(particle) = &sandbox[x][y - 1] {
            if particle.ptype == ParticleType::Life {
                unsafe { ptr::swap(&mut sandbox[x][y - 1], &mut sandbox[x][y]) }
                y -= 1;
                swapped = true;
            }
        }
    }
    if !swapped && x != 0 {
        if let Some(particle) = &sandbox[x - 1][y] {
            if particle.ptype == ParticleType::Life {
                unsafe { ptr::swap(&mut sandbox[x - 1][y], &mut sandbox[x][y]) }
                x -= 1;
            }
        }
    }

    // Then move like normal Life twice
    for _ in 0..2 {
        let (x2, y2) = move_life(sandbox, x, y);
        x = x2;
        y = y2;
    }

    (x, y)
}

pub fn move_fire(sandbox: &mut Strip, x: usize, y: usize) -> (usize, usize) {
    let new_position = move_gas(sandbox, x, y);
    let extra_data2 = &mut sandbox[new_position.0][new_position.1]
        .as_mut()
        .unwrap()
        .extra_data2;
    if new_position.1 == y {
        *extra_data2 += 1;
    } else {
        *extra_data2 = extra_data2.saturating_sub(1);
    }
    new_position
}

pub fn update_sand(sandbox: &mut Strip, x: usize, y: usize) {
    // When wet and temperature >= 30, dry out
    if sandbox[x][y].unwrap().extra_data1 == 1 && sandbox[x][y].unwrap().temperature >= 30 {
        sandbox[x][y].as_mut().unwrap().extra_data1 = 0;
    }

    // When temperature >= 120, turn into Glass
    if sandbox[x][y].unwrap().temperature >= 120 {
        sandbox[x][y].as_mut().unwrap().ptype = ParticleType::Glass;
    }
}

/// Chance per tick that Water soaks into dry Sand directly below it.
const WETTING_CHANCE: f64 = 0.1;

/// How much longer, on average, each further cell of depth takes to soak: the chance of
/// wetting dry Sand d cells below the Water is `WETTING_CHANCE / WETTING_SLOWDOWN^(d - 1)`.
const WETTING_SLOWDOWN: f64 = 1.5;

pub fn update_water(sandbox: &mut Strip, x: usize, y: usize) {
    if sandbox[x][y].unwrap().temperature >= 100 {
        let t = (sandbox[x][y].unwrap().temperature as f64 / 150.0).clamp(0.0, 1.0);
        let chance = (1.0 - t) * 0.3 + t * 0.7;
        if sandbox.rng.gen_bool(chance) {
            sandbox[x][y].as_mut().unwrap().ptype = ParticleType::Steam;
            return;
        }
    }

    // Seep down through Sand, one row at a time, to a random Sand cell below, below-left or
    // below-right. At the first dry Sand, maybe delete this particle and turn the Sand
    // wet. Over many drops this spreads the wetness in a cone. The chance shrinks
    // exponentially with depth, so the longer Water stands on Sand the deeper it soaks,
    // each cell taking longer than the last.
    let (mut x2, mut y2) = (x, y);
    while y2 + 1 < SANDBOX_HEIGHT {
        let is_sand = |sandbox: &Strip, x: usize| {
            sandbox[x][y2 + 1].map(|p| p.ptype) == Some(ParticleType::Sand)
        };
        let mut options = [0; 3];
        let mut count = 0;
        for candidate in [x2.wrapping_sub(1), x2, x2 + 1] {
            // Stay within MAX_REACH columns of the Water, or Strip panics
            if candidate < SANDBOX_WIDTH
                && candidate.abs_diff(x) <= MAX_REACH
                && is_sand(sandbox, candidate)
            {
                options[count] = candidate;
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        x2 = options[sandbox.rng.gen_range(0..count)];
        y2 += 1;
        if sandbox[x2][y2].unwrap().extra_data1 == 0 {
            let depth = (y2 - y) as i32;
            let chance = WETTING_CHANCE / WETTING_SLOWDOWN.powi(depth - 1);
            if sandbox.rng.gen_bool(chance) {
                sandbox[x][y] = None;
                sandbox[x2][y2].as_mut().unwrap().extra_data1 = 1;
            }
            return;
        }
    }
}

pub fn update_acid(sandbox: &mut Strip, x: usize, y: usize) {
    if y != SANDBOX_HEIGHT - 1 {
        if let Some(particle) = &sandbox[x][y + 1] {
            if particle.dissolved_by_acid() {
                // Heat nearby particles when dissolving water
                if particle.ptype == ParticleType::Water {
                    for x_offset in -3..=3 {
                        for y_offset in -3..=3 {
                            let x = x as isize + x_offset;
                            let y = y as isize + y_offset;
                            if !(x_offset == 0 && y_offset == 0)
                                && (0..(SANDBOX_WIDTH as isize)).contains(&x)
                                && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                            {
                                if let Some(particle) = sandbox[x as usize][y as usize].as_mut() {
                                    particle.temperature += 2;
                                }
                            }
                        }
                    }
                }
                // Delete both this particle and the adjacent one
                sandbox[x][y] = None;
                sandbox[x][y + 1] = None;
                return;
            }
        }
    }
    if x != SANDBOX_WIDTH - 1 {
        if let Some(particle) = &sandbox[x + 1][y] {
            if particle.dissolved_by_acid() {
                // Heat nearby particles when dissolving water
                if particle.ptype == ParticleType::Water {
                    for x_offset in -3..=3 {
                        for y_offset in -3..=3 {
                            let x = x as isize + x_offset;
                            let y = y as isize + y_offset;
                            if !(x_offset == 0 && y_offset == 0)
                                && (0..(SANDBOX_WIDTH as isize)).contains(&x)
                                && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                            {
                                if let Some(particle) = sandbox[x as usize][y as usize].as_mut() {
                                    particle.temperature += 2;
                                }
                            }
                        }
                    }
                }
                // Delete both this particle and the adjacent one
                sandbox[x][y] = None;
                sandbox[x + 1][y] = None;
                return;
            }
        }
    }
    if y != 0 {
        if let Some(particle) = &sandbox[x][y - 1] {
            if particle.dissolved_by_acid() {
                // Heat nearby particles when dissolving water
                if particle.ptype == ParticleType::Water {
                    for x_offset in -3..=3 {
                        for y_offset in -3..=3 {
                            let x = x as isize + x_offset;
                            let y = y as isize + y_offset;
                            if !(x_offset == 0 && y_offset == 0)
                                && (0..(SANDBOX_WIDTH as isize)).contains(&x)
                                && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                            {
                                if let Some(particle) = sandbox[x as usize][y as usize].as_mut() {
                                    particle.temperature += 2;
                                }
                            }
                        }
                    }
                }
                // Delete both this particle and the adjacent one
                sandbox[x][y] = None;
                sandbox[x][y - 1] = None;
                return;
            }
        }
    }
    if x != 0 {
        if let Some(particle) = &sandbox[x - 1][y] {
            if particle.dissolved_by_acid() {
                // Heat nearby particles when dissolving water
                if particle.ptype == ParticleType::Water {
                    for x_offset in -3..=3 {
                        for y_offset in -3..=3 {
                            let x = x as isize + x_offset;
                            let y = y as isize + y_offset;
                            if !(x_offset == 0 && y_offset == 0)
                                && (0..(SANDBOX_WIDTH as isize)).contains(&x)
                                && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                            {
                                if let Some(particle) = sandbox[x as usize][y as usize].as_mut() {
                                    particle.temperature += 2;
                                }
                            }
                        }
                    }
                }
                // Delete both this particle and the adjacent one
                sandbox[x][y] = None;
                sandbox[x - 1][y] = None;
                return;
            }
        }
    }
}

pub fn update_replicator(sandbox: &mut Strip, x: usize, y: usize) {
    sandbox[x][y].as_mut().unwrap().extra_data1 = 0;
    if y < SANDBOX_HEIGHT - 2 {
        if let Some(particle) = sandbox[x][y + 1] {
            if particle.ptype != ParticleType::Replicator {
                sandbox[x][y].as_mut().unwrap().extra_data1 = 1;
                if sandbox[x][y + 2].is_none() {
                    let mut particle = particle.clone();
                    particle.color_offset = sandbox.rng.gen_range(-10..11);
                    sandbox[x][y + 2] = Some(particle);
                }
            }
        }
    }
    if x < SANDBOX_WIDTH - 2 {
        if let Some(particle) = sandbox[x + 1][y] {
            if particle.ptype != ParticleType::Replicator {
                sandbox[x][y].as_mut().unwrap().extra_data1 = 1;
                if sandbox[x + 2][y].is_none() {
                    let mut particle = particle.clone();
                    particle.color_offset = sandbox.rng.gen_range(-10..11);
                    sandbox[x + 2][y] = Some(particle);
                }
            }
        }
    }
    if y > 1 {
        if let Some(particle) = sandbox[x][y - 1] {
            if particle.ptype != ParticleType::Replicator {
                sandbox[x][y].as_mut().unwrap().extra_data1 = 1;
                if sandbox[x][y - 2].is_none() {
                    let mut particle = particle.clone();
                    particle.color_offset = sandbox.rng.gen_range(-10..11);
                    sandbox[x][y - 2] = Some(particle);
                }
            }
        }
    }
    if x > 1 {
        if let Some(particle) = sandbox[x - 1][y] {
            if particle.ptype != ParticleType::Replicator {
                sandbox[x][y].as_mut().unwrap().extra_data1 = 1;
                if sandbox[x - 2][y].is_none() {
                    let mut particle = particle.clone();
                    particle.color_offset = sandbox.rng.gen_range(-10..11);
                    sandbox[x - 2][y] = Some(particle);
                }
            }
        }
    }
}

pub fn update_plant(sandbox: &mut Strip, x: usize, y: usize) {
    // If temperature > 100, turn into Fire
    if sandbox[x][y].unwrap().temperature > 100 {
        sandbox[x][y].as_mut().unwrap().ptype = ParticleType::Fire;
        return;
    }

    // If above wet Sand or another Plant that's growable, mark as growable (extra_data2 = 1)
    if y != SANDBOX_HEIGHT - 1 {
        if let Some(particle) = sandbox[x][y + 1] {
            if particle.ptype == ParticleType::Sand && particle.extra_data1 == 1 {
                sandbox[x][y].as_mut().unwrap().extra_data2 = 1;
            }
            if particle.ptype == ParticleType::Plant && particle.extra_data2 == 1 {
                sandbox[x][y].as_mut().unwrap().extra_data2 = 1;
            }
        }
    }

    // If growable and growing_time_left (extra_data_1) > 0, create another Plant nearby with 1 less growing_time_left
    if y != 0 {
        if sandbox[x][y].unwrap().extra_data2 == 1 {
            let extra_data1 = sandbox[x][y].unwrap().extra_data1;
            if extra_data1 > 0 {
                let x_offset = sandbox.rng.gen_range(-1..2);
                let y_offset = sandbox.rng.gen_range(-2..3);
                let x = x as isize + x_offset;
                let y = y as isize + y_offset;
                if (0..(SANDBOX_WIDTH as isize)).contains(&x)
                    && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                {
                    if sandbox[x as usize][y as usize].is_none() {
                        let mut particle = Particle::new(ParticleType::Plant, &mut sandbox.rng);
                        particle.extra_data1 = extra_data1 - 1;
                        particle.extra_data2 = 1;
                        sandbox[x as usize][y as usize] = Some(particle);
                    }
                }
            }
        }
    }
}

// Check if temperature >= 0, and if so, wait 1/3rd of a second, and then delete itself and freeze around it
pub fn update_cryotheum(sandbox: &mut Strip, x: usize, y: usize) {
    if sandbox[x][y].unwrap().temperature >= 0 && sandbox[x][y].unwrap().extra_data1 == 0 {
        sandbox[x][y].as_mut().unwrap().extra_data1 = 21;
        return;
    }

    if sandbox[x][y].unwrap().extra_data1 > 1 {
        sandbox[x][y].as_mut().unwrap().extra_data1 -= 1;
    }

    if sandbox[x][y].unwrap().extra_data1 == 1 {
        sandbox[x][y] = None;

        for x_offset in (-15..=15).skip(0) {
            for y_offset in (-15..=15).skip(0) {
                if x_offset * x_offset + y_offset * y_offset > 15 * 15 {
                    continue;
                }
                let x = x as isize + x_offset;
                let y = y as isize + y_offset;
                if (0..(SANDBOX_WIDTH as isize)).contains(&x)
                    && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                {
                    if let Some(particle) = sandbox[x as usize][y as usize].as_mut() {
                        if particle.affected_by_cryotheum_coldsnap() {
                            particle.temperature -= 100;
                        }
                    }
                }
            }
        }
    }
}

pub fn update_unstable(sandbox: &mut Strip, x: usize, y: usize) {
    // Increase temperature by 10 every half a second
    let mut particle = sandbox[x][y].as_mut().unwrap();
    if particle.extra_data1 == 30 {
        particle.extra_data1 = 0;
        particle.temperature += 10;
    } else {
        particle.extra_data1 += 1;
    }

    // When temperature >= 200 (10 seconds of existing), replace the surrounding area with Smoke
    if particle.temperature >= 200 {
        for x_offset in -30..=30 {
            for y_offset in -30..=30 {
                let x = x as isize + x_offset;
                let y = y as isize + y_offset;
                if (0..(SANDBOX_WIDTH as isize)).contains(&x)
                    && (0..(SANDBOX_HEIGHT as isize)).contains(&y)
                {
                    if let Some(particle) = sandbox[x as usize][y as usize] {
                        if particle.can_be_vaporized_by_unstable() {
                            sandbox[x as usize][y as usize] =
                                Some(Particle::new(ParticleType::Smoke, &mut sandbox.rng));
                        }
                    }
                }
            }
        }
    }
}

pub fn update_electricity(sandbox: &mut Strip, x: usize, y: usize) {
    // If this particle was unable able to move, delete it. Check for any negative value:
    // a Replicator can copy a marked particle into a cell already updated this tick.
    if sandbox[x][y].unwrap().extra_data2 < 0 {
        sandbox[x][y] = None;
    }
}

pub fn update_life(sandbox: &mut Strip, x: usize, y: usize) {
    // When temperature less than -50, or greater than 50, this particle dies
    let mut particle = sandbox[x][y].as_mut().unwrap();
    if particle.temperature < -50 || particle.temperature > 50 {
        particle.extra_data2 = 1;
    }

    // When alive and touching a Plant particle, chance to turn it into a new Life particle
    // When alive and touching a Blood particle, turn into SuperLife
    if particle.extra_data2 == 0 {
        if y != SANDBOX_HEIGHT - 1 {
            if let Some(particle) = sandbox[x][y + 1] {
                if particle.ptype == ParticleType::Plant && sandbox.rng.gen_bool(0.2) {
                    sandbox[x][y + 1] = Some(Particle::new(ParticleType::Life, &mut sandbox.rng));
                    return;
                }
                if particle.ptype == ParticleType::Blood
                    && sandbox[x][y].unwrap().ptype != ParticleType::SuperLife
                {
                    sandbox[x][y + 1] = None;
                    sandbox[x][y].as_mut().unwrap().ptype = ParticleType::SuperLife;
                    return;
                }
            }
        }
        if x != SANDBOX_WIDTH - 1 {
            if let Some(particle) = sandbox[x + 1][y] {
                if particle.ptype == ParticleType::Plant && sandbox.rng.gen_bool(0.2) {
                    sandbox[x + 1][y] = Some(Particle::new(ParticleType::Life, &mut sandbox.rng));
                    return;
                }
                if particle.ptype == ParticleType::Blood
                    && sandbox[x][y].unwrap().ptype != ParticleType::SuperLife
                {
                    sandbox[x + 1][y] = None;
                    sandbox[x][y].as_mut().unwrap().ptype = ParticleType::SuperLife;
                    return;
                }
            }
        }
        if y != 0 {
            if let Some(particle) = sandbox[x][y - 1] {
                if particle.ptype == ParticleType::Plant && sandbox.rng.gen_bool(0.2) {
                    sandbox[x][y - 1] = Some(Particle::new(ParticleType::Life, &mut sandbox.rng));
                    return;
                }
                if particle.ptype == ParticleType::Blood
                    && sandbox[x][y].unwrap().ptype != ParticleType::SuperLife
                {
                    sandbox[x][y - 1] = None;
                    sandbox[x][y].as_mut().unwrap().ptype = ParticleType::SuperLife;
                    return;
                }
            }
        }
        if x != 0 {
            if let Some(particle) = sandbox[x - 1][y] {
                if particle.ptype == ParticleType::Plant && sandbox.rng.gen_bool(0.2) {
                    sandbox[x - 1][y] = Some(Particle::new(ParticleType::Life, &mut sandbox.rng));
                    return;
                }
                if particle.ptype == ParticleType::Blood
                    && sandbox[x][y].unwrap().ptype != ParticleType::SuperLife
                {
                    sandbox[x - 1][y] = None;
                    sandbox[x][y].as_mut().unwrap().ptype = ParticleType::SuperLife;
                    return;
                }
            }
        }
    } else {
        // Else if dead, and if enough particles stacked above, chance to turn into blood
        let mut count = 1;
        while count <= y {
            match sandbox[x][y - count] {
                Some(_) => count += 1,
                None => break,
            }
        }
        count -= 1;
        if count > 30 && sandbox.rng.gen_bool(0.1) {
            sandbox[x][y] = Some(Particle::new(ParticleType::Blood, &mut sandbox.rng));
        }
    }
}

pub fn update_blood(sandbox: &mut Strip, x: usize, y: usize) {
    // Evaporate above a certain temperature
    if sandbox[x][y].unwrap().temperature >= 137 {
        sandbox[x][y] = None;
    }
}

pub fn update_smoke(sandbox: &mut Strip, x: usize, y: usize) {
    let mut particle = sandbox[x][y].as_mut().unwrap();
    if particle.extra_data1 == 0 {
        particle.extra_data2 -= 1;
        if particle.extra_data2 == 0 {
            sandbox[x][y] = None;
        }
    } else {
        particle.extra_data1 -= 1;
    }
}

pub fn update_fire(sandbox: &mut Strip, x: usize, y: usize) {
    // When this particle hasn't moved for more than a second or temperature < 40, delete it
    if sandbox[x][y].unwrap().extra_data2 > 60 || sandbox[x][y].unwrap().temperature < 40 {
        sandbox[x][y] = None;
    }

    // Replace adjacent flammable particles with fire
    if y != SANDBOX_HEIGHT - 1 {
        if let Some(particle) = &sandbox[x][y + 1] {
            if particle.is_flammable() && sandbox.rng.gen_bool(0.35) {
                sandbox[x][y] = None;
                sandbox[x][y + 1] = Some(Particle::new(ParticleType::Fire, &mut sandbox.rng));
            }
        }
    }
    if x != SANDBOX_WIDTH - 1 {
        if let Some(particle) = &sandbox[x + 1][y] {
            if particle.is_flammable() && sandbox.rng.gen_bool(0.35) {
                sandbox[x][y] = None;
                sandbox[x + 1][y] = Some(Particle::new(ParticleType::Fire, &mut sandbox.rng));
            }
        }
    }
    if y != 0 {
        if let Some(particle) = &sandbox[x][y - 1] {
            if particle.is_flammable() && sandbox.rng.gen_bool(0.35) {
                sandbox[x][y] = None;
                sandbox[x][y - 1] = Some(Particle::new(ParticleType::Fire, &mut sandbox.rng));
            }
        }
    }
    if x != 0 {
        if let Some(particle) = &sandbox[x - 1][y] {
            if particle.is_flammable() && sandbox.rng.gen_bool(0.35) {
                sandbox[x][y] = None;
                sandbox[x - 1][y] = Some(Particle::new(ParticleType::Fire, &mut sandbox.rng));
            }
        }
    }
}

pub fn update_mirror(sandbox: &mut Strip, x: usize, y: usize) {
    // Update the frame counter
    let extra_data1 = &mut sandbox[x][y].as_mut().unwrap().extra_data1;
    *extra_data1 += 1;
    if *extra_data1 > 120 {
        *extra_data1 = 0;
    }

    // If a non-Mirror particle is above this particle, teleport it down to the last empty cell before another non-Mirror particle
    if y != 0 {
        if sandbox[x][y - 1].is_some() {
            if sandbox[x][y - 1].unwrap().ptype != ParticleType::Mirror {
                let mut new_y = y + 1;
                while new_y != SANDBOX_HEIGHT {
                    if sandbox[x][new_y].is_none() {
                        sandbox[x][new_y] = sandbox[x][y - 1].take();
                        return;
                    } else if sandbox[x][new_y].unwrap().ptype != ParticleType::Mirror {
                        return;
                    }
                    new_y += 1;
                }
            }
        }
    }
}

pub fn update_steam(sandbox: &mut Strip, x: usize, y: usize) {
    if sandbox[x][y].unwrap().temperature < 100 {
        sandbox[x][y].as_mut().unwrap().ptype = ParticleType::Water;
    }
}

pub fn update_glitch(sandbox: &mut Strip, x: usize, y: usize) {
    // Convert adjacent other particle types to a random type
    if y != SANDBOX_HEIGHT - 1 {
        if sandbox[x][y + 1].is_some() {
            if sandbox[x][y + 1].unwrap().ptype != ParticleType::Glitch
                && sandbox[x][y + 1].unwrap().ptype != ParticleType::Replicator
            {
                sandbox[x][y] = None;
                sandbox[x][y + 1] = Some(Particle::new(sandbox.rng.gen(), &mut sandbox.rng));
            }
        }
    }
    if x != SANDBOX_WIDTH - 1 {
        if sandbox[x + 1][y].is_some() {
            if sandbox[x + 1][y].unwrap().ptype != ParticleType::Glitch
                && sandbox[x + 1][y].unwrap().ptype != ParticleType::Replicator
            {
                sandbox[x][y] = None;
                sandbox[x + 1][y] = Some(Particle::new(sandbox.rng.gen(), &mut sandbox.rng));
            }
        }
    }
    if y != 0 {
        if sandbox[x][y - 1].is_some() {
            if sandbox[x][y - 1].unwrap().ptype != ParticleType::Glitch
                && sandbox[x][y - 1].unwrap().ptype != ParticleType::Replicator
            {
                sandbox[x][y] = None;
                sandbox[x][y - 1] = Some(Particle::new(sandbox.rng.gen(), &mut sandbox.rng));
            }
        }
    }
    if x != 0 {
        if sandbox[x - 1][y].is_some() {
            if sandbox[x - 1][y].unwrap().ptype != ParticleType::Glitch
                && sandbox[x - 1][y].unwrap().ptype != ParticleType::Replicator
            {
                sandbox[x][y] = None;
                sandbox[x - 1][y] = Some(Particle::new(sandbox.rng.gen(), &mut sandbox.rng));
            }
        }
    }
}
