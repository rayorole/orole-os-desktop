//! The controls with the pointer and the keyboard.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use companion_app::ui::{
    self, Button, Choice, Dialog, Draft, DraftEvent, Menu, MenuItem, MessageBox, Row, Switch, Toast,
};
use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, Focusable, Hsla, InteractiveElement, IntoElement, Modifiers,
    ParentElement, Pixels, Point, Render, Role, Styled, TestAppContext, VisualTestContext, Window, base,
    base::TestSupportExt,
    canvas, div, point, px,
    test::{TestQueryExt, TestWindowExt},
};

type Log = Rc<RefCell<Vec<String>>>;
type Draw = Box<dyn Fn(&Log, &mut Window, &mut App) -> gpui_kit::AnyElement>;

struct Page {
    log: Log,
    draw: Draw,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().child((self.draw)(&self.log, window, cx)).child(ui::layers(window, cx))
    }
}

/// Shows what `draw` gives. It writes what happens in the log.
fn show<E: IntoElement>(
    cx: &mut TestAppContext,
    draw: impl Fn(&Log, &mut Window, &mut App) -> E + 'static,
) -> (Log, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        ui::init(cx);
    });
    let log = Log::default();
    let page = Page {
        log: log.clone(),
        draw: Box::new(move |log, window, cx| draw(log, window, cx).into_any_element()),
    };
    let (_, cx) = cx.add_window_view(|window, cx| {
        let page = cx.new(|_| page);
        base::Root::new(page, window, cx)
    });
    cx.update(|window, cx| window.render_frame(cx));
    (log, cx)
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.press(key, cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
}

fn click(cx: &mut VisualTestContext, name: &str) {
    let at = cx.update(|window, _| window.find_by_label(name).bounds().center());
    cx.simulate_click(at, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
}

fn focused(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.find_by_label(name).focused() == Some(true))
}

fn there(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.try_find_by_label(name).is_some())
}

fn take(log: &Log) -> Vec<String> {
    log.take()
}

fn note(log: &Log, text: impl Into<String>) {
    log.borrow_mut().push(text.into());
}

#[gpui_kit::test]
fn a_button_works_with_the_keyboard_unless_it_is_off(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let (save, gone) = (log.clone(), log.clone());
        div()
            .child(Button::main("gone", "Delete").disabled(true).on_click(move |_, _, _| note(&gone, "gone")))
            .child(Button::main("save", "Save").on_click(move |_, _, _| note(&save, "save")))
    });
    click(cx, "Delete");
    assert!(take(&log).is_empty());
    assert!(cx.update(|window, _| window.find("gone").disabled() == Some(true)));
    press(cx, "tab");
    assert!(focused(cx, "Save"), "what is off is skipped");
    press(cx, "enter");
    press(cx, "space");
    click(cx, "Save");
    assert_eq!(take(&log), ["save", "save", "save"]);
}

fn fruit(log: &Log) -> Vec<MenuItem> {
    ["Apple", "Banana", "Blueberry", "Cherry"]
        .into_iter()
        .map(|name| {
            let log = log.clone();
            let item = MenuItem::new(name, move |_, _| note(&log, name));
            if name == "Banana" { item.disabled("Sold out") } else { item.checked(name == "Apple") }
        })
        .collect()
}

#[gpui_kit::test]
fn a_menu_works_with_the_keyboard(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log))
    });
    press(cx, "tab");
    press(cx, "enter");
    cx.update(|window, _| {
        let items = window.find_all_by_role(Role::MenuItemRadio);
        let checked: Vec<_> = items.iter().map(|item| item.checked()).collect();
        assert_eq!(checked, [Some(true), Some(false), Some(false)], "a screen reader hears the choice");
    });
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(take(&log), ["Blueberry"], "the one that is off is skipped");
    assert!(!there(cx, "Cherry") && focused(cx, "Fruit"), "closed, with the focus back on the button");

    press(cx, "enter");
    press(cx, "c");
    press(cx, "space");
    assert_eq!(take(&log), ["Cherry"], "a letter finds a name");

    press(cx, "enter");
    press(cx, "down");
    press(cx, "escape");
    assert!(take(&log).is_empty() && !there(cx, "Cherry") && focused(cx, "Fruit"));
}

#[gpui_kit::test]
fn a_menu_closes_with_its_button_and_beside_it(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        div().child(Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log)))
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click(cx, "Fruit");
    assert!(there(cx, "Cherry"));
    let button = cx.update(|window, _| window.find("open").bounds().center());
    cx.simulate_mouse_down(button, gpui_kit::MouseButton::Left, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    cx.simulate_mouse_up(button, gpui_kit::MouseButton::Left, Default::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!there(cx, "Cherry"), "the second click closes it, also a slow one");
    click(cx, "Fruit");
    click(cx, "Banana");
    assert!(take(&log).is_empty() && there(cx, "Cherry"), "what is off does nothing");
    cx.simulate_click(gpui_kit::point(px(700.), px(500.)), Default::default());
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!there(cx, "Cherry"));
    click(cx, "Fruit");
    click(cx, "Apple");
    assert_eq!(take(&log), ["Apple"]);
}

#[gpui_kit::test]
fn a_menu_whose_button_was_pressed_and_left_still_closes(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        div().child(Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log)))
    });
    let held = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        click(cx, "Fruit");
        let button = cx.update(|window, _| window.find("open").bounds().center());
        cx.simulate_mouse_down(button, gpui_kit::MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.simulate_mouse_up(point(px(500.), px(500.)), gpui_kit::MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
        assert!(there(cx, "Cherry"));
    };
    held(cx);
    press(cx, "escape");
    assert!(!there(cx, "Cherry") && focused(cx, "Fruit"), "Escape closes it");
    held(cx);
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!there(cx, "Cherry"), "so does another window");
    assert!(take(&log).is_empty());
}

#[gpui_kit::test]
fn a_menu_opens_inside_the_window(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        let menu = Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log));
        div().absolute().right_0().bottom_0().child(menu)
    });
    click(cx, "Fruit");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let (menu, button) = (window.find_all_by_role(Role::Menu)[0].bounds(), window.find("open").bounds());
        let all = gpui_kit::Bounds { origin: Default::default(), size: window.viewport_size() };
        assert!(all.contains(&menu.origin) && all.contains(&menu.bottom_right()), "{menu:?} in {all:?}");
        assert!(menu.bottom() <= button.top(), "above its button, not over it");
    });
}

/// Where the open menu and its button are.
fn menu_and_button(cx: &mut VisualTestContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, cx| {
        window.render_frame(cx);
        (window.find_all_by_role(Role::Menu)[0].bounds(), window.find("open").bounds())
    })
}

#[gpui_kit::test]
fn a_long_menu_scrolls_beside_its_button(cx: &mut TestAppContext) {
    for top in [300., 560.] {
        let (_, cx) = show(cx, move |_, _, _| {
            let items = |_: &mut Window, _: &mut App| {
                (1..=60)
                    .map(|n| MenuItem::new(format!("Item {n}"), |_, _| {}).checked(n == 50))
                    .collect::<Vec<_>>()
            };
            let menu = Menu::new("menu", Button::chip("open", "Many"), items);
            div().absolute().left(px(20.)).top(px(top)).child(menu)
        });
        cx.simulate_resize(gpui_kit::size(px(960.), px(700.)));
        cx.update(|window, cx| window.render_frame(cx));
        click(cx, "Many");
        let (menu, button) = menu_and_button(cx);
        assert!(menu.top() >= px(8.) && menu.bottom() <= px(692.), "{menu:?}");
        assert!(menu.bottom() <= button.top() || menu.top() >= button.bottom(), "{menu:?} over {button:?}");
        let chosen = cx.update(|window, _| window.find_by_label("Item 50").bounds());
        assert!(chosen.top() >= menu.top() && chosen.bottom() <= menu.bottom(), "what is chosen is in view");
    }
}

/// An open menu with `count` items, its button `top` px from the top of a window 700 px high.
fn items_at(count: usize, top: f32, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = show(cx, move |_, _, _| {
        let items = move |_: &mut Window, _: &mut App| {
            (1..=count).map(|n| MenuItem::new(format!("Item {n}"), |_, _| {})).collect::<Vec<_>>()
        };
        div().absolute().left(px(20.)).top(px(top)).child(Menu::new(
            "menu",
            Button::chip("open", "Many"),
            items,
        ))
    });
    cx.simulate_resize(gpui_kit::size(px(960.), px(700.)));
    cx.update(|window, cx| window.render_frame(cx));
    click(cx, "Many");
    cx
}

fn item(cx: &mut VisualTestContext, n: usize) -> Bounds<Pixels> {
    cx.update(|window, _| window.find_by_label(&format!("Item {n}")).bounds())
}

/// The quads of one colour in `area`, in pixels of the window.
fn painted(cx: &mut VisualTestContext, area: Bounds<Pixels>, color: Hsla) -> Vec<Bounds<Pixels>> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.painted_scene().quads.iter().filter(|quad| quad.background == color.into());
        let bounds = quads.map(|quad| quad.bounds.map(|side| px(side.as_f32() / scale)));
        let mut all: Vec<_> = bounds.filter(|bounds| area.contains(&bounds.center())).collect();
        // A round corner is drawn apart.
        all.dedup();
        all
    })
}

#[gpui_kit::test]
fn a_menu_opens_on_the_side_where_all_of_it_fits(cx: &mut TestAppContext) {
    // 8 items are 308 px high. The last two tops are just enough and just too little room below the button.
    for (top, below) in [(40., true), (500., false), (348., true), (349., false)] {
        let cx = items_at(8, top, cx);
        let (menu, button) = menu_and_button(cx);
        assert_eq!(button.size.height, px(30.), "the tops above count on it");
        assert_eq!(menu.size.height, px(308.), "all of it, with the button at {top}");
        assert!(menu.top() >= px(8.) && menu.bottom() <= px(692.), "{menu:?}");
        if below {
            assert_eq!(menu.top(), button.bottom() + px(6.));
        } else {
            assert_eq!(menu.bottom(), button.top() - px(6.));
        }
    }
}

#[gpui_kit::test]
fn a_menu_that_scrolls_shows_where_more_follows(cx: &mut TestAppContext) {
    let lines = |cx: &mut VisualTestContext| {
        let (menu, _) = menu_and_button(cx);
        let border = cx.update(|_, cx| ui::theme(cx).border);
        let lines = painted(cx, menu, border).into_iter().filter(|line| line.size.height == px(1.));
        lines.map(|line| line.top() < menu.center().y).collect::<Vec<_>>()
    };
    let thumbs = |cx: &mut VisualTestContext| {
        let (menu, _) = menu_and_button(cx);
        let color = cx.update(|_, cx| ui::theme(cx).input);
        painted(cx, menu, color)
    };
    let (above, below) = (true, false);

    let cx = items_at(60, 300., cx);
    assert_eq!(lines(cx), [below]);
    let (thumb, first) = (thumbs(cx), item(cx, 1));
    assert_eq!(thumb.len(), 1, "a bar shows how much there is");
    assert!(thumb[0].left() >= first.right(), "{thumb:?} over {first:?}");
    for _ in 0..30 {
        press(cx, "down");
    }
    assert_eq!(lines(cx), [above, below]);
    press(cx, "end");
    assert_eq!(lines(cx), [above]);
    press(cx, "home");
    assert_eq!(lines(cx), [below]);

    let cx = items_at(4, 300., cx);
    assert!(lines(cx).is_empty() && thumbs(cx).is_empty(), "all of it is in view");
}

#[gpui_kit::test]
fn the_marked_item_never_touches_the_edge_of_the_menu(cx: &mut TestAppContext) {
    let cx = items_at(60, 300., cx);
    let (menu, _) = menu_and_button(cx);
    // The border and 5 px, as at the sides.
    let free = menu.inset(px(6.));
    let check = |cx: &mut VisualTestContext, n: usize| {
        cx.update(|window, cx| window.render_frame(cx));
        let item = item(cx, n);
        assert!(item.top() >= free.top() && item.bottom() <= free.bottom(), "{n} at {item:?} in {free:?}");
        item
    };
    for n in 1..=20 {
        press(cx, "down");
        check(cx, n);
    }
    press(cx, "end");
    assert_eq!(check(cx, 60).bottom(), free.bottom());
    for n in (40..60).rev() {
        press(cx, "up");
        check(cx, n);
    }
    press(cx, "home");
    assert_eq!(check(cx, 1).top(), free.top());
}

#[gpui_kit::test]
fn a_menu_stays_with_its_button_when_the_window_changes(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        let menu = Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log));
        div().absolute().left(px(20.)).top_1_2().child(menu)
    });
    click(cx, "Fruit");
    cx.simulate_resize(gpui_kit::size(px(900.), px(500.)));
    cx.run_until_parked();
    let (menu, button) = menu_and_button(cx);
    assert_eq!(menu.top(), button.bottom() + px(6.));
}

#[gpui_kit::test]
fn the_lines_of_a_menu_are_evenly_spaced(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log))
    });
    click(cx, "Fruit");
    cx.update(|window, _| {
        let tops = ["Apple", "Banana", "Blueberry", "Cherry"].map(|name| window.find_by_label(name).bounds());
        assert!(tops.windows(2).all(|two| two[1].top() - two[0].top() == px(37.)), "{tops:?}");
    });
}

#[gpui_kit::test]
fn a_group_is_named_once_above_its_items(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |_, _, _| {
        Menu::new("menu", Button::chip("open", "Food"), |_, _| {
            [("Apple", "Fruit"), ("Pear", "Fruit"), ("Leek", "Vegetables")]
                .map(|(name, group)| MenuItem::new(name, |_, _| {}).group(group))
                .into()
        })
    });
    click(cx, "Food");
    cx.update(|window, _| {
        assert_eq!(window.find_all_by_label("Fruit").len(), 1);
        let tops = ["Fruit", "Apple", "Pear", "Vegetables", "Leek"]
            .map(|name| f32::from(window.find_by_label(name).bounds().top()));
        assert!(tops.is_sorted(), "{tops:?}");
        assert_eq!(window.find_by_label("Pear").description(), Some("Fruit"), "also heard with each item");
    });
}

type Names = Rc<RefCell<Vec<&'static str>>>;

/// An open menu whose names can change.
fn changing(cx: &mut TestAppContext) -> (Log, Names, &mut VisualTestContext) {
    let names = Rc::new(RefCell::new(vec!["Ada", "Bo", "Cy", "Di"]));
    let shown = names.clone();
    let (log, cx) = show(cx, move |log, _, _| {
        let (log, shown) = (log.clone(), shown.clone());
        Menu::new("menu", Button::chip("open", "Bots"), move |_, _| {
            let item = |name: &&'static str| {
                let (name, log) = (*name, log.clone());
                MenuItem::new(name, move |_, _| note(&log, name))
            };
            shown.borrow().iter().map(item).collect()
        })
    });
    press(cx, "tab");
    press(cx, "enter");
    (log, names, cx)
}

#[gpui_kit::test]
fn a_menu_that_gets_shorter_has_no_place_past_its_end(cx: &mut TestAppContext) {
    let (log, names, cx) = changing(cx);
    press(cx, "end");
    names.borrow_mut().truncate(2);
    cx.update(|window, _| window.refresh());
    press(cx, "enter");
    assert!(take(&log).is_empty() && there(cx, "Ada"), "what was marked is gone, so nothing is chosen");
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(take(&log), ["Ada"], "the keys start again at the top");
}

#[gpui_kit::test]
fn the_marked_item_stays_marked_when_the_order_changes(cx: &mut TestAppContext) {
    let (log, names, cx) = changing(cx);
    press(cx, "down");
    names.borrow_mut().rotate_right(1);
    cx.update(|window, _| window.refresh());
    press(cx, "enter");
    assert_eq!(take(&log), ["Ada"]);
}

#[gpui_kit::test]
fn a_question_closes_an_open_menu(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        div().child(Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log)))
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click(cx, "Fruit");
    let asking = log.clone();
    cx.update(|window, cx| ask(&asking, window, cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!there(cx, "Cherry") && focused(cx, "Cancel"));
    let text =
        cx.update(|window, _| window.find("dialog").bounds().origin) + gpui_kit::point(px(30.), px(50.));
    cx.simulate_click(text, Default::default());
    press(cx, "escape");
    assert!(!there(cx, "Cancel"), "the focus stayed inside the question");
    cx.update(|window, cx| window.render_frame(cx));
    assert!(focused(cx, "Fruit"), "and goes back to the menu's button");
}

#[gpui_kit::test]
fn a_menu_closes_when_another_window_comes_in_front(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        div().child(Menu::new("menu", Button::chip("open", "Fruit"), move |_, _| fruit(&log)))
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click(cx, "Fruit");
    assert!(there(cx, "Cherry"));
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!there(cx, "Cherry") && focused(cx, "Fruit"));
    assert!(take(&log).is_empty());
}

#[gpui_kit::test]
fn a_long_name_in_a_chip_leaves_room_for_the_rest(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |log, _, _| {
        let (bots, access) = (log.clone(), log.clone());
        let line = |width: f32, id: &'static str| {
            let (bots, access) = (bots.clone(), access.clone());
            div()
                .id(id)
                .flex()
                .w(px(width))
                .child(Menu::new("bots", Button::chip("long", "name ".repeat(40)), move |_, _| fruit(&bots)))
                .child(Menu::new("access", Button::chip("short", "Ask first"), move |_, _| fruit(&access)))
                .child(Button::round("send", ui::Icon::Send, "Send"))
        };
        div().child(line(640., "wide")).child(line(300., "narrow"))
    });
    cx.update(|window, _| {
        for (line, room) in [("wide", px(640.)), ("narrow", px(300.))] {
            let line = window.within(line);
            let (long, short, send) =
                (line.find("long").bounds(), line.find("short").bounds(), line.find("send").bounds());
            assert!(long.size.width <= px(240.), "{long:?}");
            assert!(long.right() <= short.left() && short.right() <= send.left(), "{long:?} {short:?}");
            assert!(send.right() <= room && send.size.width == px(32.), "{send:?}");
        }
        let short = window.find_all_by_label("Ask first");
        assert_eq!(short[0].bounds().size, short[1].bounds().size, "a short name is not cut for a long one");
    });
}

#[gpui_kit::test]
fn a_choice_is_one_stop_and_moves_with_the_arrows(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let change = log.clone();
        let next = Choice::new("look", "Look", ["Windows", "Light", "Dark"], 2)
            .on_change(move |to, _, _| note(&change, to.to_string()));
        div().child(next).child(Button::plain("after", "After"))
    });
    press(cx, "tab");
    for key in ["left", "right", "home", "end"] {
        press(cx, key);
    }
    click(cx, "Light");
    click(cx, "Dark");
    assert_eq!(take(&log), ["1", "0", "0", "2", "1"], "a click on what is chosen changes nothing");
    cx.update(|window, _| {
        // On Windows a screen reader is told `checked`; `selected` is for other systems.
        let state = |name| (window.find_by_label(name).checked(), window.find_by_label(name).selected());
        assert_eq!(state("Dark"), (Some(true), Some(true)));
        assert_eq!(state("Light"), (Some(false), Some(false)));
    });
    press(cx, "tab");
    assert!(focused(cx, "After"));
}

#[gpui_kit::test]
fn a_switch_turns_with_a_click_and_with_space(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let (on, off) = (log.clone(), log.clone());
        div()
            .child(
                Switch::new("on", "Sound", true).on_change(move |to, _, _| note(&on, format!("sound {to}"))),
            )
            .child(
                Switch::new("off", "Light", false)
                    .on_change(move |to, _, _| note(&off, format!("light {to}")))
                    .disabled("Not on this PC"),
            )
    });
    click(cx, "Sound");
    click(cx, "Light");
    press(cx, "space");
    assert_eq!(take(&log), ["sound false", "sound false"]);
}

#[gpui_kit::test]
fn a_long_name_leaves_room_for_the_mark(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |_, _, _| {
        let mark = div().id("mark").test_support().size(px(16.));
        div().w(px(224.)).child(Row::new("row", "name ".repeat(40)).lead(div()).trail(mark))
    });
    cx.update(|window, _| {
        let (row, mark) = (window.find("row").bounds(), window.find("mark").bounds());
        assert_eq!((mark.size.width, mark.right()), (px(16.), row.right() - px(8.)));
        assert_eq!(row.size.width, px(224.));
    });
}

/// Draws nothing. It tells the colour that text has there, for every frame.
fn probe(tell: impl Fn(Hsla) + 'static) -> impl IntoElement {
    canvas(move |_, window, _| tell(window.text_style().color), |_, _, _, _| {}).size(px(1.))
}

fn point_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    // A pointer is on a whole pixel.
    let at = at.map(|at| at.floor());
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
}

#[gpui_kit::test]
fn a_row_that_was_left_is_quiet_again(cx: &mut TestAppContext) {
    let (frames, chosen) = (Rc::new(RefCell::new(vec![])), Rc::new(Cell::new("")));
    let (drawn, on) = (frames.clone(), chosen.clone());
    let (_, cx) = show(cx, move |_, _, _| {
        let row = |name: &'static str| {
            let choose = on.clone();
            Row::new(name, name).selected(on.get() == name).on_click(move |_, window, _| {
                choose.set(name);
                window.refresh();
            })
        };
        let (now, drawn) = (on.get(), drawn.clone());
        let probe = probe(move |color| drawn.borrow_mut().push((now, color)));
        div().w(px(224.)).child(row("Apps").trail(probe)).child(row("Settings"))
    });
    let (quiet, full) = cx.update(|_, cx| (ui::theme(cx).muted, ui::theme(cx).foreground));
    for (name, color) in [("Apps", full), ("Settings", quiet)] {
        let at = cx.update(|window, _| window.find_by_label(name).bounds().center());
        point_at(cx, at);
        click(cx, name);
        // The first frame is often the last one for a long time.
        let frames: Vec<_> = frames.take().into_iter().filter(|(now, _)| *now == name).collect();
        assert!(!frames.is_empty() && frames.iter().all(|(_, drawn)| *drawn == color), "{name}: {frames:?}");
    }
}

#[gpui_kit::test]
fn a_button_that_was_off_is_quiet_again(cx: &mut TestAppContext) {
    let (color, off) = (Rc::new(Cell::new(Hsla::default())), Rc::new(Cell::new(false)));
    let (drawn, now) = (color.clone(), off.clone());
    let (_, cx) = show(cx, move |_, _, _| {
        let drawn = drawn.clone();
        div().child(Button::chip("chip", "Website").lead(probe(move |c| drawn.set(c))).disabled(now.get()))
    });
    let at = cx.update(|window, _| window.find("chip").bounds().center());
    point_at(cx, at);
    let (quiet, full) = cx.update(|_, cx| (ui::theme(cx).muted, ui::theme(cx).foreground));
    assert_eq!(color.get(), full);
    for to in [true, false] {
        off.set(to);
        cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
        });
        assert_eq!(color.get(), quiet, "off: {to}");
        point_at(cx, point(px(700.), px(500.)));
    }
}

/// Rests the pointer at `at` and gives the place of the hint.
fn hint_at(cx: &mut VisualTestContext, at: Point<Pixels>) -> Option<Bounds<Pixels>> {
    point_at(cx, at);
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_role(Role::Tooltip).first().map(|hint| hint.bounds())
    })
}

#[gpui_kit::test]
fn a_hint_never_covers_its_button(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |_, _, _| {
        let button = |id: &'static str| Button::icon(id, ui::Icon::Search, "Search");
        div()
            .size_full()
            .child(div().absolute().top(px(40.)).left(px(100.)).child(button("middle")))
            .child(div().absolute().top(px(40.)).right_0().child(button("right")))
            .child(div().absolute().bottom_0().left_0().child(button("low")))
    });
    for id in ["middle", "right", "low"] {
        let (button, all) = cx.update(|window, _| (window.find(id).bounds(), window.viewport_size()));
        let hint = hint_at(cx, button.center()).expect(id);
        assert!(hint.left() >= px(0.) && hint.right() <= all.width, "{id}: {hint:?}");
        assert!(hint.size.height < px(40.), "on one line");
        if id == "low" {
            assert_eq!(hint.bottom(), button.top() - px(6.));
        } else {
            assert_eq!(hint.top(), button.bottom() + px(6.));
        }
    }
}

#[gpui_kit::test]
fn the_hint_of_a_long_name_stands_beside_the_list(cx: &mut TestAppContext) {
    let (_, cx) = show(cx, |_, _, _| {
        let more = Button::icon("more", ui::Icon::More, "More").small().in_row();
        div()
            .w(px(240.))
            .p(px(8.))
            .child(Row::new("row", "name ".repeat(40)).lead(div()).trail(more))
            .child(Row::new("short", "Chief"))
    });
    let (row, short, more) =
        cx.update(|window, _| ["row", "short", "more"].map(|id| window.find(id).bounds()).into());
    let hint = hint_at(cx, row.center()).expect("it is cut");
    assert!(hint.left() > px(240.), "{hint:?}");
    assert_eq!(hint.top(), row.top());
    assert_eq!(hint.size.height, px(3. * 18. + 12.), "three lines at most");
    point_at(cx, more.center());
    let left = cx.update(|window, _| window.find_all_by_role(Role::Tooltip).len());
    assert_eq!(left, 0, "gone as soon as the pointer is at the dots");
    assert_eq!(hint_at(cx, short.center()), None, "this one is there in full");
}

fn ask(log: &Log, window: &mut Window, cx: &mut App) {
    let log = log.clone();
    Dialog::new("Delete Chief?", "It is gone for good.", "Delete bot", move |_, _| note(&log, "deleted"))
        .risk()
        .open(window, cx);
}

#[gpui_kit::test]
fn a_dialog_keeps_the_focus_and_says_no_by_default(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |log, _, _| {
        let log = log.clone();
        Button::plain("open", "Delete").on_click(move |_, window, cx| ask(&log, window, cx))
    });
    press(cx, "tab");
    press(cx, "enter");
    assert!(focused(cx, "Cancel"), "the safe answer comes first");
    press(cx, "tab");
    assert!(focused(cx, "Delete bot"));
    press(cx, "tab");
    assert!(focused(cx, "Cancel"), "Tab stays inside");
    press(cx, "shift-tab");
    assert!(focused(cx, "Delete bot"));
    press(cx, "escape");
    assert!(!there(cx, "Cancel") && focused(cx, "Delete"));
    assert!(take(&log).is_empty());

    press(cx, "enter");
    press(cx, "enter");
    assert!(take(&log).is_empty() && !there(cx, "Cancel"), "Enter twice is still no");

    press(cx, "enter");
    let text =
        cx.update(|window, _| window.find("dialog").bounds().origin) + gpui_kit::point(px(30.), px(50.));
    cx.simulate_click(text, Default::default());
    press(cx, "escape");
    assert!(!there(cx, "Cancel"), "Escape also works after a click on the text");

    press(cx, "enter");
    cx.simulate_click(gpui_kit::point(px(5.), px(300.)), Default::default());
    cx.update(|window, cx| window.render_frame(cx));
    assert!(take(&log).is_empty() && !there(cx, "Cancel"), "a click beside it is no");

    press(cx, "enter");
    press(cx, "tab");
    press(cx, "enter");
    assert_eq!(take(&log), ["deleted"]);
    assert!(!there(cx, "Cancel"));
}

#[gpui_kit::test]
fn a_toast_goes_away_and_can_take_back(cx: &mut TestAppContext) {
    let (log, cx) = show(cx, |_, _, _| div());
    let pass = |cx: &mut VisualTestContext, ms| {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    };
    cx.update(|_, cx| Toast::new("Copied").show(cx));
    pass(cx, 1000);
    assert!(there(cx, "Copied"));
    pass(cx, 2000);
    pass(cx, 500);
    assert!(!there(cx, "Copied"));

    let undone = log.clone();
    cx.update(|_, cx| Toast::new("Archived").action("Undo", move |_, _| note(&undone, "undone")).show(cx));
    pass(cx, 5000);
    assert!(there(cx, "Archived"), "longer, as there is something to do");
    click(cx, "Undo");
    pass(cx, 500);
    assert_eq!(take(&log), ["undone"]);
    assert!(!there(cx, "Archived"));
}

/// A message box with the focus in it.
fn message_box(cx: &mut TestAppContext) -> (Log, Entity<Draft>, &mut VisualTestContext) {
    let slot: Rc<RefCell<Option<Entity<Draft>>>> = Rc::default();
    let drawn = slot.clone();
    let (log, cx) = show(cx, move |_, _, _| div().children(drawn.borrow().as_ref().map(MessageBox::new)));
    let draft = cx.update(|window, cx| {
        let draft = cx.new(|cx| Draft::new("Message Chief", window, cx));
        let log = log.clone();
        cx.subscribe(&draft, move |_, event, _| match event {
            DraftEvent::Send(text) => note(&log, text.clone()),
            DraftEvent::Stop => note(&log, "(stop)"),
            DraftEvent::Changed => {}
        })
        .detach();
        draft.focus_handle(cx).focus(window, cx);
        draft
    });
    *slot.borrow_mut() = Some(draft.clone());
    cx.update(|window, cx| window.render_frame(cx));
    (log, draft, cx)
}

#[gpui_kit::test]
fn enter_sends_and_shift_enter_does_not(cx: &mut TestAppContext) {
    let (log, draft, cx) = message_box(cx);
    press(cx, "enter");
    assert!(take(&log).is_empty(), "nothing to send");
    cx.update(|window, cx| window.input("One", cx));
    press(cx, "shift-enter");
    cx.update(|window, cx| window.input("two", cx));
    assert!(take(&log).is_empty());
    press(cx, "enter");
    press(cx, "ctrl-enter");
    assert_eq!(take(&log), ["One\ntwo", "One\ntwo"]);
    assert_eq!(draft.read_with(cx, |draft, cx| draft.text(cx)), "One\ntwo", "kept until it was sent");

    draft.update(cx, |draft, cx| draft.set_sending(true, cx));
    press(cx, "enter");
    click(cx, "Send");
    assert!(take(&log).is_empty(), "the same text does not go twice");
    draft.update(cx, |draft, cx| draft.set_sending(false, cx));
    cx.update(|window, cx| window.render_frame(cx));
    click(cx, "Send");
    assert_eq!(take(&log).len(), 1);
}

#[gpui_kit::test]
fn stop_is_there_while_it_runs_and_send_joins_it_with_text(cx: &mut TestAppContext) {
    let (log, draft, cx) = message_box(cx);
    draft.update(cx, |draft, cx| draft.set_running(true, cx));
    cx.update(|window, cx| window.render_frame(cx));
    click(cx, "Stop");
    assert_eq!(take(&log), ["(stop)"]);
    cx.update(|window, cx| {
        draft.focus_handle(cx).focus(window, cx);
        window.input("And this", cx);
        window.render_frame(cx);
    });
    click(cx, "Send");
    click(cx, "Stop");
    assert_eq!(take(&log), ["And this", "(stop)"], "with text there are both");
    cx.update(|window, _| {
        let (stop, send) = (window.find_by_label("Stop").bounds(), window.find_by_label("Send").bounds());
        assert!(stop.right() <= send.left());
    });
    draft.update(cx, |draft, cx| draft.set_running(false, cx));
    cx.update(|window, cx| window.render_frame(cx));
    assert!(there(cx, "Send") && !there(cx, "Stop"));
}

#[gpui_kit::test]
fn long_names_under_the_text_leave_room_for_send(cx: &mut TestAppContext) {
    let draft: Rc<RefCell<Option<Entity<Draft>>>> = Rc::default();
    let drawn = draft.clone();
    let (_, cx) = show(cx, move |_, _, _| {
        let chip = |id, name: &str| Button::chip(id, name.repeat(10));
        div().w(px(460.)).children(drawn.borrow().as_ref().map(|draft| {
            let menu = Menu::new("menu", chip("project", "project "), |_, _| vec![]);
            let access = Button::chip("access", "Ask first");
            MessageBox::new(draft).large().left(menu).left(access).right(chip("model", "model "))
        }))
    });
    *draft.borrow_mut() = Some(cx.update(|window, cx| cx.new(|cx| Draft::new("Message", window, cx))));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let at = ["project", "access", "model", "send"].map(|id| window.find(id).bounds());
        assert!(at.windows(2).all(|two| two[0].right() <= two[1].left()), "{at:?}");
        assert!(at[3].right() <= px(452.) && at[3].size.width == px(32.), "{at:?}");
    });
}

#[gpui_kit::test]
fn the_box_grows_with_its_text(cx: &mut TestAppContext) {
    let (_, draft, cx) = message_box(cx);
    let height = |cx: &mut VisualTestContext, text: String| {
        cx.update(|window, cx| {
            draft.update(cx, |draft, cx| draft.set_text(text, window, cx));
            window.render_frame(cx);
            window.render_frame(cx);
            window.find_all_by_role(Role::MultilineTextInput)[0].bounds().size.height
        })
    };
    let one = height(cx, "a".into());
    let three = height(cx, "a\nb\nc".into());
    let many = height(cx, "a\n".repeat(30));
    assert_eq!(three - one, px(40.));
    assert_eq!(many - one, px(140.), "eight lines at most");
}

struct Field(Entity<gpui_kit::component::input::InputState>);

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(gpui_kit::component::input::Input::new(&self.0))
    }
}

/// As on Windows, the caret stops blinking a while after the last key, so a still window draws nothing.
#[gpui_kit::test]
fn the_caret_rests_a_while_after_the_last_key(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        ui::set_theme(&companion_theme::Theme::default(), true, cx);
    });
    let (field, cx) = cx.add_window_view(|window, cx| {
        Field(cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx)))
    });
    let input = field.read_with(cx, |field, _| field.0.clone());
    cx.update(|window, cx| {
        window.activate_window();
        input.focus_handle(cx).focus(window, cx);
    });
    let draws = Rc::new(Cell::new(0));
    let count = draws.clone();
    let _seen = cx.update(|_, cx| cx.observe(&input, move |_, _| count.set(count.get() + 1)));
    cx.update(|window, cx| window.input("Half a thought", cx));
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert!(draws.get() > 1, "it blinks just after typing");
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    let settled = draws.get();
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(draws.get(), settled, "it still blinks long after the last key");
}
