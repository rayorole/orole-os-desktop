//! One line at the top of the window for a request that belongs to no bot or task.

use companion_state::{Changes, Need, NeedKind};
use gpui_kit::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, base::TestSupportExt, div,
    prelude::FluentBuilder, px,
};

use crate::{
    app::{App, AppEvent},
    title_bar::{BUTTONS, DragStrip, HEIGHT, over_strip},
    ui::{Button, Dialog, Mark, State, Toast, theme},
};

pub struct Requests {
    app: Entity<App>,
    /// The oldest one, and how many more there are.
    shown: Option<(Need, usize)>,
    _follow: Subscription,
}

impl Requests {
    pub fn new(app: Entity<App>, cx: &mut Context<Self>) -> Self {
        let follow = cx.subscribe(&app, |this, _, event, cx| {
            if matches!(event, AppEvent::Data(changes) if changes.contains(Changes::NEEDS)) {
                this.refresh(cx);
            } else if *event == AppEvent::Ui {
                cx.notify();
            }
        });
        let mut this = Self { app, shown: None, _follow: follow };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let needs = self.app.read(cx).store().needs();
        let mut of_nobody = needs.iter().filter(|need| need.target.is_none());
        let shown = of_nobody.next().cloned().map(|first| (first, of_nobody.count()));
        if shown != self.shown {
            self.shown = shown;
            cx.notify();
        }
    }

    /// The whole request, with its answers. Closing it answers nothing.
    fn review(&mut self, kind: NeedKind, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.app.read(cx).request(&kind, cx);
        let app = self.app.clone();
        cx.spawn_in(window, async move |_, cx| {
            let request = match asked.await {
                Ok(Some(request)) => request,
                Ok(None) => return cx.update(|_, cx| Toast::new("This does not wait any more.").show(cx)),
                Err(problem) => return cx.update(|_, cx| Toast::problem(problem).show(cx)),
            };
            let answer = move |yes: bool| {
                let (app, kind) = (app.clone(), kind.clone());
                move |_: &mut Window, cx: &mut gpui_kit::App| {
                    Toast::if_failed(app.update(cx, |app, cx| app.answer(&kind, yes, cx)), cx);
                }
            };
            let (yes, no) = request.answers;
            let dialog = Dialog::new(request.title, request.text, yes, answer(true))
                .facts(request.facts)
                .no(no)
                .on_no(answer(false));
            cx.update(|window, cx| dialog.open(window, cx))
        })
        .detach();
    }
}

impl Render for Requests {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((need, more)) = self.shown.clone() else { return div().into_any_element() };
        let text: SharedString = need.text.into();
        let more = (more > 0).then(|| format!("and {more} more"));
        let said = more.iter().fold(text.to_string(), |said, more| format!("{said}, {more}"));
        let aside = self.app.read(cx).ui().sidebar_hidden;
        let kind = need.kind;
        let can = matches!(kind, NeedKind::Permission { .. } | NeedKind::Automation { .. });
        let theme = theme(cx);
        div()
            .id("request")
            .test_support()
            .role(Role::Alert)
            .aria_label(said)
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(HEIGHT)
            .pl(px(if aside { 46. } else { 20. }))
            .pr(BUTTONS + px(8.))
            .border_b_1()
            .border_color(theme.warn_line)
            .bg(theme.warn_fill)
            .child(DragStrip)
            .child(Mark::new("waits", State::Waiting))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().child(text))
                    .children(more.map(|more| div().flex_none().text_color(theme.muted).child(more))),
            )
            .when(can, |line| {
                line.child(over_strip(
                    Button::plain("review", "Review").small().on_click(
                        cx.listener(move |this, _, window, cx| this.review(kind.clone(), window, cx)),
                    ),
                ))
            })
            .into_any_element()
    }
}
