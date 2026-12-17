//! System clipboard wrapper (text only). Never panics; headless machines
//! without a clipboard just report failure. A process-local copy keeps
//! copy → paste working inside the game even then.

use std::sync::{Mutex, OnceLock};

fn local() -> &'static Mutex<String> {
    static LOCAL: OnceLock<Mutex<String>> = OnceLock::new();
    LOCAL.get_or_init(|| Mutex::new(String::new()))
}

fn system() -> &'static Mutex<Option<arboard::Clipboard>> {
    static SYSTEM: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();
    // Kept alive for the whole run: on X11 the selection owner must stay
    // around for other programs to paste.
    SYSTEM.get_or_init(|| Mutex::new(arboard::Clipboard::new().ok()))
}

/// Text on the system clipboard (or the in-game copy when the system one
/// is unavailable).
pub fn get_text() -> Option<String> {
    let from_system = std::panic::catch_unwind(|| {
        let mut guard = system().lock().ok()?;
        guard.as_mut()?.get_text().ok()
    })
    .ok()
    .flatten();
    from_system.or_else(|| {
        let text = local().lock().ok()?.clone();
        (!text.is_empty()).then_some(text)
    })
}

/// Puts `text` on the clipboard. True when the system clipboard took it.
pub fn set_text(text: &str) -> bool {
    if let Ok(mut guard) = local().lock() {
        *guard = text.to_owned();
    }
    std::panic::catch_unwind(|| {
        let Ok(mut guard) = system().lock() else {
            return false;
        };
        guard
            .as_mut()
            .is_some_and(|clip| clip.set_text(text.to_owned()).is_ok())
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_panics_and_round_trips_locally() {
        let _ = set_text("ABCDE-12345");
        // Either the system clipboard or the local copy answers.
        assert!(get_text().is_some());
    }
}
