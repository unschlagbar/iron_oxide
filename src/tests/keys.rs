use winit::keyboard::{Key, KeyCode, NamedKey};

use crate::ui::keys::letter_code;

fn character(text: &str) -> Key {
    Key::Character(text.into())
}

#[test]
fn latin_letters_map_to_their_key() {
    assert_eq!(letter_code(&character("z")), Some(KeyCode::KeyZ));
    assert_eq!(letter_code(&character("Y")), Some(KeyCode::KeyY));
    assert_eq!(letter_code(&character("a")), Some(KeyCode::KeyA));
}

#[test]
fn everything_else_falls_back_to_the_position() {
    assert_eq!(letter_code(&character("ö")), None);
    assert_eq!(letter_code(&character("я")), None);
    assert_eq!(letter_code(&character("1")), None);
    assert_eq!(letter_code(&character("&")), None);
    assert_eq!(letter_code(&character("ab")), None);
    assert_eq!(letter_code(&Key::Named(NamedKey::Home)), None);
}
