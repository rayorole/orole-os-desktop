//! The lines of the list and where each one is. Their heights are known, so only those in view are drawn.

use std::ops::Range;

use companion_state::{Row, Sidebar, Target};

/// Stays free above the list when it is scrolled.
pub const GAP: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Bots,
    Tasks,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head(Section),
    /// Instead of rows, once it is known that there are none.
    Empty(Section),
    Project(String),
    Row {
        row: Row,
        /// The name of its project.
        project: Option<String>,
    },
    /// Shows the older tasks, or hides them again.
    Older,
}

/// What the arrow keys stop at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Row(Target),
    Older,
}

impl Line {
    pub fn height(&self) -> f32 {
        match self {
            // With the space above it.
            Self::Head(Section::Bots) => 44. - GAP,
            Self::Head(Section::Tasks) => 44.,
            Self::Project(_) => 29.,
            Self::Empty(_) | Self::Row { .. } | Self::Older => 31.,
        }
    }

    pub fn spot(&self) -> Option<Spot> {
        match self {
            Self::Row { row, .. } => Some(Spot::Row(row.target.clone())),
            Self::Older => Some(Spot::Older),
            _ => None,
        }
    }
}

#[derive(Default, PartialEq)]
pub struct Lines {
    all: Vec<Line>,
    /// Where each line starts, and at the end the height of all.
    tops: Vec<f32>,
}

impl Lines {
    /// `known` says for the bots and for the tasks whether they were loaded.
    pub fn new(sidebar: Sidebar, known: (bool, bool)) -> Self {
        let mut all = vec![Line::Head(Section::Bots)];
        if sidebar.bots.is_empty() && known.0 {
            all.push(Line::Empty(Section::Bots));
        }
        all.extend(sidebar.bots.into_iter().map(|row| Line::Row { row, project: None }));
        all.push(Line::Head(Section::Tasks));
        if sidebar.projects.is_empty() && !sidebar.has_older && known.1 {
            all.push(Line::Empty(Section::Tasks));
        }
        for group in sidebar.projects {
            all.push(Line::Project(group.name.clone()));
            let project = Some(group.name);
            all.extend(group.rows.into_iter().map(|row| Line::Row { row, project: project.clone() }));
        }
        if sidebar.has_older {
            all.push(Line::Older);
        }
        let mut end = 0.;
        let mut tops = vec![end];
        tops.extend(all.iter().map(|line| {
            end += line.height();
            end
        }));
        Self { all, tops }
    }

    pub fn height(&self) -> f32 {
        self.tops.last().copied().unwrap_or_default()
    }

    /// The lines with a part between these two heights.
    pub fn between(&self, from: f32, to: f32) -> Range<usize> {
        let first = self.tops.partition_point(|top| *top <= from).saturating_sub(1);
        let end = self.tops.partition_point(|top| *top < to).min(self.all.len());
        first.min(end)..end
    }

    pub fn get(&self, index: usize) -> (&Line, f32) {
        (&self.all[index], self.tops[index])
    }

    pub fn spots(&self) -> Vec<Spot> {
        self.all.iter().filter_map(Line::spot).collect()
    }

    pub fn index_of(&self, spot: &Spot) -> Option<usize> {
        self.all.iter().position(|line| line.spot().as_ref() == Some(spot))
    }

    pub fn top_of(&self, spot: &Spot) -> Option<f32> {
        self.index_of(spot).map(|index| self.tops[index])
    }

    pub fn row(&self, target: &Target) -> Option<&Row> {
        self.all.iter().find_map(|line| match line {
            Line::Row { row, .. } if row.target == *target => Some(row),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use companion_state::{Group, Mark};

    use super::*;

    fn row(target: Target) -> Row {
        Row { name: target.id().into(), target, mark: Mark::None, pinned: false }
    }

    fn sidebar() -> Sidebar {
        let task = |id: &str| row(Target::Task(id.into()));
        Sidebar {
            bots: vec![row(Target::Bot("b".into()))],
            projects: vec![Group {
                id: "p".into(),
                name: "website".into(),
                rows: vec![task("t"), task("u")],
            }],
            has_older: true,
        }
    }

    #[test]
    fn every_line_starts_where_the_one_before_ends() {
        let lines = Lines::new(sidebar(), (true, true));
        assert_eq!(lines.tops, [0., 38., 69., 113., 142., 173., 204., 235.]);
        assert_eq!(lines.height(), 235.);
        assert_eq!(lines.top_of(&Spot::Row(Target::Task("t".into()))), Some(142.));
        assert_eq!(lines.top_of(&Spot::Older), Some(204.));
        assert_eq!(lines.spots().len(), 4);
    }

    #[test]
    fn only_lines_in_view_are_given() {
        let lines = Lines::new(sidebar(), (true, true));
        assert_eq!(lines.between(0., 500.), 0..7);
        assert_eq!(lines.between(0., 38.), 0..1);
        assert_eq!(lines.between(38., 70.), 1..3);
        assert_eq!(lines.between(144., 154.), 4..5);
        assert_eq!(lines.between(900., 1000.), 7..7);
        assert_eq!(Lines::default().between(0., 100.), 0..0);
    }

    #[test]
    fn nothing_is_called_empty_before_it_is_known() {
        let heads = [Line::Head(Section::Bots), Line::Head(Section::Tasks)];
        assert_eq!(Lines::new(Sidebar::default(), (false, false)).all, heads);
        let all = Lines::new(Sidebar::default(), (true, true)).all;
        assert!(all.contains(&Line::Empty(Section::Bots)) && all.contains(&Line::Empty(Section::Tasks)));
        let older = Sidebar { has_older: true, ..Sidebar::default() };
        assert!(!Lines::new(older, (true, true)).all.contains(&Line::Empty(Section::Tasks)));
    }
}
