//! What the active keyboard layout can put in Windows' menu.
//!
//! The native menu turns each shortcut into an accelerator, and its key
//! is looked up in the layout active then. A letter the layout does not
//! have (Z on a Russian one) is refused, and so is the Windows key. The
//! refused item is not put in, Slint passes over the error, and an item
//! after it is then put in past the menu's end, which panics (issue
//! 930). So such a shortcut is left out of the menu here, and the item
//! stays without it.
//!
//! The shortcuts are asked for again when the layout changes, before
//! Slint has the event it is noticed on.

/// Whether Windows' menu refuses `keys` on the active layout. Never
/// elsewhere.
#[cfg(windows)]
pub(super) fn refuses(keys: &slint::Keys) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;
    // SAFETY: takes a character by value and reads the thread's layout.
    refused(keys, |c| unsafe { VkKeyScanW(c) } != -1)
}

#[cfg(not(windows))]
pub(super) fn refuses(_: &slint::Keys) -> bool {
    false
}

/// [`refuses`] with `has` saying which characters the layout has.
#[cfg(any(windows, test))]
pub(super) fn refused(keys: &slint::Keys, has: impl Fn(u16) -> bool) -> bool {
    let parts: Vec<&str> = keys.to_parts().collect();
    let Some((key, mods)) = parts.split_last() else {
        return false;
    };
    if mods.contains(&"Meta") {
        return true;
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        // Tab, F5, an arrow: the same on every layout. Slint keeps them
        // as control characters and in Unicode's private use area.
        (Some(c), None) if c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c) => false,
        (Some(c), None) => !u16::try_from(u32::from(c)).is_ok_and(has),
        _ => true,
    }
}

/// Whether the active layout is another than when last asked. Always
/// false but on Windows.
#[cfg(windows)]
pub(crate) fn changed() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    // SAFETY: 0 is the calling thread, the window's.
    let now = unsafe { GetKeyboardLayout(0) };
    note(now as isize)
}

#[cfg(not(windows))]
pub(crate) fn changed() -> bool {
    false
}

/// The layout is `now`: whether it was another before. The first one
/// noted is no change.
#[cfg(any(windows, test))]
fn note(now: isize) -> bool {
    thread_local! {
        static LAST: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
    }
    LAST.replace(Some(now)).is_some_and(|was| was != now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_change_is_said_once() {
        assert!(!note(0x409));
        assert!(!note(0x409));
        assert!(note(0x419));
        assert!(!note(0x419));
        assert!(note(0x409));
    }

    /// Asked of Windows itself: a character no layout types and the
    /// Windows key are refused, a key that is no character is not.
    #[cfg(windows)]
    #[test]
    fn windows_is_asked_for_the_key() {
        let keys = |parts: &[&str]| slint::Keys::from_parts(parts.iter().copied()).unwrap();
        assert!(refuses(&keys(&["Control", "\u{2603}"])));
        assert!(refuses(&keys(&["Meta", "F5"])));
        assert!(!refuses(&keys(&["Control", "1"])));
        assert!(!refuses(&keys(&["Alt", "LeftArrow"])));
        assert!(!refuses(&keys(&["F5"])));
        assert!(!refuses(&slint::Keys::default()));
    }
}
