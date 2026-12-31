//! The desktop's own notification.

use std::time::Duration;

use gpui::{App, AppContext, Global, QuitMode, Task};
use notify_rust::{Hint, Notification};

use super::Notice;

/// About as long as GNOME shows one.
const SHOWN: Duration = Duration::from_secs(4);

/// The one that is up. The next takes its place, and with it the time until the app quits.
struct Shown(#[expect(dead_code, reason = "dropping it takes the notification down")] Task<()>);

impl Global for Shown {}

/// Not with gpui's own function for it, which leaves every notification in the
/// desktop's list.
pub fn post(notice: Notice, cx: &mut App) {
    // The app would quit with its last window, and GNOME takes a notification down when
    // the app that sent it is gone.
    cx.set_quit_mode(QuitMode::Explicit);
    let timer = cx.background_executor().timer(SHOWN);
    let shown = cx.background_spawn(async move {
        let shown = Notification::new()
            .appname("Cuecard")
            .icon("cuecard")
            // All in the title, because the text below it can have markup.
            .summary(&format!("{} “{}”", notice.what, notice.name))
            .hint(Hint::DesktopEntry("cuecard".into()))
            .hint(Hint::Transient(true))
            .show_async()
            .await;
        match shown {
            Ok(shown) => {
                timer.await;
                shown.close_async().await;
            }
            Err(error) => eprintln!("Cuecard couldn't post a notification: {error}"),
        }
    });
    let shown = cx.spawn(async move |cx| {
        shown.await;
        cx.update(|cx| {
            cx.set_quit_mode(QuitMode::Default);
            if cx.windows().is_empty() {
                cx.quit();
            }
        });
    });
    cx.set_global(Shown(shown));
}
