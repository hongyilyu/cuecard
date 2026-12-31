//! What only macOS needs: the menu bar and the right display.

use gpui::{App, DisplayId, KeyBinding, Menu, MenuItem, OsAction, actions};
use gpui_base::input;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSPanel, NSScreen};
use objc2_foundation::{NSNumber, ns_string};

use crate::launcher::{Copy, Dismiss, NewPrompt, Save};

actions!(cuecard, [Open, Hide, Quit]);

/// `show` brings up the window. Without one, it is the only item that can.
pub fn set_menus(show: impl Fn() + 'static, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
    cx.on_action(move |_: &Open, _| show());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([
        Menu::new("Cuecard").items([
            MenuItem::action("Open Cuecard", Open),
            MenuItem::separator(),
            MenuItem::action("Hide Cuecard", Hide),
            MenuItem::separator(),
            MenuItem::action("Quit Cuecard", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Prompt", NewPrompt),
            MenuItem::action("Save", Save),
            MenuItem::action("Copy Prompt", Copy),
            MenuItem::separator(),
            MenuItem::action("Close", Dismiss),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
        ]),
    ]);
}

/// Keeps notices on the screen when the app hides, which it does with its window, and lets
/// clicks through them. They are its only panels.
pub fn keep_panels() {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main_thread).windows() {
        if let Ok(panel) = window.downcast::<NSPanel>() {
            panel.setHidesOnDeactivate(false);
            panel.setCanHide(false);
            panel.setIgnoresMouseEvents(true);
        }
    }
}

/// The display you are typing on, whichever app that is in.
pub fn active_display() -> Option<DisplayId> {
    let number = NSScreen::mainScreen(MainThreadMarker::new()?)?
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?
        .downcast::<NSNumber>()
        .ok()?;
    Some(DisplayId::new(number.unsignedIntValue().into()))
}
