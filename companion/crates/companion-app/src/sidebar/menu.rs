//! What can be done with a row: one menu, for the right click, the button and the keyboard.

use std::{cell::Cell, rc::Rc};

use companion_state::Target;
use gpui_kit::{AnyElement, Bounds, ClipboardItem, Context, Entity, Pixels, Window, point, px};

use super::{Sidebar, lines::Spot};
use crate::{
    app::App,
    ui::{Button, Dialog, Icon, MenuItem, Popup, Toast},
};

/// A question stays easy to read, however long the name is.
fn short(name: &str) -> String {
    const MOST: usize = 60;
    if name.chars().count() <= MOST {
        return name.into();
    }
    let cut: String = name.chars().take(MOST - 1).collect();
    format!("{}…", cut.trim_end())
}

type Act = fn(&mut Sidebar, &Target, &mut Window, &mut Context<Sidebar>);

impl Sidebar {
    /// The three dots, in the row under the pointer.
    pub(super) fn more(&self, target: &Target, open: bool, cx: &mut Context<Self>) -> Button {
        let target = target.clone();
        Button::icon("more", Icon::More, "More").small().in_row().opens(open).on_click(cx.listener(
            move |this, _, window, cx| {
                let row = this.bounds_of(&target);
                let dots = Bounds::from_corners(point(row.right() - px(44.), row.top()), row.bottom_right());
                this.open_menu(&target, dots, window, cx);
            },
        ))
    }

    pub(super) fn open_menu(
        &mut self,
        target: &Target,
        beside: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.at = Some(Spot::Row(target.clone()));
        self.menu_of = Some(target.clone());
        Popup::toggle(&self.menu, beside, window, cx);
    }

    pub(super) fn draw_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.menu_of.as_ref().and_then(|target| self.lines.row(target)).cloned();
        let this = cx.entity();
        let items = move |_: &mut Window, _: &mut gpui_kit::App| {
            let Some(row) = row else { return vec![] };
            let item = |name: &'static str, act: Act| {
                let (this, target) = (this.clone(), row.target.clone());
                MenuItem::new(name, move |window, cx| {
                    this.update(cx, |this, cx| act(this, &target, window, cx));
                })
            };
            let pin = if row.pinned { "Unpin" } else { "Pin" };
            let remove = if matches!(row.target, Target::Bot(_)) { "Archive" } else { "Delete" };
            vec![item(pin, Self::pin), item("Rename", Self::start_rename), item(remove, Self::ask_to_remove)]
        };
        Popup::draw(&self.menu, px(180.), items, window, cx)
    }

    fn pin(&mut self, target: &Target, _: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.lines.row(target) else { return };
        let pinned = !row.pinned;
        // The row does not move yet while the pointer is over the list.
        let said =
            format!("{} is {}.", short(&row.name), if pinned { "pinned" } else { "not pinned any more" });
        let done = self.app.update(cx, |app, cx| app.pin(target, pinned, cx));
        Toast::after(done, said, cx);
    }

    /// Archives a bot or deletes a task, after a yes.
    pub(super) fn ask_to_remove(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.lines.row(target) else { return };
        let name = short(&row.name);
        let dialog = match target {
            Target::Bot(id) => archive(&self.app, id, &name, cx),
            Target::Task(id) => delete(&self.app, id, &name, cx),
        };
        dialog.open(window, cx);
    }
}

fn archive(app: &Entity<App>, id: &str, name: &str, cx: &gpui_kit::App) -> Dialog {
    let bot = app.read(cx).store().bot(id);
    let stops = if bot.is_some_and(|bot| bot.running) { "It stops what it is doing now. " } else { "" };
    // A bot that may not use a computer any more can still have one.
    let computer = if bot.is_some_and(|bot| bot.config.computer) {
        "Its own computer is deleted for good, with everything on it."
    } else {
        "If it has had a computer of its own, that is deleted for good."
    };
    let text = format!("{stops}Its conversation and memory are kept. {computer}");
    let (app, id, said) = (app.clone(), id.to_owned(), format!("{name} is archived."));
    Dialog::new(format!("Archive {name}?"), text, "Archive bot", move |_, cx| {
        let done = app.update(cx, |app, cx| app.archive_bot(id.clone(), cx));
        Toast::after(done, said.clone(), cx);
    })
    .risk()
}

/// The task is gone, so this is the last time that its folder is named: it stays until it is closed.
fn still_there(folder: String) -> Dialog {
    // A long path goes on to the next line after a backslash, not in the middle of a name.
    let shown = folder.replace('\\', "\\\u{200b}");
    let text = format!(
        "The code task is deleted. Close the programs that use this folder, then delete it yourself:\n{shown}"
    );
    Dialog::new("Part of its worktree is still there", text, "Copy path", move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(folder.clone()));
    })
    .no("Close")
}

fn delete(app: &Entity<App>, id: &str, name: &str, cx: &gpui_kit::App) -> Dialog {
    let state = app.read(cx);
    let runs = state.store().task(id).is_some_and(|task| task.live);
    let stops = if runs { "It is stopped first. " } else { "" };
    let text = format!("{stops}Its conversation and attachments are deleted for good.");
    let offer = state.has_own_worktree(id);
    let worktree = Rc::new(Cell::new(false));
    let (app, id, also) = (app.clone(), id.to_owned(), worktree.clone());
    let dialog = Dialog::new(format!("Delete {name}?"), text, "Delete code task", move |window, cx| {
        if also.get() {
            // Many files take a while.
            Toast::new("Deleting the code task and its worktree…").show(cx);
        }
        let done = app.update(cx, |app, cx| app.delete_task(id.clone(), also.get(), cx));
        window
            .spawn(cx, async move |cx| {
                let _ = match done.await {
                    Ok(None) => Ok(()),
                    Ok(Some(folder)) => cx.update(|window, cx| still_there(folder).open(window, cx)),
                    Err(problem) => cx.update(|_, cx| Toast::problem(problem).show(cx)),
                };
            })
            .detach();
    })
    .risk();
    if !offer {
        return dialog;
    }
    let detail = "Changes that were not committed are lost. The branch stays.";
    dialog.extra("Also delete its worktree", detail, worktree)
}
