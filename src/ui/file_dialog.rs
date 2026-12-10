//! A dialog that chooses a file to open or a name to save to, keyboard
//! first: the path is typed, the folder it names is listed, filtered by the
//! name being typed, and Tab completes it. See [`Ui::open_file_dialog`].

use std::{
    fs,
    path::{MAIN_SEPARATOR, Path, PathBuf},
};

use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, Container, DrawInfo, ElementBuilder, ElementFlags, FlexAxis, InputResult,
        KeyModifiers, ListRow, ListView, QueuedEvent, Shadow, Text, TextInput, TextInputContext,
        Theme, Ui, UiElement, UiEvent, UiRect, UiRef, UiUnit,
        materials::{MatType, UiInstance},
        units::FlexAlign,
        widget::Widget,
    },
};

/// The panel's size, its margin to the window, its padding and the gaps
/// between its parts, in logical pixels.
const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 440.0;
const MARGIN: f32 = 24.0;
const PADDING: f32 = 14.0;
const GAP: f32 = 10.0;
const SHADOW_OFFSET: i16 = 4;
const SHADOW_BLUR: u16 = 24;

/// The children of the panel, the dialog's one child, after the title.
const FIELD: usize = 1;
const LIST: usize = 2;
const HINT: usize = 3;

const OPEN_KEYS: &str = "Enter opens   Tab completes   Alt+Up goes up   Esc cancels";
const SAVE_KEYS: &str = "Enter saves   Tab completes   Alt+Up goes up   Esc cancels";

/// What the file dialog asks for.
#[derive(Clone, Debug)]
pub struct FileRequest {
    pub title: String,
    /// The folder it opens in.
    pub directory: PathBuf,
    /// The extensions of the files it lists, in lower case and without the
    /// dot; folders are always listed. Empty lists every file.
    pub extensions: &'static [&'static str],
    /// The file name the path starts with, after the folder.
    pub name: String,
    /// It asks for a name to write to: Enter takes the name typed, with the
    /// first extension added when it has none of them, and a file is only
    /// highlighted when named exactly or moved to.
    pub save: bool,
}

pub(crate) struct FileDialog {
    request: FileRequest,
    message: u16,
    /// The folder part of the path the entries were read for, as typed.
    listed: Option<String>,
    /// Whether that folder could not be read.
    unreadable: bool,
    /// Its entries, folders first, then by name.
    entries: Vec<Entry>,
    /// The entries shown, as indices into `entries`: the ones whose name
    /// starts with the name typed, then the ones that contain it.
    shown: Vec<usize>,
}

enum Target {
    /// A folder to list, as the path to type.
    Folder(String),
    File(PathBuf),
    Nothing,
}

struct Entry {
    name: String,
    /// The name in lower case, which the typed name is matched against.
    key: String,
    folder: bool,
    /// In bytes.
    size: u64,
}

impl FileDialog {
    /// The dialog's tree: the window-wide root that holds the panel.
    pub fn element(request: FileRequest, message: u16, theme: &Theme) -> UiElement {
        let colors = &theme.colors;
        let metrics = &theme.metrics;
        let text = |text: &str, color: RGBA| Text {
            text: text.into(),
            color,
            ..Default::default()
        };
        let title = text(&request.title, colors.text).wrap_transparent("");
        let mut input = TextInput::default();
        input.color = colors.text;
        input.placeholder = "Path";
        input.placeholder_color = colors.disabled;
        input.on_input = Some(field_keys);
        let field = Container {
            width: UiUnit::FILL,
            height: UiUnit::Fit,
            margin: UiRect {
                top: UiUnit::Px(GAP),
                ..Default::default()
            },
            padding: UiRect::axes(UiUnit::Px(7.0), UiUnit::Px(9.0)),
            color: colors.surface_hover,
            border_color: colors.focus,
            border: [1; 4],
            corner: [UiUnit::Px(metrics.corner); 4],
            ..Default::default()
        }
        .wrap_childs_transparent("", vec![input.wrap()]);
        let list = Container {
            width: UiUnit::FILL,
            height: UiUnit::Fill(1.0),
            margin: UiRect {
                top: UiUnit::Px(GAP),
                ..Default::default()
            },
            border_color: colors.border,
            border: [1; 4],
            corner: [UiUnit::Px(metrics.corner); 4],
            ..Default::default()
        }
        .wrap_childs_transparent("", vec![ListView::default().wrap()]);
        let hint = Text {
            margin: UiRect {
                top: UiUnit::Px(GAP),
                ..Default::default()
            },
            ..text(keys(&request), colors.dim)
        }
        .wrap_transparent("");
        let panel = Container {
            width: UiUnit::FILL,
            height: UiUnit::FILL,
            padding: UiRect::all(UiUnit::Px(PADDING)),
            flex_axis: FlexAxis::Vertical,
            color: colors.surface,
            border_color: colors.border,
            border: [1; 4],
            corner: [UiUnit::Px(metrics.popup_corner); 4],
            shadow: Shadow {
                offset: Vec2::new(0, SHADOW_OFFSET),
                blur: SHADOW_BLUR,
                color: colors.shadow,
            },
            ..Default::default()
        }
        .wrap_childs("", vec![title, field, list, hint]);
        let dialog = Self {
            request,
            message,
            listed: None,
            unreadable: false,
            entries: Vec::new(),
            shown: Vec::new(),
        };
        UiElement::from_raw(
            "",
            ElementFlags::empty(),
            std::ptr::null_mut(),
            vec![panel],
            dialog,
        )
    }

    /// Runs once the dialog is a root: the path field reports to it and takes
    /// the focus, and the folder it opens in is listed.
    pub fn opened(ui: &mut Ui, mut root: UiRef) {
        let id = root.id;
        let mut field = part(root, FIELD);
        let mut list = part(root, LIST);
        unsafe { list.as_mut() }.downcast_mut::<ListView>().owner = Some(id);
        let input = unsafe { field.as_mut() }.downcast_mut::<TextInput>();
        input.owner = Some(id);
        let this = unsafe { root.as_mut() }.downcast_mut::<Self>();
        let mut start = this.request.directory.display().to_string();
        if !start.ends_with(is_separator) {
            start.push(MAIN_SEPARATOR);
        }
        start.push_str(&this.request.name);
        this.set_path(ui, root, start);
    }

    /// The path typed.
    fn path(root: UiRef) -> String {
        part(root, FIELD)
            .as_ref()
            .downcast_ref::<TextInput>()
            .map(|input| input.text.clone())
            .unwrap_or_default()
    }

    /// Types `path` into the field, with the caret at its end, and lists it.
    fn set_path(&mut self, ui: &mut Ui, root: UiRef, path: String) {
        let mut field = part(root, FIELD);
        let input = unsafe { field.as_mut() }.downcast_mut::<TextInput>();
        input.set_new(path);
        input.set_new_cursor();
        ui.layout_changed();
        focus_field(ui, root);
        self.refresh(ui, root);
    }

    /// Lists the folder the typed path names, filtered by its last part.
    fn refresh(&mut self, ui: &mut Ui, root: UiRef) {
        let path = Self::path(root);
        let (folder, name) = split(&path);
        if self.listed.as_deref() != Some(folder) {
            self.read(&self.folder(folder));
            self.listed = Some(folder.to_owned());
        }
        let key = name.to_lowercase();
        self.shown.clear();
        let entries = &self.entries;
        let starts = |e: &Entry| e.key.starts_with(&key);
        self.shown
            .extend((0..entries.len()).filter(|&i| starts(&entries[i])));
        self.shown.extend(
            (0..entries.len()).filter(|&i| !starts(&entries[i]) && entries[i].key.contains(&key)),
        );
        let rows = self.shown.iter().map(|&i| row(&self.entries[i])).collect();
        // The entry named exactly, else the best match, but a new name is
        // no match for one to save to.
        let exact = self.shown.iter().position(|&i| self.entries[i].key == key);
        let best = (!self.request.save).then_some(0);
        let highlight = exact.or(best).filter(|_| !name.is_empty());
        ListView::set_rows(ui, part(root, LIST), rows, highlight);

        // Saving over a file is said before Enter does it.
        let replaced = match self.target(root) {
            Target::File(file) if self.request.save && file.is_file() => file.file_name().map(|name| name.to_string_lossy().into_owned()),
            _ => None,
        };
        let hint = match (&replaced, self.unreadable, self.shown.is_empty()) {
            (Some(name), ..) => format!("Enter replaces {name}   Esc cancels"),
            (None, true, _) => "This folder cannot be read".into(),
            (None, false, true) if !self.request.save => "Nothing here matches".into(),
            (None, ..) => keys(&self.request).into(),
        };
        let mut hint_element = part(root, HINT);
        if unsafe { hint_element.as_mut() }
            .downcast_mut::<Text>()
            .set_text(&hint)
        {
            ui.layout_changed();
        }
    }

    /// The folder a typed folder part names: relative to the folder the
    /// dialog opened in.
    fn folder(&self, typed: &str) -> PathBuf {
        self.request.directory.join(typed)
    }

    fn read(&mut self, folder: &Path) {
        self.entries.clear();
        let Ok(dir) = fs::read_dir(folder) else {
            self.unreadable = true;
            return;
        };
        self.unreadable = false;
        let extensions = self.request.extensions;
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // A link counts as what it points to.
            let Ok(metadata) = fs::metadata(entry.path()) else {
                continue;
            };
            let folder = metadata.is_dir();
            let listed = folder
                || extensions.is_empty()
                || Path::new(&name).extension().is_some_and(|ext| {
                    let ext = ext.to_string_lossy().to_lowercase();
                    extensions.contains(&ext.as_str())
                });
            if listed {
                self.entries.push(Entry {
                    key: name.to_lowercase(),
                    name,
                    folder,
                    size: metadata.len(),
                });
            }
        }
        self.entries
            .sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.key.cmp(&b.key)));
    }

    /// The entry the list highlights.
    fn highlighted(&self, root: UiRef) -> Option<&Entry> {
        let list = part(root, LIST);
        let row = list.as_ref().downcast_ref::<ListView>()?.highlighted()?;
        self.shown.get(row).map(|&i| &self.entries[i])
    }

    /// Enter: opens the highlighted folder or chooses the highlighted file;
    /// without one, the path typed: a folder opens, and in save mode a name
    /// is chosen.
    pub(crate) fn activate(&mut self, ui: &mut Ui, root: UiRef) {
        match self.target(root) {
            Target::Folder(path) => self.set_path(ui, root, path),
            Target::File(file) => self.choose(ui, root, file),
            Target::Nothing => {}
        }
    }

    /// What Enter does with the path typed and the highlight.
    fn target(&self, root: UiRef) -> Target {
        let path = Self::path(root);
        let (folder, name) = split(&path);
        if let Some(entry) = self.highlighted(root) {
            let target = format!("{folder}{}", entry.name);
            return match entry.folder {
                true => Target::Folder(format!("{target}{MAIN_SEPARATOR}")),
                false => Target::File(self.folder(&target)),
            };
        }
        let typed = self.folder(&path);
        if typed.is_dir() {
            match path.ends_with(is_separator) {
                true => Target::Nothing,
                false => Target::Folder(format!("{path}{MAIN_SEPARATOR}")),
            }
        } else if typed.is_file() {
            Target::File(typed)
        } else if self.request.save && !name.is_empty() {
            Target::File(with_extension(typed, self.request.extensions))
        } else {
            Target::Nothing
        }
    }

    /// Tab: completes the typed name to the highlighted entry, else to the
    /// first one shown.
    pub(crate) fn complete(&mut self, ui: &mut Ui, root: UiRef) {
        let path = Self::path(root);
        let (folder, _) = split(&path);
        let entry = match self.highlighted(root) {
            Some(entry) => entry,
            None => match self.shown.first() {
                Some(&i) => &self.entries[i],
                None => return,
            },
        };
        let mut completed = format!("{folder}{}", entry.name);
        if entry.folder {
            completed.push(MAIN_SEPARATOR);
        }
        if completed != path {
            self.set_path(ui, root, completed);
        }
    }

    /// Alt+Up: the folder above the one listed.
    pub(crate) fn up(&mut self, ui: &mut Ui, root: UiRef) {
        let path = Self::path(root);
        let (folder, _) = split(&path);
        let trimmed = folder.trim_end_matches(is_separator);
        if let Some(end) = trimmed.rfind(is_separator) {
            self.set_path(ui, root, trimmed[..=end].to_owned());
        }
    }

    fn choose(&mut self, ui: &mut Ui, root: UiRef, file: PathBuf) {
        ui.popups.chosen = Some(file);
        ui.push_event(QueuedEvent::new(&root, UiEvent::FileChosen, self.message));
        ui.close_file_dialog();
    }
}

/// A part of the panel, by its index there; the field and the list are the
/// ones inside their frames.
fn part(root: UiRef, index: usize) -> UiRef {
    let panel = &root.as_ref().childs[0];
    let element = &panel.childs[index];
    match index {
        FIELD | LIST => UiRef::new_ref(&element.childs[0]),
        _ => UiRef::new_ref(element),
    }
}

/// Gives the path field the focus, with the caret at its end, unless it
/// has it: the field keeps the focus while the dialog is open.
fn focus_field(ui: &mut Ui, root: UiRef) {
    let mut field = part(root, FIELD);
    if ui.selection.focused.is_some_and(|f| f.as_ref().id == field.id) {
        return;
    }
    let input = unsafe { field.as_mut() }.downcast_mut::<TextInput>();
    input.focus(ui, field);
    input.set_new_cursor();
    ui.color_changed();
}

fn row(entry: &Entry) -> ListRow {
    match entry.folder {
        true => ListRow {
            label: format!("{}{MAIN_SEPARATOR}", entry.name),
            detail: String::new(),
        },
        false => ListRow {
            label: entry.name.clone(),
            detail: size_text(entry.size),
        },
    }
}

/// A file size in the units Windows shows them in, 1024 to the next.
pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    match size < 10.0 {
        true => format!("{size:.1} {}", UNITS[unit]),
        false => format!("{size:.0} {}", UNITS[unit]),
    }
}

fn keys(request: &FileRequest) -> &'static str {
    match request.save {
        true => SAVE_KEYS,
        false => OPEN_KEYS,
    }
}

/// `file`, with the first of `extensions` added unless it has one of them.
pub(crate) fn with_extension(file: PathBuf, extensions: &[&str]) -> PathBuf {
    let has = file
        .extension()
        .is_some_and(|ext| extensions.contains(&ext.to_string_lossy().to_lowercase().as_str()));
    match extensions.first() {
        Some(first) if !has => {
            let mut name = file.into_os_string();
            name.push(".");
            name.push(first);
            PathBuf::from(name)
        }
        _ => file,
    }
}

fn is_separator(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// A typed path as its folder, up to and with the last separator, and the
/// name after it.
pub(crate) fn split(path: &str) -> (&str, &str) {
    match path.rfind(is_separator) {
        Some(i) => path.split_at(i + 1),
        None => ("", path),
    }
}

/// The path field's `on_input`: the keys that steer the dialog pass the
/// field by, to the dialog.
fn field_keys(ctx: &mut TextInputContext) {
    if let Key::Named(
        NamedKey::Enter
        | NamedKey::Escape
        | NamedKey::Tab
        | NamedKey::ArrowUp
        | NamedKey::ArrowDown
        | NamedKey::PageUp
        | NamedKey::PageDown,
    ) = ctx.event.logical_key
    {
        ctx.ingore = true;
    }
}

impl Widget for FileDialog {
    fn predict_size(&mut self, context: &mut BuildContext) {
        context.predict(context.available_space);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let window = context.available_space;
        let panel = self.panel_size(window, context.scale_factor);
        let mut child_ctx = context.child(panel, Vec2::zero(), FlexAxis::Vertical, FlexAlign::Start);
        for child in &mut *childs {
            child.predict_size(&mut child_ctx);
        }
        child_ctx.next();
        for child in childs {
            child.build_size(&mut child_ctx);
        }
        context.apply_size(window);
    }

    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let window = context.element_size;
        let pos = context.child_start_pos;
        let panel = self.panel_size(window, context.scale_factor);
        let start = (pos + (window - panel) * 0.5).round();
        let mut child_ctx = context.child(panel, start, FlexAxis::Vertical, FlexAlign::Start);
        for child in childs {
            child.build(&mut child_ctx);
        }
        context.apply_pos(pos);
    }

    /// A scrim over the window, under the panel.
    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: info.theme.colors.shadow,
                border_color: RGBA::ZERO,
                border: [0; 4],
                pos: element.pos.into_i16(),
                size: element.size,
                corner: 0,
            },
            info,
        );
    }

    /// The pointer anywhere stops here, and so do the reports of its field
    /// and list.
    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        match event {
            UiEvent::TextInput => self.refresh(ui, element),
            UiEvent::UnFocus => focus_field(ui, element),
            UiEvent::Submit => self.activate(ui, element),
            _ => {}
        }
        InputResult::New
    }

    /// Every key ends here while the dialog is open; see `Ui::key_input`.
    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed {
            return InputResult::New;
        }
        let alt = ui.modifiers.contains(KeyModifiers::Alt);
        match event.logical_key {
            Key::Named(NamedKey::Escape) => ui.close_file_dialog(),
            Key::Named(NamedKey::Enter) => self.activate(ui, element),
            Key::Named(NamedKey::Tab) => self.complete(ui, element),
            Key::Named(NamedKey::ArrowUp) if alt => self.up(ui, element),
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

impl FileDialog {
    /// The panel's size in a window of `window`, in physical pixels.
    fn panel_size(&self, window: Vec2<f32>, scale: f32) -> Vec2<f32> {
        let margin = 2.0 * MARGIN * scale;
        Vec2::new(
            (WIDTH * scale).min(window.x - margin).max(0.0),
            (HEIGHT * scale).min(window.y - margin).max(0.0),
        )
        .floor()
    }
}
