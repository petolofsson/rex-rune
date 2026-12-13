//! Per-host state transitions. Reading the inventory never advances a clock.
use crate::app::{
    activity::{blocks, deciding},
    program_icons::{ProgramIcon, program_icon},
};
use rex_rune::connection::{
    HostModel,
    activity::{ProgramState, TerminalProgress, time::Age},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

// Use Rex's existing process aliases and script recognition. A title, a bell or
// a build reporting progress is never enough to make a pane an agent.
fn agent_icon(model: &HostModel, block: &str, app: Option<&str>) -> Option<&'static ProgramIcon> {
    let icon = program_icon(
        app.or_else(|| model.programs.get(block).map(String::as_str)),
        model.scripts.get(block).map(String::as_str),
        model.executables.get(block).map(String::as_str),
    );
    matches!(
        icon.slug,
        "codex"
            | "claude-code"
            | "opencode"
            | "gemini"
            | "pi"
            | "omp"
            | "copilot"
            | "cursor"
            | "amp"
            | "antigravity"
            | "crush"
            | "droid"
            | "goose"
            | "devin"
            | "grok"
            | "hermes"
            | "ibm-bob"
            | "junie"
            | "kimi"
            | "kiro"
            | "mastra"
            | "mistral"
            | "openclaw"
            | "poolside"
            | "prime-agent"
    )
    .then_some(icon)
}

#[derive(Clone, Copy)]
pub(super) struct Status {
    epoch: u64,
    pub(super) icon: &'static ProgramIcon,
    pub(super) state: ProgramState,
    pub(super) age: Option<Age>,
    live: bool,
    // Fallback for programs with no timestamp. Never present it as a reported age.
    idle_since: Option<Instant>,
    pub(super) changed: Option<Instant>,
}

pub(super) fn status(model: &HostModel, block: &str) -> Option<Status> {
    use ProgramState::*;
    let report = model.activity.get(block).and_then(|r| deciding(r.values()));
    let icon = agent_icon(model, block, report.and_then(|r| r.app.as_deref()))?;
    let reported = report.map_or(Idle, |r| r.state);
    let state = match (reported, model.progress.get(block)) {
        (Blocked | Error, _) => reported,
        (_, Some(TerminalProgress::Error(_))) => Error,
        (_, Some(TerminalProgress::Paused(_))) => Blocked,
        (Idle, Some(_)) => Working,
        _ => reported,
    };
    Some(Status {
        epoch: model.activity_epoch,
        icon,
        state,
        age: report.filter(|r| r.state == state).and_then(|r| r.age),
        live: report.is_some_and(|r| r.live) || state != reported,
        idle_since: None,
        changed: None,
    })
}

impl Status {
    fn same_agent(&self, other: &Self) -> bool {
        self.epoch == other.epoch && self.icon.slug == other.icon.slug
    }

    /// A reconnect, a new pane or a different program establishes a baseline.
    /// Only a live transition may start a result flash.
    fn observe(&mut self, previous: Option<Self>, now: Instant) -> bool {
        let previous = previous.filter(|p| self.same_agent(p));
        if self.state == ProgramState::Idle {
            self.idle_since = Some(now);
        }
        let Some(prev) = previous else { return false };
        if self.state == prev.state {
            self.age = prev.age.or(self.age);
            self.changed = prev.changed;
            self.idle_since = prev.idle_since;
            return false;
        }
        if self.live || self.state == ProgramState::Idle {
            self.age = Some(Age::live(now));
            self.changed = Some(now);
        }
        true
    }

    pub(super) fn idle_for(&self, now: Instant) -> Option<Duration> {
        if self.state != ProgramState::Idle {
            return None;
        }
        self.age.map(|age| age.elapsed(now)).or_else(|| {
            self.idle_since
                .map(|since| now.saturating_duration_since(since))
        })
    }
}

#[derive(Default)]
pub struct Tracker {
    panes: HashMap<String, Status>,
}

impl Tracker {
    /// Forget absent panes and reuse the block ids of surviving agents.
    pub(super) fn update(&mut self, model: &HostModel, now: Instant) -> bool {
        if !model.connected {
            self.panes.clear();
            return false;
        }
        let mut next = HashMap::with_capacity(self.panes.len());
        let mut moved = false;
        for block in model
            .views
            .values()
            .flat_map(|v| &v.windows)
            .flat_map(blocks)
        {
            let Some(mut current) = status(model, block) else {
                continue;
            };
            let (id, previous) = match self.panes.remove_entry(block) {
                Some((id, previous)) => (id, Some(previous)),
                None => (block.to_owned(), None),
            };
            moved |= current.observe(previous, now);
            next.insert(id, current);
        }
        self.panes = next;
        moved
    }

    /// The model is authoritative even between host updates. Only reuse clocks
    /// for the same program in the same state on this connection.
    pub(super) fn current(&self, model: &HostModel, block: &str) -> Option<Status> {
        let current = status(model, block)?;
        Some(
            self.panes
                .get(block)
                .filter(|p| p.same_agent(&current) && p.state == current.state)
                .copied()
                .unwrap_or(current),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProgramState::*;
    use rex_rune::connection::activity::StatusRecord;

    fn sample() -> HostModel {
        let mut model = HostModel::default();
        model.programs.insert("pane".into(), "codex".into());
        model
    }

    #[test]
    fn progress_alone_is_not_an_agent_and_never_overrides_a_request_for_input() {
        let mut model = HostModel::default();
        model
            .progress
            .insert("pane".into(), TerminalProgress::Error(None));
        assert!(status(&model, "pane").is_none());
        model.programs.insert("pane".into(), "codex".into());
        assert_eq!(status(&model, "pane").unwrap().state, Error);
        model.activity.entry("pane".into()).or_default().insert(
            String::new(),
            StatusRecord {
                state: Blocked,
                ..Default::default()
            },
        );
        assert_eq!(status(&model, "pane").unwrap().state, Blocked);
    }

    #[test]
    fn an_unknown_idle_age_can_expire_without_becoming_a_reported_time() {
        let model = sample();
        let now = Instant::now();
        let later = now + Duration::from_secs(900);
        let mut first = status(&model, "pane").unwrap();
        assert!(!first.observe(None, now));
        let mut next = status(&model, "pane").unwrap();
        assert!(!next.observe(Some(first), later));
        assert_eq!(next.idle_for(later), Some(Duration::from_secs(900)));
        assert_eq!(next.age, None);
    }

    #[test]
    fn only_a_live_result_on_the_same_connection_and_program_flashes() {
        let mut model = sample();
        let now = Instant::now();
        let idle = status(&model, "pane").unwrap();
        model.activity.entry("pane".into()).or_default().insert(
            String::new(),
            StatusRecord {
                state: Done,
                ..Default::default()
            },
        );
        let mut read_back = status(&model, "pane").unwrap();
        assert!(read_back.observe(Some(idle), now));
        assert_eq!(read_back.changed, None);
        let mut live = read_back;
        live.live = true;
        assert!(live.observe(Some(idle), now));
        assert_eq!(live.changed, Some(now));
        let mut repeated = read_back;
        assert!(!repeated.observe(Some(live), now + Duration::from_secs(5)));
        assert_eq!(repeated.changed, Some(now));

        model
            .progress
            .insert("pane".into(), TerminalProgress::Error(None));
        model.activity_epoch += 1;
        let mut reconnect = status(&model, "pane").unwrap();
        assert!(!reconnect.observe(Some(live), now));
        assert_eq!(reconnect.changed, None);
        model.progress.clear();
        model.programs.insert("pane".into(), "gemini".into());
        let mut replacement = status(&model, "pane").unwrap();
        assert!(!replacement.observe(Some(reconnect), now));
        assert_eq!(replacement.changed, None);
    }
}
