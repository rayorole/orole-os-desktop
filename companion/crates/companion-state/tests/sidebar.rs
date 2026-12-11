//! The rules of the sidebar (design 7.1).

mod common;

use common::*;
use companion_protocol::{
    DaemonEvent,
    agents::{ReviewState, Session, Status},
    chat::{Bot, BotAction, BotConfig, MessageStatus, Role, RunState},
    policy::PendingItems,
    projects::Project,
};
use companion_state::{Changes, HeldOrder, Mark, Snapshot, Store, Target};

fn pinned(mut bot: Bot) -> Bot {
    bot.config = BotConfig { pinned: true, ..BotConfig::default() };
    bot
}

fn asks(actors: &[&str]) -> DaemonEvent {
    DaemonEvent::PolicyPending(PendingItems { items: actors.iter().map(|a| pending(a, a)).collect() })
}

#[test]
fn bots_are_pinned_first_then_by_last_activity() {
    let mut store = store(
        vec![
            answered("old", ms(3, 0)),
            pinned(answered("pin", ms(2, 0))),
            answered("recent", ms(9, 0)),
            Bot { created_at: ms(5, 0), ..bot("unused") },
        ],
        vec![],
    );
    assert_eq!(ids(&sidebar(&store).bots), ["pin", "recent", "unused", "old"]);
    assert!(sidebar(&store).bots[0].pinned);

    store.apply(said(message("old", 1, Role::User, "hello")), now());
    assert_eq!(ids(&sidebar(&store).bots), ["pin", "old", "recent", "unused"]);
}

#[test]
fn saving_a_bot_is_not_activity() {
    let store = store(vec![answered("a", ms(9, 0)), Bot { updated_at: now(), ..bot("b") }], vec![]);
    assert_eq!(ids(&sidebar(&store).bots), ["a", "b"]);
}

#[test]
fn tasks_are_grouped_under_their_project() {
    let of = |id: &str, project_id: &str, project: &str, day| Session {
        project_id: project_id.into(),
        project: project.into(),
        ..task(id, Status::Done, time(day, 0))
    };
    let mut store = Store::default();
    let tasks = vec![
        of("new", "web", "C:/code/web", 18),
        of("before-ids", "", "c:/CODE/web/", 15),
        of("api", "api", "C:/code/api", 19),
        of("folder", "", "D:/else/tools", 10),
        Session { machine: "box".into(), ..of("remote", "", "/srv/web", 9) },
        of("removed-project", "gone", "D:/else/tools/", 11),
    ];
    let snapshot = all(&store, vec![], tasks, vec![project("web"), project("api"), project("empty")]);
    store.load(snapshot, now());

    let sidebar = sidebar(&store);
    let groups: Vec<_> = sidebar.projects.iter().map(|g| (g.name.as_str(), ids(&g.rows))).collect();
    assert_eq!(
        groups,
        [
            ("api", vec!["api"]),
            ("web", vec!["new", "before-ids"]),
            ("tools", vec!["removed-project", "folder"]),
            ("web", vec!["remote"]),
        ]
    );
    assert_ne!(sidebar.projects[1].id, sidebar.projects[3].id);
}

#[test]
fn bots_and_tasks_never_share_a_section() {
    let mut started = task("t", Status::Working, time(19, 0));
    started.owner = "bot:b".into();
    let store = store(vec![bot("b")], vec![started]);
    let sidebar = sidebar(&store);
    assert!(sidebar.bots.iter().all(|row| matches!(row.target, Target::Bot(_))));
    assert!(sidebar.projects.iter().flat_map(|g| &g.rows).all(|row| matches!(row.target, Target::Task(_))));
    // The bot itself does nothing while its task runs.
    assert_eq!(mark(&store, &bot_target("b")), Mark::None);
}

#[test]
fn tasks_older_than_14_days_are_behind_show_older() {
    let seen = |id: &str, day| task(id, Status::Stopped, time(day, 0));
    let store = store(vec![], vec![seen("young", 6), seen("old", 5)]);
    let now = ms(20, 0);
    let recent = store.sidebar(now, false);
    assert_eq!(task_ids(&recent), ["young"]);
    assert!(recent.has_older);
    let all = store.sidebar(now, true);
    assert_eq!(task_ids(&all), ["young", "old"]);
    assert!(all.has_older);
    assert!(!store.sidebar(ms(7, 0), false).has_older);
}

#[test]
fn old_tasks_stay_while_they_are_not_looked_at_pinned_or_waiting() {
    let mut store = store(
        vec![],
        vec![
            task("unseen", Status::Done, time(3, 0)),
            Session { pinned: true, ..task("pin", Status::Stopped, time(2, 0)) },
            Session { pending: vec![permission("p")], ..task("waits", Status::NeedsYou, time(2, 0)) },
        ],
    );
    assert_eq!(task_ids(&sidebar(&store)), ["waits", "pin", "unseen"]);
    store.look(&task_target("unseen"), now());
    assert_eq!(task_ids(&sidebar(&store)), ["waits", "pin"]);
}

#[test]
fn an_old_task_can_be_kept_in_the_list() {
    let seen = |id: &str, day| task(id, Status::Stopped, time(day, 0));
    let store = store(vec![], vec![seen("young", 19), seen("open", 3)]);
    let open = |target: &Target| *target == task_target("open");
    let kept = store.sidebar_keeping(now(), false, open);
    assert_eq!(task_ids(&kept), ["young", "open"]);
    assert!(!kept.has_older, "there is nothing more to show");
    assert!(store.sidebar_keeping(now(), true, open).has_older, "they can be hidden again");

    let mut order = HeldOrder::default();
    order.arrange(kept);
    assert!(!order.keeps(&task_target("open")));
    order.hold(true);
    assert!(order.keeps(&task_target("open")) && !order.keeps(&task_target("other")));
}

#[test]
fn what_needs_the_owner_rises_in_its_own_section() {
    let mut store = store(
        vec![pinned(bot("pin")), answered("recent", ms(9, 0)), bot("quiet")],
        vec![
            task("newest", Status::Stopped, time(19, 0)),
            Session { pinned: true, ..task("pin", Status::Stopped, time(18, 0)) },
            task("older", Status::Stopped, time(17, 0)),
            Session {
                project: "C:/b".into(),
                project_id: String::new(),
                ..task("b", Status::Stopped, time(16, 0))
            },
            Session {
                project: "C:/b".into(),
                project_id: String::new(),
                ..task("b2", Status::Stopped, time(15, 0))
            },
        ],
    );
    assert_eq!(task_ids(&sidebar(&store)), ["pin", "newest", "older", "b", "b2"]);

    let changes = store.apply(asks(&["bot:quiet", "agent:b2"]), now());
    assert!(changes.contains(Changes::NEEDS | Changes::BOTS | Changes::TASKS));
    let risen = sidebar(&store);
    assert_eq!(ids(&risen.bots), ["quiet", "pin", "recent"]);
    assert_eq!(task_ids(&risen), ["b2", "b", "pin", "newest", "older"]);

    store.apply(asks(&[]), now());
    assert_eq!(ids(&sidebar(&store).bots), ["pin", "recent", "quiet"]);
}

#[test]
fn a_failed_task_is_marked_but_does_not_rise() {
    let store = store(
        vec![],
        vec![task("ok", Status::Stopped, time(19, 0)), task("bad", Status::Failed, time(18, 0))],
    );
    assert_eq!(task_ids(&sidebar(&store)), ["ok", "bad"]);
    assert_eq!(mark(&store, &task_target("bad")), Mark::Failed);
    assert!(store.needs().is_empty());
}

#[test]
fn working_tasks_do_not_swap_places() {
    let mut store = store(
        vec![],
        vec![task("a", Status::Working, time(19, 10)), task("b", Status::Working, time(19, 0))],
    );
    let moved = Session { updated_at: time(19, 50), ..task("b", Status::Working, time(19, 0)) };
    store.apply(updated(moved), now());
    assert_eq!(task_ids(&sidebar(&store)), ["a", "b"]);
}

#[test]
fn a_row_has_one_mark_and_the_highest_wins() {
    assert!(Mark::None < Mark::New && Mark::New < Mark::Working);
    assert!(Mark::Working < Mark::Failed && Mark::Failed < Mark::NeedsYou);

    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    assert_eq!(mark(&store, &b), Mark::None);
    store.apply(said(message("b", 1, Role::Assistant, "done")), now());
    assert_eq!(mark(&store, &b), Mark::New);
    store.apply(run("b", true), now());
    assert_eq!(mark(&store, &b), Mark::Working);
    let mut failed = message("b", 2, Role::Assistant, "");
    failed.status = MessageStatus::Error;
    store.apply(said(failed), now());
    assert_eq!(mark(&store, &b), Mark::Failed);
    store.apply(asks(&["bot:b"]), now());
    assert_eq!(mark(&store, &b), Mark::NeedsYou);

    store.apply(asks(&[]), now());
    store.apply(run("b", false), now());
    store.apply(said(message("b", 3, Role::User, "again")), now());
    store.look(&b, now());
    assert_eq!(mark(&store, &b), Mark::None);
}

#[test]
fn a_paused_queue_is_not_work() {
    let b = bot_target("b");
    // The daemon's list says `running` for a paused queue too.
    let mut store = store(vec![Bot { running: true, paused: true, ..bot("b") }], vec![]);
    assert_eq!(mark(&store, &b), Mark::None);
    assert!(store.bot("b").unwrap().paused);
    // The pause can also come while an answer is still being written.
    let mut writing = message("b", 1, Role::Assistant, "so far");
    writing.status = MessageStatus::Running;
    store.apply(said(writing), now());
    assert_eq!(mark(&store, &b), Mark::Working);
    store.apply(
        DaemonEvent::ChatRun(RunState { bot_id: "b".into(), paused: true, ..RunState::default() }),
        now(),
    );
    assert_eq!(mark(&store, &b), Mark::None);
}

#[test]
fn images_group_and_draft_bots_are_hidden() {
    let image = Session {
        group: "images".into(),
        pending: vec![permission("p")],
        ..task("image", Status::NeedsYou, time(19, 0))
    };
    let mut store = store(vec![bot("b")], vec![image]);
    let mut draft = message("draft:1", 1, Role::Assistant, "preview");
    draft.status = MessageStatus::Error;
    assert_eq!(store.apply(said(draft), now()), Changes::empty());
    assert_eq!(store.apply(run("draft:1", true), now()), Changes::empty());

    let sidebar = store.sidebar(now(), true);
    assert_eq!(ids(&sidebar.bots), ["b"]);
    assert!(sidebar.projects.is_empty() && !sidebar.has_older);
    assert!(store.needs().is_empty());
    assert!(companion_state::search(&store, "image").is_empty());
}

#[test]
fn discarded_work_is_behind_show_older() {
    let discarded =
        Session { review: ReviewState::Discarded, ..task("discarded", Status::Stopped, time(19, 0)) };
    let store = store(vec![], vec![discarded]);
    assert!(sidebar(&store).projects.is_empty() && sidebar(&store).has_older);
    assert_eq!(task_ids(&store.sidebar(now(), true)), ["discarded"]);
}

#[test]
fn a_name_is_one_line_whatever_is_in_it() {
    let name = "\u{202e}  Fix\r\n the\t\u{2028}upload\u{0} \u{2066}👩‍👩‍👧 مرحبا ";
    let long = "é".repeat(200);
    let mut untitled = task("untitled", Status::Stopped, time(17, 0));
    (untitled.title, untitled.task) = (" ".into(), "\n\nAdd a button\nthat works".into());
    let mut nothing = task("nothing", Status::Stopped, time(16, 0));
    nothing.title = "\u{202e}".into();
    let store = store(
        vec![Bot { name: name.into(), ..bot("b") }],
        vec![
            Session { title: name.into(), ..task("t", Status::Stopped, time(19, 0)) },
            Session { title: long.clone(), ..task("long", Status::Stopped, time(18, 0)) },
            untitled,
            nothing,
        ],
    );
    let sidebar = sidebar(&store);
    assert_eq!(sidebar.bots[0].name, "Fix the upload 👩‍👩‍👧 مرحبا");
    let names: Vec<_> = sidebar.projects[0].rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Fix the upload 👩‍👩‍👧 مرحبا", &long, "Add a button", "Code task"]);
}

#[test]
fn order_is_held_under_the_pointer() {
    let mut store = store(
        vec![answered("a", ms(9, 0)), answered("b", ms(8, 0)), answered("c", ms(7, 0))],
        vec![
            task("t1", Status::Stopped, time(19, 0)),
            task("t2", Status::Stopped, time(18, 0)),
            Session {
                project: "C:/z".into(),
                project_id: String::new(),
                ..task("z", Status::Stopped, time(17, 0))
            },
        ],
    );
    let mut order = HeldOrder::default();
    let shown = order.arrange(sidebar(&store));
    assert_eq!(shown, sidebar(&store));

    order.hold(true);
    store.apply(asks(&["bot:c", "agent:t2", "agent:z"]), now());
    let held = order.arrange(sidebar(&store));
    assert_eq!(ids(&held.bots), ["a", "b", "c"]);
    assert_eq!(task_ids(&held), ["t1", "t2", "z"]);
    // Only the place waits: the mark is there at once.
    assert_eq!(held.bots[2].mark, Mark::NeedsYou);

    // New rows come at the end of their section and stay there; removed ones go at once.
    store.apply(updated(task("t3", Status::Working, time(20, 0))), now());
    store.apply(
        updated(Session {
            project: "C:/y".into(),
            project_id: String::new(),
            ..task("y", Status::Working, time(20, 5))
        }),
        now(),
    );
    store.apply(changed("a", BotAction::Archived), now());
    store.apply(removed("t1"), now());
    assert_eq!(task_ids(&order.arrange(sidebar(&store))), ["t2", "t3", "z", "y"]);
    store.apply(updated(task("t4", Status::Working, time(20, 9))), now());
    let held = order.arrange(sidebar(&store));
    assert_eq!(ids(&held.bots), ["b", "c"]);
    assert_eq!(task_ids(&held), ["t2", "t3", "t4", "z", "y"]);

    order.hold(false);
    let released = order.arrange(sidebar(&store));
    assert_eq!(released, sidebar(&store));
    assert_eq!(ids(&released.bots), ["c", "b"]);
}

#[test]
fn a_project_that_was_just_added_stays_when_an_older_list_arrives() {
    let mut store = store(vec![], vec![]);
    let names = |store: &Store| store.projects().iter().map(|one| one.name.clone()).collect::<Vec<_>>();
    let list = |store: &mut Store, since, projects| {
        store.load(Snapshot { since, projects: Some(projects), ..Snapshot::default() }, now());
    };
    let since = store.revision();
    list(&mut store, since, vec![project("web")]);
    assert_eq!(store.put_project(project("notes")), Changes::PROJECTS);
    assert_eq!(names(&store), ["notes", "web"]);
    assert_eq!(store.stale(), Changes::PROJECTS);
    list(&mut store, since, vec![project("web")]);
    assert_eq!(names(&store), ["notes", "web"]);
    assert_eq!(store.stale(), Changes::PROJECTS);
    store.put_project(Project { name: "Notes".into(), ..project("notes") });
    assert_eq!(names(&store), ["Notes", "web"]);

    let since = store.revision();
    list(&mut store, since, vec![project("web")]);
    assert_eq!(names(&store), ["web"], "this list is newer");
    assert_eq!(store.stale(), Changes::empty());
}
