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
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, ElementFlags, InputResult, KeyModifiers, ListRow, ListView, QueuedEvent,
        TextInput, Theme, Ui, UiElement, UiEvent, UiRef,
        search_panel::{self, FIELD, LIST, Placement, part},
        widget::Widget,
    },
};

/// The panel's largest size, in logical pixels.
const SIZE: Vec2<f32> = Vec2 { x: 640.0, y: 440.0 };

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
        let panel = search_panel::panel(&request.title, "Path", keys(&request), theme);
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
        search_panel::opened(ui, root);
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
        search_panel::typed(root)
    }

    /// Types `path` into the field, with the caret at its end, and lists it.
    fn set_path(&mut self, ui: &mut Ui, root: UiRef, path: String) {
        let mut field = part(root, FIELD);
        let input = unsafe { field.as_mut() }.downcast_mut::<TextInput>();
        input.set_new(path);
        input.set_new_cursor();
        ui.layout_changed();
        search_panel::focus_field(ui, root);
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
        self.shown = search_panel::matching(self.entries.iter().map(|e| e.key.as_str()), &key);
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
        search_panel::set_hint(ui, root, &hint);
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
        let row = search_panel::highlighted(root)?;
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
        ui.close_dialog();
    }
}

fn row(entry: &Entry) -> ListRow {
    match entry.folder {
        true => ListRow {
            label: format!("{}{MAIN_SEPARATOR}", entry.name),
            ..Default::default()
        },
        false => ListRow {
            label: entry.name.clone(),
            detail: size_text(entry.size),
            ..Default::default()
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
impl Widget for FileDialog {
    fn predict_size(&mut self, context: &mut BuildContext) {
        context.predict(context.available_space);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        search_panel::build_size(childs, context, SIZE);
    }

    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        search_panel::build_layout(childs, context, SIZE, Placement::Center);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        search_panel::draw_scrim(element, resources, info);
    }

    /// The pointer anywhere stops here, and so do the reports of its field
    /// and list.
    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        match event {
            UiEvent::TextInput => self.refresh(ui, element),
            UiEvent::UnFocus => search_panel::focus_field(ui, element),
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
            Key::Named(NamedKey::Escape) => ui.close_dialog(),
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
