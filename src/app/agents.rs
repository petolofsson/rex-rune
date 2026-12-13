//! Pane inventory and navigation shared by the Agents sidebar and its finder.
mod tracker;
mod view;

pub(super) use tracker::Tracker;
pub(super) use view::list;

use super::{
    activity::{blocks, deciding, default_pane_label, default_title, focused_block},
    activity_list::KnownTab,
    notify::NoteTarget,
    workspace::Workspace,
};
use rex_rune::connection::{HostCommand, activity::ProgramState, perform::sanitize_text};
use rexrs::api::session::{LayerBlock, Window};
use rune::Tx;
use std::{collections::HashSet, time::Instant};
use tracker::Status;

#[derive(Clone, Debug)]
pub struct Target {
    tab: NoteTarget,
    block: String,
    epoch: u64,
    app: &'static str,
}

impl Target {
    fn key(&self) -> String {
        format!("agent:{}:{}:{}", self.tab.host.0, self.epoch, self.block)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Active,
    Working,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Working => "Working",
        }
    }
}

struct Agent {
    target: Target,
    host: usize,
    name: String,
    session: String,
    focused: bool,
    status: Status,
    group: Group,
}

struct Sidebar {
    rows: Vec<Agent>,
    active: usize,
    sessions: usize,
    hidden_idle: bool,
}

impl Workspace {
    /// Called once per model update, even while the sidebar is hidden.
    pub(super) fn track_agents(&mut self, index: usize, now: Instant, tx: &mut Tx) {
        let host = &mut self.hosts[index];
        let moved = host.agent_times.update(&host.model, now);
        let options = self.settings.interface.agents;
        if moved && self.showing_agents() && (options.animate || options.flash) {
            tx.animated();
        }
    }

    fn agent_name(
        &self,
        tab: &KnownTab<'_>,
        pane: &LayerBlock,
        block: &str,
        fallback: &str,
    ) -> String {
        let model = &self.hosts[tab.host].model;
        let title;
        let name = if !default_title(tab.window) && blocks(tab.window).nth(1).is_none() {
            tab.window.label.as_deref()
        } else {
            title = model.shown_title(block, self.generated_titles());
            pane.label
                .as_deref()
                .filter(|s| !s.is_empty() && !default_pane_label(pane))
                .or(title.as_deref())
                .or_else(|| {
                    model
                        .activity
                        .get(block)
                        .and_then(|r| deciding(r.values()))?
                        .title
                        .as_deref()
                })
        };
        let name = sanitize_text(name.unwrap_or_default(), 160);
        if name.trim().is_empty() {
            fallback.to_owned()
        } else {
            name
        }
    }

    fn agents(&self) -> Vec<Agent> {
        let separate = self.settings.interface.agents.separate_working;
        let mut rows = Vec::new();
        for tab in self.known_tabs() {
            let host = &self.hosts[tab.host];
            let session = &tab.session.session_id;
            let front = if self.slots.in_workspace() {
                self.slot_ctx(Some(self.slots.focused)).is_some_and(|cx| {
                    cx.host == tab.host
                        && cx.session == Some(session)
                        && cx.window.and_then(|w| w.window_id.as_deref()) == Some(tab.id)
                })
            } else {
                self.tab_in_front(tab.host, session, tab.id)
            };

            let focused = focused_block(tab.window);
            for pane in tab.window.layers.iter().flat_map(|l| &l.blocks) {
                let Some(block) = pane.block_id.as_deref() else {
                    continue;
                };
                let Some(mut status) = host.agent_times.current(&host.model, block) else {
                    continue;
                };
                if self.tab_muted(tab.host, tab.id) {
                    status.changed = None;
                }
                let group = if separate && status.state == ProgramState::Working {
                    Group::Working
                } else {
                    Group::Active
                };
                rows.push(Agent {
                    target: Target {
                        tab: NoteTarget {
                            host: host.id,
                            session: session.clone(),
                            window: Some(tab.id.into()),
                        },
                        epoch: host.model.activity_epoch,
                        block: block.into(),
                        app: status.icon.slug,
                    },
                    host: tab.host,
                    name: self.agent_name(&tab, pane, block, status.icon.name),
                    group,
                    session: tab.session.label.clone(),
                    focused: front && focused == Some(block),
                    status,
                });
            }
        }

        // A stable sort preserves inventory order when clocks tie or are unknown.
        rows.sort_by(|a, b| {
            a.group
                .cmp(&b.group)
                .then_with(|| match (a.status.age, b.status.age) {
                    (Some(a), Some(b)) => b.cmp_start(a),
                    (a, b) => b.is_some().cmp(&a.is_some()),
                })
        });
        rows
    }

    /// Search uses the whole inventory, including idle and filtered-out agents.
    fn agent_sidebar(&self, now: Instant) -> Sidebar {
        let timeout = self.settings.interface.agents.hide_idle_after.duration();
        let mut rows = self.agents();
        let mut hidden_idle = false;
        rows.retain(|a| {
            if !self.host_visible_in_sidebar(a.host) {
                return false;
            }
            let hidden = !a.focused
                && timeout
                    .zip(a.status.idle_for(now))
                    .is_some_and(|(limit, elapsed)| elapsed >= limit);
            hidden_idle |= hidden;
            !hidden
        });
        let active = rows.partition_point(|a| a.group == Group::Active);
        let sessions = rows
            .iter()
            .map(|a| (a.host, &a.target.tab.session))
            .collect::<HashSet<_>>()
            .len();
        Sidebar {
            rows,
            active,
            sessions,
            hidden_idle,
        }
    }

    fn agent_window(&self, target: &Target) -> Option<(usize, &Window)> {
        let index = self.host_index(target.tab.host)?;
        let model = &self.hosts[index].model;
        if !model.connected
            || model.activity_epoch != target.epoch
            || tracker::status(model, &target.block)?.icon.slug != target.app
        {
            return None;
        }
        let window = model
            .views
            .get(&target.tab.session)?
            .windows
            .iter()
            .find(|w| w.window_id == target.tab.window && blocks(w).any(|b| b == target.block))?;
        Some((index, window))
    }

    pub(super) fn choose_agent(&mut self, target: Target, tx: &mut Tx) {
        if self.agent_window(&target).is_none() {
            self.inform("That agent is no longer available.");
            return;
        }
        self.choose_activity(target.tab.clone(), tx);
        if let Some(pending) = self.navigation.pending.as_mut() {
            pending.agent = Some(target);
        } else {
            // A workspace slot can take focus immediately.
            self.focus_agent(target);
        }
    }

    pub(super) fn focus_agent(&mut self, target: Target) {
        if let Some((index, window)) = self.agent_window(&target)
            && focused_block(window) != Some(&target.block)
            && self.tab_in_front(
                index,
                &target.tab.session,
                target.tab.window.as_deref().unwrap_or_default(),
            )
        {
            self.send(
                index,
                HostCommand::Request {
                    method: "session.focus_block".into(),
                    payload: serde_json::json!({
                        "session_id": target.tab.session,
                        "block_id": target.block,
                    }),
                },
            );
        }
    }
}
