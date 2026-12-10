use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::ui::style::line_px;
use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, InputResult, KeyModifiers, MenuEntry, QueuedEvent, Ui, UiElement,
        UiEvent, UiRef, UiUnit, control,
        materials::{MSDFVertex, MatType, UiInstance},
        events::Recipient,
        menu::{MenuPanel, chevron_down},
        popup::{Anchor, build_text},
        text_layout::TextLayout,
        widget::{Focusable, Widget},
    },
};

/// Sizes in logical pixels.
const PADDING: f32 = 8.0;
/// Room right of the label for the chevron.
const CHEVRON: f32 = 22.0;

/// One of a list of options, chosen from a menu it opens. Choosing one, or Up
/// and Down while focused, reports `UiEvent::Choice`.
pub struct Dropdown {
    pub options: Vec<String>,
    pub selected: usize,
    pub width: UiUnit,
    pub message: u16,
    label: TextLayout,
    /// The label shows another option than the one laid out.
    stale: bool,
    hovered: bool,
}

impl Dropdown {
    pub fn new(options: &[&str], selected: usize) -> Self {
        Self {
            options: options.iter().map(|o| o.to_string()).collect(),
            selected,
            width: UiUnit::FILL,
            message: 0,
            label: TextLayout::default(),
            stale: true,
            hovered: false,
        }
    }

    /// Shows `selected` without reporting it.
    pub fn set_selected(ui: &mut Ui, mut element: UiRef, selected: usize) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.selected != selected {
            this.selected = selected;
            this.stale = true;
            ui.layout_changed();
        }
    }

    fn natural_width(&self, scale: f32) -> f32 {
        (self.label.size.x + (PADDING + CHEVRON) * scale).ceil()
    }

    fn choose(&mut self, element: UiRef, ui: &mut Ui, i: usize) {
        if i == self.selected || i >= self.options.len() {
            return;
        }
        self.selected = i;
        self.stale = true;
        ui.layout_changed();
        ui.push_event(QueuedEvent::new(&element, UiEvent::Choice(i), self.message));
    }

    fn open(&self, element: UiRef, ui: &mut Ui, keyboard: bool) {
        let entries = self
            .options
            .iter()
            .enumerate()
            .map(|(i, option)| {
                MenuEntry::item(option.as_str(), i as u16).checked(i == self.selected)
            })
            .collect();
        let size = element.size.into_f32();
        let panel = MenuPanel::new(
            entries,
            Anchor::below(element.pos, size),
            0,
            Recipient::Element(element.id),
            size.x,
        );
        let panel = match keyboard {
            true => panel.highlighting(Some(self.selected)),
            false => panel,
        };
        ui.queue_menu(panel, 0);
    }
}

impl Widget for Dropdown {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        let text = self.options.get(self.selected).map_or("", String::as_str);
        if std::mem::take(&mut self.stale) {
            self.label.build(text, ctx);
        } else {
            build_text(&mut self.label, text, ctx);
        }
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.control_height * ctx.scale_factor;
        control::predict(ctx, self.width, natural, height);
    }

    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.control_height * ctx.scale_factor;
        control::size(ctx, self.width, natural, height);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        control::layout(ctx);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let colors = &theme.colors;
        let pos = element.pos;
        let size = element.size.into_f32();
        let (fill, border) = match self.hovered {
            true => (colors.surface_hover, colors.border_hover),
            false => (colors.surface, colors.border),
        };
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: fill,
                border_color: border,
                border: [line_px(1.0, scale) as u8; 4],
                pos: pos.into_i16(),
                size: element.size,
                corner: (theme.metrics.corner * scale) as u16,
            },
            info,
        );
        let middle = pos.y + size.y * 0.5;
        let chevron = Vec2::new(pos.x + size.x - CHEVRON * 0.5 * scale, middle);
        let mark = control::mark_size(info);
        chevron_down(&mut resources.ui, info, chevron, mark, colors.dim);

        let font = self.label.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        let at = Vec2::new(
            pos.x + PADDING * scale,
            (middle - self.label.size.y * 0.5).round(),
        );
        self.label
            .push_glyphs(&mut batch, font, at, |_| colors.text);
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        control::hover(&mut self.hovered, element, ui, event);
        match event {
            UiEvent::Press(MouseButton::Left) => self.open(element, ui, false),
            UiEvent::Menu(i) => self.choose(element, ui, i as usize),
            UiEvent::HoverEnd | UiEvent::Scroll(_) => return InputResult::None,
            _ => {}
        }
        InputResult::New
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let alt = ui.modifiers.contains(KeyModifiers::Alt);
        let pressed = event.state == ElementState::Pressed;
        match event.logical_key {
            Key::Named(NamedKey::Space | NamedKey::Enter) => {
                if pressed && !event.repeat {
                    self.open(element, ui, true);
                }
            }
            Key::Named(NamedKey::ArrowDown) if alt => {
                if pressed {
                    self.open(element, ui, true);
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if pressed {
                    self.choose(element, ui, self.selected + 1);
                }
            }
            Key::Named(NamedKey::ArrowUp) => {
                if pressed && self.selected > 0 {
                    self.choose(element, ui, self.selected - 1);
                }
            }
            _ => return InputResult::None,
        }
        InputResult::New
    }

    fn focusable(&self) -> Focusable {
        Focusable::Ring
    }
}
