//! Additional choices for the sidebar's existing host filter. Each sidebar
//! view remembers its own choices. The terminal finder never applies them.
use super::Workspace;
use crate::app::panel::{Entry, Intent};
use rex_rune::settings::{HostFilter, TabPosition, interface::ActivityGrouping};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    GroupActivity(ActivityGrouping),
    GroupTabs(TabPosition),
    ShowIdleProcesses,
    ShowIdleTabs,
}

impl Filter {
    pub fn apply(self, s: &mut Workspace) {
        let prefs = &mut s.settings.interface;
        match self {
            Self::GroupTabs(position) => return s.set_tab_position(position),
            Self::GroupActivity(grouping) => prefs.activity_grouping = grouping,
            Self::ShowIdleProcesses => prefs.hide_idle_activity ^= true,
            Self::ShowIdleTabs => prefs.hide_idle_tabs ^= true,
        }
        s.save();
    }
}

impl Workspace {
    pub(in crate::app) fn has_sidebar_filters(&self) -> bool {
        self.hosts.len() > 1 || self.sidebar.is_open()
    }

    pub(in crate::app) fn sidebar_filter_title(&self) -> &'static str {
        if self.activity_sidebar() {
            "Filter activity"
        } else if self.sidebar_tabs() || self.hosts.len() == 1 {
            "Filter tabs"
        } else {
            "Filter hosts"
        }
    }

    pub(super) fn sidebar_filter_active(&self) -> bool {
        if !matches!(self.settings.sidebar_host_filter, HostFilter::All) {
            return true;
        }
        let prefs = &self.settings.interface;
        if self.activity_sidebar() {
            prefs.hide_idle_activity || prefs.activity_grouping != ActivityGrouping::Priority
        } else {
            self.sidebar_tabs() && prefs.hide_idle_tabs
        }
    }

    pub(in crate::app) fn sidebar_filter_entries(&self) -> Vec<Entry> {
        use Filter::*;
        if !self.sidebar.is_open() {
            return self.host_filter_entries();
        }
        let mut entries = if self.hosts.len() > 1 {
            self.host_filter_entries()
        } else {
            Vec::new()
        };
        let prefs = &self.settings.interface;
        let activity = self.activity_sidebar();
        let group = if entries.is_empty() {
            ""
        } else if activity {
            "Activity"
        } else {
            "All Tabs"
        };
        let mut add = |id: &str, label: &str, filter, checked, section| {
            let mut entry =
                Entry::new(label, "", group, Intent::SidebarFilter(filter)).in_section(section);
            entry.id = Some(format!("sidebar-filter:{id}").into());
            entry.current = checked;
            entry.enabled = filter != ShowIdleTabs || self.sidebar_tabs();
            entries.push(entry);
        };
        if activity {
            for (id, label, grouping) in [
                ("session", "Group by Session", ActivityGrouping::Session),
                ("priority", "Group by Priority", ActivityGrouping::Priority),
                (
                    "working-last",
                    "Group by Attention",
                    ActivityGrouping::WorkingLast,
                ),
            ] {
                add(
                    id,
                    label,
                    GroupActivity(grouping),
                    prefs.activity_grouping == grouping,
                    0,
                );
            }
        } else {
            for (id, label, position) in [
                ("tabs-session", "Group by Session", TabPosition::Sidebar),
                ("tabs-state", "Group by Terminal", TabPosition::ByState),
            ] {
                add(
                    id,
                    label,
                    GroupTabs(position),
                    self.settings.tab_position() == position,
                    0,
                );
            }
        }
        let (idle, hidden) = if activity {
            (ShowIdleProcesses, prefs.hide_idle_activity)
        } else {
            (ShowIdleTabs, prefs.hide_idle_tabs)
        };
        add("idle", "Show Idle Tabs", idle, !hidden, 1);
        entries
    }
}
