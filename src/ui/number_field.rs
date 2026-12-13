use std::time::Instant;

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::CursorIcon,
};

use super::{BuildContext, UiElement};
use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        Container, DrawInfo, ElementBuilder, ElementFlags, KeyModifiers, QueuedEvent, StateChange,
        StateChangeCtx, TextInput, TextInputContext, Ui, UiEvent, UiRef, Unit, ValueChange,
        container::{BoxStyle, draw_box},
        expression::parse_number,
        click::ClickCounter,
        system::InputResult,
        widget::{Focusable, Widget},
    },
};

/// How far the pointer moves before a press becomes a drag, in pixels.
const DRAG_THRESHOLD: f32 = 3.0;
/// Shift scales the drag speed by this.
const FINE: f64 = 0.1;

/// A number the user drags or types.
///
/// Dragging changes the value by `speed` per pixel, Shift by a tenth of that,
/// and Ctrl snaps it to multiples of `step`. Esc during a drag cancels it. A
/// double click, or Tab, opens the text for typing an expression in `units`
/// ([`parse_number`]): Enter or a click outside commits, Esc cancels. Enter on
/// text that is not a number keeps typing and marks the field in the theme's
/// error colour; a click outside then cancels. Each change is reported as
/// [`ValueChange`] in a [`UiEvent::Value`].
///
/// The field is its `frame`, holding one [`TextInput`] that shows the value
/// and is only reachable while typing; build it with
/// [`NumberField::into_element`].
pub struct NumberField {
    pub frame: Container,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// Value change per pixel of drag.
    pub speed: f64,
    pub step: f64,
    pub decimals: usize,
    /// The units typed text may use, besides plain numbers in the field's own.
    pub units: Vec<Unit>,
    pub message: u16,
    pub interaction: Interaction,
}

/// What the pointer and keyboard are doing to the field. Public only so the
/// field can be built with `..Default::default()`.
#[derive(Default)]
pub struct Interaction {
    state: FieldState,
    clicks: ClickCounter,
    /// Enter was pressed on text that is not a number.
    invalid: bool,
}

#[derive(Clone, Copy, Default)]
enum FieldState {
    #[default]
    Idle,
    /// Pressed, not yet moved past the threshold.
    Pressed {
        at: Vec2<f32>,
    },
    Dragging {
        begin: f64,
        /// The value without Ctrl's snapping, so letting go of Ctrl resumes
        /// where the drag really is.
        raw: f64,
        last: Vec2<f32>,
    },
    Typing {
        begin: f64,
    },
}

impl NumberField {
    pub fn into_element(self, name: &'static str, mut input: TextInput) -> UiElement {
        input.text = self.format();
        input.layout.tabular_digits = true;
        input.focus_on_click = true;
        input.state_change = Some(typing_ended);
        input.on_input = Some(typed_key);
        input.message = 0;
        self.wrap_childs(name, vec![input.wrap_childs_transparent("", Vec::new())])
    }

    /// Shows `value` without reporting it, for a change that came from
    /// elsewhere, such as undo. Ignored while the user is changing the value.
    /// `element` is the number field.
    pub fn set_value(ui: &mut Ui, mut element: UiRef, value: f64) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if matches!(this.interaction.state, FieldState::Idle) && value != this.value {
            this.value = value;
            this.show(element, ui);
        }
    }

    fn format(&self) -> String {
        format!("{:.*}", self.decimals, self.value)
    }

    fn show(&self, mut element: UiRef, ui: &mut Ui) {
        let input = unsafe { element.as_mut() }.childs[0].downcast_mut::<TextInput>();
        input.set_new(self.format());
        ui.layout_changed();
    }

    fn report(&self, element: UiRef, ui: &mut Ui, change: ValueChange) {
        ui.push_event(QueuedEvent::new(
            &element,
            UiEvent::Value(change),
            self.message,
        ));
    }

    fn begin_drag(&mut self, element: UiRef, ui: &mut Ui, at: Vec2<f32>) {
        self.interaction.state = FieldState::Dragging {
            begin: self.value,
            raw: self.value,
            last: at,
        };
        self.report(element, ui, ValueChange::Begin(self.value));
        ui.request_pointer_lock();
    }

    fn drag(&mut self, element: UiRef, ui: &mut Ui, dx: f64) {
        let FieldState::Dragging { raw, .. } = &mut self.interaction.state else {
            return;
        };
        let speed = if ui.modifiers.contains(KeyModifiers::Shift) {
            self.speed * FINE
        } else {
            self.speed
        };
        *raw = (*raw + dx * speed).clamp(self.min, self.max);
        let value = if ui.modifiers.contains(KeyModifiers::Ctrl) {
            ((*raw / self.step).round() * self.step).clamp(self.min, self.max)
        } else {
            *raw
        };
        if value != self.value {
            self.value = value;
            self.show(element, ui);
            self.report(element, ui, ValueChange::Preview(value));
        }
    }

    fn end_drag(&mut self, element: UiRef, ui: &mut Ui, cancel: bool) {
        let FieldState::Dragging { begin, .. } = self.interaction.state else {
            return;
        };
        self.interaction.state = FieldState::Idle;
        ui.release_pointer_lock();
        if cancel {
            self.value = begin;
            self.show(element, ui);
            self.report(element, ui, ValueChange::Cancel(begin));
        } else {
            self.report(element, ui, ValueChange::Commit(self.value));
        }
    }

    fn click(&mut self, element: UiRef, ui: &mut Ui, at: Vec2<f32>) {
        if self.interaction.clicks.click(at, Instant::now()) == 2 {
            self.start_typing(element, ui);
        }
    }

    fn start_typing(&mut self, mut element: UiRef, ui: &mut Ui) {
        self.interaction.state = FieldState::Typing { begin: self.value };
        self.report(element, ui, ValueChange::Begin(self.value));
        let child = &mut unsafe { element.as_mut() }.childs[0];
        child.flags.remove(ElementFlags::Transparent);
        let child_ref = UiRef::new(child);
        let input = child.downcast_mut::<TextInput>();
        input.focus(ui, child_ref);
        input.select_all();
        ui.color_changed();
    }

    fn end_typing(&mut self, mut element: UiRef, ui: &mut Ui, change: StateChange) {
        let FieldState::Typing { begin } = self.interaction.state else {
            return;
        };
        self.interaction.state = FieldState::Idle;
        if std::mem::take(&mut self.interaction.invalid) {
            ui.color_changed();
        }
        let child = &mut unsafe { element.as_mut() }.childs[0];
        child.flags.insert(ElementFlags::Transparent);
        let typed = parse_number(&child.downcast_mut::<TextInput>().text, &self.units);

        match typed {
            Some(value) if !matches!(change, StateChange::Escape) => {
                self.value = value.clamp(self.min, self.max);
                self.report(element, ui, ValueChange::Commit(self.value));
            }
            _ => {
                self.value = begin;
                self.report(element, ui, ValueChange::Cancel(begin));
            }
        }
        // Also when committing: the typed text becomes the formatted value.
        self.show(element, ui);
    }
}

/// The `on_input` of a number field's input: Enter commits only a number,
/// and any other key clears the mark of one that was not.
fn typed_key(ctx: &mut TextInputContext) {
    let mut parent = ctx
        .element
        .parent
        .expect("a number field's input has the field as parent");
    let field = unsafe { parent.as_mut() }.downcast_mut::<NumberField>();
    match &ctx.event.logical_key {
        Key::Named(NamedKey::Enter) => {
            let input = unsafe { ctx.element.as_mut() }.downcast_mut::<TextInput>();
            if parse_number(&input.text, &field.units).is_some() {
                ctx.submit = StateChange::Submit;
            } else {
                field.interaction.invalid = true;
                ctx.used = true;
                ctx.ui.color_changed();
            }
        }
        Key::Named(NamedKey::Escape) => ctx.submit = StateChange::Escape,
        _ if field.interaction.invalid => {
            field.interaction.invalid = false;
            ctx.ui.color_changed();
        }
        _ => {}
    }
}

/// The `state_change` of a number field's input.
fn typing_ended(ctx: StateChangeCtx) {
    if matches!(ctx.change, StateChange::Focus) {
        return;
    }
    let mut parent = ctx
        .element
        .parent
        .expect("a number field's input has the field as parent");
    let field = unsafe { parent.as_mut() }.downcast_mut::<NumberField>();
    field.end_typing(parent, ctx.ui, ctx.change);
}

impl Widget for NumberField {
    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        self.frame.build_layout(childs, context);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        self.frame.build_size(childs, context);
    }

    fn predict_size(&mut self, context: &mut BuildContext) {
        self.frame.predict_size(context);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        if self.interaction.invalid {
            let frame = &self.frame;
            let style = BoxStyle {
                color: frame.color,
                border_color: info.theme.colors.error,
                border: frame.border.map(|b| b.max(1)),
                corner: frame.corner[0],
                shadow: &frame.shadow,
            };
            draw_box(element, resources, info, style);
        } else {
            self.frame.draw_data(element, resources, info);
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        if let FieldState::Typing { .. } = self.interaction.state {
            return InputResult::None;
        }
        let cursor = ui.cursor_pos.into_f32();

        match (event, self.interaction.state) {
            (UiEvent::Press(MouseButton::Left), FieldState::Idle) => {
                ui.selection.set_capture(element);
                self.interaction.state = FieldState::Pressed { at: cursor };
            }
            (UiEvent::Move, FieldState::Pressed { at }) => {
                let moved = cursor - at;
                if moved.x.abs() > DRAG_THRESHOLD || moved.y.abs() > DRAG_THRESHOLD {
                    self.begin_drag(element, ui, cursor);
                }
            }
            (UiEvent::Move, FieldState::Dragging { begin, raw, last }) => {
                self.interaction.state = FieldState::Dragging {
                    begin,
                    raw,
                    last: cursor,
                };
                self.drag(element, ui, (cursor.x - last.x) as f64);
            }
            (UiEvent::Motion(dx, _), FieldState::Dragging { .. }) => self.drag(element, ui, dx),
            (UiEvent::Release(MouseButton::Left), FieldState::Pressed { .. }) => {
                self.interaction.state = FieldState::Idle;
                self.click(element, ui, cursor);
            }
            (UiEvent::Release(MouseButton::Left), FieldState::Dragging { .. }) => {
                self.end_drag(element, ui, false);
            }
            (UiEvent::CaptureLost, FieldState::Dragging { .. }) => {
                self.end_drag(element, ui, true);
            }
            (UiEvent::CaptureLost, FieldState::Pressed { .. }) => {
                self.interaction.state = FieldState::Idle;
            }
            (UiEvent::Focus, FieldState::Idle) => self.start_typing(element, ui),
            (UiEvent::Move, _) => {}
            _ => return InputResult::None,
        }

        ui.cursor_icon = CursorIcon::EwResize;
        InputResult::New
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if let FieldState::Dragging { .. } = self.interaction.state
            && event.state == ElementState::Pressed
            && event.logical_key == Key::Named(NamedKey::Escape)
        {
            ui.selection.captured = None;
            self.end_drag(element, ui, true);
            InputResult::New
        } else {
            InputResult::None
        }
    }

    /// Tab starts typing, and the focus passes to the text.
    fn focusable(&self) -> Focusable {
        Focusable::Caret
    }
}

impl Default for NumberField {
    fn default() -> Self {
        Self {
            frame: Container::default(),
            value: 0.0,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            speed: 0.1,
            step: 1.0,
            decimals: 2,
            units: Vec::new(),
            message: 0,
            interaction: Interaction::default(),
        }
    }
}
