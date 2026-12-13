//! Search presentation and keyed sidebar cards. Both groups share one parent
//! so cards can travel across the divider without losing their identity.
use super::{Agent, Group, Sidebar, Status};
use crate::app::{
    activity_list::{Presentation, elapsed},
    matching,
    panel::{Entry, Intent},
    sidebar::count_words,
    theme::*,
    widgets::{glyph, program_tile},
    workspace::Workspace,
};
use rex_rune::{connection::activity::ProgramState, settings::PaneDensity};
use rune::{Beat, Cursor, El, Icon, LoopSpec, Sequence, Tx, col, el, row, text};
use std::time::{Duration, Instant};

impl Status {
    fn detail(&self) -> (&'static str, &'static Icon, u32) {
        use ProgramState::*;
        match self.state {
            Done => ("Done", &AGENT_DONE, palette().live),
            Error => ("Failed", &ERROR, danger()),
            Blocked => ("Needs input", &WAITING, warning()),
            Working => ("Working", &AGENT_WORKING, accent()),
            Idle => ("Idle", &AGENT_IDLE, muted_on_rail()),
        }
    }
}

impl Workspace {
    pub(in crate::app) fn agent_entries(&self, query: &str) -> Vec<Entry> {
        let now = Instant::now();
        let rows = self
            .agents()
            .into_iter()
            .filter_map(|a| {
                let (word, _, tone) = a.status.detail();
                let place = format!(
                    "{} · {} · {}",
                    a.session, self.settings.hosts[a.host].label, a.status.icon.name
                );
                let id = a.target.key();
                let mut entry = Entry::new(a.name, word, a.group.label(), Intent::Agent(a.target));
                let rank = matching::label_or_fields(query, &mut entry, &place)?;
                entry.id = Some(id.into());
                entry.current = a.focused;
                entry.activity = Some(Presentation {
                    icon: a.status.icon,
                    place,
                    tone,
                    elapsed: a.status.age.map(|age| elapsed(age, a.status.state, now)),
                });
                Some((entry, rank))
            })
            .collect();
        matching::rank_in_groups(rows)
    }
}

const CARD_RADIUS: f32 = 8.;
const MOVE: rune::Spring = rune::Spring {
    duration: 0.54,
    bounce: 0.,
};
const FLASH: &[Beat] = &[
    Beat::new(0.).opacity(0.),
    Beat::new(0.10).opacity(1.),
    Beat::new(0.23).opacity(0.85),
    Beat::new(0.86).opacity(0.),
];

fn heading(group: Group, n: usize, reduce: bool, animate: bool) -> El {
    let label = group.label();
    let working = group == Group::Working;
    let (icon, color) = if working {
        (&AGENT_WORKING, accent())
    } else {
        (&AGENT_INBOX, muted_on_rail())
    };
    let mut symbol = glyph(icon, 16., rgb(color));
    if working && !reduce {
        symbol = symbol.looping(LoopSpec::rotation(1.4));
    }
    let mut line = row()
        .key(format!("agents:{label}"))
        .label(format!("{label} {n}"))
        .help(label)
        .h(22.)
        .px(10.)
        .gap(7.)
        .center_y()
        .child(symbol)
        .child(text(n.to_string()).font(medium(12.)).color(rgb(ink())));
    if animate {
        line = line.frame_motion(MOVE);
    }
    if !working {
        line = line
            .child(el().grow(1.))
            .child(glyph(&BY_STATE, 12., rgb(muted_on_rail())))
            .child(
                text("Latest first")
                    .font(ui(11.))
                    .color(rgb(muted_on_rail())),
            );
    }
    line
}

fn result_flash(s: &Workspace, agent: &Agent, key: &str) -> Option<El> {
    let ansi = match agent.status.state {
        ProgramState::Done => 2,
        ProgramState::Error => 1,
        _ => return None,
    };
    let (word, _, tone) = agent.status.detail();
    let flash = rgb(s
        .term_theme
        .as_ref()
        .and_then(|t| t.palette.iter().find(|(i, _)| *i == ansi))
        .map_or(tone, |(_, c)| *c));
    let mut overlay = el()
        .key(format!("{key}:flash:{word}"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(CARD_RADIUS)
        .fill(flash.alpha(0.22))
        .animated_changes()
        .sequence(Sequence::new(FLASH))
        .inert();
    if s.settings.interface.agents.show_borders {
        overlay = overlay.border(1., flash.alpha(0.64));
    }
    Some(overlay)
}

fn title(name: String, status: Status, now: Instant, compact: bool, show_elapsed: bool) -> El {
    let mut top = row().gap(5.).center_y().child(
        text(name)
            .font(medium(if compact { 12.5 } else { 13.5 }))
            .color(rgb(ink()))
            .truncate()
            .grow(1.)
            .min_w(0.)
            .shrink(),
    );
    if show_elapsed && let Some(age) = status.age {
        let time = elapsed(age, status.state, now);
        top = top.child(
            text(time.text.trim_start_matches("reported ").to_owned())
                .help(time.label)
                .color(rgb(muted_on_rail()))
                .font(ui(11.)),
        );
    }
    top
}

fn status_line(session: Option<String>, status: Status, compact: bool, reduce: bool) -> El {
    let (word, icon, tone) = status.detail();
    let mut symbol = glyph(icon, 12., rgb(tone));
    if status.state == ProgramState::Working && !reduce {
        symbol = symbol.looping(LoopSpec::rotation(1.4));
    }
    let font = ui(if compact { 10.5 } else { 12. });
    let mut bottom = row().center_y().gap(4.);
    if let Some(session) = session {
        bottom = bottom
            .child(
                text(session)
                    .key("agent-session-label")
                    .font(font)
                    .color(rgb(muted_on_rail()))
                    .truncate()
                    .min_w(0.)
                    .shrink(),
            )
            .child(
                text("·")
                    .key("agent-dot")
                    .font(font)
                    .color(rgb(muted_on_rail())),
            );
    }
    bottom
        .child(symbol.key("status-icon"))
        .child(text(word).key("status").font(font).color(rgb(tone)))
}

fn card(s: &Workspace, a: Agent, now: Instant, reduce: bool) -> El {
    let (word, _, _) = a.status.detail();
    let options = s.settings.interface.agents;
    let dense = options.density == PaneDensity::Compact;
    let compact = dense || crate::app::sidebar::width(s) < 260.;
    let key = a.target.key();
    let host = &s.settings.hosts[a.host].label;
    let description = format!(
        "{} · {} · {} · {} · {word}",
        a.name, a.status.icon.name, a.session, host
    );
    let mut card = row()
        .key(key.clone())
        .role("button")
        .label(description.clone())
        .help(description)
        .h(if dense { 54. } else { 68. })
        .px(if compact { 8. } else { 12. })
        .gap(if compact { 7. } else { 12. })
        .center_y()
        .radius(CARD_RADIUS)
        .continuous_corners()
        .hover(tint(0.06))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1);
    if options.show_borders {
        card = card.border(1., tint(0.095));
    }
    if options.animate && !reduce {
        card = card.frame_motion(MOVE);
    }
    let base = palette().surface_rail;
    let fill = if a.focused {
        mix(accent(), base, 0.16)
    } else {
        base
    };
    card = card.fill(rgb(fill));
    if !reduce
        && let Some(changed) = a.status.changed
        && now.saturating_duration_since(changed) < Duration::from_secs(1)
    {
        card = card.paint_order(1);
        if options.flash
            && let Some(overlay) = result_flash(s, &a, &key)
        {
            card = card.child(overlay);
        }
    }
    let top = title(a.name, a.status, now, compact, options.show_elapsed);
    let bottom = status_line(
        options.show_session.then_some(a.session),
        a.status,
        compact,
        reduce,
    );
    if options.show_icon {
        card = card
            .child(program_tile(a.status.icon, if compact { 20. } else { 26. }).key("agent-logo"));
    }
    card.child(
        col()
            .key("agent-details")
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(if dense { 3. } else { 5. })
            .child(top)
            .child(bottom),
    )
    .on_press(move |s: &mut Workspace, tx: &mut Tx| s.perform(Intent::Agent(a.target.clone()), tx))
}

pub(in crate::app) fn list(s: &Workspace, mut list: El, height: f32, reduce: bool) -> (El, El) {
    let options = s.settings.interface.agents;
    let animate = options.animate && !reduce;
    let now = Instant::now();
    let Sidebar {
        rows,
        active,
        sessions,
        hidden_idle,
    } = s.agent_sidebar(now);
    let count = rows.len();
    list = list
        .min_h(height)
        .gap(if options.density == PaneDensity::Compact {
            4.
        } else {
            8.
        })
        .pb(4.);
    if animate {
        list = list.animated_changes();
    } else {
        list = list.instant_changes();
    }
    if count == 0 {
        list = list
            .child(
                text(if hidden_idle {
                    "Idle agents hidden"
                } else {
                    "No agents detected"
                })
                .key("agents-empty")
                .font(medium(13.))
                .color(rgb(ink()))
                .mx(8.)
                .mt(12.),
            )
            .child(
                text(if hidden_idle {
                    "Use Find an agent to open a hidden agent."
                } else {
                    "Start a coding agent in a terminal to see it here."
                })
                .font(ui(12.))
                .color(rgb(muted_on_rail()))
                .wrap()
                .mx(8.),
            );
    }
    if active > 0 {
        list = list.child(heading(Group::Active, active, reduce, animate));
    }
    for (i, a) in rows.into_iter().enumerate() {
        if i == active {
            list = list
                .child(el().key("agents-space").grow(1.).min_h(6.))
                .child(heading(Group::Working, count - active, reduce, animate));
        }
        list = list.child(card(s, a, now, reduce));
    }
    (list, footer(s, count, sessions))
}

fn footer(s: &Workspace, count: usize, sessions: usize) -> El {
    let color = rgb(muted_on_rail());
    let mut footer = row()
        .key("sidebar-footer")
        .h(34.)
        .px(14.)
        .center_y()
        .gap(6.)
        .child(glyph(&MONITOR, 14., color));
    if crate::app::sidebar::width(s) >= 262. {
        footer = footer.child(text("All sessions").font(ui(11.)).color(color));
    }
    footer.child(el().grow(1.)).child(
        text(format!(
            "{} · {}",
            count_words(count, "agent"),
            count_words(sessions, "session")
        ))
        .key("sidebar-session-count")
        .font(ui(11.))
        .color(color),
    )
}
