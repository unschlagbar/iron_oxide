use crate::graphics::formats::RGBA;

/// How the widgets look. The application provides it when it creates the
/// [`Ui`](crate::ui::Ui); widgets read it from `BuildContext` and `DrawInfo`.
#[derive(Clone, Debug)]
pub struct Theme {
    pub colors: Palette,
    pub metrics: Metrics,
}

#[derive(Clone, Debug)]
pub struct Palette {
    /// Fields, controls and menus.
    pub surface: RGBA,
    pub surface_hover: RGBA,
    pub border: RGBA,
    pub border_hover: RGBA,
    /// What is on, chosen or highlighted.
    pub accent: RGBA,
    /// Marks drawn on the accent: a check, a switch's knob.
    pub on_accent: RGBA,
    /// A switch that is off.
    pub track: RGBA,
    pub text: RGBA,
    /// Secondary text and marks: shortcuts, chevrons.
    pub dim: RGBA,
    pub disabled: RGBA,
    pub tooltip: RGBA,
    pub tooltip_border: RGBA,
    /// The ring around the element with the keyboard focus.
    pub focus: RGBA,
    /// What the user has to correct, such as text that is not a number.
    pub error: RGBA,
    /// Under menus.
    pub shadow: RGBA,
}

/// The size text is laid out at: a role the theme gives a size, so a theme
/// change resizes it, or a fixed size in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FontSize {
    #[default]
    Body,
    Small,
    /// Icons, which are glyphs of the font.
    Icon,
    Px(f32),
}

impl FontSize {
    /// In logical pixels.
    pub fn resolve(self, metrics: &Metrics) -> f32 {
        match self {
            Self::Body => metrics.font_size,
            Self::Small => metrics.small_font_size,
            Self::Icon => metrics.icon_size,
            Self::Px(size) => size,
        }
    }
}

/// Sizes in logical pixels.
#[derive(Clone, Debug)]
pub struct Metrics {
    /// [`FontSize::Body`]: labels, fields, controls and menus.
    pub font_size: f32,
    /// [`FontSize::Small`]: tooltips.
    pub small_font_size: f32,
    /// [`FontSize::Icon`]: the em size icons are drawn at.
    pub icon_size: f32,
    /// Dropdowns and segmented controls.
    pub control_height: f32,
    /// The side of a toolbar's square buttons.
    pub tool_button: f32,
    /// Menu items, toggles and section headers.
    pub row_height: f32,
    pub corner: f32,
    /// Menus and tooltips.
    pub popup_corner: f32,
    /// The strip a scrollbar takes beside the content.
    pub scrollbar: f32,
    /// The space between a splitter's panes.
    pub divider: f32,
}
