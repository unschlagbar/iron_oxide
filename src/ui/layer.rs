/// Where a root element draws, bottom to top. A layer is drawn and hit-tested
/// whole above the ones before it, whatever the depth of its elements, so a
/// popup covers every panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    #[default]
    Base,
    /// Between the panels and popups: where an application draws content
    /// anchored in its own space, such as labels on a 3D model.
    Overlay,
    Popup,
    Tooltip,
    Drag,
}

/// The z values of one layer. Children sit 10 above their parent, so a layer
/// holds trees up to 600 levels deep.
const SPAN: i16 = 6000;

impl Layer {
    pub const ALL: [Self; 5] = [
        Self::Base,
        Self::Overlay,
        Self::Popup,
        Self::Tooltip,
        Self::Drag,
    ];

    pub(crate) const fn root_z(self) -> i16 {
        self as i16 * SPAN + 10
    }

    pub(crate) fn of_z(z: i16) -> Self {
        Self::ALL[(z.max(0) / SPAN) as usize]
    }
}
