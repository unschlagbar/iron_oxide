use std::{
    fs,
    path::{MAIN_SEPARATOR, PathBuf},
    rc::Rc,
};

use crate::{
    primitives::Vec2,
    ui::{
        FileRequest, Font, ListView, Text, TextInput, Ui, UiEvent, UiRef,
        file_dialog::{FileDialog, size_text, split, with_extension},
    },
};

const MESSAGE: u16 = 7;

/// A folder of its own under the system's temp folder, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("iron_oxide_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("models")).unwrap();
        fs::create_dir_all(path.join("Mockups")).unwrap();
        fs::write(path.join("models").join("gear.stl"), [0; 84]).unwrap();
        fs::write(path.join("bracket.stl"), [0; 2048]).unwrap();
        fs::write(path.join("bracket.obj"), b"v 0 0 0").unwrap();
        fs::write(path.join("notes.txt"), b"not listed").unwrap();
        fs::write(path.join("model.PLY"), b"ply").unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(folder: &Folder) -> Ui {
    open_as(folder, "", false)
}

fn open_as(folder: &Folder, name: &str, save: bool) -> Ui {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(1000.0, 800.0));
    let request = FileRequest {
        title: "Import".into(),
        directory: folder.0.clone(),
        extensions: &["stl", "obj", "ply"],
        name: name.into(),
        save,
    };
    ui.open_file_dialog(request, MESSAGE);
    ui.settle();
    ui.build();
    ui
}

fn dialog(ui: &mut Ui) -> UiRef {
    ui.dialog().expect("the dialog is open")
}

fn field(ui: &mut Ui) -> UiRef {
    let root = dialog(ui);
    UiRef::new_ref(&root.as_ref().childs[0].childs[1].childs[0])
}

fn list(ui: &mut Ui) -> &ListView {
    let root = dialog(ui);
    root.as_ref().childs[0].childs[2].childs[0]
        .downcast_ref::<ListView>()
        .unwrap()
}

fn path(ui: &mut Ui) -> String {
    field(ui).as_ref().downcast_ref::<TextInput>().unwrap().text.clone()
}

fn labels(ui: &mut Ui) -> Vec<String> {
    list(ui).rows().iter().map(|row| row.label.clone()).collect()
}

fn hint(ui: &mut Ui) -> String {
    let root = dialog(ui);
    root.as_ref().childs[0].childs[3].downcast_ref::<Text>().unwrap().text.to_string()
}

/// Types `text` over the path, as the field reports an edit.
fn type_path(ui: &mut Ui, text: &str) {
    let mut field = field(ui);
    unsafe { field.as_mut() }
        .downcast_mut::<TextInput>()
        .set_new(text.into());
    let root = dialog(ui).id;
    ui.deliver(root, UiEvent::TextInput);
    ui.settle();
}

/// Runs one of the dialog's key actions, as its key would.
fn press(ui: &mut Ui, action: fn(&mut FileDialog, &mut Ui, UiRef)) {
    let mut root = dialog(ui);
    let this = unsafe { root.as_mut() }.downcast_mut::<FileDialog>();
    action(this, ui, root);
    ui.settle();
}

/// The path of `folder` or a folder in it, as the field shows a folder.
fn folder_path(folder: &Folder, name: Option<&str>) -> String {
    let path = match name {
        Some(name) => folder.0.join(name),
        None => folder.0.clone(),
    };
    format!("{}{MAIN_SEPARATOR}", path.display())
}

#[test]
fn lists_folders_first_then_the_files_it_opens() {
    let folder = Folder::new("lists");
    let mut ui = open(&folder);
    assert_eq!(path(&mut ui), folder_path(&folder, None));
    let sep = MAIN_SEPARATOR;
    assert_eq!(
        labels(&mut ui),
        [
            format!("Mockups{sep}"),
            format!("models{sep}"),
            "bracket.obj".into(),
            "bracket.stl".into(),
            "model.PLY".into(),
        ]
    );
    assert_eq!(list(&mut ui).rows()[3].detail, "2.0 KB");
    assert_eq!(list(&mut ui).highlighted(), None);
}

#[test]
fn typing_filters_by_name_prefix_first() {
    let folder = Folder::new("filters");
    let mut ui = open(&folder);
    let start = path(&mut ui);
    type_path(&mut ui, &format!("{start}model"));
    let sep = MAIN_SEPARATOR;
    assert_eq!(
        labels(&mut ui),
        [format!("models{sep}"), "model.PLY".into()]
    );
    assert_eq!(list(&mut ui).highlighted(), Some(0));

    type_path(&mut ui, &format!("{start}ket"));
    assert_eq!(labels(&mut ui), ["bracket.obj", "bracket.stl"]);

    // The name typed exactly is highlighted over a longer match.
    type_path(&mut ui, &format!("{start}MOCKUPS"));
    assert_eq!(labels(&mut ui), [format!("Mockups{sep}")]);
}

#[test]
fn tab_completes_a_folder_and_lists_it() {
    let folder = Folder::new("completes");
    let mut ui = open(&folder);
    let start = path(&mut ui);
    type_path(&mut ui, &format!("{start}mod"));
    press(&mut ui, FileDialog::complete);
    assert_eq!(path(&mut ui), folder_path(&folder, Some("models")));
    assert_eq!(labels(&mut ui), ["gear.stl"]);

    press(&mut ui, FileDialog::up);
    assert_eq!(path(&mut ui), start);
    assert_eq!(labels(&mut ui).len(), 5);
}

#[test]
fn enter_on_a_file_chooses_it_and_closes() {
    let folder = Folder::new("chooses");
    let mut ui = open(&folder);
    let start = path(&mut ui);
    type_path(&mut ui, &format!("{start}bracket.s"));
    press(&mut ui, FileDialog::activate);

    let event = ui.pop_event().expect("a choice is reported");
    assert_eq!((event.event, event.message), (UiEvent::FileChosen, MESSAGE));
    assert_eq!(ui.take_chosen_file(), Some(folder.0.join("bracket.stl")));
    assert_eq!(ui.take_chosen_file(), None);
    assert!(!ui.file_dialog_open());
}

#[test]
fn enter_on_a_typed_folder_opens_it() {
    let folder = Folder::new("opens");
    let mut ui = open(&folder);
    let models = folder.0.join("models").display().to_string();
    type_path(&mut ui, &models);
    // The folder's own entry is highlighted; the path typed names it too.
    press(&mut ui, FileDialog::activate);
    assert_eq!(path(&mut ui), folder_path(&folder, Some("models")));
    assert!(ui.file_dialog_open());
}

#[test]
fn a_missing_folder_lists_nothing() {
    let folder = Folder::new("missing");
    let mut ui = open(&folder);
    let start = path(&mut ui);
    type_path(&mut ui, &format!("{start}nowhere{MAIN_SEPARATOR}"));
    assert!(labels(&mut ui).is_empty());
}

#[test]
fn splits_a_path_at_its_last_separator() {
    assert_eq!(split("a/b/c.stl"), ("a/b/", "c.stl"));
    assert_eq!(split("a/b/"), ("a/b/", ""));
    assert_eq!(split("name"), ("", "name"));
    if cfg!(windows) {
        assert_eq!(split(r"C:\models\gear"), (r"C:\models\", "gear"));
    }
}

#[test]
fn sizes_read_as_windows_shows_them() {
    assert_eq!(size_text(0), "0 B");
    assert_eq!(size_text(1023), "1023 B");
    assert_eq!(size_text(1024), "1.0 KB");
    assert_eq!(size_text(52 * 1024 * 1024 + 300_000), "52 MB");
    assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GB");
}


#[test]
fn saving_starts_with_the_name_and_takes_a_new_one() {
    let folder = Folder::new("saves");
    let mut ui = open_as(&folder, "part", true);
    assert_eq!(path(&mut ui), format!("{}part", folder_path(&folder, None)));
    // A longer name that starts alike is listed but not taken.
    type_path(&mut ui, &format!("{}bracket", folder_path(&folder, None)));
    assert_eq!(labels(&mut ui), ["bracket.obj", "bracket.stl"]);
    assert_eq!(list(&mut ui).highlighted(), None);
    assert_eq!(hint(&mut ui), "Enter replaces bracket.stl   Esc cancels");
    type_path(&mut ui, &format!("{}bracket2", folder_path(&folder, None)));
    assert!(hint(&mut ui).starts_with("Enter saves"));
    press(&mut ui, FileDialog::activate);
    assert_eq!(ui.take_chosen_file(), Some(folder.0.join("bracket2.stl")));
}

#[test]
fn saving_over_a_file_takes_its_exact_name() {
    let folder = Folder::new("overwrites");
    let mut ui = open_as(&folder, "", true);
    type_path(&mut ui, &format!("{}Bracket.STL", folder_path(&folder, None)));
    assert_eq!(list(&mut ui).highlighted(), Some(0));
    press(&mut ui, FileDialog::activate);
    assert_eq!(ui.take_chosen_file(), Some(folder.0.join("bracket.stl")));
}

#[test]
fn a_name_gets_the_first_extension_unless_it_has_one() {
    let exts = &["stl", "obj"];
    assert_eq!(with_extension("a/part".into(), exts), PathBuf::from("a/part.stl"));
    assert_eq!(with_extension("part.v2".into(), exts), PathBuf::from("part.v2.stl"));
    assert_eq!(with_extension("part.OBJ".into(), exts), PathBuf::from("part.OBJ"));
}
