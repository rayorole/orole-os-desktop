//! The companion in its pool: how it moves, and what is at each point. The same as `makeScene` in
//! `docs/superpowers/specs/companion-mockup.html`. All in pixels from the corner of the scene.

/// What is at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Matter {
    Air,
    /// How dense, from 0 to 1.
    Body(f32),
    Water(f32),
    /// The line of the water, with how deep in it: 0 is the top and 1 the bottom.
    Surface(f32),
}

/// Where the glass lies, and how large the companion is beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geometry {
    pub width: f32,
    pub height: f32,
    /// The box: left, top, width and height.
    pub glass: [f32; 4],
}

impl Geometry {
    /// Half as wide as the companion.
    pub fn size(&self) -> f32 {
        (self.width * 0.2).min((self.glass[1] - 26.) / 1.55).clamp(64., 142.)
    }

    fn middle(&self) -> f32 {
        self.width / 2.
    }

    /// The height of the companion's middle when it rests.
    fn rest(&self) -> f32 {
        self.glass[1] - self.size() * 0.46
    }

    /// Where the water is.
    pub fn level(&self) -> f32 {
        self.glass[1] + self.glass[3] * 0.62
    }

    /// Where the line of text gets to after so many letters.
    fn letter(&self, letters: usize, wrap: bool) -> f32 {
        let (along, room) = (letters as f32 * 8., (self.glass[2] - 60.).max(1.));
        self.glass[0] + 30. + if wrap { along % room } else { along.min(room) }
    }
}

struct Ripple {
    x: f32,
    at: f32,
    high: f32,
}

/// The most that are drawn at once. A key that is held down makes many.
const RIPPLES: usize = 24;

/// Deeper than this, the water is too thin to draw.
const FAINT: f32 = 288.;

/// A value that is pulled to its goal.
#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
}

impl Spring {
    fn step(&mut self, goal: f32, (pull, drag): (f32, f32), time: f32) {
        self.speed += ((goal - self.at) * pull - self.speed * drag) * time;
        self.at += self.speed * time;
    }
}

pub struct Pool {
    time: f32,
    /// 0 is under the water and 1 at rest.
    rise: Spring,
    goal: f32,
    hop: Spring,
    /// When it comes down from a hop.
    splash: Option<f32>,
    /// Where it looks, and where it is going to.
    eyes: [f32; 2],
    look: [f32; 2],
    /// 0 is closed.
    open: f32,
    blink: f32,
    looked: f32,
    ripples: Vec<Ripple>,
    rippled: f32,
    /// There is text, so the glass clears.
    text: bool,
    clear: f32,
}

impl Default for Pool {
    /// Under the water.
    fn default() -> Self {
        Self {
            time: 0.,
            rise: Spring::default(),
            goal: 1.,
            hop: Spring::default(),
            splash: None,
            eyes: [0.1, -0.16],
            look: [0.1, -0.16],
            open: 1.,
            blink: 1.8,
            looked: -9.,
            ripples: vec![],
            rippled: -9.,
            text: false,
            clear: 0.,
        }
    }
}

impl Pool {
    pub fn step(&mut self, time: f32, at: &Geometry) {
        // In small steps, so that a slow frame does not overshoot.
        let steps = (time / 0.025).ceil().max(1.);
        for _ in 0..steps as usize {
            self.small_step(time / steps, at);
        }
    }

    fn small_step(&mut self, step: f32, at: &Geometry) {
        self.time += step;
        let time = self.time;
        self.rise.step(self.goal, (70., 11.), step);
        self.hop.step(0., (160., 9.), step);
        if self.splash.is_some_and(|splash| time >= splash) {
            self.splash = None;
            self.ripple(at.middle(), 20.);
        }
        if time > self.blink {
            self.open -= step * 13.;
            if self.open < 0. {
                self.open = 0.;
                self.blink = time + 2.4 + (time * 7.3).sin().abs() * 3.8;
            }
        } else {
            self.open = (self.open + step * 9.).min(1.);
        }
        if time - self.looked > 5. {
            self.look = [0.1 + (time * 0.5).sin() * 0.16, -0.16 + (time * 0.33).sin() * 0.05];
        }
        for (eye, look) in self.eyes.iter_mut().zip(self.look) {
            *eye += (look - *eye) * (step * 9.).min(1.);
        }
        let clear = if self.text { 1. } else { 0. };
        self.clear += (clear - self.clear) * (step * 7.).min(1.);
        self.ripples.retain(|ripple| time - ripple.at < 4.);
    }

    /// As it is without any motion.
    pub fn rest(&mut self) {
        let text = self.text;
        *self = Self { text, clear: if text { 1. } else { 0. }, ..Self::default() };
        self.rise.at = 1.;
    }

    /// It stops, but never with its eyes closed, half risen or in the air:
    /// a window that is not in front shows where it was going.
    pub fn pause(&mut self) {
        self.open = 1.;
        self.rise = Spring { at: self.goal, speed: 0. };
        self.hop = Spring::default();
        self.splash = None;
    }

    pub fn dive(&mut self) {
        self.goal = -0.1;
    }

    pub fn come_up(&mut self) {
        self.goal = 1.;
    }

    fn ripple(&mut self, x: f32, high: f32) {
        if self.ripples.len() == RIPPLES {
            self.ripples.remove(0);
        }
        self.ripples.push(Ripple { x, at: self.time, high });
    }

    fn look_at(&mut self, x: f32, y: f32, at: &Geometry) {
        self.looked = self.time;
        let part = |from: f32, all: f32| (from / (all * 0.4).max(1.)).clamp(-1., 1.);
        self.look = [part(x - at.middle(), at.width) * 0.36, -0.08 + part(y - at.rest(), at.height) * 0.24];
    }

    pub fn pointer(&mut self, x: f32, y: f32, at: &Geometry) {
        self.look_at(x, y, at);
        let over = (0. ..at.width).contains(&x) && (y - at.level()).abs() < 90.;
        if over && self.time - self.rippled > 0.16 {
            self.rippled = self.time;
            self.ripple(x, 7.);
        }
    }

    pub fn click(&mut self, x: f32, y: f32, at: &Geometry) {
        if (x - at.middle()).hypot(y - at.rest()) < at.size() {
            self.hop.speed = 250.;
            self.splash = Some(self.time + 0.24);
        } else {
            self.ripple(x, 16.);
        }
    }

    pub fn typed(&mut self, letters: usize, at: &Geometry) {
        self.text = letters > 0;
        self.look_at(at.letter(letters, false), at.glass[1] + 40., at);
        self.ripple(at.letter(letters, true), 5.);
    }

    /// How much of the scene shows inside the glass.
    pub fn inside(&self) -> f32 {
        0.4 - 0.28 * self.clear
    }

    /// Nothing is above this.
    pub fn top(&self, at: &Geometry) -> f32 {
        let size = at.size();
        (at.glass[1] - size * 1.5 - self.hop.at + (1. - self.rise.at) * size * 2.3).min(at.glass[1])
    }

    /// The height of the water at `x`.
    pub fn water(&self, x: f32, at: &Geometry) -> f32 {
        let time = self.time;
        let calm = (x * 0.011 + time * 0.9).sin() * 7. + (x * 0.023 - time * 1.25).sin() * 3.5;
        self.ripples.iter().fold(at.level() + calm, |height, ripple| {
            let (far, age) = ((x - ripple.x).abs(), time - ripple.at);
            if far >= age * 190. + 20. {
                return height;
            }
            height + ripple.high * (-age * 1.5 - far * 0.006).exp() * (far * 0.06 - age * 7.).sin()
        })
    }

    /// What is at this point. `water` is its height there, and `line` how thick its surface is.
    pub fn matter_at(&self, x: f32, y: f32, water: f32, line: f32, at: &Geometry) -> Matter {
        let (time, size) = (self.time, at.size());
        let aside = x - at.middle();
        // Most of a wide scene is so far beside it that the rest need not be worked out.
        let (nx, ny) = if aside.abs() > size * 1.6 {
            (2., 0.)
        } else {
            let middle = at.rest() + (1. - self.rise.at) * size * 2.3 + (time * 1.3).sin() * 3. - self.hop.at;
            let breath = 1. + (time * 1.3 + 0.6).sin() * 0.012;
            (aside / (size * breath * (1. - self.hop.at * 0.002)), (y - middle) / (size * 1.01 / breath))
        };
        let far = nx.abs() > 1.5 || ny.abs() > 1.6;
        if far && y < water - 60. {
            return Matter::Air;
        }
        let body =
            if far { 999. } else { ((nx.abs().powf(3.7) + ny.abs().powf(3.7)).powf(1. / 3.7) - 1.) * size };
        // The water climbs a little against the body.
        let (above, round) = (water - y, 46.);
        let part = (0.5 + 0.5 * (above - body) / round).clamp(0., 1.);
        let edge = above + (body - above) * part - round * part * (1. - part);
        if edge > 0. {
            return Matter::Air;
        }
        if part > 0.5 {
            return if body < 0. { self.face(nx, ny) } else { None }.unwrap_or_else(|| {
                let light = 0.56 - nx * 0.16 - ny * 0.3;
                let wave = (nx * 5. + time * 0.7 + (ny * 4. - time * 0.5).sin() * 1.4).sin() * 0.09;
                let rim = if edge > -5. { -0.34 } else { 0. };
                let sunk = ((y - at.level()) / 70.).clamp(0., 1.);
                Matter::Body((light + wave + rim + 0.16).clamp(0.22, 1.) * (1. - sunk * 0.75))
            });
        }
        let depth = -edge;
        if depth < line {
            return Matter::Surface(depth / line);
        }
        if depth > FAINT {
            return Matter::Air;
        }
        let stream = (x * 0.017 + (y * 0.035 + time * 0.55).sin() * 1.7 + time * 0.45).sin()
            * (y * 0.05 - time * 0.35 + x * 0.006).sin();
        Matter::Water((-depth / 96.).exp() * (0.1 + 0.5 * (0.5 + 0.5 * stream)))
    }

    fn face(&self, nx: f32, ny: f32) -> Option<Matter> {
        [(-0.335, 0.062), (0.335, -0.062)].into_iter().find_map(|(x, y)| {
            let wide = (nx - self.eyes[0] - x) / 0.172;
            let high = (ny - self.eyes[1] - y) / (0.262 * self.open.max(0.07));
            match wide.hypot(high) {
                out if out < 0.93 => Some(Matter::Air),
                out if out < 1.12 => Some(Matter::Body(0.3 + (out - 0.93) * 1.6)),
                _ => None,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Geometry = Geometry { width: 1040., height: 800., glass: [200., 382., 640., 118.] };

    fn after(pool: &mut Pool, seconds: f32) {
        for _ in 0..(seconds * 20.) as usize {
            pool.step(0.05, &AT);
        }
    }

    fn resting() -> Pool {
        let mut pool = Pool::default();
        pool.rest();
        pool
    }

    /// Whether its forehead is above the box.
    fn is_up(pool: &Pool) -> bool {
        let (x, y) = (AT.middle(), AT.rest() - AT.size() * 0.8);
        matches!(pool.matter_at(x, y, pool.water(x, &AT), 13., &AT), Matter::Body(_))
    }

    #[test]
    fn it_rises_dives_and_comes_up_again() {
        let mut pool = Pool::default();
        assert!(!is_up(&pool));
        after(&mut pool, 2.);
        assert!(is_up(&pool));
        pool.dive();
        after(&mut pool, 1.);
        assert!(!is_up(&pool));
        pool.come_up();
        after(&mut pool, 2.);
        assert!(is_up(&pool));
    }

    #[test]
    fn a_window_that_opens_behind_others_shows_it_where_it_is_going() {
        let mut pool = Pool::default();
        pool.pause();
        assert!(is_up(&pool), "not in front from the start: it is simply there");
        pool.click(AT.middle(), AT.rest(), &AT);
        after(&mut pool, 0.1);
        pool.dive();
        pool.pause();
        assert!(!is_up(&pool), "a dive that is paused ends under the water");
        assert_eq!(pool.hop.at, 0., "never frozen in the air");
    }

    #[test]
    fn it_looks_at_the_pointer_then_at_the_text_and_wanders_after_a_while() {
        let mut pool = resting();
        pool.pointer(1000., 100., &AT);
        after(&mut pool, 1.);
        assert!(pool.eyes[0] > 0.3 && pool.eyes[1] < -0.2, "{:?}", pool.eyes);
        pool.typed(1, &AT);
        after(&mut pool, 1.);
        assert!(pool.eyes[0] < -0.2, "the first letter is on the left: {:?}", pool.eyes);
        after(&mut pool, 8.);
        assert!(pool.eyes[0] > -0.1, "{:?}", pool.eyes);
    }

    #[test]
    fn a_click_on_it_makes_it_hop_and_a_click_beside_it_only_moves_the_water() {
        let mut pool = resting();
        pool.click(AT.middle(), AT.rest(), &AT);
        after(&mut pool, 0.1);
        assert!(pool.hop.at > 8., "{}", pool.hop.at);
        assert!(pool.ripples.is_empty());
        after(&mut pool, 0.3);
        assert_eq!(pool.ripples.len(), 1, "where it comes down");

        let mut pool = resting();
        pool.click(40., 700., &AT);
        after(&mut pool, 0.1);
        assert_eq!((pool.hop.at, pool.ripples.len()), (0., 1));
    }

    #[test]
    fn the_glass_clears_when_there_is_text() {
        let mut pool = resting();
        let before = pool.inside();
        pool.typed(3, &AT);
        after(&mut pool, 2.);
        assert!(pool.inside() < before / 2.);
        pool.typed(0, &AT);
        after(&mut pool, 2.);
        assert!((pool.inside() - before).abs() < 0.01);
    }

    #[test]
    fn it_blinks_but_never_stops_with_its_eyes_closed() {
        let mut pool = resting();
        let mut least = 1_f32;
        for _ in 0..200 {
            pool.step(0.05, &AT);
            least = least.min(pool.open);
            pool.pointer(0., 0., &AT);
        }
        assert!(least < 0.3);
        pool.open = 0.;
        pool.pause();
        assert_eq!(pool.open, 1.);
    }

    #[test]
    fn a_key_that_is_held_down_makes_no_storm() {
        let mut pool = resting();
        (1..500).for_each(|letters| pool.typed(letters, &AT));
        assert_eq!(pool.ripples.len(), RIPPLES);
    }
}
