use super::activity_list_tests::fixture;
use super::pane_verb_tests::{Camera, framed_terminal, rect, studio};
use super::*;
use rex_rune::{
    connection::activity::{ProgramState, StatusRecord, time::Age},
    settings::{PaneDensity, TabPosition, interface::IdleTimeout},
};
use std::time::{Duration, Instant};

fn report<'a>(ws: &'a mut Workspace, host: usize, block: &str) -> &'a mut StatusRecord {
    ws.hosts[host]
        .model
        .activity
        .get_mut(block)
        .unwrap()
        .get_mut("")
        .unwrap()
}

fn sample() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = fixture();
    ws.sidebar.set_width(350.);
    let now = Instant::now();
    for (host, id, name, app, minutes) in [
        (0, "front", "Fix cursor blinking", "claude", 1),
        (0, "blocked", "Restore split layouts", "codex", 2),
        (0, "done", "Review auth changes", "opencode", 5),
        (1, "build", "Run integration tests", "codex", 3),
        (1, "idle", "Update release notes", "claude", 9),
    ] {
        let r = report(&mut ws, host, id);
        r.app = Some(app.into());
        r.age = Some(Age {
            observed: now,
            initial: Duration::from_secs(60 * minutes),
            reported: false,
        });
        let m = &mut ws.hosts[host].model;
        m.sessions[0].label = if host == 0 { "rex-rune" } else { "docs" }.into();
        m.sessions[1].label = "api-gateway".into();
        m.activity_reading = false;
        m.sessions.truncate(2);
        m.views
            .values_mut()
            .flat_map(|v| &mut v.windows)
            .find(|w| w.window_id.as_deref() == Some(id))
            .unwrap()
            .label = Some(name.into());
    }
    ws.set_tab_position(TabPosition::Agents);
    ws.track_agents(0, now, &mut rune::Tx::default());
    ws.track_agents(1, now, &mut rune::Tx::default());
    (ws, rx)
}

fn key(ws: &Workspace, host: usize, id: &str) -> String {
    format!(
        "agent:{}:{}:{id}",
        ws.hosts[host].id.0, ws.hosts[host].model.activity_epoch
    )
}

fn frames(rt: &mut Runtime<Workspace>, n: usize) {
    for _ in 0..n {
        rt.frame(1. / 60.);
    }
}

fn transition(rt: &mut Runtime<Workspace>, host: usize, block: &str, state: ProgramState) {
    rt.update(|ws, tx| {
        report(ws, host, block).state = state;
        ws.track_activity(host);
        ws.track_agents(host, Instant::now(), tx);
    });
}

#[test]
fn across_sessions_and_hosts_only_agents_are_listed_and_searchable() {
    let (ws, rx) = sample();
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    assert_eq!(
        element_text(&rt, "sidebar-session-count"),
        ["5 agents · 3 sessions"]
    );
    let ys = [
        (0, "blocked"),
        (0, "done"),
        (1, "idle"),
        (0, "front"),
        (1, "build"),
    ]
    .map(|(h, id)| rect(&rt, &key(&rt.state, h, id))[1]);
    assert!(ys.is_sorted() && ys[3] - ys[2] > 150., "{ys:?}");
    assert!(!has(&rt, &key(&rt.state, 0, "build")));
    assert!(!has(
        &rt,
        &format!("{}:flash:Done", key(&rt.state, 0, "done"))
    ));
    click(&mut rt, "session-search");
    frames(&mut rt, 40);
    assert_eq!(rt.state.entries().len(), 5);
    rt.ime(rune::Ime::Commit("api-gateway codex".into()));
    frames(&mut rt, 10);
    assert_eq!(rt.state.entries().len(), 1);
    assert!(rx.iter().all(|r| r.is_empty()));
    press(&mut rt, Key::Enter);
    assert!(rx[1].try_iter().any(|c|matches!(c,HostCommand::Navigate{session,window,..} if session=="other" && window.as_deref()==Some("build"))));
}

#[test]
fn an_open_agent_search_keeps_its_scope_when_the_sidebar_closes() {
    let (mut ws, _) = sample();
    ws.switch_or_find();
    let ids = |ws: &Workspace| ws.entries().into_iter().map(|e| e.id).collect::<Vec<_>>();
    let agents = ids(&ws);
    assert_eq!(agents.len(), 5);
    ws.toggle_sidebar();
    assert!(!ws.showing_agents());
    assert_eq!(ws.panel.as_ref().unwrap().title, "Find an agent");
    assert_eq!(ids(&ws), agents);
}

#[test]
fn muted_results_move_to_the_top_without_flashing() {
    let (mut ws, _rx) = sample();
    let target = ws.tab_target(0, "s", "front").unwrap();
    ws.set_tab_muted(&target, true);
    let k = key(&ws, 0, "front");
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    let top = rect(&rt, &key(&rt.state, 0, "blocked"))[1];
    transition(&mut rt, 0, "front", ProgramState::Done);
    frames(&mut rt, 6);
    assert!(!has(&rt, &format!("{k}:flash:Done")));
    frames(&mut rt, 60);
    assert!((rect(&rt, &k)[1] - top).abs() < 1.);
}

#[test]
fn rows_move_both_ways_and_only_live_results_flash() {
    let (ws, _rx) = sample();
    let k = key(&ws, 0, "front");
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    let start = rect(&rt, &k)[1];
    let top = rect(&rt, &key(&rt.state, 0, "blocked"))[1];
    transition(&mut rt, 0, "front", ProgramState::Done);
    frames(&mut rt, 6);
    let mid = rect(&rt, &k)[1];
    assert!(has(&rt, &format!("{k}:flash:Done")));
    frames(&mut rt, 60);
    let end = rect(&rt, &k)[1];
    assert!(
        start > mid && mid > end && (end - top).abs() < 1.,
        "{start} {mid} {end} {top}"
    );
    transition(&mut rt, 0, "front", ProgramState::Working);
    frames(&mut rt, 6);
    assert!((end..start).contains(&rect(&rt, &k)[1]));
    frames(&mut rt, 60);
    assert!((rect(&rt, &k)[1] - start).abs() < 1.);
    transition(&mut rt, 0, "front", ProgramState::Error);
    frames(&mut rt, 4);
    assert!(has(&rt, &format!("{k}:flash:Failed")));
    transition(&mut rt, 1, "build", ProgramState::Blocked);
    frames(&mut rt, 60);
    assert!((rect(&rt, &key(&rt.state, 1, "build"))[1] - top).abs() < 1.);
    assert!(rect(&rt, &k)[1] > top);
    rt.set_system_reduced_motion(true);
    transition(&mut rt, 1, "build", ProgramState::Done);
    frames(&mut rt, 2);
    assert!(!has(
        &rt,
        &format!("{}:flash:Done", key(&rt.state, 1, "build"))
    ));
}

#[test]
fn minimal_cards_keep_their_spacing_selection_and_status() {
    let (ws, _rx) = sample();
    let k = key(&ws, 0, "front");
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    let initial = rect(&rt, &k);
    rt.update(|ws, _| {
        let a = &mut ws.settings.interface.agents;
        a.show_borders = false;
        a.show_elapsed = false;
        a.show_session = false;
        a.show_icon = false;
    });
    frames(&mut rt, 60);
    assert_eq!(rect(&rt, &k), initial);
    assert_eq!(element_text(&rt, &k), ["Fix cursor blinking", "Working"]);
    assert!(!has(&rt, "agent-logo"));
    rt.update(|ws, _| {
        let a = &mut ws.settings.interface.agents;
        a.separate_working = false;
        a.density = PaneDensity::Compact;
    });
    frames(&mut rt, 60);
    assert!(!has(&rt, "agents:Working"));
    assert!(rect(&rt, &k)[3] < initial[3]);
    assert!(rect(&rt, &k)[1] < rect(&rt, &key(&rt.state, 0, "blocked"))[1]);
}

#[test]
fn idle_filter_keeps_focused_and_actionable_cards_and_search_finds_hidden_agents() {
    let (mut ws, _rx) = sample();
    ws.settings.interface.agents.hide_idle_after = IdleTimeout::FifteenMinutes;
    for host in &mut ws.hosts {
        host.agent_times = Default::default();
    }
    report(&mut ws, 0, "front").state = ProgramState::Idle;
    for (host, id) in [
        (0, "front"),
        (0, "blocked"),
        (0, "done"),
        (1, "idle"),
        (1, "build"),
    ] {
        report(&mut ws, host, id).age.as_mut().unwrap().initial = Duration::from_secs(900);
    }
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    let idle = key(&rt.state, 1, "idle");
    assert!(!has(&rt, &idle));
    assert_eq!(
        element_text(&rt, "sidebar-session-count"),
        ["4 agents · 2 sessions"]
    );
    assert_eq!(rt.state.agent_entries("Update release notes").len(), 1);
    transition(&mut rt, 1, "idle", ProgramState::Working);
    frames(&mut rt, 60);
    assert!(has(&rt, &idle));
}

#[test]
fn movement_and_result_flashes_are_independent() {
    let (mut ws, _rx) = sample();
    ws.settings.interface.agents.animate = false;
    ws.settings.interface.agents.show_borders = false;
    let k = key(&ws, 0, "front");
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    let top = rect(&rt, &key(&rt.state, 0, "blocked"))[1];
    transition(&mut rt, 0, "front", ProgramState::Done);
    frames(&mut rt, 3);
    assert!((rect(&rt, &k)[1] - top).abs() < 1.);
    assert!(has(&rt, &format!("{k}:flash:Done")));
    rt.update(|ws, _| {
        ws.settings.interface.agents.animate = true;
        ws.settings.interface.agents.flash = false;
    });
    frames(&mut rt, 60);
    transition(&mut rt, 0, "front", ProgramState::Working);
    frames(&mut rt, 60);
    let start = rect(&rt, &k)[1];
    transition(&mut rt, 0, "front", ProgramState::Error);
    frames(&mut rt, 6);
    assert!((top..start).contains(&rect(&rt, &k)[1]));
    assert!(!has(&rt, &format!("{k}:flash:Failed")));
}

#[test]
fn split_click_focuses_the_exact_pane_only_after_navigation_succeeds() {
    let (mut ws, rx) = sample();
    let m = &mut ws.hosts[0].model;
    let layer = &mut m.views.get_mut("s").unwrap().windows[0].layers[0];
    let mut other = layer.blocks[0].clone();
    other.block_id = Some("agent2".into());
    layer.blocks.push(other);
    m.programs.insert("agent2".into(), "gemini".into());
    let k = key(&ws, 0, "agent2");
    let mut rt = runtime_at(ws, (1200., 900.));
    frames(&mut rt, 60);
    click(&mut rt, &k);
    let id = rt.state.navigation.pending.as_ref().unwrap().id;
    assert!(
        !rx[0]
            .try_iter()
            .any(|c| matches!(c, HostCommand::Request { .. }))
    );
    rt.update(|ws, _| {
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
    });
    assert!(rx[0].try_iter().any(|c|matches!(c,HostCommand::Request{method,payload} if method=="session.focus_block" && payload["block_id"]=="agent2" && payload["session_id"]=="s")));
}

#[test]
fn a_reconnect_or_closed_pane_invalidates_a_captured_card() {
    let (mut ws, rx) = sample();
    let action = ws.agent_entries("Fix cursor").remove(0).action;
    ws.hosts[0].model.activity_epoch += 1;
    ws.perform(action, &mut rune::Tx::default());
    assert!(rx[0].is_empty());
    let action = ws.agent_entries("Fix cursor").remove(0).action;
    ws.hosts[0].model.activity.remove("front");
    ws.perform(action, &mut rune::Tx::default());
    assert!(rx[0].is_empty());
}

#[test]
fn selector_opens_all_three_modes_at_minimum_width() {
    let (mut ws, _rx) = sample();
    ws.viewport = [640., 480.];
    let mut rt = runtime_at(ws, (640., 480.));
    for (label, position) in [
        ("By state", TabPosition::ByState),
        ("Sessions", TabPosition::Sidebar),
        ("Agents", TabPosition::Agents),
    ] {
        frames(&mut rt, 60);
        click(&mut rt, &format!("sidebar-mode:{label}"));
        assert_eq!(rt.state.settings.tab_position(), position);
    }
}

#[test]
#[ignore = "run individually with REX_TEST_SNAP_DIR"]
fn draw() {
    let mut camera = Camera::new().expect("REX_TEST_SNAP_DIR");
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = sample();
    let sender = ws.hosts[0].connection.commands.clone();
    let _term = framed_terminal(
        &mut ws,
        "front",
        &sender,
        b"$ cargo test cursor_blink\r\n\r\nrunning 3 tests\r\n",
    );
    let mut rt = studio(ws, (1150., 790.), Env::new(true, 1.), true);
    frames(&mut rt, 60);
    camera.snap(&mut rt, "agents");
    rt.update(|ws, _| ws.settings.interface.agents.show_borders = false);
    frames(&mut rt, 60);
    camera.snap(&mut rt, "borderless");
    rt.update(|ws, _| {
        let a = &mut ws.settings.interface.agents;
        a.density = PaneDensity::Compact;
        a.show_icon = false;
        a.show_elapsed = false;
        a.show_session = false;
    });
    frames(&mut rt, 60);
    camera.snap(&mut rt, "minimal");
    rt.update(|ws, _| ws.settings.interface.agents = Default::default());
    rt.update(|ws, _| ws.set_tab_position(TabPosition::Sidebar));
    frames(&mut rt, 60);
    camera.snap(&mut rt, "sessions");
    rt.update(|ws, _| ws.set_tab_position(TabPosition::Agents));
    frames(&mut rt, 60);
    transition(&mut rt, 0, "front", ProgramState::Done);
    frames(&mut rt, 21);
    camera.snap(&mut rt, "complete");
    frames(&mut rt, 60);
    transition(&mut rt, 1, "build", ProgramState::Error);
    frames(&mut rt, 21);
    camera.snap(&mut rt, "failed");
    rt.update(|ws, _| {
        ws.settings.interface.agents.show_borders = false;
        ws.settings.interface.agents.animate = false;
    });
    frames(&mut rt, 60);
    transition(&mut rt, 1, "build", ProgramState::Done);
    frames(&mut rt, 10);
    camera.snap(&mut rt, "borderless-flash");
    rt.update(|ws, tx| {
        ws.settings.interface.agents = Default::default();
        ws.perform(Intent::Settings, tx);
        ws.open_section(crate::app::panel::SettingsSection::Interface);
        ws.settings_nav.agents_open = true;
        tx.scroll_center("agent-borders");
    });
    frames(&mut rt, 90);
    camera.snap(&mut rt, "options");
}
