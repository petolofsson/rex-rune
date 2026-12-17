use super::activity_list_tests::fixture;
use super::pane_verb_tests::{Camera, framed_terminal, rect, studio};
use super::*;
use crate::app::sidebar::Filter;
use rex_rune::{
    connection::activity::{ProgramState, time::Age},
    settings::{TabPosition, interface::ActivityGrouping},
};
use std::time::{Duration, Instant};

fn sample() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = fixture();
    ws.sidebar.set_width(304.);
    ws.hosts.truncate(1);
    ws.settings.hosts.truncate(1);
    ws.settings.hosts[0].label = "Laptop".into();
    let m = &mut ws.hosts[0].model;
    m.activity_reading = false;
    m.sessions.truncate(2);
    m.sessions[0].label = "rex-rune".into();
    m.sessions[1].label = "atlas".into();
    m.activity.remove("front");
    let now = Instant::now();
    for (id, name, app, minutes) in [
        ("front", "Shell", "zsh", 0),
        ("blocked", "Restore split layouts", "codex", 1),
        ("error", "Review auth changes", "opencode", 2),
        ("done", "Refine tab spacing", "claude", 7),
        ("idle", "Update release notes", "claude", 0),
        ("build", "Keyboard tests", "codex", 5),
    ] {
        let w = m
            .views
            .values_mut()
            .flat_map(|v| &mut v.windows)
            .find(|w| w.window_id.as_deref() == Some(id))
            .unwrap();
        w.label = Some(name.into());
        if let Some(records) = m.activity.get_mut(id) {
            let r = records.get_mut("").unwrap();
            r.age = Some(Age::live(now - Duration::from_secs(minutes * 60)));
            r.app = Some(app.into());
            if id == "error" {
                r.state = ProgramState::Done;
            } else if id == "blocked" {
                r.kind = Some(rex_rune::connection::activity::BlockedKind::Question);
            }
        }
    }
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.interface.sidebar_activity = true;
    ws.settings.interface.compact_activity = true;
    ws.track_activity(0);
    (ws, rx)
}

fn key(ws: &Workspace, block: &str) -> String {
    format!(
        "activity-pane:{}:{}:{block}",
        ws.hosts[0].id.0, ws.hosts[0].model.activity_epoch
    )
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..55 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn by_state_keeps_the_header_and_search_controls_when_toggling_activity() {
    let (ws, rx) = sample();
    let mut rt = runtime_at(ws, (1000., 740.));
    settle(&mut rt);
    let eye = rect(&rt, "sidebar-activity-eye");
    let search = rect(&rt, "session-search");
    let filter = rect(&rt, "sidebar-host-filter");
    let check_eye = |rt: &Runtime<Workspace>, expected: &str| {
        let button = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-activity-eye"))
            .unwrap();
        assert_eq!(button.help.as_deref(), Some(expected));
        assert_eq!(button.label.as_deref(), Some(expected));
    };
    for (show_all, heading, help) in [
        (true, "All Tabs", "Show Activity"),
        (false, "Activity", "Show All Tabs"),
    ] {
        click(&mut rt, "sidebar-activity-eye");
        settle(&mut rt);
        check_eye(&rt, help);
        assert_eq!(has(&rt, "machines"), show_all);
        assert_eq!(element_text(&rt, "sidebar-heading"), [heading]);
        assert!(has(&rt, "new-session"));
        assert_eq!(rect(&rt, "sidebar-activity-eye"), eye);
        assert_eq!(rect(&rt, "session-search"), search);
        assert_eq!(rect(&rt, "sidebar-host-filter"), filter);
    }
    assert!(rx[0].is_empty());
    rt.update(|ws, _| ws.set_tab_position(TabPosition::Top));
    settle(&mut rt);
    assert!(has(&rt, "new-session"));
    check_eye(&rt, "Show All Tabs");
    assert!(has(&rt, "sidebar-host-filter"));
}

#[test]
fn new_session_opens_the_host_picker_above_either_sidebar_view() {
    let (mut ws, rx) = sample();
    ws.viewport = [640., 480.];
    let mut rt = runtime_at(ws, (640., 480.));
    for (keep_tabs, position, title) in [
        (false, TabPosition::Top, "All Tabs"),
        (false, TabPosition::Sidebar, "All Tabs"),
        (false, TabPosition::ByState, "All Tabs"),
        (true, TabPosition::Top, "Activity"),
        (true, TabPosition::Sidebar, "Activity"),
        (true, TabPosition::ByState, "Activity"),
    ] {
        rt.update(|s, _| {
            s.settings.interface.sidebar_activity = title == "Activity";
            s.settings.keep_tabs_in_toolbar = keep_tabs;
            s.set_tab_position(position);
        });
        settle(&mut rt);
        assert_eq!(element_text(&rt, "sidebar-heading"), [title]);
        let [x, y, w, h] = rect(&rt, "new-session");
        assert!(x >= 0. && w > 0. && x + w <= 200.);
        assert!(h > 0. && y + h <= rect(&rt, "session-search")[1]);
        click(&mut rt, "new-session");
        settle(&mut rt);
        assert!(matches!(
            rt.state.panel.as_ref().map(|p| &p.kind),
            Some(PanelKind::Hosts(query)) if query.is_empty()
        ));
        press(&mut rt, Key::Escape);
        settle(&mut rt);
        assert!(rt.state.panel.is_none());
        assert_eq!(rt.state.model().focused(), Some("front"));
    }
    assert!(
        rx[0]
            .try_iter()
            .all(|c| matches!(c, HostCommand::PrefetchViews(_)))
    );
}

#[test]
fn both_tab_groupings_hide_idle_without_filtering_activity_or_search() {
    let (mut ws, rx) = sample();
    ws.settings.interface.sidebar_activity = false;
    let host = ws.hosts[0].id;
    let tab = |sid: &str, id: &str| crate::app::terminals::terminal_key(host, sid, id);
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    assert!(has(&rt, &tab("other", "build")));
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    let entries = rt.state.entries();
    let idle = entries.len() - 1;
    assert!(entries[idle].current);
    assert_ne!(entries[idle - 1].section, entries[idle].section);
    click(&mut rt, &format!("entry:{idle}"));
    settle(&mut rt);
    assert!(!has(&rt, &tab("s", "idle")));
    assert!(has(&rt, &tab("s", "front")));
    assert!(has(&rt, &tab("s", "error")));
    assert!(has(&rt, &tab("other", "build")));
    let restored = relaunch(&rt.state);
    assert!(restored.settings.interface.hide_idle_tabs);
    click(&mut rt, "session-search");
    settle(&mut rt);
    assert_eq!(rt.state.entries().len(), 6);
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Session");
    assert!(!has(&rt, "sidebar-tab:0:s:idle"));
    assert!(has(&rt, "sidebar-tab:0:s:front"));
    assert!(has(&rt, "sidebar-tab:0:other:build"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, &key(&rt.state, "idle")));
    assert!(has(&rt, &key(&rt.state, "build")));
    assert!(
        rx[0]
            .try_iter()
            .all(|c| matches!(c, HostCommand::PrefetchViews(_)))
    );
}

#[test]
fn activity_reveal_skips_quiet_shells_and_hidden_idle_panes() {
    let (mut ws, _) = sample();
    assert_eq!(ws.active_tab_place(), None);
    ws.hosts[0]
        .model
        .views
        .get_mut("s")
        .unwrap()
        .active_window_id = Some("idle".into());
    assert_eq!(ws.active_tab_place(), Some((key(&ws, "idle"), 0)));
    ws.settings.interface.hide_idle_activity = true;
    assert_eq!(ws.active_tab_place(), None);
}

#[test]
fn the_eye_and_density_leave_toolbar_tabs_and_the_notification_preference_alone() {
    let (mut ws, rx) = sample();
    ws.set_tab_position(TabPosition::Top);
    let mut rt = runtime_at(ws, (1400., 800.));
    settle(&mut rt);
    let tabs = |rt: &Runtime<Workspace>| {
        ["front", "blocked", "error", "done", "idle"].map(|id| {
            let key = format!("tab:{id}");
            (rect(rt, &key), element_text(rt, &key))
        })
    };
    let original = tabs(&rt);
    assert_eq!(element_text(&rt, "tab-word:blocked"), ["Question"]);
    rt.update(|ws, _| ws.set_tab_position(TabPosition::ByState));
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"));
    rt.update(|ws, _| ws.settings.interface.compact_activity = false);
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"));
    rt.update(|ws, _| ws.set_tab_position(TabPosition::Top));
    settle(&mut rt);
    assert_eq!(tabs(&rt), original);
    rt.update(|ws, _| ws.settings.notifications.show_in_tabs = false);
    settle(&mut rt);
    assert!(!has(&rt, "tab-word:blocked"));
    rt.update(|ws, _| ws.set_tab_position(TabPosition::ByState));
    settle(&mut rt);
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(!has(&rt, "tab-word:blocked"));
    assert!(has(&rt, &key(&rt.state, "blocked")));
    assert_eq!(rt.state.model().focused(), Some("front"));
    assert!(rx[0].is_empty());
}

#[test]
fn activity_in_top_layout_lists_each_state_once_in_priority_order() {
    let (mut ws, _rx) = sample();
    ws.set_tab_position(TabPosition::Top);
    ws.settings.interface.sidebar_activity = false;
    ws.settings.interface.compact_activity = false;
    ws.hosts[0]
        .model
        .activity
        .get_mut("error")
        .unwrap()
        .get_mut("")
        .unwrap()
        .state = ProgramState::Error;
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert!(has(&rt, "sidebar-host-filter"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, "tab:front"));
    assert_eq!(
        rt.state.active_tab_places(),
        [None, Some(("tab:front".into(), 0))]
    );
    let mut previous = 0.;
    for (state, block) in [
        ("Blocked", "blocked"),
        ("Failed", "error"),
        ("Working", "build"),
        ("Done", "done"),
        ("Idle", "idle"),
    ] {
        let header = rect(&rt, &format!("activity-section:{state}"))[1];
        let row = rect(&rt, &key(&rt.state, block))[1];
        assert!(previous < header && header < row, "{state}");
        previous = row;
    }
    let blocked = key(&rt.state, "blocked");
    let labels = element_text(&rt, &blocked);
    assert!(labels.iter().any(|s| s == "rex-rune"));
    assert!(!labels.iter().any(|s| s == "Blocked"));
    choose_filter(&mut rt, "Group by Session");
    let labels = element_text(&rt, &blocked);
    assert!(labels.iter().any(|s| s == "Blocked"));
    assert!(!labels.iter().any(|s| s == "rex-rune"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, "tab:front") && has(&rt, "sidebar-host-filter"));
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Top);
}

#[test]
fn activity_is_local_and_the_finder_still_includes_shells() {
    let (ws, rx) = sample();
    let keys = ["blocked", "build", "error", "done", "idle"].map(|id| key(&ws, id));
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"));
    assert!(!has(&rt, &key(&rt.state, "front")));
    let tops = keys.each_ref().map(|k| rect(&rt, k)[1]);
    assert!(
        tops.is_sorted() && tops.windows(2).all(|pair| pair[1] - pair[0] < 100.),
        "{tops:?}"
    );
    assert!(has(&rt, &format!("{}:unread", keys[2])));
    click(&mut rt, "session-search");
    settle(&mut rt);
    assert_eq!(rt.state.entries().len(), 6);
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    assert_eq!(rt.state.entries().len(), 4);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(!has(&rt, &keys[4]));
    assert!(has(&rt, &keys[2]));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, "machines") && !has(&rt, "tab-track"));
    assert!(!has(&rt, &keys[2]));
    assert!(rx[0].is_empty());
}

#[test]
fn sidebar_tabs_offer_grouping_alongside_host_filters() {
    let (mut ws, _rx) = fixture();
    ws.settings.interface.sidebar_activity = false;
    for position in [TabPosition::Sidebar, TabPosition::Top, TabPosition::ByState] {
        ws.set_tab_position(position);
        assert!(ws.has_sidebar_filters());
        let entries = ws.sidebar_filter_entries();
        assert_eq!(entries[0].label, "All Hosts");
        assert_eq!(entries[1].label, "Online Hosts");
        let groups: Vec<_> = entries
            .iter()
            .filter(|e| e.label.starts_with("Group by"))
            .map(|e| (e.label.as_str(), e.current))
            .collect();
        assert_eq!(
            groups,
            [
                ("Group by Session", position == TabPosition::Sidebar),
                ("Group by Terminal", position == TabPosition::ByState),
            ]
        );
        let idle = entries.last().unwrap();
        assert_eq!(idle.label, "Show Idle Tabs");
        assert_eq!(idle.enabled, position != TabPosition::Top);
        assert!(matches!(
            idle.action,
            Intent::SidebarFilter(Filter::ShowIdleTabs)
        ));
    }
}

#[test]
fn activity_menu_keeps_idle_last_for_one_or_many_hosts() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.interface.sidebar_activity = true;
    let mut rt = runtime_at(ws, (1000., 740.));
    for hosts in [2, 1] {
        rt.update(|ws, tx| {
            ws.hosts.truncate(hosts);
            ws.settings.hosts.truncate(hosts);
            ws.open_host_filter(tx);
        });
        settle(&mut rt);
        let entries = rt.state.entries();
        let [.., session, priority, working_last, idle] = entries.as_slice() else {
            panic!("missing filter options")
        };
        assert!(matches!(
            priority.action,
            Intent::SidebarFilter(Filter::GroupActivity(ActivityGrouping::Priority))
        ));
        assert!(matches!(
            session.action,
            Intent::SidebarFilter(Filter::GroupActivity(ActivityGrouping::Session))
        ));
        assert!(matches!(
            idle.action,
            Intent::SidebarFilter(Filter::ShowIdleProcesses)
        ));
        assert_eq!(idle.label, "Show Idle Tabs");
        assert_eq!(session.label, "Group by Session");
        assert_eq!(priority.label, "Group by Priority");
        assert!(idle.current && priority.current && !session.current);
        assert_eq!(priority.section, session.section);
        assert_eq!(working_last.label, "Group by Attention");
        assert!(!working_last.current);
        assert_eq!(working_last.section, priority.section);
        assert_eq!(session.group, idle.group);
        assert_ne!(session.section, idle.section);
        press(&mut rt, Key::Escape);
        settle(&mut rt);
    }
}

#[test]
fn group_by_attention_keeps_completed_work_visible_and_remembers_the_layout() {
    let (mut ws, rx) = sample();
    ws.settings.interface.compact_activity = false;
    let keys = ["blocked", "error", "done", "idle", "build"].map(|id| key(&ws, id));
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Attention");
    let tops = keys.each_ref().map(|k| rect(&rt, k)[1]);
    assert!(tops.is_sorted() && tops[4] - tops[3] > 160., "{tops:?}");
    assert!(has(&rt, "activity-section:Needs input"));
    assert_eq!(element_text(&rt, "activity-section:Idle"), ["Idle", "3"]);
    assert!(
        element_text(&rt, &keys[1])
            .iter()
            .any(|label| label == "Done")
    );
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(!has(&rt, &keys[3]));
    assert!(has(&rt, &keys[1]) && has(&rt, &keys[2]));
    let saved = relaunch(&rt.state);
    assert!(saved.activity_sidebar() && saved.settings.interface.hide_idle_activity);
    let entries = saved.sidebar_filter_entries();
    let checked: Vec<_> = entries
        .iter()
        .filter(|e| e.current)
        .map(|e| e.label.as_str())
        .collect();
    assert_eq!(checked, ["Group by Attention"]);
    choose_filter(&mut rt, "Group by Priority");
    assert!(!has(&rt, "activity-space") && has(&rt, "activity-section:Done"));
    assert!(rx[0].is_empty());
}

#[test]
fn group_by_session_keeps_server_order_in_a_narrow_sidebar() {
    let (mut ws, rx) = sample();
    ws.sidebar.set_width(200.);
    let host = ws.hosts[0].id.0;
    let mut rt = runtime_at(ws, (900., 740.));
    settle(&mut rt);
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(rt.state.settings.interface.activity_grouping == ActivityGrouping::Session);
    let first = rect(&rt, &format!("activity-session:{host}:s"))[1];
    let second = rect(&rt, &format!("activity-session:{host}:other"))[1];
    assert!(first < second);
    assert_eq!(rt.state.model().focused(), Some("front"));
    assert!(rx[0].is_empty());
}

#[test]
fn sidebar_only_reveals_the_focused_pane_and_acknowledges_just_its_result() {
    let (mut ws, _rx) = sample();
    let m = &mut ws.hosts[0].model;
    let view = m.views.get_mut("s").unwrap();
    view.active_window_id = Some("done".into());
    let layer = &mut view.windows[3].layers[0];
    let mut split = layer.blocks[0].clone();
    split.block_id = Some("split".into());
    layer.blocks.push(split);
    m.activity
        .insert("split".into(), m.activity["done"].clone());
    ws.track_activity(0);
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    for block in ["done", "split"] {
        let k = key(&rt.state, block);
        assert!(has(&rt, &k));
        assert_eq!(has(&rt, &format!("{k}:unread")), block == "split");
    }
    assert_eq!(
        rt.state.active_tab_place(),
        Some((key(&rt.state, "done"), 0))
    );
    assert!(!has(&rt, "tab-track"));
}

#[test]
fn pane_results_survive_view_changes_and_background_updates() {
    let (mut ws, _) = sample();
    // Read one result and leave the other unread.
    ws.hosts[0]
        .model
        .views
        .get_mut("s")
        .unwrap()
        .active_window_id = Some("done".into());
    ws.track_activity(0);
    ws.hosts[0]
        .model
        .views
        .get_mut("s")
        .unwrap()
        .active_window_id = Some("front".into());
    let mut rt = runtime_at(ws, (1200., 900.));
    for position in [
        TabPosition::ByState,
        TabPosition::Sidebar,
        TabPosition::Top,
        TabPosition::ByState,
    ] {
        rt.update(|ws, _| {
            ws.set_tab_position(position);
            ws.track_activity(0);
        });
        if position == TabPosition::Top {
            continue;
        }
        settle(&mut rt);
        for (block, unread) in [("done", false), ("error", true)] {
            let k = key(&rt.state, block);
            assert!(has(&rt, &k));
            assert_eq!(
                has(&rt, &format!("{k}:unread")),
                unread,
                "{position:?} {block}"
            );
        }
    }
}

fn with_split(window: usize) -> (Workspace, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = sample();
    let m = &mut ws.hosts[0].model;
    let layer = &mut m.views.get_mut("s").unwrap().windows[window].layers[0];
    let mut split = layer.blocks[0].clone();
    split.block_id = Some("split".into());
    layer.blocks.push(split);
    m.activity
        .insert("split".into(), m.activity["done"].clone());
    ws.track_activity(0);
    (ws, rx.into_iter().next().unwrap())
}

#[test]
fn activity_prefers_the_report_then_terminal_title_and_keeps_split_names() {
    let (mut ws, _rx) = with_split(1);
    ws.settings.keep_tabs_in_toolbar = true;
    ws.settings.interface.activity_grouping = ActivityGrouping::WorkingLast;
    let m = &mut ws.hosts[0].model;
    let windows = &mut m.views.get_mut("s").unwrap().windows;
    windows[1].layers[0].blocks[0].label = Some("Review".into());
    windows[1].layers[0].blocks[1].label = Some("Tests".into());
    windows[2].label = None;
    windows[2].layers[0].blocks[0].label = Some("Pane name".into());
    m.titles
        .insert("error".into(), ("Terminal title".into(), None));
    windows[3].label = Some("Design".into());
    m.titles.insert("done".into(), ("Old title".into(), None));
    m.activity
        .get_mut("done")
        .unwrap()
        .get_mut("")
        .unwrap()
        .title = Some("Refine\ntab\u{202e} spacing".into());

    let mut rt = runtime_at(ws, (1500., 900.));
    settle(&mut rt);
    for (id, expected) in [
        ("error", "Terminal title"),
        ("idle", "Update release notes"),
    ] {
        assert_eq!(element_text(&rt, &format!("tab-name:{id}")), [expected]);
        assert_eq!(element_text(&rt, &key(&rt.state, id))[0], expected);
    }
    let done = key(&rt.state, "done");
    assert_eq!(element_text(&rt, "tab-name:done"), ["Design"]);
    assert_eq!(
        element_text(&rt, &done),
        ["Refine tab spacing", "Done", "· Design"]
    );
    assert_eq!(
        element_text(&rt, &key(&rt.state, "error")),
        ["Terminal title", "Done"]
    );
    assert_eq!(element_text(&rt, &key(&rt.state, "blocked"))[0], "Review");
    assert_eq!(element_text(&rt, &key(&rt.state, "split"))[0], "Tests");
}

#[test]
fn activity_keeps_the_program_title_when_its_tab_is_renamed() {
    let (mut ws, _rx) = sample();
    ws.settings.interface.compact_activity = false;
    let m = &mut ws.hosts[0].model;
    m.titles
        .insert("blocked".into(), ("Restore split layouts".into(), None));
    m.views.get_mut("s").unwrap().windows[1].label = Some("Sidebar".into());
    let row = key(&ws, "blocked");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert_eq!(
        &element_text(&rt, &row)[..2],
        ["Restore split layouts", "Sidebar · rex-rune"]
    );
    rt.update(|ws, _| {
        ws.hosts[0].model.views.get_mut("s").unwrap().windows[1].label = Some("Layout".into());
        ws.settings.interface.activity_grouping = ActivityGrouping::Session;
        ws.settings.interface.compact_activity = true;
    });
    settle(&mut rt);
    assert_eq!(
        element_text(&rt, &row),
        ["Restore split layouts", "Blocked · Layout"]
    );
}

#[test]
fn activity_tab_menu_renames_a_background_tab_without_switching_sessions() {
    let (ws, rx) = sample();
    let row = key(&ws, "build");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    secondary_click(&mut rt, &row);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Window)
    ));
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.panel.as_ref().unwrap().inputs[0].text,
        "Keyboard tests"
    );
    press(&mut rt, Key::Text("Build".into()));
    press(&mut rt, Key::Enter);
    let sent = requests(&rx[0]);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.set_window_label");
    assert_eq!(
        sent[0].2,
        serde_json::json!({"session_id":"other","window_id":"build","label":"Build"})
    );
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));
}

#[test]
fn activity_double_click_renames_the_tab_containing_the_split() {
    let (ws, _rx) = with_split(1);
    let row = key(&ws, "split");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    click(&mut rt, &row);
    click(&mut rt, &row);
    let panel = rt.state.panel.as_ref().expect("rename form");
    assert!(matches!(&panel.kind, PanelKind::Form(Form::RenameWindow(id)) if id == "blocked"));
    assert_eq!(panel.inputs[0].text, "Restore split layouts");
}

pub(super) fn select_split() -> (Runtime<Workspace>, flume::Receiver<HostCommand>, u64) {
    let (ws, rx) = with_split(0);
    let k = key(&ws, "split");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert!(has(&rt, &format!("{k}:unread")));
    click(&mut rt, &k);
    let id = rt.state.navigation.pending.as_ref().unwrap().id;
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, HostCommand::FocusActivityPane(_)))
    );
    (rt, rx, id)
}

#[test]
fn split_wait_leaves_pin_and_mute_alone_except_for_an_explicit_target() {
    use crate::app::actions;
    use serde_json::json;
    let (mut rt, _rx, id) = select_split();
    rt.state.settings.experimental.multi_server_workspaces = true;
    for acknowledged in [false, true] {
        rt.update(|s, tx| {
            if acknowledged {
                s.hosts[0].model.navigation_result = Some((id, true));
                s.observe_navigation();
            }
            assert!(actions::run(s, "client.tab.pin", &json!({}), tx));
            assert!(actions::run(
                s,
                actions::MUTE_TAB,
                &json!({"muted": true}),
                tx
            ));
            assert!(s.settings.pinned_tabs.is_empty());
            assert!(!s.tab_muted(0, "front"));
            assert!(actions::run(
                s,
                actions::MUTE_TAB,
                &json!({"window_id": "done", "session_id": "s", "muted": !acknowledged}),
                tx
            ));
            assert_eq!(s.tab_muted(0, "done"), !acknowledged);
        });
    }
}

#[test]
fn split_wait_does_not_target_the_old_layout_or_offer_to_close_the_whole_tab() {
    use crate::app::actions;
    for action in [
        "client.close",
        "client.tab.close",
        "client.tab.close_others",
        "session.close",
        "pane.balance",
        "pane.move.right",
    ] {
        let (mut rt, rx, id) = select_split();
        for acknowledged in [false, true] {
            rt.update(|s, tx| {
                if acknowledged {
                    s.hosts[0].model.navigation_result = Some((id, true));
                    s.observe_navigation();
                }
                assert!(
                    actions::run(s, action, &serde_json::Value::Null, tx),
                    "{action}"
                );
            });
            assert!(rt.state.panel.is_none(), "{action}");
            for command in rx.try_iter() {
                assert!(
                    !matches!(
                        command,
                        HostCommand::Request { .. } | HostCommand::Close { .. }
                    ),
                    "{action}"
                );
            }
            assert!(
                rt.state
                    .commands()
                    .iter()
                    .all(|c| c.id != "tab.close" || !c.entry.enabled)
            );
        }
    }
}

#[test]
fn compact_activity_needs_no_timer_unless_the_terminal_finder_is_open() {
    let (mut ws, _rx) = sample();
    let now = Instant::now();
    assert_eq!(ws.poll_terminal_list(now), (false, None));
    ws.switch_or_find();
    assert!(ws.poll_terminal_list(now).1.is_some());
    ws.close_panel(&mut rune::Tx::default());
    assert_eq!(ws.poll_terminal_list(now), (false, None));
    ws.settings.interface.compact_activity = false;
    assert_eq!(
        ws.poll_terminal_list(now),
        (false, Some(Duration::from_secs(60)))
    );
}

#[test]
fn split_wait_discards_the_old_input_method_composition() {
    let (ws, _rx) = with_split(0);
    let mut rt = runtime_at(ws, (1200., 900.));
    let (send, _received) = flume::unbounded();
    let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
    settle(&mut rt);
    let before = rt.state.focused_key().unwrap();
    rt.state.active_terminal_mut().unwrap().preedit = "ni".into();
    let k = key(&rt.state, "split");
    click(&mut rt, &k);
    rt.update(|s, tx| {
        crate::app::input::on_ime(s, &rune::Ime::Disabled, tx);
    });
    assert!(rt.state.terminals[&before].preedit.is_empty());
}

#[test]
fn split_release_goes_back_to_the_pane_that_received_the_press() {
    for confirmed in [false, true] {
        let (ws, _rx) = with_split(0);
        let mut rt = runtime_at(ws, (1200., 900.));
        let (send, received) = flume::unbounded();
        let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
        let _split = framed_terminal(&mut rt.state, "split", &send, b"new");
        settle(&mut rt);
        let k = key(&rt.state, "split");
        let event = KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        };
        rt.key(event.clone());
        rt.frame(1. / 60.);
        assert_eq!(sent_keys(&received).len(), 1);
        click(&mut rt, &k);
        if confirmed {
            rt.update(|ws, _| {
                let id = ws.navigation.pending.as_ref().unwrap().id;
                let model = &mut ws.hosts[0].model;
                model.navigation_result = Some((id, true));
                model.views.get_mut("s").unwrap().windows[0].focused_block_id =
                    Some("split".into());
                ws.observe_navigation();
            });
        }
        rt.key_up(event);
        rt.frame(1. / 60.);
        let releases = received
            .try_iter()
            .filter_map(|c| match c {
                HostCommand::Terminal {
                    block,
                    command: rex_rune::connection::Command::Key(_),
                    ..
                } => Some(block),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(releases, ["front"]);
    }
}

fn confirm_focus(ws: &mut Workspace) {
    let focus = ws.navigation.pane_focus.as_ref().unwrap();
    ws.hosts[0].model.pane_focus_result = Some((focus.id, true));
    ws.observe_navigation();
}

#[test]
fn split_acknowledges_only_the_requested_result_after_both_replies() {
    let (ws, _rx) = with_split(3);
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    let split = key(&rt.state, "split");
    let original = key(&rt.state, "done");
    click(&mut rt, &split);
    for focused in ["done", "split"] {
        rt.update(|s, _| {
            let m = &mut s.hosts[0].model;
            if let Some(p) = &s.navigation.pending {
                m.navigation_result = Some((p.id, true));
            }
            let v = m.views.get_mut("s").unwrap();
            v.active_window_id = Some("done".into());
            v.windows[3].focused_block_id = Some(focused.into());
            if focused == "split" {
                confirm_focus(s);
            } else {
                s.observe_navigation();
            }
            s.track_activity(0);
        });
        settle(&mut rt);
        assert!(has(&rt, &format!("{original}:unread")));
        assert_eq!(has(&rt, &format!("{split}:unread")), focused != "split");
    }
}

#[test]
fn split_wait_survives_timeout_and_superseding_navigation_until_worker_finishes() {
    for outcome in ["failed", "timeout", "reconnect", "superseded"] {
        let (mut rt, rx, id) = select_split();
        rt.update(|ws, tx| {
            ws.hosts[0].model.navigation_result = Some((id, outcome != "failed"));
            ws.observe_navigation();
            if outcome != "failed" {
                assert!(ws.focused_block().is_none());
                // A program ending cannot acknowledge the focus request.
                ws.hosts[0].model.activity.remove("split");
                ws.observe_navigation();
                assert!(ws.focused_block().is_none());
            }
            match outcome {
                "timeout" => {
                    assert!(ws.poll_navigation(Instant::now() + Duration::from_secs(6), tx))
                }
                "reconnect" => {
                    ws.hosts[0].model.connection_epoch += 1;
                    ws.observe_navigation();
                }
                "superseded" => ws.select_window(0, "s".into(), "idle".into(), tx),
                _ => {}
            }
            if matches!(outcome, "timeout" | "superseded") {
                assert!(ws.focused_block().is_none());
                let focus = ws.navigation.pane_focus.as_ref().unwrap();
                ws.hosts[0].model.pane_focus_result = Some((focus.id, false));
                if let Some(visit) = &ws.navigation.pending {
                    ws.hosts[0].model.navigation_result = Some((visit.id, false));
                }
                ws.observe_navigation();
            }
            assert_eq!(ws.focused_block().as_deref(), Some("front"));
        });
        assert_eq!(
            rx.try_iter()
                .filter(|c| matches!(c, HostCommand::FocusActivityPane(_)))
                .count(),
            usize::from(outcome != "failed")
        );
    }
}

fn split_in_slot() -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = with_split(0);
    ws.settings.experimental.multi_server_workspaces = true;
    let mut rt = runtime_at(ws, (1200., 900.));
    rt.update(|s, tx| s.split_workspace(rex_rune::slots::SplitAxis::Horizontal, tx));
    rt.update(|s, _| {
        let m = &mut s.hosts[0].model;
        m.activity
            .insert("front".into(), m.activity["done"].clone());
        s.track_activity(0);
    });
    settle(&mut rt);
    assert!(rt.state.slots.has_siblings());
    (rt, rx)
}

#[test]
fn split_in_slot_keeps_the_first_focus_request_until_acknowledged() {
    let (mut rt, rx) = split_in_slot();
    let split = key(&rt.state, "split");
    let front = key(&rt.state, "front");
    click(&mut rt, &split);
    assert!(rt.state.navigation.awaiting_pane());
    click(&mut rt, &front);
    assert!(rt.state.navigation.awaiting_pane());
    assert!(!rt.state.notices.is_empty());
    assert_eq!(
        rx.try_iter()
            .filter(|c| matches!(c, HostCommand::FocusActivityPane(_)))
            .count(),
        1
    );
    rt.update(|s, _| {
        s.hosts[0].model.views.get_mut("s").unwrap().windows[0].focused_block_id =
            Some("split".into());
        confirm_focus(s);
    });
    assert_eq!(rt.state.focused_block().as_deref(), Some("split"));
    click(&mut rt, &front);
    assert!(rt.state.navigation.awaiting_pane());
}

#[test]
fn split_in_slot_does_not_lose_the_release_of_an_earlier_press() {
    let (mut rt, _rx) = split_in_slot();
    let old = rt.state.focused_block().unwrap();
    let (send, received) = flume::unbounded();
    let _term = framed_terminal(&mut rt.state, &old, &send, b"old");
    let event = KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    };
    rt.key(event.clone());
    rt.frame(1. / 60.);
    assert_eq!(sent_keys(&received).len(), 1);
    let k = key(&rt.state, "split");
    click(&mut rt, &k);
    rt.key_up(event);
    rt.frame(1. / 60.);
    let releases = sent_keys(&received);
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0]["action"], "release");
}

#[test]
fn split_click_focuses_the_existing_workspace_slot_without_reopening_it() {
    let (mut rt, rx) = split_in_slot();
    let k = key(&rt.state, "split");
    let other = format!("{}:unread", key(&rt.state, "front"));
    assert!(has(&rt, &other));
    rx.try_iter().count();
    click(&mut rt, &k);
    settle(&mut rt);
    assert!(has(&rt, &other));
    assert_eq!(rt.state.slots.focused, rex_rune::slots::SlotId(0));
    assert!(rt.state.slots.has_siblings());
    assert!(rt.state.focused_block().is_none());
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, HostCommand::Navigate { .. }))
    );
    rt.update(|ws, _| {
        ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].focused_block_id =
            Some("split".into());
        confirm_focus(ws);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert!(has(&rt, &other));
    assert!(!has(&rt, &format!("{k}:unread")));
    assert_eq!(rt.state.focused_block().as_deref(), Some("split"));
}

#[test]
fn sessions_and_by_state_activity_keep_coverage_and_retry_available() {
    for mode in [TabPosition::Sidebar, TabPosition::ByState] {
        let (mut ws, rx) = sample();
        ws.set_tab_position(mode);
        ws.hosts[0].model.connected = false;
        let mut rt = runtime_at(ws, (1024., 750.));
        settle(&mut rt);
        assert!(has(&rt, "terminal-coverage"));
        assert!(!has(&rt, "activity-empty"));
        click(&mut rt, "retry-host:0");
        assert!(
            rx[0]
                .try_iter()
                .any(|c| matches!(c, HostCommand::Reconnect))
        );
        rt.update(|s, _| {
            s.hosts[0].model.connected = true;
            s.hosts[0].model.activity_incomplete = true;
        });
        settle(&mut rt);
        assert!(has(&rt, "terminal-coverage"));
        assert!(!has(&rt, "retry-host:0"));
    }
}

#[test]
fn sidebar_activity_uses_cached_views_and_reveals_a_pin_even_for_a_quiet_shell() {
    let (mut ws, _rx) = sample();
    ws.set_tab_position(TabPosition::Sidebar);
    ws.settings.experimental.multi_server_workspaces = true;
    ws.sync_prefetch();
    assert!(ws.hosts[0].prefetch.is_empty());
    assert_eq!(ws.active_tab_places(), [None, None]);
    ws.toggle_pin(&ws.active_tab().unwrap());
    assert_eq!(
        ws.active_tab_places(),
        [None, Some(("pinned-tab:0".into(), 0))]
    );
    ws.settings.interface.sidebar_activity = false;
    ws.sync_prefetch();
    assert!(!ws.hosts[0].prefetch.is_empty());
}

#[test]
fn split_click_never_types_into_the_old_pane_while_waiting_for_focus() {
    use rex_rune::connection::Command;
    let (mut rt, _rx, id) = select_split();
    let (send, received) = flume::unbounded();
    let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
    let _split = framed_terminal(&mut rt.state, "split", &send, b"new");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|_, tx| tx.copy("paste".to_owned()));
    let typed = || {
        received
            .try_iter()
            .filter_map(|c| match c {
                HostCommand::Terminal {
                    block,
                    command: Command::Key(_) | Command::Paste(_),
                    ..
                } => Some(block),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for acknowledged in [false, true] {
        if acknowledged {
            rt.update(|s, _| {
                s.hosts[0].model.navigation_result = Some((id, true));
                s.observe_navigation();
            });
        }
        press(&mut rt, Key::Text("x".into()));
        rt.update(|s, tx| {
            crate::app::input::on_ime(s, &rune::Ime::Commit("abc".into()), tx);
            s.paste_clipboard(tx);
        });
        settle(&mut rt);
        assert_eq!(
            typed(),
            Vec::<String>::new(),
            "tab acknowledged {acknowledged}"
        );
    }
    rt.update(|s, _| {
        s.hosts[0].model.views.get_mut("s").unwrap().windows[0].focused_block_id =
            Some("split".into());
        confirm_focus(s);
    });
    settle(&mut rt);
    assert!(typed().is_empty());
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(typed(), ["split"]);
}

#[test]
fn reconnect_cancels_pending_split_focus() {
    let (mut rt, rx, id) = select_split();
    rt.update(|ws, _| {
        ws.hosts[0].model.activity_epoch += 1;
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
    });
    assert!(rt.state.navigation.pending.is_none());
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, HostCommand::FocusActivityPane(_)))
    );
}

#[test]
fn split_click_waits_for_navigation_before_focusing_the_other_pane() {
    let (mut rt, rx, id) = select_split();
    rt.update(|ws, _| {
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
    });
    assert!(rx.try_iter().any(|command| matches!(
        command,
        HostCommand::FocusActivityPane(focus)
            if focus.block == "split" && focus.session == "s" && focus.window == "front"
    )));
}

#[test]
#[ignore = "run individually with REX_TEST_SNAP_DIR"]
fn activity_sidebar_draw() {
    let mut camera = Camera::new().expect("REX_TEST_SNAP_DIR");
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = sample();
    let m = &mut ws.hosts[0].model;
    m.views.get_mut("s").unwrap().windows[1].label = Some("Sidebar".into());
    m.titles
        .insert("blocked".into(), ("Restore split layouts".into(), None));
    let size = (1120., 720.);
    ws.viewport = [size.0, size.1];
    let sender = ws.hosts[0].connection.commands.clone();
    let _terminal = framed_terminal(
        &mut ws,
        "front",
        &sender,
        b"$ cargo test --locked terminals_tests\r\n\r\ntest result: ok. 19 passed\r\n$ ",
    );
    let mut rt = studio(ws, size, Env::new(true, 1.), true);
    rt.on_key = Some(crate::app::input::on_window_key);
    settle(&mut rt);
    camera.snap(&mut rt, "compact");
    rt.update(|s, _| s.settings.keep_tabs_in_toolbar = true);
    settle(&mut rt);
    camera.snap(&mut rt, "compact-with-toolbar");
    choose_filter(&mut rt, "Group by Session");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "sessions-activity");
    choose_filter(&mut rt, "Group by Priority");
    rt.pointer_move(2., 400.);
    rt.update(|s, _| s.settings.interface.compact_activity = false);
    settle(&mut rt);
    camera.snap(&mut rt, "comfortable-with-toolbar");
    choose_filter(&mut rt, "Group by Session");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "comfortable-by-session");
    choose_filter(&mut rt, "Group by Attention");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "working-at-bottom");
    choose_filter(&mut rt, "Group by Priority");
    settle(&mut rt);
    click(&mut rt, "new-session");
    settle(&mut rt);
    camera.snap(&mut rt, "new-session");
    press(&mut rt, Key::Escape);
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    rt.update(|s, _| s.settings.keep_tabs_in_toolbar = false);
    settle(&mut rt);
    camera.snap(&mut rt, "comfortable");
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    camera.snap(&mut rt, "filter");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    click(&mut rt, "sidebar-activity-eye");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "all-tabs");
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    camera.snap(&mut rt, "all-tabs-filter");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    rt.update(|s, _| s.settings.keep_tabs_in_toolbar = true);
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Session");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "sessions-with-toolbar");
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    camera.snap(&mut rt, "sessions-filter");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Terminal");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    rt.update(|s, tx| {
        s.perform(Intent::Settings, tx);
        s.open_section(crate::app::panel::SettingsSection::Interface);
    });
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_center("tab-position"));
    settle(&mut rt);
    camera.snap(&mut rt, "interface");
    rt.update(|s, _| s.set_tab_position(TabPosition::Top));
    settle(&mut rt);
    camera.snap(&mut rt, "interface-top");
    let (mut ws, _rx) = sample();
    ws.settings.keep_tabs_in_toolbar = true;
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    ws.open_section(crate::app::panel::SettingsSection::Interface);
    let mut small = studio(ws, (640., 480.), Env::new(true, 1.), true);
    settle(&mut small);
    small.update(|_, tx| tx.scroll_center("tab-position"));
    settle(&mut small);
    Camera::new().unwrap().snap(&mut small, "interface-minimum");
}

#[test]
fn completions_move_to_the_top_of_their_section_and_respect_reduced_motion() {
    for (grouping, section) in [
        (ActivityGrouping::Priority, "Done"),
        (ActivityGrouping::WorkingLast, "Idle"),
    ] {
        for reduced in [false, true] {
            let (mut ws, _rx) = sample();
            ws.settings.interface.activity_grouping = grouping;
            let k = key(&ws, "build");
            let mut rt = runtime_at(ws, (1200., 900.));
            rt.set_system_reduced_motion(reduced);
            settle(&mut rt);
            assert!(has(&rt, "activity-section:Working"));
            rt.update(|ws, tx| {
                let mut model = ws.hosts[0].model.clone();
                let r = model
                    .activity
                    .get_mut("build")
                    .unwrap()
                    .get_mut("")
                    .unwrap();
                r.state = ProgramState::Done;
                r.age = Some(Age::live(Instant::now()));
                *ws.hosts[0].connection.model.lock().unwrap() = model;
                ws.sync(0, tx);
            });
            for _ in 0..5 {
                rt.frame(1. / 60.);
            }
            let mid = rect(&rt, &k)[1];
            settle(&mut rt);
            let first = rect(&rt, &k)[1];
            assert!(rect(&rt, &format!("activity-section:{section}"))[1] < first);
            assert!(first < rect(&rt, &key(&rt.state, "error"))[1]);
            assert!((mid - first).abs() < 1.);
            assert!(!has(&rt, "activity-section:Working"));
        }
    }
}

fn choose_filter(rt: &mut Runtime<Workspace>, label: &str) {
    click(rt, "sidebar-host-filter");
    settle(rt);
    let entries = rt.state.entries();
    let index = entries.iter().position(|e| e.label == label).unwrap();
    assert!(!entries[index].current);
    click(rt, &format!("entry:{index}"));
    settle(rt);
    assert!(rt.state.panel.is_none());
}

#[test]
fn toolbar_and_grouping_survive_sidebar_toggle_and_relaunch() {
    let (mut ws, rx) = sample();
    ws.settings.keep_tabs_in_toolbar = true;
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    assert!(has(&rt, "tab:front") && has(&rt, &key(&rt.state, "blocked")));
    assert!(!has(&rt, "sidebar-views"));
    assert!(has(&rt, "new-session"));
    let eye = rect(&rt, "sidebar-activity-eye");
    let filter = rect(&rt, "sidebar-host-filter");
    choose_filter(&mut rt, "Group by Session");
    assert!(
        rt.state.by_state()
            && rt.state.settings.interface.activity_grouping == ActivityGrouping::Session
    );
    assert!(!has(&rt, "activity-section:Working"));
    assert!(has(&rt, &key(&rt.state, "blocked")));
    assert_eq!(eye, rect(&rt, "sidebar-activity-eye"));
    assert_eq!(filter, rect(&rt, "sidebar-host-filter"));
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    assert!(matches!(
        rt.state.entries().last().unwrap().action,
        Intent::SidebarFilter(Filter::ShowIdleProcesses)
    ));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, "machines"));
    choose_filter(&mut rt, "Group by Session");
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Sidebar);
    assert!(has(&rt, "tab:front") && has(&rt, "sidebar-tab:0:s:front"));
    secondary_click(&mut rt, "sidebar-tab:0:s:front");
    settle(&mut rt);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Window)
    ));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Terminal");
    assert!(has(&rt, "tab:front") && has(&rt, "machines"));
    let saved = relaunch(&rt.state);
    assert!(saved.by_state() && saved.settings.keep_tabs_in_toolbar);
    let mut restored = runtime_at(saved, (1120., 720.));
    settle(&mut restored);
    assert!(restored.state.settings.interface.activity_grouping == ActivityGrouping::Session);
    assert!(!restored.state.activity_sidebar());
    rt.update(|s, _| s.settings.keep_tabs_in_toolbar = false);
    settle(&mut rt);
    assert!(has(&rt, "machines") && !has(&rt, "tab-track"));
    click(&mut rt, "toggle-sidebar");
    settle(&mut rt);
    assert!(has(&rt, "tab:front") && !has(&rt, "sidebar"));
    click(&mut rt, "toggle-sidebar");
    settle(&mut rt);
    assert!(has(&rt, "machines") && !has(&rt, "tab-track"));
    rt.update(|s, _| s.set_tab_position(TabPosition::Top));
    settle(&mut rt);
    assert!(has(&rt, "tab:front") && has(&rt, "sidebar-heading"));
    assert!(!has(&rt, "sidebar-views") && has(&rt, "sidebar-activity-eye"));
    rt.update(|s, _| {
        s.settings.keep_tabs_in_toolbar = true;
        s.set_tab_position(TabPosition::ByState);
    });
    settle(&mut rt);
    assert!(has(&rt, "tab:front") && has(&rt, "machines"));
    assert_eq!(rt.state.model().focused(), Some("front"));
    assert!(
        rx[0]
            .try_iter()
            .all(|c| matches!(c, HostCommand::PrefetchViews(_)))
    );
}

#[test]
fn eye_and_new_session_fit_above_search_and_filter_at_minimum_width() {
    let (mut ws, _rx) = sample();
    ws.viewport = [640., 480.];
    let mut rt = runtime_at(ws, (640., 480.));
    for keep_tabs in [false, true] {
        rt.update(|s, _| s.settings.keep_tabs_in_toolbar = keep_tabs);
        settle(&mut rt);
        assert!(!has(&rt, "sidebar-views"));
        let [x, y, w, h] = rect(&rt, "session-search");
        let [ex, ey, ew, eh] = rect(&rt, "sidebar-activity-eye");
        let [fx, fy, fw, fh] = rect(&rt, "sidebar-host-filter");
        let [px, py, pw, ph] = rect(&rt, "new-session");
        assert!(x >= 0. && w > 0. && x + w <= fx && fx + fw <= 200.);
        assert!(ex >= 0. && ew > 0. && ex + ew <= px && px + pw <= 200.);
        assert!(ey + eh <= y && (ey + eh / 2. - py - ph / 2.).abs() < 1.);
        assert!((y + h / 2. - fy - fh / 2.).abs() < 1.);
        secondary_click(&mut rt, "session-search");
        settle(&mut rt);
        assert!(rt.state.panel.is_none());
    }
}

#[test]
fn toolbar_tabs_keep_activity_grouping_independent_of_all_tabs() {
    let (mut ws, _rx) = sample();
    ws.set_tab_position(TabPosition::Sidebar);
    let mut rt = runtime_at(ws, (980., 650.));
    settle(&mut rt);
    choose_filter(&mut rt, "Group by Attention");
    for keep in [false, true] {
        rt.update(|s, _| s.settings.keep_tabs_in_toolbar = keep);
        settle(&mut rt);
        assert_eq!(has(&rt, "tab:front"), keep);
        assert!(has(&rt, "activity-space") && has(&rt, "activity-section:Needs input"));
        assert!(has(&rt, "activity-section:Working") && !has(&rt, "host:0"));
        assert!(
            rt.state
                .sidebar_filter_entries()
                .iter()
                .any(|entry| entry.label == "Group by Session")
        );
    }
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(
        !rt.state.by_state()
            && rt.state.settings.interface.activity_grouping == ActivityGrouping::Session
    );
    assert!(!has(&rt, "activity-section:Working"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(has(&rt, "sidebar-tab:0:s:front"));
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(rt.state.by_state() && has(&rt, "tab:front"));
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(rt.state.activity_sidebar() && !has(&rt, "activity-section:Working"));
    choose_filter(&mut rt, "Group by Priority");
    assert!(has(&rt, "activity-section:Working"));
    assert_eq!(rt.state.model().focused(), Some("front"));
}

#[test]
fn superseding_navigation_keeps_input_guard() {
    let (mut ws, rx) = with_split(0);
    ws.settings.keep_tabs_in_toolbar = true;
    let k = key(&ws, "split");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    click(&mut rt, &k);
    let id = rt.state.navigation.pending.as_ref().unwrap().id;
    let (send, received) = flume::unbounded();
    let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
    let _split = framed_terminal(&mut rt.state, "split", &send, b"new");
    rt.update(|ws, _| {
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
        assert!(ws.focused_block().is_none());
        assert!(
            rx.try_iter()
                .any(|c| matches!(c, HostCommand::FocusActivityPane(_)))
        );
    });
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("paste");
    rt.use_clipboard(&clipboard);
    click(&mut rt, "tab:front");
    press(&mut rt, Key::Text("x".into()));
    rt.update(|ws, tx| {
        crate::app::input::on_ime(ws, &rune::Ime::Commit("abc".into()), tx);
        ws.paste_clipboard(tx);
        assert!(crate::app::actions::run(
            ws,
            "client.close",
            &serde_json::Value::Null,
            tx
        ));
    });
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert!(
        !rx.try_iter()
            .any(|cmd| matches!(cmd, HostCommand::Close { .. }))
    );
    let typed = received
        .try_iter()
        .filter_map(|c| match c {
            HostCommand::Terminal {
                block,
                command:
                    rex_rune::connection::Command::Key(_) | rex_rune::connection::Command::Paste(_),
                ..
            } => Some(block),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(typed.is_empty(), "unconfirmed focus sent key to {typed:?}");
}

#[test]
fn unlisted_session_preserves_server_selection() {
    for (activity, direction) in [(false, 1), (false, -1), (true, 1), (true, -1)] {
        let (mut ws, rx) = sample();
        ws.settings.interface.sidebar_activity = activity;
        ws.settings.interface.hide_idle_tabs = true;
        let m = &mut ws.hosts[0].model;
        m.activity.remove("build");
        m.background_views.insert("other".into());
        m.views.get_mut("s").unwrap().active_window_id =
            Some(if direction > 0 { "idle" } else { "front" }.into());
        let other = m.views.get_mut("other").unwrap();
        let mut second = other.windows[0].clone();
        second.window_id = Some("actually-active".into());
        second.focused_block_id = Some("second-block".into());
        second.layers[0].blocks[0].block_id = Some("second-block".into());
        other.windows.push(second);
        other.active_window_id = Some("actually-active".into());

        let mut rt = runtime_at(ws, (1000., 740.));
        settle(&mut rt);
        assert!(!has(&rt, &key(&rt.state, "build")));
        assert!(!has(
            &rt,
            &crate::app::terminals::terminal_key(rt.state.hosts[0].id, "other", "build")
        ));
        rt.update(|ws, tx| {
            ws.cycle_tab(direction, tx);
            ws.poll_navigation(Instant::now() + Duration::from_secs(1), tx);
        });
        let visit = rx[0].try_iter().find_map(|command| match command {
            HostCommand::Navigate {
                session, window, ..
            } => Some((session, window)),
            _ => None,
        });
        assert_eq!(visit, Some(("other".into(), None)));
    }
}

#[test]
fn second_reporter_on_already_read_pane() {
    let (mut ws, _rx) = sample();
    let dot = format!("{}:unread", key(&ws, "done"));
    for active in ["done", "front"] {
        ws.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some(active.into());
        ws.track_activity(0);
    }
    let mut rt = runtime_at(ws, (1000., 740.));
    settle(&mut rt);
    assert!(!has(&rt, &dot));
    rt.update(|ws, _| {
        let records = ws.hosts[0].model.activity.get_mut("done").unwrap();
        let mut next = records[""].clone();
        next.app = Some("codex".into());
        next.age = Some(Age::live(Instant::now()));
        records.insert("second".into(), next);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert!(
        has(&rt, &dot),
        "a different reporter completed while the pane was hidden"
    );
    rt.update(|ws, _| {
        let records = ws.hosts[0].model.activity.get_mut("done").unwrap();
        records.remove("second");
        let mut snapshot = records[""].clone();
        snapshot.live = false;
        records.insert("snapshot".into(), snapshot);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert!(!has(&rt, &dot), "read-back or an older result became news");
}

#[test]
fn active_row_after_regroup() {
    use super::header_fading_tests::element;
    let (mut ws, _rx) = sample();
    let k = key(&ws, "front");
    let m = &mut ws.hosts[0].model;
    m.activity
        .insert("front".into(), m.activity["build"].clone());
    for i in 0..22 {
        let id = format!("extra-{i}");
        let mut w = m.views["s"].windows[0].clone();
        w.window_id = Some(id.clone());
        w.layers[0].blocks[0].block_id = Some(id.clone());
        w.focused_block_id = Some(id.clone());
        m.views.get_mut("s").unwrap().windows.push(w);
        m.activity.insert(id, m.activity["idle"].clone());
    }
    ws.track_activity(0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let before = element(&rt, &k);
    assert!(before.visible[3] > 0., "initial reveal failed");
    rt.update(|ws, _| {
        let record = ws.hosts[0]
            .model
            .activity
            .get_mut("front")
            .unwrap()
            .get_mut("")
            .unwrap();
        record.state = ProgramState::Blocked;
        record.age = Some(Age::live(Instant::now()));
        ws.track_activity(0);
    });
    settle(&mut rt);
    let after = element(&rt, &k);
    assert!(
        after.visible[3] > 0.,
        "active row moved from {:?} to {:?} with visible rect {:?}",
        before.rect,
        after.rect,
        after.visible
    );

    rt.update(|_, tx| tx.scroll_to("sidebar-list", 0., 540.));
    settle(&mut rt);
    assert_eq!(element(&rt, &k).visible[3], 0.);
    rt.update(|ws, _| {
        ws.hosts[0]
            .model
            .activity
            .get_mut("front")
            .unwrap()
            .get_mut("")
            .unwrap()
            .state = ProgramState::Working;
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert_eq!(element(&rt, &k).visible[3], 0., "manual scroll was undone");
}

#[test]
fn activity_tab_timeout_keeps_input_paused_until_the_worker_replies_or_disconnects() {
    for outcome in ["rejected", "disconnected", "reconnected"] {
        let (mut rt, _rx, id) = select_split();
        let (send, received) = flume::unbounded();
        let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
        rt.update(|ws, tx| {
            let deadline = ws.navigation.pending.as_ref().unwrap().deadline;
            ws.poll_navigation(deadline, tx);
        });
        press(&mut rt, Key::Text("x".into()));
        assert!(sent_keys(&received).is_empty());
        rt.update(|ws, _| {
            let model = &mut ws.hosts[0].model;
            match outcome {
                "disconnected" => model.connected = false,
                "reconnected" => model.activity_epoch += 1,
                _ => model.navigation_result = Some((id, false)),
            }
            ws.observe_navigation();
            assert!(!ws.navigation.awaiting_pane());
        });
    }
}

#[test]
fn timeout_with_focus_still_queued() {
    let (mut rt, rx, id) = select_split();
    let (send, received) = flume::unbounded();
    let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
    rt.update(|ws, tx| {
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
        assert!(ws.focused_block().is_none());
        assert!(ws.poll_navigation(Instant::now() + Duration::from_secs(6), tx));
    });
    press(&mut rt, Key::Text("x".into()));
    assert!(sent_keys(&received).is_empty());
    let focus = rx
        .try_iter()
        .find_map(|command| match command {
            HostCommand::FocusActivityPane(focus) => Some(focus),
            _ => None,
        })
        .unwrap();
    assert!(focus.deadline < Instant::now() + Duration::from_secs(6));
    rt.update(|ws, _| {
        ws.hosts[0].model.pane_focus_result = Some((focus.id - 1, true));
        ws.observe_navigation();
        assert!(ws.focused_block().is_none());
        ws.hosts[0].model.pane_focus_result = Some((focus.id, false));
        ws.observe_navigation();
    });
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(sent_keys(&received).len(), 1);
}

#[test]
fn reported_age_visible() {
    let (mut ws, _rx) = sample();
    ws.settings.interface.compact_activity = false;
    let k = key(&ws, "build");
    let r = ws.hosts[0]
        .model
        .activity
        .get_mut("build")
        .unwrap()
        .get_mut("")
        .unwrap();
    r.live = false;
    r.age = Some(Age {
        observed: Instant::now(),
        initial: Duration::from_secs(240),
        reported: true,
    });
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    let labels = element_text(&rt, &k);
    assert!(
        labels.iter().any(|text| text == "reported 4m"),
        "read-back row shows {labels:?}"
    );
}

#[test]
fn space_toggles_idle_filter() {
    for filter in [Filter::ShowIdleProcesses, Filter::ShowIdleTabs] {
        let (mut ws, _rx) = sample();
        let activity = filter == Filter::ShowIdleProcesses;
        ws.settings.interface.sidebar_activity = activity;
        let mut rt = runtime_at(ws, (1000., 740.));
        settle(&mut rt);
        click(&mut rt, "sidebar-host-filter");
        settle(&mut rt);
        let i = rt
            .state
            .entries()
            .iter()
            .position(|e| {
                matches!(
                    e.action, crate::app::panel::Intent::SidebarFilter(f) if f == filter
                )
            })
            .unwrap();
        rt.update(|ws, _| {
            let panel = ws.panel.as_mut().unwrap();
            panel.selected = i;
            panel.row = None;
        });
        let hidden = |ws: &Workspace| {
            if activity {
                ws.settings.interface.hide_idle_activity
            } else {
                ws.settings.interface.hide_idle_tabs
            }
        };
        let before = hidden(&rt.state);
        press(&mut rt, Key::Text(" ".into()));
        assert_ne!(hidden(&rt.state), before);
        assert_eq!(rt.state.panel.as_ref().unwrap().selected, i);
    }
}

#[test]
fn sidebar_displays_single_line_labels_without_changing_server_data() {
    let (mut ws, _rx) = sample();
    ws.settings.interface.compact_activity = false;
    let original = "Atlas\nreview\u{202e}";
    ws.hosts[0].model.sessions[1].label = original.into();
    let pane = key(&ws, "build");
    let tab = crate::app::terminals::terminal_key(ws.hosts[0].id, "other", "build");
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    let labels = element_text(&rt, &pane);
    assert!(
        labels.iter().any(|text| text == "Atlas review"),
        "{labels:?}"
    );
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    let labels = element_text(&rt, &tab);
    assert!(
        labels
            .iter()
            .any(|text| text.contains("Atlas review · Laptop")),
        "{labels:?}"
    );
    assert_eq!(rt.state.hosts[0].model.sessions[1].label, original);
    rt.update(|ws, _| {
        ws.set_tab_position(TabPosition::Top);
        let model = &mut ws.hosts[0].model;
        model.views.get_mut("other").unwrap().windows[0].label = Some(original.into());
        model
            .activity
            .get_mut("build")
            .unwrap()
            .get_mut("")
            .unwrap()
            .state = ProgramState::Blocked;
    });
    settle(&mut rt);
    let word = super::tab_icon_tests::element(&rt, "session-word:0:other");
    assert_eq!(word.help.as_deref(), Some("Atlas review"));
    assert!(word.label.unwrap().ends_with("Atlas review"));
    rt.update(|ws, _| ws.tab_menu(0, "other", "build", (10., 10.)));
    let panel = rt.state.panel.as_ref().unwrap();
    assert_eq!(panel.title, "Atlas review · Atlas review");
    assert_eq!(panel.tab.as_ref().unwrap().name, "Atlas review");
    assert_eq!(
        rt.state.model().views["other"].windows[0].label.as_deref(),
        Some(original)
    );
}
