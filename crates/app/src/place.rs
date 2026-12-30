//! How the panels share the window.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Panel {
    Tree,
    View,
    History,
}

/// How wide the side panels are, in points.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Widths {
    pub tree: f32,
    pub view: f32,
    pub history: f32,
}

impl Default for Widths {
    fn default() -> Self {
        Widths { tree: 272., view: 272., history: 316. }
    }
}

/// The least they stay readable at.
const LEAST: Widths = Widths { tree: 200., view: 230., history: 250. };
/// What the panels leave to the picture.
const PICTURE: f32 = 320.;

impl Widths {
    pub fn of(&self, p: Panel) -> f32 {
        match p {
            Panel::Tree => self.tree,
            Panel::View => self.view,
            Panel::History => self.history,
        }
    }
    fn set(&mut self, p: Panel, to: f32) {
        match p {
            Panel::Tree => self.tree = to,
            Panel::View => self.view = to,
            Panel::History => self.history = to,
        }
    }

    /// The widths of the open panels in a window this wide: as chosen, or narrower where the picture would get too little.
    pub fn fit(mut self, open: &[Panel], room: f32) -> Widths {
        for &p in open {
            self.set(p, self.of(p).max(LEAST.of(p)));
        }
        let over = open.iter().map(|&p| self.of(p)).sum::<f32>() + PICTURE - room;
        let spare: f32 = open.iter().map(|&p| self.of(p) - LEAST.of(p)).sum();
        if over <= 0. || spare <= 0. {
            return self;
        }
        // Each gives up the same share of what it has to spare.
        let share = (over / spare).min(1.);
        for &p in open {
            self.set(p, self.of(p) - (self.of(p) - LEAST.of(p)) * share);
        }
        self
    }

    /// The widths after one panel is dragged to `to`. The others keep theirs, so it stops where the picture has the least it needs.
    pub fn dragged(mut self, open: &[Panel], room: f32, panel: Panel, to: f32) -> Widths {
        let others: f32 = open.iter().filter(|&&p| p != panel).map(|&p| self.of(p)).sum();
        self.set(panel, to.min(room - PICTURE - others).max(LEAST.of(panel)).round());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_give_way_to_the_picture() {
        let open = [Panel::Tree, Panel::History];
        assert_eq!(Widths::default().fit(&open, 1440.), Widths::default());
        let w = Widths::default().fit(&open, 800.);
        assert!(w.tree >= LEAST.tree && w.history >= LEAST.history && w.tree + w.history <= 800. - PICTURE + 0.01);
        assert_eq!(Widths::default().dragged(&open, 1440., Panel::Tree, 9000.).tree, 1440. - PICTURE - 316.);
    }
}
