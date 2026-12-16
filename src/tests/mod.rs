mod click;
mod command_search;
mod file_dialog;
mod font;
mod keys;
mod layer;
mod list_view;
mod expression;
mod number_field;
mod popup;
#[cfg(ui_ref_check)]
mod ref_check;
mod scroll_panel;
mod serial;
mod splitter;
mod text_edit;

/// A theme for tests that build a `Ui`; its colours are never looked at.
fn theme() -> crate::ui::Theme {
    use crate::{
        graphics::formats::RGBA,
        ui::{Metrics, Palette, Theme},
    };

    let color = RGBA::ZERO;
    Theme {
        colors: Palette {
            surface: color,
            surface_hover: color,
            border: color,
            border_hover: color,
            accent: color,
            on_accent: color,
            track: color,
            text: color,
            dim: color,
            disabled: color,
            tooltip: color,
            tooltip_border: color,
            focus: color,
            error: color,
            shadow: color,
        },
        metrics: Metrics {
            font_size: 13.0,
            small_font_size: 12.0,
            icon_size: 16.0,
            control_height: 28.0,
            tool_button: 32.0,
            row_height: 24.0,
            corner: 4.0,
            popup_corner: 6.0,
            scrollbar: 10.0,
            divider: 5.0,
        },
    }
}
