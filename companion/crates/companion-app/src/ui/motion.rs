//! One family of movements. GPUI keeps the place and speed of a spring, so a new target takes over at any moment.
//! With reduced motion every spring and fade below jumps to its end, and [`beat`] gives nothing.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui_kit::{
    Animation, AnimationElement, AnimationExt, AnyWindowHandle, App, ElementId, EntityId, Global,
    SpringAnimation, SpringAnimationElement, SpringConfig, StyleRefinement, Styled, Window, px,
};

use crate::platform::{self, Seen};

/// A thumb, a selection or a dialog: there in about 300 ms, a little past the end and back.
pub const SPRING: SpringConfig = SpringConfig::new(520., 32., 1.);

const FRONT: Duration = Duration::from_millis(33);
const VISIBLE: Duration = Duration::from_millis(100);
const HIDDEN: Duration = Duration::from_millis(500);

/// How a control gives way under the pointer, next to its tint.
pub fn press(style: StyleRefinement) -> StyleRefinement {
    style.top(px(1.))
}

/// Moves `element` to `to`, from wherever it is now.
pub fn spring<E: gpui_kit::IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    to: f32,
    place: impl FnOnce(E, f32) -> E + 'static,
) -> SpringAnimationElement<E> {
    element.with_spring(id, SpringAnimation::new(SPRING).to(to), place)
}

/// Fades `element` in while it rises the last 6 px. For what opens: a menu, a tooltip, a hint.
pub fn rise<E: Styled + gpui_kit::IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    let ease = |t: f32| 1. - (1. - t).powi(3);
    element.with_animation(id, Animation::new(Duration::from_millis(200)).with_easing(ease), |element, t| {
        element.opacity(t).top(px(6. * (1. - t)))
    })
}

/// Springs `element` up the last 14 px when it comes, and down again once `shown` is false. For a dialog or a toast.
pub fn arrive<E: Styled + gpui_kit::IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    shown: bool,
) -> SpringAnimationElement<E> {
    let spring = SpringAnimation::new(SPRING).to(if shown { 1. } else { 0. }).from(0.);
    element.with_spring(id, spring, |element, at: f32| {
        element.opacity(at.clamp(0., 1.)).top(px(14. * (1. - at)))
    })
}

/// The views that asked for a next frame, and the one timer that gives it to them.
#[derive(Default)]
struct Beats {
    due: HashMap<(AnyWindowHandle, EntityId), Instant>,
    start: Option<Instant>,
    /// The last round of the timer.
    last: Option<Instant>,
    running: bool,
}

impl Global for Beats {}

/// For motion that repeats. Call it while drawing a view: it gives the seconds on a clock that all views share, and
/// draws this view again in time for `fps`, 30 at most. Slower when the window is not in front, and not at all while
/// it cannot be seen. `None` means draw it still.
pub fn beat(fps: f32, window: &mut Window, cx: &mut App) -> Option<f32> {
    if cx.reduce_motion() {
        return None;
    }
    let now = cx.background_executor().now();
    let view = (window.window_handle(), window.current_view());
    let beats = cx.default_global::<Beats>();
    let step = FRONT.max(Duration::from_secs_f32(1. / fps));
    // Counted from the round that asked for this frame, so that the time to draw it does not add up.
    let from = beats.last.filter(|last| *last + step > now).unwrap_or(now);
    beats.due.insert(view, from + step);
    let start = *beats.start.get_or_insert(now);
    if !std::mem::replace(&mut beats.running, true) {
        cx.spawn(async move |cx| {
            let mut wait = FRONT;
            loop {
                cx.background_executor().timer(wait).await;
                let Some(next) = cx.update(give) else { break };
                wait = next;
            }
        })
        .detach();
    }
    Some((now - start).as_secs_f32())
}

/// Draws the views that are due. Gives the time to wait, or `None` when nothing moves any more.
fn give(cx: &mut App) -> Option<Duration> {
    let due = std::mem::take(&mut cx.global_mut::<Beats>().due);
    if due.is_empty() {
        let beats = cx.global_mut::<Beats>();
        beats.running = false;
        beats.last = None;
        return None;
    }
    // A little early is better than a whole round late.
    let round = cx.background_executor().now();
    let now = round + Duration::from_millis(2);
    cx.global_mut::<Beats>().last = Some(round);
    let mut windows = HashMap::new();
    let mut wait = HIDDEN;
    for ((window, view), at) in due {
        let seen = *windows
            .entry(window)
            .or_insert_with(|| window.update(cx, |_, window, _| platform::seen(window)).ok());
        // The window is gone.
        let Some(seen) = seen else { continue };
        let ready = seen != Seen::Hidden && at <= now;
        wait = wait.min(match seen {
            Seen::Front if ready => FRONT,
            Seen::Front => (at - round).clamp(Duration::from_millis(8), FRONT),
            Seen::Visible => VISIBLE,
            Seen::Hidden => HIDDEN,
        });
        if ready {
            cx.notify(view);
        } else {
            cx.global_mut::<Beats>().due.insert((window, view), at);
        }
    }
    Some(wait)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, VisualTestContext, div};

    use super::*;

    struct Mover {
        fps: f32,
        moves: bool,
        frames: usize,
    }

    impl Render for Mover {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.frames += 1;
            if self.moves {
                beat(self.fps, window, cx);
            }
            div()
        }
    }

    fn pass(cx: &mut VisualTestContext, time: Duration) {
        for _ in 0..time.as_millis() / 11 {
            cx.executor().advance_clock(Duration::from_millis(11));
            cx.run_until_parked();
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[gpui_kit::test]
    fn moves_at_the_asked_speed_and_stops_when_nothing_asks(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Mover { fps: 60., moves: true, frames: 0 });
        cx.update(|window, _| window.activate_window());
        pass(cx, SECOND / 10);
        // The window itself draws a few times when it opens.
        view.update(cx, |view, _| view.frames = 0);
        pass(cx, SECOND);
        let fast = view.update(cx, |view, _| std::mem::replace(&mut view.frames, 0));
        assert!((20..=31).contains(&fast), "30 a second at most, got {fast}");

        view.update(cx, |view, _| view.fps = 10.);
        pass(cx, SECOND);
        let slow = view.update(cx, |view, _| std::mem::replace(&mut view.frames, 0));
        assert!((7..=12).contains(&slow), "10 a second, got {slow}");

        view.update(cx, |view, cx| {
            view.moves = false;
            cx.notify();
        });
        pass(cx, SECOND / 10);
        view.update(cx, |view, _| view.frames = 0);
        pass(cx, SECOND);
        assert_eq!(view.read_with(cx, |view, _| view.frames), 0, "only what was asked before still comes");
        assert!(!cx.update(|_, cx| cx.global::<Beats>().running), "the timer ends");

        view.update(cx, |view, cx| {
            view.moves = true;
            cx.notify();
        });
        pass(cx, SECOND);
        assert!(view.read_with(cx, |view, _| view.frames) > 5, "and starts again");
    }

    #[gpui_kit::test]
    fn moves_slower_when_not_in_front(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Mover { fps: 30., moves: true, frames: 0 });
        cx.deactivate_window();
        pass(cx, SECOND);
        let frames = view.read_with(cx, |view, _| view.frames);
        assert!((7..=13).contains(&frames), "got {frames}");
    }

    #[gpui_kit::test]
    fn stands_still_with_reduced_motion(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (view, cx) = cx.add_window_view(|_, _| Mover { fps: 30., moves: true, frames: 0 });
        pass(cx, SECOND);
        assert_eq!(view.read_with(cx, |view, _| view.frames), 1);
    }
}
