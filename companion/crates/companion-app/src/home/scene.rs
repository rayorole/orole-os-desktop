//! Draws the companion in its pool with characters on a grid, behind the glass of the message box.
//! It moves only while the owner can see it and did something in the last minute.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    Bounds, Context, FontId, FontWeight, GlyphId, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription,
    TextRenderingMode, TextRun, Window, canvas, div, font, point, px,
};

use super::pool::{Geometry, Matter, Pool};
use crate::{
    platform::{self, Seen},
    ui::{motion, theme},
};

/// Each character has this room, and is drawn this large.
const WIDE: f32 = 8.;
const HIGH: f32 = 13.;
const SIZE: Pixels = px(12.);
const FPS: f32 = 20.;
/// A wider scene has more to draw, so it gets fewer frames.
const WIDE_SCENE: f32 = 1300.;
const WIDE_FPS: f32 = 16.;
const IDLE: Duration = Duration::from_secs(60);

/// From thin to dense, then the three of the surface.
const RAMP: [char; 18] =
    [' ', '.', '\'', ':', ';', '-', '=', '+', '*', 'o', 'x', 'O', '#', '%', '@', '_', '~', '^'];
const SHADES: usize = 15;
/// So far from the edge the glass bends what is behind it, and by so much.
const LENS: f32 = 30.;
const BEND: f32 = 58.;
/// The part of the edge that shows beside the buttons too.
const RIM: f32 = 7.;
/// Nothing of the water shows deeper than this.
const DEEP: f32 = 330.;

/// What lies over the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glass {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    /// So much at the bottom has buttons: nothing is drawn behind them.
    pub buttons: Pixels,
}

struct Ink {
    font: SharedString,
    /// Each character of the ramp, with where it starts in its cell.
    glyphs: Vec<Option<(FontId, GlyphId, Point<Pixels>)>>,
}

pub struct Scene {
    pool: Pool,
    glass: Rc<Cell<Glass>>,
    still: bool,
    input: Instant,
    /// The last frame while it moves.
    moved: Option<Instant>,
    letters: usize,
    /// Where it was drawn last.
    at: Geometry,
    corner: Point<Pixels>,
    ink: Option<Ink>,
    #[cfg(test)]
    frames: usize,
    _front: Subscription,
}

impl Scene {
    /// It starts under the water and rises as soon as it is seen.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            pool: Pool::default(),
            glass: Rc::default(),
            still: false,
            input: cx.background_executor().now(),
            moved: None,
            letters: 0,
            at: Geometry::default(),
            corner: Point::default(),
            ink: None,
            #[cfg(test)]
            frames: 0,
            _front: cx.observe_window_activation(window, |this, _, cx| this.wake(cx)),
        }
    }

    /// Put where the glass is in here while laying it out.
    pub fn glass(&self) -> Rc<Cell<Glass>> {
        self.glass.clone()
    }

    pub fn set_still(&mut self, still: bool, cx: &mut Context<Self>) {
        if self.still != still {
            self.still = still;
            cx.notify();
        }
    }

    pub fn moves(&self, cx: &gpui_kit::App) -> bool {
        !self.still && !cx.reduce_motion()
    }

    /// The owner did something.
    fn wake(&mut self, cx: &mut Context<Self>) {
        self.input = cx.background_executor().now();
        if self.moved.is_none() {
            cx.notify();
        }
    }

    /// Home is shown again: it is simply there.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.pool.rest();
        self.wake(cx);
    }

    pub fn dive(&mut self, cx: &mut Context<Self>) {
        self.pool.dive();
        self.wake(cx);
    }

    pub fn come_up(&mut self, cx: &mut Context<Self>) {
        self.pool.come_up();
        self.wake(cx);
    }

    /// The text has so many letters now.
    pub fn typed(&mut self, letters: usize, cx: &mut Context<Self>) {
        if letters != self.letters {
            self.letters = letters;
            self.pool.typed(letters, &self.at);
            self.wake(cx);
        }
    }

    fn inside(&self, at: Point<Pixels>) -> (f32, f32) {
        let at = at - self.corner;
        (at.x.into(), at.y.into())
    }

    fn pointer(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if self.moves(cx) && platform::seen(window) == Seen::Front {
            let (x, y) = self.inside(event.position);
            self.pool.pointer(x, y, &self.at);
            self.wake(cx);
        }
    }

    fn click(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.moves(cx) {
            let (x, y) = self.inside(event.position);
            self.pool.click(x, y, &self.at);
            self.wake(cx);
        }
    }

    /// Goes on to the next frame, and asks for another one if there is a reason to.
    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.moves(cx) {
            self.moved = None;
            return self.pool.rest();
        }
        let now = cx.background_executor().now();
        let runs = platform::seen(window) == Seen::Front && now - self.input < IDLE;
        if !runs {
            self.moved = None;
            return self.pool.pause();
        }
        motion::beat(if self.at.width > WIDE_SCENE { WIDE_FPS } else { FPS }, window, cx);
        let passed = self.moved.map_or(0., |moved| (now - moved).as_secs_f32().min(0.1));
        self.pool.step(passed, &self.at);
        self.moved = Some(now);
    }

    fn ink(&mut self, window: &Window, cx: &gpui_kit::App) -> &Ink {
        let family = &theme(cx).mono;
        if self.ink.as_ref().is_none_or(|ink| ink.font != *family) {
            // One by one: some fonts draw "-=" as one character.
            let glyphs = RAMP.map(|letter| {
                let run = TextRun {
                    len: 1,
                    font: gpui_kit::Font { weight: FontWeight::MEDIUM, ..font(family.clone()) },
                    color: Hsla::default(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().layout_line(letter.to_string(), SIZE, &[run], None);
                let run = line.runs.first()?;
                let start = point((px(WIDE) - line.width) / 2., (px(HIGH) + line.ascent - line.descent) / 2.);
                // On whole pixels they are all equally sharp.
                Some((run.font_id, run.glyphs.first()?.id, start.map(|at| at.round())))
            });
            self.ink = Some(Ink { font: family.clone(), glyphs: glyphs.into() });
        }
        self.ink.as_ref().expect("it was just made")
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Glass { bounds: glass, radius, buttons } = self.glass.get();
        self.corner = bounds.origin;
        let (x, y) = self.inside(glass.origin);
        self.at = Geometry {
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            glass: [x, y, glass.size.width.into(), glass.size.height.into()],
        };
        let (brand, water) = (theme(cx).brand, theme(cx).foreground);
        self.ink(window, cx);
        let (at, pool) = (&self.at, &self.pool);
        let Some(Ink { glyphs, .. }) = &self.ink else { return };
        let lens = Lens::new(at, radius.into(), buttons.into(), pool.inside());
        let middle = |index: usize, size: f32| (index as f32 + 0.5) * size;
        let columns = (at.width / WIDE).ceil() as usize;
        let level: Vec<f32> = (0..columns).map(|column| pool.water(middle(column, WIDE), at)).collect();
        let first = (pool.top(at) / HIGH - 1.).max(0.) as usize;
        let last = ((at.level() + DEEP).min(at.height) / HIGH).ceil() as usize;
        // The other way gives such thin characters coloured edges.
        let before = cx.text_rendering_mode();
        cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
        window.paint_layer(bounds, |window| {
            for row in first..last {
                let y = middle(row, HIGH);
                for (column, level) in level.iter().enumerate() {
                    let x = middle(column, WIDE);
                    let (from, share) = lens.through(x, y);
                    if share == 0. {
                        continue;
                    }
                    let matter = match from {
                        None => pool.matter_at(x, y, *level, HIGH, at),
                        Some((x, y)) => pool.matter_at(x, y, pool.water(x, at), HIGH, at),
                    };
                    let Some((shape, strong, body)) = shape(matter, grain(column, row)) else { continue };
                    let strong = strong.clamp(0., 1.) * share;
                    let Some((font, glyph, start)) = glyphs[shape].filter(|_| strong >= 0.05) else {
                        continue;
                    };
                    let corner = point(px(column as f32 * WIDE), px(row as f32 * HIGH));
                    let ink = if body { brand } else { water }.opacity(strong);
                    let _ = window.paint_glyph(bounds.origin + corner + start, font, glyph, SIZE, ink);
                }
            }
        });
        cx.set_text_rendering_mode(before);
    }
}

/// A little noise, always the same in the same cell.
fn grain(column: usize, row: usize) -> f32 {
    let mixed = (column as u32).wrapping_mul(73856093) ^ (row as u32).wrapping_mul(19349663);
    (mixed % 97) as f32 / 97. * 0.09 - 0.045
}

/// The place in the ramp, how strong it is drawn, and whether it is the companion.
fn shape(matter: Matter, grain: f32) -> Option<(usize, f32, bool)> {
    let shade = |dense: f32| ((1. + dense * (SHADES - 1) as f32) as usize).min(SHADES - 1);
    match matter {
        Matter::Body(dense) | Matter::Water(dense) if dense <= 0.03 => None,
        Matter::Air => None,
        Matter::Body(dense) => {
            let dense = (dense + grain).clamp(0., 1.);
            Some((shade(dense), 0.42 + dense * 0.6, true))
        }
        Matter::Water(dense) => {
            let dense = (dense + grain).clamp(0., 1.);
            Some((shade(dense), dense * 1.15 + 0.1, false))
        }
        Matter::Surface(deep) => {
            let shape = match deep {
                deep if deep < 0.3 => 15,
                deep if deep < 0.55 => 1,
                deep if deep < 0.78 => 16,
                _ => 17,
            };
            Some((shape, (0.62 + grain) * 1.15 + 0.1, false))
        }
    }
}

/// The glass: it shows less of what is behind it, and bends it near its edge.
struct Lens {
    middle: (f32, f32),
    half: (f32, f32),
    radius: f32,
    /// Below this are the buttons.
    buttons: f32,
    inside: f32,
}

impl Lens {
    fn new(at: &Geometry, radius: f32, buttons: f32, inside: f32) -> Self {
        let [x, y, width, height] = at.glass;
        let half = (width / 2., height / 2.);
        let radius = radius.clamp(0., 24.).min(half.0).min(half.1);
        Self { middle: (x + half.0, y + half.1), half, radius, buttons: y + height - buttons, inside }
    }

    /// The point that shows here, if it is another one, and how much of it shows.
    fn through(&self, x: f32, y: f32) -> (Option<(f32, f32)>, f32) {
        let (dx, dy) = (x - self.middle.0, y - self.middle.1);
        let (qx, qy) = (dx.abs() - self.half.0 + self.radius, dy.abs() - self.half.1 + self.radius);
        let (ox, oy) = (qx.max(0.), qy.max(0.));
        let round = ox.hypot(oy);
        let deep = self.radius - round - qx.max(qy).min(0.);
        if deep <= 0. {
            return (None, 1.);
        }
        if y > self.buttons && deep > RIM {
            return (None, 0.);
        }
        let near = (1. - deep / LENS).max(0.);
        let share = self.inside + (1. - self.inside) * near * near;
        if near == 0. {
            return (None, share);
        }
        let (tx, ty) = match round {
            round if round > 0. => (ox / round, oy / round),
            _ if qx > qy => (1., 0.),
            _ => (0., 1.),
        };
        let bend = near * near * BEND;
        (Some((x - tx.copysign(dx) * bend, y - ty.copysign(dy) * bend)), share)
    }
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.frames += 1;
        }
        self.advance(window, cx);
        let this = cx.entity();
        let draw = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                this.update(cx, |this, cx| this.paint(bounds, window, cx));
                // Also over the sidebar: it looks wherever the pointer goes.
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        this.update(cx, |this, cx| this.pointer(event, window, cx));
                    }
                });
            },
        );
        div()
            .id("scene")
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.click(event, cx)))
            .child(draw.size_full())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::*;

    fn open(cx: &mut TestAppContext) -> (Entity<Scene>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::init(cx);
        });
        let (scene, cx) = cx.add_window_view(Scene::new);
        let glass = Bounds::new(point(px(200.), px(300.)), gpui_kit::size(px(400.), px(118.)));
        scene.read_with(cx, |scene, _| {
            scene.glass().set(Glass { bounds: glass, radius: px(22.), buttons: px(50.) });
        });
        cx.update(|window, _| window.activate_window());
        frames(&scene, 1000, cx);
        (scene, cx)
    }

    /// How many frames are drawn in this time.
    fn frames(scene: &Entity<Scene>, ms: u64, cx: &mut VisualTestContext) -> usize {
        let before = scene.read_with(cx, |scene, _| scene.frames);
        for _ in 0..ms / 10 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        scene.read_with(cx, |scene, _| scene.frames) - before
    }

    #[gpui_kit::test]
    fn it_moves_at_its_own_pace(cx: &mut TestAppContext) {
        let (scene, cx) = open(cx);
        cx.simulate_resize(gpui_kit::size(px(1040.), px(800.)));
        frames(&scene, 100, cx);
        let drawn = frames(&scene, 3000, cx);
        assert!((54..=61).contains(&drawn), "{drawn}");
        cx.simulate_resize(gpui_kit::size(px(1680.), px(1080.)));
        frames(&scene, 100, cx);
        let drawn = frames(&scene, 3000, cx);
        assert!((42..=49).contains(&drawn), "{drawn}");
    }

    #[gpui_kit::test]
    fn it_stops_after_a_minute_and_goes_on_with_the_next_move(cx: &mut TestAppContext) {
        let (scene, cx) = open(cx);
        frames(&scene, 60_000, cx);
        assert_eq!(frames(&scene, 5000, cx), 0);
        cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::default());
        assert!(frames(&scene, 1000, cx) > 10);
    }

    #[gpui_kit::test]
    fn it_stops_when_another_window_is_in_front(cx: &mut TestAppContext) {
        let (scene, cx) = open(cx);
        cx.deactivate_window();
        // One frame may still be on its way, at the pace of a window that is not in front.
        frames(&scene, 200, cx);
        assert_eq!(frames(&scene, 5000, cx), 0);
        cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::default());
        assert!(frames(&scene, 1000, cx) <= 1, "the pointer alone does not wake it");
        cx.update(|window, _| window.activate_window());
        assert!(frames(&scene, 1000, cx) > 10);
    }

    #[gpui_kit::test]
    fn without_motion_it_is_one_still_frame(cx: &mut TestAppContext) {
        let (scene, cx) = open(cx);
        scene.update(cx, |scene, cx| scene.set_still(true, cx));
        frames(&scene, 100, cx);
        assert_eq!(frames(&scene, 5000, cx), 0);
        let up = scene.read_with(cx, |scene, _| scene.pool.top(&scene.at) < scene.at.glass[1]);
        assert!(up, "it is there, also when it never rose");
        cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::default());
        cx.simulate_click(point(px(50.), px(50.)), Modifiers::default());
        assert_eq!(frames(&scene, 1000, cx), 0);

        scene.update(cx, |scene, cx| scene.set_still(false, cx));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frames(&scene, 100, cx);
        assert_eq!(frames(&scene, 5000, cx), 0);
    }
}
