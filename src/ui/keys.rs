use winit::{
    event::KeyEvent,
    keyboard::{Key, KeyCode, PhysicalKey},
};

/// The key a shortcut means. A letter key counts as the letter the layout
/// puts on it, so Ctrl+Z is the key labelled Z on QWERTY, QWERTZ and AZERTY
/// alike. Every other key, and every key of a layout without Latin letters,
/// counts by its position.
pub fn shortcut_key(event: &KeyEvent) -> Option<KeyCode> {
    letter_code(&unmodified_key(event)).or(match event.physical_key {
        PhysicalKey::Code(code) => Some(code),
        PhysicalKey::Unidentified(_) => None,
    })
}

/// The key's meaning without Ctrl, Alt or Shift, which would otherwise turn
/// Ctrl+Z into a control character on some platforms.
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn unmodified_key(event: &KeyEvent) -> Key {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    event.key_without_modifiers()
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn unmodified_key(event: &KeyEvent) -> Key {
    event.logical_key.clone()
}

pub(crate) fn letter_code(key: &Key) -> Option<KeyCode> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    let Key::Character(text) = key else {
        return None;
    };
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => {
            Some(LETTERS[(c.to_ascii_lowercase() as u8 - b'a') as usize])
        }
        _ => None,
    }
}
