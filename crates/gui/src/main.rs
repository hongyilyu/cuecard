//! The Cuecard desktop app. The `cuecard` command does the work behind it.

mod cli;
mod frame;
mod instance;
mod launcher;
#[cfg(target_os = "macos")]
mod macos;
mod theme;

use std::{io, process::ExitCode, sync::Arc};

use futures::{
    StreamExt,
    channel::mpsc::{UnboundedReceiver, unbounded},
};
use gpui::{
    App, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowHandle, WindowOptions, px, size,
};

use crate::{
    cli::Cli,
    launcher::{Answer, Launcher, Request, Session},
    theme::Icons,
};

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cuecard couldn't start: {error}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> io::Result<()> {
    let (requests, incoming) = unbounded();
    // macOS has no runtime directory, and it empties the temporary one.
    let directory = dirs::runtime_dir()
        .or_else(dirs::data_dir)
        .ok_or_else(|| io::Error::other("you have no home directory"))?
        .join("cuecard");
    let toggle = {
        let requests = requests.clone();
        move || {
            // Fails only while the app is quitting.
            let _ = requests.unbounded_send(Request::Toggle);
        }
    };
    let Some(running) = instance::claim(&directory, toggle.clone())? else {
        return Ok(());
    };

    let app = gpui_platform::application().with_assets(Icons);
    // Clicking the Dock icon.
    app.on_reopen(move |_| {
        let _ = requests.unbounded_send(Request::Show);
    });
    app.run(move |cx: &mut App| {
        gpui_base::init(cx);
        launcher::bind_keys(cx);
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let mut session = Session::default();
        #[cfg(target_os = "macos")]
        let shortcut = {
            macos::set_menus(cx);
            // Gives the keyboard back to the app you came from.
            cx.on_window_closed(|cx, _| cx.hide()).detach();
            let shortcut = macos::register_shortcut(toggle);
            if let Err(error) = &shortcut {
                session.notice = Some(format!("Couldn't set up the ⌃⌥P shortcut: {error}"));
            }
            shortcut
        };
        cx.spawn(async move |cx| {
            let _running = running;
            #[cfg(target_os = "macos")]
            let _shortcut = shortcut;
            serve(incoming, session, cx).await;
        })
        .detach();
    });
    Ok(())
}

/// Opens the window, then opens, raises or dismisses it each time that's asked for.
async fn serve(mut requests: UnboundedReceiver<Request>, session: Session, cx: &mut AsyncApp) {
    let library = Arc::new(Cli::locate());
    let mut window: Option<WindowHandle<Launcher>> = None;
    let mut next = Some(session);
    loop {
        if let Some(session) = next.take() {
            let library = library.clone();
            let options = cx.update(|cx| window_options(cx));
            let opened = cx
                .open_window(options, move |window, cx| {
                    #[cfg(target_os = "macos")]
                    window.set_native_titlebar_visibility(false);
                    cx.new(|cx| Launcher::new(library, session, window, cx))
                })
                .await;
            match opened {
                Ok(opened) => {
                    if let Some(old) = window.replace(opened) {
                        // Fails only when you closed it yourself.
                        let _ = old.update(cx, |_, window, _| window.remove_window());
                    }
                    cx.update(|cx| cx.activate(true));
                }
                Err(error) => {
                    eprintln!("Cuecard couldn't open its window: {error:#}");
                    return cx.update(|cx| cx.quit());
                }
            }
        }
        let Some(request) = requests.next().await else {
            return;
        };
        // There is no answer from a window that is closed.
        let answer = window.and_then(|window| {
            window
                .update(cx, |launcher, window, cx| {
                    launcher.answer(request, window, cx)
                })
                .ok()
        });
        next = match answer {
            Some(Answer::Done) => None,
            Some(Answer::Replace(session)) => Some(session),
            None => Some(Session::default()),
        };
    }
}

fn window_options(cx: &App) -> WindowOptions {
    let display = active_display();
    let bounds = Bounds::centered(display, size(px(780.), px(500.)), cx);
    WindowOptions {
        display_id: display,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(580.), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Cuecard".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        app_owns_titlebar_drag: true,
        window_decorations: Some(WindowDecorations::Client),
        window_background: if cfg!(target_os = "macos") {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        app_id: Some("cuecard".into()),
        ..Default::default()
    }
}

#[cfg(target_os = "macos")]
use macos::active_display;

/// On Linux the desktop decides where a window opens.
#[cfg(not(target_os = "macos"))]
fn active_display() -> Option<gpui::DisplayId> {
    None
}
