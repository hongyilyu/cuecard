//! Tells you that something worked, once the window that did it is gone. How it looks
//! is up to the desktop: a card of our own where one can be placed, or else the
//! desktop's own notification.

mod card;
#[cfg(target_os = "linux")]
mod system;

use gpui::{App, SharedString, Task, Window};

#[cfg(test)]
pub use card::Card;

#[derive(Clone)]
pub struct Notice {
    /// What happened, in a word.
    pub what: SharedString,
    /// The name of what it happened to.
    pub name: SharedString,
}

/// Shows the notice where `window` is. Close that only when this is done: without a
/// window the app could quit first. A card fails on GNOME with Wayland, which lets no app
/// place a window.
pub fn show(notice: Notice, window: &Window, cx: &mut App) -> Task<()> {
    let card = card::open(notice.clone(), window, cx);
    cx.spawn(async move |_cx| {
        if let Err(error) = card.await {
            eprintln!("Cuecard couldn't show its card: {error:#}");
            #[cfg(target_os = "linux")]
            _cx.update(|cx| system::post(notice, cx));
        }
    })
}
