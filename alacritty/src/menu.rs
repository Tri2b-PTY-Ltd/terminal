//! Searchable, transient action menu. Snapshots never persist terminal contents.
use std::collections::HashMap;

use crate::config::Action;
use crate::string::{ShortenDirection, StrShortener};
use winit::event::{ElementState, Modifiers, MouseButton};
use winit::window::WindowId;

/// Keep ingress observations separate from the terminal's FIFO-dispatched state.
#[derive(Default)]
pub struct InputState {
    pub modifiers: Modifiers,
    pub terminal_modifiers: Modifiers,
    mouse_owners: HashMap<MouseButton, bool>,
}

impl InputState {
    pub fn set_menu_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// Whether this event belongs to the modal rather than the terminal.
    pub fn capture_mouse(&mut self, open: bool, state: ElementState, button: MouseButton) -> bool {
        match state {
            ElementState::Pressed => *self.mouse_owners.entry(button).or_insert(open),
            ElementState::Released => self.mouse_owners.remove(&button).unwrap_or(open),
        }
    }
}

/// Renderer cells, including a spacer after each wide glyph.
pub fn text(row: &str, columns: usize) -> StrShortener<'_> {
    StrShortener::new(row, columns, ShortenDirection::Right, None)
}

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

/// Remember the user-selected text size in logical pixels across launches.
pub fn saved_font_size() -> Option<f32> {
    let path = Theme::path()?.with_file_name("font-size");
    let size: f32 = std::fs::read_to_string(path).ok()?.trim().parse().ok()?;
    (size.is_finite() && (2.0..=200.0).contains(&size)).then_some(size)
}

pub fn save_font_size(size: Option<f32>) -> std::io::Result<()> {
    let path = Theme::path().ok_or_else(|| std::io::Error::other("No configuration directory"))?
        .with_file_name("font-size");
    if let Some(size) = size {
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, format!("{size}\n"))
    } else {
        match std::fs::remove_file(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

/// Built-in terminal colour schemes selected from the action menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    fn path() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| home::home_dir().map(|p| p.join(".config")))?;
        Some(base.join("triterm").join("theme"))
    }

    pub fn load() -> Option<Self> {
        match std::fs::read_to_string(Self::path()?).ok()?.trim() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn save(self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("No configuration directory"))?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, match self {
            Self::Light => "light\n",
            Self::Dark => "dark\n",
        })
    }

    pub fn apply(self, config: &mut crate::config::UiConfig) {
        use crate::display::color::Rgb;
        config.colors = crate::config::color::Colors::default();
        if self == Self::Light {
            let colors = &mut config.colors;
            colors.primary.background = Rgb::new(0xfa, 0xfa, 0xfa);
            colors.primary.foreground = Rgb::new(0x24, 0x24, 0x24);
            colors.normal.white = Rgb::new(0x40, 0x40, 0x40);
            colors.normal.red = Rgb::new(0xa3, 0x15, 0x15);
            colors.normal.green = Rgb::new(0x26, 0x6d, 0x2c);
            colors.normal.yellow = Rgb::new(0x80, 0x60, 0x00);
            colors.normal.blue = Rgb::new(0x00, 0x50, 0xa4);
            colors.normal.magenta = Rgb::new(0x83, 0x35, 0x91);
            colors.normal.cyan = Rgb::new(0x00, 0x68, 0x70);
            colors.bright = crate::config::color::BrightColors {
                black: Rgb::new(0x65, 0x65, 0x65),
                red: colors.normal.red,
                green: colors.normal.green,
                yellow: colors.normal.yellow,
                blue: colors.normal.blue,
                magenta: colors.normal.magenta,
                cyan: colors.normal.cyan,
                white: Rgb::new(0x30, 0x30, 0x30),
            };
        }
    }
}

#[derive(Clone, Debug)]
pub enum Target {
    Action(MenuAction),
    Theme(Theme),
    Window(WindowId),
    #[cfg(unix)]
    Pane(WindowId, String),
    #[cfg(unix)]
    PaneAction(WindowId, &'static str),
    /// Informational row; selecting it does nothing.
    Note,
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
        for (label, theme) in [("Theme: Light", Theme::Light), ("Theme: Dark", Theme::Dark)] {
            entries.push(Entry {
                label: label.into(),
                context: String::new(),
                target: Target::Theme(theme),
            });
        }
        #[cfg(unix)]
        if managed {
            for (label, command) in [
                ("Pane: Split horizontally", "split-h"),
                ("Pane: Split vertically", "split-v"),
                ("Pane: Toggle zoom", "zoom"),
                ("Pane: Close focused pane", "close"),
                ("Pane: Jump to previous shell prompt", "prev-prompt"),
                ("Pane: Jump to next shell prompt", "next-prompt"),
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

    /// Entries matching every query word. Panes needing attention come first, then
    /// entries whose label matches before entries matching only retained content.
    pub fn matches(&self) -> Vec<&Entry> {
        let query = self.query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        let mut matches: Vec<(u8, &Entry)> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let label = entry.label.to_lowercase();
                let text = format!("{label} {}", entry.context.to_lowercase());
                if !words.iter().all(|word| text.contains(word)) {
                    return None;
                }
                let rank = if entry.label.starts_with("Pane [attention]") {
                    0
                } else if words.iter().all(|word| label.contains(word)) {
                    1
                } else {
                    2
                };
                Some((rank, entry))
            })
            .collect();
        matches.sort_by_key(|(rank, _)| *rank);
        matches.into_iter().map(|(_, entry)| entry).collect()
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
    use winit::keyboard::ModifiersState;

    #[test]
    fn theme_choices_are_searchable_and_apply_contrasting_colors() {
        let mut menu = Menu::new(1, WindowId::dummy(), false);
        menu.input("theme light");
        assert!(matches!(menu.matches()[0].target, Target::Theme(Theme::Light)));
        let mut config = crate::config::UiConfig::default();
        Theme::Light.apply(&mut config);
        assert_eq!(
            config.colors.primary.background,
            crate::display::color::Rgb::new(0xfa, 0xfa, 0xfa)
        );
        Theme::Dark.apply(&mut config);
        assert_eq!(config.colors, crate::config::color::Colors::default());
    }

    #[test]
    fn ingress_modifier_release_preserves_queued_command_key() {
        let command = Modifiers::from(ModifiersState::SUPER);
        let mut input = InputState::default();
        // The previous batch ended with Command held. This batch receives C,
        // then Command release, before the terminal consumes the C event.
        input.set_menu_modifiers(command);
        input.terminal_modifiers = command;
        let queued = [None, Some(Modifiers::default())];
        input.set_menu_modifiers(Modifiers::default());
        assert!(input.modifiers.state().is_empty());
        for event in queued {
            match event {
                Some(modifiers) => input.terminal_modifiers = modifiers,
                None => assert!(input.terminal_modifiers.state().super_key()),
            }
        }
        assert!(input.terminal_modifiers.state().is_empty());
    }

    #[test]
    fn ingress_modifier_press_opens_menu_before_fifo_dispatch() {
        let mut input = InputState::default();
        let command = Modifiers::from(ModifiersState::SUPER);
        input.set_menu_modifiers(command);
        // A subsequent shortcut in the same batch sees Command immediately,
        // while earlier terminal events still see their original modifiers.
        assert!(input.modifiers.state().super_key());
        assert!(input.terminal_modifiers.state().is_empty());
        input.terminal_modifiers = command;
        assert!(input.terminal_modifiers.state().super_key());
    }

    #[test]
    fn terminal_press_release_survives_menu_toggle_in_one_batch() {
        let mut input = InputState::default();
        let mut queued = Vec::new();
        for (open, state) in [(false, ElementState::Pressed), (true, ElementState::Released)] {
            if !input.capture_mouse(open, state, MouseButton::Left) {
                queued.push(state);
            }
        }
        // Close the menu, then drain the batch before a cursor move. Both
        // events reach terminal processing so no held button remains.
        assert_eq!(queued, [ElementState::Pressed, ElementState::Released]);
        let mut button = ElementState::Released;
        for state in queued {
            button = state;
        }
        assert_eq!(button, ElementState::Released);
    }

    #[test]
    fn menu_press_release_stays_captured_after_close() {
        let mut input = InputState::default();
        assert!(input.capture_mouse(true, ElementState::Pressed, MouseButton::Left));
        assert!(input.capture_mouse(false, ElementState::Released, MouseButton::Left));
        assert!(!input.capture_mouse(false, ElementState::Pressed, MouseButton::Left));
        assert!(!input.capture_mouse(false, ElementState::Released, MouseButton::Left));
    }

    #[test]
    fn simultaneous_buttons_keep_independent_owners() {
        let mut input = InputState::default();
        assert!(!input.capture_mouse(false, ElementState::Pressed, MouseButton::Left));
        assert!(input.capture_mouse(true, ElementState::Pressed, MouseButton::Right));
        assert!(input.capture_mouse(true, ElementState::Pressed, MouseButton::Other(4)));
        assert!(!input.capture_mouse(true, ElementState::Released, MouseButton::Left));
        assert!(input.capture_mouse(false, ElementState::Released, MouseButton::Right));
        assert!(input.capture_mouse(false, ElementState::Released, MouseButton::Other(4)));
    }

    #[test]
    fn menu_text_reserves_wide_spacers_and_clips_by_cells() {
        assert_eq!(text("中abc", 5).collect::<Vec<_>>(), ['中', ' ', 'a', 'b', 'c']);
        assert_eq!(text("中abc", 5).nth(2), Some('a'));
        assert_eq!(text("中abc", 1).collect::<String>(), "");
        assert_eq!(text("中abc", 2).collect::<String>(), "中 ");
        assert_eq!(text("中abc", 0).collect::<String>(), "");
    }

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
    fn attention_panes_rank_first_then_label_before_content() {
        let id = WindowId::from(1);
        let mut menu = Menu::new(1, id, false);
        menu.entries.clear();
        for (label, context) in [
            ("Pane: s:0.0 | shell", "build agent finished"),
            ("Pane: s:0.1 | agent", ""),
            ("Pane [attention]: s:0.2 | other", "waiting on agent"),
        ] {
            menu.entries.push(Entry {
                label: label.into(),
                context: context.into(),
                target: Target::Window(id),
            });
        }
        menu.input("agent");
        let labels: Vec<_> = menu.matches().iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Pane [attention]: s:0.2 | other", "Pane: s:0.1 | agent", "Pane: s:0.0 | shell"]
        );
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
