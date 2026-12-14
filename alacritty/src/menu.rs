//! Searchable, transient action menu. Snapshots never persist terminal contents.
use crate::config::Action;
use winit::window::WindowId;

#[derive(Clone, Copy, Debug)]
pub enum MenuAction {
    Copy,
    Paste,
    SearchForward,
    ClearHistory,
    CreateNewWindow,
    ToggleFullscreen,
    IncreaseFontSize,
    DecreaseFontSize,
}

impl MenuAction {
    pub fn action(self) -> Action {
        match self {
            Self::Copy => Action::Copy,
            Self::Paste => Action::Paste,
            Self::SearchForward => Action::SearchForward,
            Self::ClearHistory => Action::ClearHistory,
            Self::CreateNewWindow => Action::CreateNewWindow,
            Self::ToggleFullscreen => Action::ToggleFullscreen,
            Self::IncreaseFontSize => Action::IncreaseFontSize,
            Self::DecreaseFontSize => Action::DecreaseFontSize,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Target {
    Action(MenuAction),
    Window(WindowId),
    #[cfg(unix)]
    Pane(WindowId, String),
    #[cfg(unix)]
    PaneAction(WindowId, &'static str),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub label: String,
    pub context: String,
    pub target: Target,
}

#[derive(Debug)]
pub struct Menu {
    pub generation: u64,
    pub query: String,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub loading: bool,
    pub composing: bool,
}

impl Menu {
    pub fn new(generation: u64, window: WindowId, managed: bool) -> Self {
        let mut entries = Vec::new();
        for (label, action) in [
            ("Terminal: Copy selection", MenuAction::Copy),
            ("Pane: Paste clipboard", MenuAction::Paste),
            ("Terminal: Search scrollback", MenuAction::SearchForward),
            ("Terminal: Clear scrollback", MenuAction::ClearHistory),
            ("Terminal: New window", MenuAction::CreateNewWindow),
            ("Terminal: Toggle fullscreen", MenuAction::ToggleFullscreen),
            ("Terminal: Increase font size", MenuAction::IncreaseFontSize),
            ("Terminal: Decrease font size", MenuAction::DecreaseFontSize),
        ] {
            entries.push(Entry {
                label: label.into(),
                context: String::new(),
                target: Target::Action(action),
            });
        }
        #[cfg(unix)]
        if managed {
            for (label, command) in [
                ("Pane: Split horizontally", "split-h"),
                ("Pane: Split vertically", "split-v"),
                ("Pane: Toggle zoom", "zoom"),
                ("Pane: Close focused pane", "close"),
            ] {
                entries.push(Entry {
                    label: label.into(),
                    context: String::new(),
                    target: Target::PaneAction(window, command),
                });
            }
        }
        let _ = (window, managed);
        Self {
            generation,
            entries,
            query: String::new(),
            selected: 0,
            loading: true,
            composing: false,
        }
    }

    pub fn matches(&self) -> Vec<&Entry> {
        let query = self.query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        self.entries
            .iter()
            .filter(|entry| {
                let text = format!("{} {}", entry.label, entry.context).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .collect()
    }

    pub fn input(&mut self, text: &str) {
        self.query.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(1024usize.saturating_sub(self.query.chars().count())),
        );
        self.selected = 0;
    }

    pub fn move_selection(&mut self, forward: bool) {
        let count = self.matches().len();
        self.selected = if count == 0 {
            0
        } else if forward {
            (self.selected + 1) % count
        } else {
            (self.selected + count - 1) % count
        };
    }

    pub fn rows(&self, limit: usize) -> Vec<String> {
        let mut rows = vec![
            String::from("Triterm actions and running sessions"),
            format!("Search: {}_", self.query),
        ];
        let matches = self.matches();
        let start = self.selected.saturating_sub(limit.saturating_sub(4));
        for (index, entry) in matches.iter().enumerate().skip(start).take(limit.saturating_sub(3)) {
            rows.push(format!(
                "{} {}",
                if index == self.selected { ">" } else { " " },
                entry
                    .label
                    .chars()
                    .map(|ch| if ch.is_control() { ' ' } else { ch })
                    .collect::<String>()
            ));
        }
        if matches.is_empty() {
            rows.push("No matching actions or running sessions".into());
        }
        rows.push(if self.loading {
            "Loading session text... | Esc close".into()
        } else {
            "Up/Down select | Enter run | Esc close".into()
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_matches_retained_work_and_resets_navigation() {
        let id = WindowId::from(1);
        let mut menu = Menu::new(1, id, false);
        menu.entries.push(Entry {
            label: "Session: build".into(),
            context: "old deployment Zürich".into(),
            target: Target::Window(id),
        });
        menu.input("ZÜRICH deployment");
        assert_eq!(menu.matches().len(), 1);
        assert_eq!(menu.matches()[0].label, "Session: build");
        menu.move_selection(true);
        assert_eq!(menu.selected, 0);
        menu.input(&String::from_iter([char::from(10), char::from(13)]));
        assert!(!menu.query.chars().any(char::is_control));
        menu.input("missing");
        assert!(menu.matches().is_empty());
        menu.move_selection(false);
        assert_eq!(menu.selected, 0);
    }
    #[test]
    fn navigation_wraps_and_scope_is_explicit() {
        let id = WindowId::from(1);
        let mut menu = Menu::new(1, id, false);
        menu.move_selection(false);
        assert_eq!(menu.selected, menu.entries.len() - 1);
        menu.move_selection(true);
        assert_eq!(menu.selected, 0);
        assert!(!menu.entries.iter().any(|e| e.label.contains("Split")));
        #[cfg(unix)]
        assert!(Menu::new(1, id, true).entries.iter().any(|e| e.label.contains("Split")));
    }
}
