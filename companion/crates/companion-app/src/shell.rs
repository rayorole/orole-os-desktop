//! The window: the sidebar, the main part, and what lies over both.

use std::time::Duration;

use gpui_kit::{
    AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Result,
    Styled, Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, size,
};

use crate::{
    app::{App, AppEvent},
    keys::ToggleSidebar,
    pages::Pages,
    platform::{self, desktop},
    requests::Requests,
    search::Search,
    sidebar::Sidebar,
    title_bar::{CaptionButtons, DragStrip, over_strip},
    trouble::Trouble,
    ui::{self, Button, Icon, set_theme, theme},
    window_state::{Place, SMALLEST},
};

/// So long is waited for the place of the window from the settings before it opens without.
const PLACE_WAIT: Duration = Duration::from_millis(600);
/// A moved or resized window is kept once it stood still for so long.
const STILL: Duration = Duration::from_millis(400);

/// Call once, after `ui::init`.
pub fn init(cx: &mut gpui_kit::App) {
    crate::keys::init(cx);
}

/// Where the window opens: where it was, when that is still on a screen.
pub fn bounds(app: &Entity<App>, cx: &gpui_kit::App) -> WindowBounds {
    let screens: Vec<_> = cx.displays().iter().map(|screen| screen.visible_bounds()).collect();
    let kept = app.read(cx).ui().window.and_then(|place| place.on(&screens));
    kept.unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx)))
}

/// Opens the window once the settings are there, or after a short wait.
pub fn open(app: Entity<App>, cx: &mut gpui_kit::App) -> Task<Result<()>> {
    cx.spawn(async move |cx| {
        let started = std::time::Instant::now();
        while started.elapsed() < PLACE_WAIT {
            let known = cx.update(|cx| {
                let app = app.read(cx);
                app.loaded(companion_state::Changes::SETTINGS)
                    || matches!(app.link(), companion_client::LinkState::Stopped { .. })
            });
            if known {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(20)).await;
        }
        let options = cx.update(|cx| WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Companion".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_bounds: Some(bounds(&app, cx)),
            window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
            ..Default::default()
        });
        let window = cx.update(|cx| {
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Shell::new(app, window, cx)))
        });
        window.await.map(drop)
    })
}

/// The window again, out of the tray or the taskbar.
pub fn bring_back(cx: &mut gpui_kit::App) {
    let Some(window) = cx.windows().first().copied() else { return };
    let _ = window.update(cx, |_, window, cx| desktop(cx).show(window));
}

pub struct Shell {
    app: Entity<App>,
    sidebar: Entity<Sidebar>,
    trouble: Entity<Trouble>,
    requests: Entity<Requests>,
    pages: Entity<Pages>,
    search: Entity<Search>,
    keep_place: Task<()>,
    _follow: [Subscription; 4],
}

impl Shell {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        platform::follow_windows(window, cx);
        let follow = [
            cx.subscribe_in(&app, window, |this, _, event, window, cx| {
                if *event == AppEvent::Ui {
                    this.paint(window, cx);
                    cx.notify();
                }
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.paint(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                let in_front = window.is_window_active();
                this.app.update(cx, |app, cx| app.set_in_front(in_front, cx));
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                this.keep_place = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(STILL).await;
                    let _ = this.update_in(cx, |this, window, cx| this.keep(window, cx));
                });
            }),
        ];
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.keep_place = Task::ready(());
                this.keep(window, cx);
            });
            let desktop = desktop(cx);
            // Without the icon in the tray, a hidden window could not be found again.
            if desktop.tray_shown() {
                desktop.hide(window)
            } else {
                desktop.minimise(window)
            }
            false
        });
        let sidebar = cx.new(|cx| Sidebar::new(app.clone(), window, cx));
        let trouble = cx.new(|cx| Trouble::new(app.clone(), window, cx));
        let requests = cx.new(|cx| Requests::new(app.clone(), cx));
        let pages = cx.new(|cx| Pages::new(app.clone(), window, cx));
        let search = Search::install(app.clone(), window, cx);
        let this = Self {
            app,
            sidebar,
            trouble,
            requests,
            pages,
            search,
            keep_place: Task::ready(()),
            _follow: follow,
        };
        this.paint(window, cx);
        this
    }

    /// Keeps where the window is, for the next start.
    fn keep(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(place) = Place::of(window.window_bounds()) else { return };
        self.app.update(cx, |app, cx| {
            if app.ui().window != Some(place) {
                app.change_ui(move |ui| ui.window = Some(place), cx);
            }
        });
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
        let show = self.app.read(cx).ui().sidebar_hidden.then(|| {
            let show = Button::icon("show-sidebar", Icon::Sidebar, "Show sidebar")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx));
            over_strip(show).absolute().top(px(8.)).left(px(10.))
        });
        let theme = theme(cx);
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(DragStrip)
            .child(div().flex_none().child(self.trouble.clone()))
            .child(div().flex_none().child(self.requests.clone()))
            .child(div().flex_1().min_h_0().child(self.pages.clone()))
            .children(show);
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
            .child(self.sidebar.clone())
            .child(main)
            .child(self.search.clone())
            .child(ui::layers(window, cx))
            .child(CaptionButtons)
    }
}
