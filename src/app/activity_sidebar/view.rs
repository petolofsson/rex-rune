//! Rows share a parent and retain their keys as reports change section.
use super::{ActivityGrouping, Process, WorkGroup, Workspace, sanitize_text};
use crate::app::{
    activity_list::elapsed,
    panel::Intent,
    tabs::{TabAction, target_ring},
    theme::*,
    widgets::{glyph, program_tile},
};
use rex_rune::connection::activity::ProgramState;
use rune::{Cursor, El, Icon, Tx, col, el, row, text};
use std::time::Instant;

impl Process {
    fn state_label(&self) -> &'static str {
        use ProgramState::*;
        match self.state {
            Blocked => "Blocked",
            Error => "Failed",
            Working => "Working",
            Done => "Done",
            Idle => "Idle",
        }
    }

    fn work_detail(&self) -> (&'static str, &'static Icon, u32) {
        use ProgramState::*;
        match self.state {
            Done => ("Done", &ACTIVITY_DONE, palette().live),
            Error => ("Error", &ERROR, danger()),
            Blocked => ("Needs input", &WAITING, warning()),
            Working => ("Working", &ACTIVITY_WORKING, accent()),
            Idle => ("Idle", &ACTIVITY_IDLE, muted_on_rail()),
        }
    }

    fn item(&self, s: &Workspace, now: Instant, place: [usize; 3], viewport: [f32; 4]) -> El {
        let compact = s.settings.interface.compact_activity;
        let grouping = s.settings.interface.activity_grouping;
        let working_last = grouping == ActivityGrouping::WorkingLast;
        let key = super::pane_key(self.target.tab.host, self.target.epoch, &self.target.block);
        let host = sanitize_text(&s.settings.hosts[self.host].label, 160);
        let mut top = row().gap(6.).center_y().child(
            text(self.name.clone())
                .font(if self.focused { medium(13.5) } else { ui(13.5) })
                .color(rgb(ink()))
                .truncate()
                .grow(1.)
                .min_w(0.)
                .shrink(),
        );
        let unread = || {
            el().key(format!("{key}:unread"))
                .size(7., 7.)
                .radius(3.5)
                .fill(rgb(accent2()))
                .inert()
        };
        if (compact || working_last) && self.unread {
            top = top.child(unread());
        }
        let mut bottom = row().gap(4.).center_y();
        let tab = self.tab_name.as_deref();
        let (word, detail) = match grouping {
            ActivityGrouping::WorkingLast => {
                let (word, icon, tone) = self.work_detail();
                let color = rgb(activity_ink(tone, muted_on_rail()));
                bottom = bottom
                    .child(glyph(icon, 11., color))
                    .child(text(word).font(medium(10.5)).color(color));
                let location = tab.or((!compact).then_some(self.session.as_str()));
                (word, location.map(|name| format!("· {name}")))
            }
            ActivityGrouping::Priority => {
                let detail = match (tab, compact) {
                    (Some(tab), false) => format!("{tab} · {}", self.session),
                    (None, false) => self.session.clone(),
                    (tab, true) => tab.unwrap_or(self.state_label()).to_owned(),
                };
                (self.state_label(), Some(detail))
            }
            ActivityGrouping::Session => {
                let word = self.state_label();
                let detail = tab.map_or_else(|| word.to_owned(), |tab| format!("{word} · {tab}"));
                (word, Some(detail))
            }
        };
        if let Some(detail) = detail {
            bottom = bottom.child(
                text(detail)
                    .font(ui(if working_last { 11. } else { 12. }))
                    .color(rgb(muted_on_rail()))
                    .truncate()
                    .grow(1.)
                    .min_w(0.)
                    .shrink(),
            );
        }
        if !compact && let Some(age) = self.age {
            let time = elapsed(age, self.state, now);
            let elapsed = text(time.text)
                .help(time.label)
                .font(ui(11.))
                .color(rgb(muted_on_rail()));
            if working_last {
                top = top.child(elapsed);
            } else {
                bottom = bottom.child(elapsed);
            }
        }
        let target = self.target.clone();
        let rename = target.clone();
        let menu = target.clone();
        let base = palette().surface_rail;
        let mut label = self.name.clone();
        if let Some(tab) = tab {
            label.push_str(" · ");
            label.push_str(tab);
        }
        let label = format!(
            "{label} · {} · {} · {host} · {word}",
            self.icon.name, self.session
        );
        let mut item = row()
            .key(key.clone())
            .role("button")
            .label(label.clone())
            .help(label)
            .h(if compact {
                42.
            } else if working_last {
                54.
            } else {
                46.
            })
            .px(10.)
            .gap(9.)
            .center_y()
            .radius(12.)
            .fill(rgb(if self.focused {
                mix(accent(), base, 0.08)
            } else {
                base
            }))
            .hover(tint(0.06))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.choose_activity_pane(target.clone(), tx)
            })
            .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
                if let Some(host) = s.reporting_window(&rename)
                    && let Some(window) = rename.tab.window.as_deref()
                    && let Some(tab) = s.tab_target(host, &rename.tab.session, window)
                {
                    s.perform(Intent::Window(tab, TabAction::Rename), tx);
                }
            })
            .on_secondary_press(move |s: &mut Workspace, p, _| {
                if let Some(host) = s.reporting_window(&menu)
                    && let Some(window) = menu.tab.window.as_deref()
                {
                    s.tab_menu(host, &menu.tab.session, window, (p.x, p.y));
                }
            });
        if let Some(window) = self.target.tab.window.as_deref()
            && s.tab_targeted(self.host, window)
        {
            item = item.child(target_ring(window, 12.));
        }
        if self.focused {
            item = item.border(1., border_strong());
            // An ordinary scroll changes the rect but leaves the row's place alone.
            // Follow a regroup only when the person could see the row before it moved.
            let row_key = key.clone();
            item = item.on_layout_tx(move |s: &mut Workspace, [_, y, _, h], tx| {
                let top = viewport[1];
                let visible = y + h > top && y < top + viewport[3];
                let previous = s
                    .followed_activity
                    .replace((row_key.clone(), place, visible));
                if !visible
                    && previous
                        .is_some_and(|(key, old, seen)| seen && key == row_key && old != place)
                {
                    tx.scroll_into_view(row_key.clone());
                } else {
                    tx.live_only();
                }
            });
        }
        item = item.motion(STILL).frame_motion(STILL);
        if !compact {
            let mut tile = program_tile(self.icon, 22.);
            if self.unread && !working_last {
                tile = tile.child(unread().pin(None, Some(1.), Some(0.), None));
            }
            item = item.child(tile);
        }
        item.child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(3.)
                .child(top)
                .child(bottom),
        )
    }
}

fn heading(s: &Workspace, section: &[Process]) -> El {
    let p = &section[0];
    let grouping = s.settings.interface.activity_grouping;
    if grouping == ActivityGrouping::WorkingLast {
        let (label, icon) = match p.work_group() {
            WorkGroup::NeedsYou => ("Needs input", &WAITING),
            WorkGroup::Idle => ("Idle", &ACTIVITY_IDLE),
            WorkGroup::Working => ("Working", &ACTIVITY_WORKING),
        };
        let ink = rgb(muted_on_rail());
        return row()
            .key(format!("activity-section:{label}"))
            .h(28.)
            .px(10.)
            .gap(7.)
            .center_y()
            .child(glyph(icon, 13., ink))
            .child(
                text(label)
                    .font(label_caps())
                    .text_case(rune::TextCase::Uppercase)
                    .color(ink),
            )
            .child(
                text(section.len().to_string())
                    .font(medium(10.5))
                    .color(ink),
            );
    }
    let mut line = row().h(28.).px(10.).center_y();
    let label = if grouping == ActivityGrouping::Session {
        line = line.key(format!(
            "activity-session:{}:{}",
            p.target.tab.host.0, p.target.tab.session
        ));
        if s.hosts.len() > 1 {
            format!(
                "{} · {}",
                p.session,
                sanitize_text(&s.settings.hosts[p.host].label, 160)
            )
        } else {
            p.session.clone()
        }
    } else {
        let label = p.state_label();
        line = line.key(format!("activity-section:{label}"));
        label.to_owned()
    };
    line = line.child(
        text(label)
            .font(medium(12.5))
            .color(rgb(muted_on_rail()))
            .truncate()
            .shrink()
            .min_w(0.),
    );
    if grouping == ActivityGrouping::Priority && p.state == ProgramState::Blocked {
        line = line.child(el().ml(5.).size(4., 4.).radius(2.).fill(rgb(warning())));
    }
    line
}

pub(in crate::app) fn list(s: &Workspace, mut list: El, viewport: [f32; 4]) -> (El, usize, usize) {
    let prefs = &s.settings.interface;
    let rows = s.processes();
    let grouping = prefs.activity_grouping;
    if grouping == ActivityGrouping::WorkingLast {
        list = list.min_h(viewport[3]);
    }
    let hidden = (0..s.hosts.len())
        .filter(|&i| !s.host_visible_in_sidebar(i))
        .count();
    let now = Instant::now();
    list = list.pb(4.).gap(2.).instant_changes();
    if rows.is_empty() && s.activity_coverage().is_empty() {
        list = list.child(
            text(if prefs.hide_idle_activity {
                "No activity to show. Idle processes are hidden."
            } else {
                "No panes are reporting activity."
            })
            .key("activity-empty")
            .mx(10.)
            .mt(12.)
            .font(ui(12.))
            .color(rgb(muted_on_rail()))
            .wrap(),
        );
    }
    for (i, section) in rows
        .chunk_by(|a, b| match grouping {
            ActivityGrouping::Session => a.same_session(b),
            ActivityGrouping::Priority => a.state == b.state,
            ActivityGrouping::WorkingLast => a.work_group() == b.work_group(),
        })
        .enumerate()
    {
        if grouping == ActivityGrouping::WorkingLast && section[0].state == ProgramState::Working {
            list = list.child(el().key("activity-space").grow(1.).min_h(8.));
        } else if i > 0 {
            list = list.child(el().h(8.));
        }
        list = list.child(heading(s, section));
        for (index, process) in section.iter().enumerate() {
            let place = [i, index, process.state as usize];
            list = list.child(process.item(s, now, place, viewport));
        }
    }
    // Disconnected hosts have no cached rows to supply a header or Retry.
    for (index, host) in s.hosts.iter().enumerate() {
        if !host.model.connected && s.host_visible_in_sidebar(index) {
            list = list.child(crate::app::sidebar::host_header(s, index, Some(0)));
        }
    }
    (list, hidden, rows.len())
}
