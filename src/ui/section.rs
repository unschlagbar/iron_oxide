use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, Container, DrawInfo, ElementFlags, FlexAxis, InputResult, QueuedEvent, Ui,
        UiElement, UiEvent, UiRef, UiUnit, control,
        materials::{MSDFVertex, MatType, UiInstance},
        menu::{chevron_down, chevron_right},
        popup::build_text,
        style::line_px,
        text_layout::TextLayout,
        widget::{Focusable, Widget},
    },
};

/// Room left of the title for the chevron.
const CHEVRON: f32 = 18.0;
/// The rule's gap after the title and its lead in the accent.
const RULE_GAP: f32 = 8.0;
const RULE_LEAD: f32 = 18.0;

/// The header of a collapsible section: its title, and the body below it that
/// a click, Space or Enter shows and hides. Left closes it, Right opens it.
/// Each change reports `UiEvent::Toggle(open)`.
pub struct Section {
    pub title: String,
    pub open: bool,
    pub message: u16,
    /// Draws a line from the title to the right edge, its start in the
    /// theme's accent.
    pub rule: bool,
    layout: TextLayout,
    hovered: bool,
}

impl Section {
    pub fn new(title: impl Into<String>, open: bool) -> Self {
        Self {
            title: title.into(),
            open,
            message: 0,
            rule: false,
            layout: TextLayout::default(),
            hovered: false,
        }
    }

    /// The section: this header, named `name`, above a column of `body`.
    pub fn into_element(self, name: &'static str, body: Vec<UiElement>) -> UiElement {
        let column = || Container {
            width: UiUnit::FILL,
            height: UiUnit::Fit,
            flex_axis: FlexAxis::Vertical,
            ..Default::default()
        };
        let hidden = match self.open {
            true => ElementFlags::Transparent,
            false => ElementFlags::Transparent | ElementFlags::Disabled,
        };
        let body = UiElement::from_raw("", hidden, std::ptr::null_mut(), body, column());
        let header = UiElement::from_raw(
            name,
            ElementFlags::default(),
            std::ptr::null_mut(),
            Vec::new(),
            self,
        );
        UiElement::from_raw(
            "",
            ElementFlags::Transparent,
            std::ptr::null_mut(),
            vec![header, body],
            column(),
        )
    }

    /// Shows the section open or closed without reporting it.
    pub fn set_open(ui: &mut Ui, mut header: UiRef, open: bool) {
        let this = unsafe { header.as_mut() }.downcast_mut::<Self>();
        if this.open != open {
            this.open = open;
            Self::show_body(ui, header, open);
        }
    }

    fn show_body(ui: &mut Ui, header: UiRef, open: bool) {
        if let Some(body) = header.parent.and_then(|section| section.child(1)) {
            ui.set_shown(body, open);
        }
    }

    fn set(&mut self, element: UiRef, ui: &mut Ui, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        Self::show_body(ui, element, open);
        ui.push_event(QueuedEvent::new(
            &element,
            UiEvent::Toggle(open),
            self.message,
        ));
    }

    fn natural_width(&self, scale: f32) -> f32 {
        (CHEVRON * scale + self.layout.size.x).ceil()
    }
}

impl Widget for Section {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        build_text(&mut self.layout, &self.title, ctx);
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.row_height * ctx.scale_factor;
        control::predict(ctx, UiUnit::FILL, natural, height);
    }

    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.row_height * ctx.scale_factor;
        control::size(ctx, UiUnit::FILL, natural, height);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        control::layout(ctx);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let colors = &theme.colors;
        let pos = element.pos;
        if self.hovered {
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: colors.surface_hover,
                    border_color: Default::default(),
                    border: [0; 4],
                    pos: pos.into_i16(),
                    size: element.size,
                    corner: (theme.metrics.corner * scale) as u16,
                },
                info,
            );
        }
        let middle = pos.y + element.size.y as f32 * 0.5;
        let chevron = Vec2::new(pos.x + CHEVRON * 0.5 * scale, middle);
        let mark = control::mark_size(info);
        match self.open {
            true => chevron_down(&mut resources.ui, info, chevron, mark, colors.dim),
            false => chevron_right(&mut resources.ui, info, chevron, mark, colors.dim),
        }

        let font = self.layout.font(info.font);
        let at = Vec2::new(
            pos.x + CHEVRON * scale,
            (middle - self.layout.size.y * 0.5).round(),
        );
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        self.layout
            .push_glyphs(&mut batch, font, at, |_| colors.text);
        drop(batch);

        if self.rule {
            let start = (at.x + self.layout.size.x + RULE_GAP * scale).ceil();
            let end = pos.x + element.size.x as f32;
            let lead = (start + RULE_LEAD * scale).round().min(end);
            let y = middle.floor();
            let width = line_px(1.0, scale);
            for (from, to, color) in [(start, lead, colors.accent), (lead, end, colors.border)] {
                if to <= from {
                    continue;
                }
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color,
                        border_color: color,
                        border: [0; 4],
                        pos: Vec2::new(from, y).into_i16(),
                        size: Vec2::new(to - from, width).into_i16(),
                        corner: 0,
                    },
                    info,
                );
            }
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        control::hover(&mut self.hovered, element, ui, event);
        match event {
            UiEvent::Press(MouseButton::Left) => self.set(element, ui, !self.open),
            UiEvent::HoverEnd | UiEvent::Scroll(_) => return InputResult::None,
            _ => {}
        }
        InputResult::New
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let open = match event.logical_key {
            Key::Named(NamedKey::Space | NamedKey::Enter) => !self.open,
            Key::Named(NamedKey::ArrowLeft) => false,
            Key::Named(NamedKey::ArrowRight) => true,
            _ => return InputResult::None,
        };
        if event.state == ElementState::Pressed && !event.repeat {
            self.set(element, ui, open);
        }
        InputResult::New
    }

    fn focusable(&self) -> Focusable {
        Focusable::Ring
    }
}
