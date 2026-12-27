//! The Cuecard desktop app. The `cuecard` command does the work behind it.

mod cli;
mod frame;
mod instance;
mod launcher;
#[cfg(target_os = "macos")]
mod macos;
mod theme;

use std::{env, io, process::ExitCode, sync::Arc};

use futures::{
    StreamExt,
    channel::mpsc::{UnboundedReceiver, unbounded},
};
use gpui::{
    App, AppContext, AsyncApp, Bounds, Pixels, Size, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowHandle, WindowOptions, px,
};

use crate::{
    cli::Cli,
    instance::Instance,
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
    // gpui would keep running without ever showing a window.
    if cfg!(target_os = "linux")
        && ["WAYLAND_DISPLAY", "DISPLAY"]
            .iter()
            .all(|name| env::var_os(name).is_none_or(|value| value.is_empty()))
    {
        return Err(io::Error::other("there is no desktop to open a window on"));
    }
    let (requests, incoming) = unbounded();
    // macOS has no runtime directory, and it empties the temporary one.
    let directory = dirs::runtime_dir()
        .or_else(dirs::data_dir)
        .ok_or_else(|| io::Error::other("you have no home directory"))?
        .join("cuecard/app");
    let Some(instance) = Instance::claim(&directory)? else {
        return Ok(());
    };
    let toggle = {
        let requests = requests.clone();
        move || {
            // Fails only while the app is quitting.
            let _ = requests.unbounded_send(Request::Toggle);
        }
    };
    let app = gpui_platform::application().with_assets(Icons);
    let show = move || {
        let _ = requests.unbounded_send(Request::Show);
    };
    // Clicking the Dock icon.
    app.on_reopen({
        let show = show.clone();
        move |_| show()
    });
    app.run(move |cx: &mut App| {
        gpui_base::init(cx);
        launcher::bind_keys(cx);
        // Not any earlier: gpui sets itself up on the promise that it has the only thread.
        if let Err(error) = instance.listen(toggle.clone()) {
            eprintln!("Cuecard won't notice when it is started again: {error}");
        }
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let mut session = Session::default();
        #[cfg(target_os = "macos")]
        let shortcut = {
            macos::set_menus(show, cx);
            // Gives the keyboard back to the app you came from.
            cx.on_window_closed(|cx, _| cx.hide()).detach();
            let shortcut = macos::register_shortcut(toggle);
            if let Err(error) = &shortcut {
                session.notice = Some(format!("Couldn't set up the ⌃⌥P shortcut: {error}"));
            }
            shortcut
        };
        cx.spawn(async move |cx| {
            let _instance = instance;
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
            let options = cx.update(|cx| window_options(session.size, cx));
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

fn window_options(size: Option<Size<Pixels>>, cx: &App) -> WindowOptions {
    let display = active_display();
    let size = size.unwrap_or(gpui::size(px(780.), px(500.)));
    let bounds = Bounds::centered(display, size, cx);
    WindowOptions {
        display_id: display,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(gpui::size(px(640.), px(320.))),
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
