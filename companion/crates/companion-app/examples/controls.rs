//! Every control in every state: `cargo run -p companion-app --example controls -- dark Moss boxes`.
//! `dark` is the mode, a name is one of the ready themes, and `boxes` is the page with the larger fields.
#![windows_subsystem = "windows"]

use companion_app::{
    platform,
    title_bar::{Brand, CaptionButtons, DragStrip},
    ui::{
        self, BotShape, Button, Choice, Dialog, Draft, DraftEvent, Field, Glide, Icon, Logo, Mark, Menu,
        MenuItem, MessageBox, ROW_HEIGHT, Row, State, Switch, Toast, icon, set_theme, theme,
    },
};
use companion_theme::Theme;
use gpui_kit::{
    AnyElement, App, AppContext, Bounds, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions,
    Window, WindowBounds, WindowOptions,
    component::input::{InputState, TextareaState},
    div, px, size,
};

struct Controls {
    boxes: bool,
    chosen: usize,
    on: bool,
    row: usize,
    access: usize,
    name: Entity<InputState>,
    wrong: Entity<InputState>,
    off: Entity<InputState>,
    about: Entity<TextareaState>,
    small: Entity<Draft>,
    long: Entity<Draft>,
    busy: Entity<Draft>,
    queue: Entity<Draft>,
    large: Entity<Draft>,
    _follow: Vec<Subscription>,
}

impl Controls {
    fn new(boxes: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = |text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_owned();
            cx.new(|cx| InputState::new(window, cx).placeholder("For example Study").default_value(text))
        };
        let draft = |text: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut draft = Draft::new("Message Chief", window, cx);
                draft.set_text(text, window, cx);
                draft
            })
        };
        let name = line("", window, cx);
        let wrong = line("https://exa mple.com", window, cx);
        let off = line("Cannot change", window, cx);
        let about = cx.new(|cx| {
            let text = "Explains the courses of this year.\nAsks before it sends anything.";
            TextareaState::new(window, cx).rows(3).default_value(text)
        });
        let small = draft("", window, cx);
        let long = draft(
            "The box grows with the text, up to eight lines.\nShift+Enter starts a new line and Enter sends it.",
            window,
            cx,
        );
        let busy = draft("", window, cx);
        let queue = draft("Also check the tests", window, cx);
        for draft in [&busy, &queue] {
            draft.update(cx, |draft, cx| draft.set_running(true, cx));
        }
        let large = cx.new(|cx| Draft::new("What should get done?", window, cx));
        let mut follow = vec![];
        for draft in [&small, &long, &busy, &queue, &large] {
            follow.push(cx.observe(draft, |_, _, cx| cx.notify()));
            follow.push(cx.subscribe_in(draft, window, |_, draft, event, window, cx| match event {
                DraftEvent::Send(_) => {
                    draft.update(cx, |draft, cx| draft.clear(window, cx));
                    Toast::new("Sent").show(cx);
                }
                DraftEvent::Stop => draft.update(cx, |draft, cx| draft.set_running(false, cx)),
                DraftEvent::Changed => {}
            }));
        }
        Self {
            boxes,
            chosen: 1,
            on: true,
            row: 1,
            access: 0,
            name,
            wrong,
            off,
            about,
            small,
            long,
            busy,
            queue,
            large,
            _follow: follow,
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let names =
            ["Chief", "Study", "A bot with a name that is far too long for one row", "Scout", "Ledger"];
        let marks = [State::Waiting, State::Running, State::New, State::New, State::Idle];
        let rows = names.into_iter().zip(marks).enumerate().map(|(index, (name, mark))| {
            Row::new(("bot", index), name)
                .lead(BotShape::of(name, "", px(16.)))
                .strong()
                .selected(self.row == index)
                .unread(mark == State::New)
                .state(mark.name())
                .trail(Mark::new(("mark", index), mark).small())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.row = index;
                    cx.notify();
                }))
        });
        let places = [("New", Icon::Edit), ("Search", Icon::Search), ("Automations", Icon::Clock)];
        let theme = theme(cx);
        let places = places.map(|(name, shape)| {
            Row::new(name, name).lead(icon(shape).text_color(theme.muted)).on_click(|_, _, _| {})
        });
        div()
            .relative()
            .flex_none()
            .w(px(240.))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(DragStrip)
            .child(Brand)
            .child(div().px(px(8.)).children(places))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.))
                    .mt(px(16.))
                    .pl(px(16.))
                    .pr(px(8.))
                    .text_size(px(13.))
                    .text_color(theme.faint)
                    .child("Bots")
                    .child(Button::icon("new-bot", Icon::Plus, "New bot").small()),
            )
            .child(div().px(px(8.)).child(
                div().relative().child(Glide::new("glide", ROW_HEIGHT * self.row, ROW_HEIGHT)).children(rows),
            ))
    }

    fn access(&self, id: &'static str, name: Option<&'static str>, cx: &mut Context<Self>) -> Menu {
        let this = cx.entity();
        let chosen = self.access;
        let names = ["Ask first", "Work in the project", "Full access"];
        let button = match name {
            Some(name) => Button::plain("open", name),
            None => Button::chip("open", names[chosen]).with_icon(Icon::Shield),
        };
        Menu::new(id, button, move |_, _| {
            let details = [
                "Asks before every change and every command.",
                "Changes files in the project. Asks for the rest.",
                "Does everything without asking.",
            ];
            let items = names.into_iter().zip(details).enumerate().map(|(index, (name, detail))| {
                let this = this.clone();
                let item = MenuItem::new(name, move |_, cx| {
                    this.update(cx, |this, cx| {
                        this.access = index;
                        cx.notify();
                    });
                });
                let item = item.detail(detail).checked(index == chosen);
                if index == 2 { item.disabled("Turn on full access in Settings first") } else { item }
            });
            items.collect()
        })
    }

    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let buttons = |off: bool| {
            line()
                .id(if off { "off" } else { "on" })
                .child(Button::main("save", "Save").disabled(off))
                .child(Button::plain("open", "Open folder").disabled(off))
                .child(Button::quiet("older", "Show older").disabled(off))
                .child(Button::risk("delete", "Delete bot").disabled(off))
                .child(Button::icon("attach", Icon::Plus, "Attach").disabled(off))
        };
        let long = "A bot with a name that is far too long for one chip";
        column().child(buttons(false)).child(buttons(true)).child(
            line()
                .child(Button::plain("new-task", "New task").with_icon(Icon::Plus))
                .child(self.access("chip", None, cx))
                .child(Button::chip("chip-bot", "Chief").lead(BotShape::of("Chief", "", px(14.))).small())
                .child(Menu::new(
                    "long",
                    Button::chip("open", long).lead(BotShape::of(long, "", px(14.))),
                    |_, _| vec![MenuItem::new("Chief", |_, _| {})],
                ))
                .child(Button::round("round", Icon::Send, "Send"))
                .child(Button::round("round-off", Icon::Send, "Send").disabled(true)),
        )
    }

    fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let set = {
            let this = this.clone();
            move |to, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    this.chosen = to;
                    cx.notify();
                });
            }
        };
        let turn = move |on, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.on = on;
                cx.notify();
            });
        };
        let look = ["Windows", "Light", "Dark"];
        let choices = line()
            .child(Choice::new("look", "Light or dark", look, self.chosen).on_change(set))
            .child(Choice::new("look-off", "Light or dark", look, 0).disabled("Your theme has only one look"))
            .child(Switch::new("on", "Start with Windows", self.on).on_change(turn.clone()))
            .child(
                Switch::new("not-on", "Not start with Windows", !self.on)
                    .on_change(move |on, window, cx| turn(!on, window, cx)),
            )
            .child(Switch::new("off", "Not possible here", true).disabled("Not possible on this PC"));
        let overlays = line()
            .child(self.access("menu", Some("Menu"), cx))
            .child(Button::plain("dialog", "Question").on_click(|_, window, cx| ask(false, window, cx)))
            .child(Button::plain("risk", "Risky question").on_click(|_, window, cx| ask(true, window, cx)))
            .child(Button::plain("toast", "Toast").on_click(|_, _, cx| Toast::new("Copied").show(cx)))
            .child(Button::plain("undo", "Toast with Undo").on_click(|_, _, cx| undo(cx)));
        let muted = theme(cx).muted;
        let marks = line().gap(px(22.)).children(State::ALL.into_iter().enumerate().map(|(index, state)| {
            let name = div().text_size(px(13.)).text_color(muted).child(state.name());
            line().gap(px(8.)).child(Mark::new(("state", index), state)).child(name)
        }));
        let shapes = line()
            .gap(px(12.))
            .children([20., 32., 56.].map(|size| Logo(px(size))))
            .children((0..7).map(|bot| BotShape::of(&format!("bot {bot}"), "", px(22.))))
            .children(
                ["blue", "violet", "pink", "red", "orange", "amber", "green", "teal", "slate"]
                    .map(|color| BotShape::of(color, color, px(22.))),
            );
        let icons =
            line().gap(px(13.)).children(Icon::ALL.iter().map(|shape| icon(*shape).text_color(muted)));
        let fields = div()
            .flex()
            .gap(px(16.))
            .child(div().flex_1().child(Field::new("Name", &self.name).detail("Shown in the sidebar")))
            .child(
                div().flex_1().child(
                    Field::new("Address", &self.wrong)
                        .detail("Of the web page")
                        .problem(Some("An address has no spaces.".into())),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .child(Field::new("Fixed", &self.off).detail("Set by the service").disabled(true)),
            );
        column()
            .gap(px(20.))
            .child(self.buttons(cx))
            .child(choices)
            .child(overlays)
            .child(marks)
            .child(shapes)
            .child(icons)
            .child(fields)
            .into_any_element()
    }

    fn message_boxes(&self, cx: &mut Context<Self>) -> AnyElement {
        let attach = |id| Button::icon(id, Icon::Plus, "Attach");
        let speak = |id| Button::icon(id, Icon::Mic, "Speak");
        column()
            .gap(px(18.))
            .child(MessageBox::new(&self.small).left(attach("a1")).right(speak("s1")))
            .child(MessageBox::new(&self.long).left(attach("a2")).right(speak("s2")))
            .child(MessageBox::new(&self.busy).left(attach("a3")).right(speak("s3")))
            .child(MessageBox::new(&self.queue).left(attach("a5")).right(speak("s5")))
            .child(
                MessageBox::new(&self.large)
                    .large()
                    .left(attach("a4"))
                    .left(Button::chip("home-bot", "A project with a name that is far too long for one chip"))
                    .left(self.access("home-access", None, cx))
                    .right(Button::chip("home-model", "A model with a name that is far too long too"))
                    .right(speak("s4")),
            )
            .child(
                Field::area("Instructions", &self.about)
                    .detail("What the bot should know and how it should work"),
            )
            .into_any_element()
    }
}

fn ask(risk: bool, window: &mut Window, cx: &mut App) {
    if risk {
        let text = "Chief and its messages are gone for good. Files that it made stay in the project.";
        let dialog =
            Dialog::new("Delete Chief?", text, "Delete bot", |_, cx| Toast::new("Bot deleted").show(cx));
        dialog.risk().open(window, cx);
    } else {
        let text = "Two tasks are running. They stop when the service restarts.";
        Dialog::new("Restart the service?", text, "Restart", |_, _| {}).no("Not now").open(window, cx);
    }
}

fn undo(cx: &mut App) {
    Toast::new("Study archived").action("Undo", |_, cx| Toast::new("Study is back").show(cx)).show(cx);
}

fn line() -> gpui_kit::Div {
    div().flex().items_center().gap(px(10.))
}

fn column() -> gpui_kit::Div {
    div().flex().flex_col().gap(px(10.))
}

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.sidebar(cx);
        let content = if self.boxes { self.message_boxes(cx) } else { self.controls(cx) };
        let theme = theme(cx);
        let title =
            div().text_size(px(24.)).line_height(px(32.)).font_weight(FontWeight::MEDIUM).child("Controls");
        let mono = div().font_family(theme.mono.clone()).text_size(px(12.5)).text_color(theme.muted);
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div().id("page").size_full().overflow_y_scroll().px(px(24.)).pt(px(34.)).child(
                    column()
                        .w(px(660.))
                        .mx_auto()
                        .gap(px(18.))
                        .child(title)
                        .child(content)
                        .child(mono.child("cargo run --example controls")),
                ),
            )
            .child(DragStrip);
        div()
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

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        let has = |word: &str| words.iter().any(|other| other == word);
        let chosen = companion_theme::ready().iter().find(|(name, _)| has(name)).map(|(_, css)| *css);
        let chosen = chosen.map_or_else(Theme::default, |css| companion_theme::parse(css).theme);
        let dark = has("dark");
        set_theme(&chosen, dark, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let boxes = has("boxes");
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Controls".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1040.), px(680.)),
                cx,
            ))),
            window_min_size: Some(size(px(960.), px(600.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            platform::follow_windows(window, cx);
            platform::paint_frame(window, dark, theme(cx).border);
            let controls = cx.new(|cx| Controls::new(boxes, window, cx));
            if boxes {
                controls.read(cx).long.focus_handle(cx).focus(window, cx);
            }
            controls
        })
        .detach();
    });
}
