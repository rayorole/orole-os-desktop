//! The window: the sidebar, the main part, and what lies over both.

use gpui_kit::{
    AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, KeyBinding, ParentElement, Render,
    Result, Styled, Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div,
    px, size,
};

use crate::{
    app::{App, AppEvent},
    platform,
    title_bar::{Brand, CaptionButtons, DragStrip},
    ui::{self, set_theme, theme},
};

const SIDEBAR: f32 = 240.;

actions!(companion, [Back, ResetTheme]);

/// Call once, after `ui::init`.
pub fn init(cx: &mut gpui_kit::App) {
    // Not on the window's view: that gets no keys while nothing has the focus.
    cx.on_action(|_: &Back, cx| App::get(cx).update(cx, App::back));
    cx.on_action(|_: &ResetTheme, cx| App::get(cx).update(cx, App::reset_theme));
    cx.bind_keys([KeyBinding::new("alt-left", Back, None)]);
    // By the place of the key: on a Belgian keyboard the 0 itself already needs Shift.
    let reset = KeyBinding::load("ctrl-shift-0", Box::new(ResetTheme), None, true, None, cx);
    cx.bind_keys(reset);
}

pub fn open(app: Entity<App>, cx: &mut gpui_kit::App) -> Task<Result<()>> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Companion".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx))),
        window_min_size: Some(size(px(960.), px(600.))),
        ..Default::default()
    };
    let window = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Shell::new(app, window, cx)));
    cx.background_spawn(async move { window.await.map(drop) })
}

pub struct Shell {
    app: Entity<App>,
    _follow: [Subscription; 3],
}

impl Shell {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        platform::follow_windows(window, cx);
        let follow = [
            cx.subscribe_in(&app, window, |this, _, event, window, cx| match event {
                AppEvent::Ui => this.paint(window, cx),
                AppEvent::Route => cx.notify(),
                _ => {}
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.paint(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                let in_front = window.is_window_active();
                this.app.update(cx, |app, cx| app.set_in_front(in_front, cx));
            }),
        ];
        let this = Self { app, _follow: follow };
        this.paint(window, cx);
        this
    }

    fn paint(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = self.app.read(cx).ui();
        let (chosen, dark) = (ui.theme(), ui.mode().is_dark(window.appearance()));
        set_theme(&chosen, dark, cx);
        platform::paint_frame(window, dark, theme(cx).border);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let sidebar = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .w(px(SIDEBAR))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(DragStrip)
            .child(Brand);
        let main = div().relative().flex_1().min_w_0().h_full().child(DragStrip);
        div()
            .id("companion")
            .relative()
            .size_full()
            .flex()
            .bg(theme.background)
            .font_family(theme.sans.clone())
            .text_size(px(14.))
            .line_height(px(21.))
            .text_color(theme.foreground)
            .child(sidebar)
            .child(main)
            .child(ui::layers(window, cx))
            .child(CaptionButtons)
    }
}
