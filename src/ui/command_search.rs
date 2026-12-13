//! A search over a list of rows, as a command palette: what is typed filters
//! the rows by label, and Enter chooses one. See [`Ui::open_search`].

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, ElementFlags, InputResult, ListRow, ListView, QueuedEvent, Theme,
        Ui, UiElement, UiEvent, UiRef,
        search_panel::{self, LIST, Placement, part},
        widget::Widget,
    },
};

/// The panel's largest size, in logical pixels.
const SIZE: Vec2<f32> = Vec2 { x: 520.0, y: 380.0 };
const KEYS: &str = "Enter runs   Up and Down choose   Esc closes";

pub(crate) struct CommandSearch {
    rows: Vec<ListRow>,
    /// Each row's label in lower case, which what is typed is matched against.
    keys: Vec<String>,
    /// The rows shown, as indices into `rows`.
    shown: Vec<usize>,
    message: u16,
}

impl CommandSearch {
    /// The search's tree: the window-wide root that holds the panel.
    pub fn element(title: &str, rows: Vec<ListRow>, message: u16, theme: &Theme) -> UiElement {
        let panel = search_panel::panel(title, "Search", KEYS, theme);
        let search = Self {
            keys: rows.iter().map(|row| row.label.to_lowercase()).collect(),
            rows,
            shown: Vec::new(),
            message,
        };
        UiElement::from_raw(
            "",
            ElementFlags::empty(),
            std::ptr::null_mut(),
            vec![panel],
            search,
        )
    }

    /// Runs once the search is a root: lists every row.
    pub fn opened(ui: &mut Ui, mut root: UiRef) {
        search_panel::opened(ui, root);
        unsafe { root.as_mut() }.downcast_mut::<Self>().refresh(ui, root);
    }

    /// Shows the rows matching what is typed, the best one highlighted.
    fn refresh(&mut self, ui: &mut Ui, root: UiRef) {
        let typed = search_panel::typed(root).to_lowercase();
        self.shown = search_panel::matching(self.keys.iter().map(String::as_str), &typed);
        let rows = self.shown.iter().map(|&i| self.rows[i].clone()).collect();
        let highlight = (!self.shown.is_empty()).then_some(0);
        ListView::set_rows(ui, part(root, LIST), rows, highlight);
        let hint = if self.shown.is_empty() { "Nothing matches" } else { KEYS };
        search_panel::set_hint(ui, root, hint);
    }

    /// Chooses the highlighted row.
    fn activate(&mut self, ui: &mut Ui, root: UiRef) {
        let Some(&row) = search_panel::highlighted(root).and_then(|i| self.shown.get(i)) else {
            return;
        };
        ui.push_event(QueuedEvent::new(&root, UiEvent::Choice(row), self.message));
        ui.close_dialog();
    }
}

impl Widget for CommandSearch {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        ctx.predict(ctx.available_space);
    }

    fn build_size(&mut self, childs: &mut [UiElement], ctx: &mut BuildContext) {
        search_panel::build_size(childs, ctx, SIZE);
    }

    fn build_layout(&mut self, childs: &mut [UiElement], ctx: &mut BuildContext) {
        search_panel::build_layout(childs, ctx, SIZE, Placement::Top);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        search_panel::draw_scrim(element, resources, info);
    }

    /// The pointer anywhere stops here, and so do the reports of the field
    /// and the list; a press outside the panel closes the search.
    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        match event {
            UiEvent::TextInput => self.refresh(ui, element),
            UiEvent::UnFocus => search_panel::focus_field(ui, element),
            UiEvent::Submit => self.activate(ui, element),
            UiEvent::Press(MouseButton::Left | MouseButton::Right)
                if !element.as_ref().childs[0].is_in(ui.cursor_pos) =>
            {
                ui.close_dialog();
            }
            _ => {}
        }
        InputResult::New
    }

    /// Every key ends here while the search is open; see `Ui::key_input`.
    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed {
            return InputResult::New;
        }
        match event.logical_key {
            Key::Named(NamedKey::Escape) => ui.close_dialog(),
            Key::Named(NamedKey::Enter) => self.activate(ui, element),
            Key::Named(
                NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::PageUp | NamedKey::PageDown,
            ) => {
                let mut list = part(element, LIST);
                unsafe { list.as_mut() }.handle_key(ui, event);
            }
            _ => {}
        }
        InputResult::New
    }
}
