//! What only macOS needs: the global shortcut, the menu bar and the right display.

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui::{App, DisplayId, KeyBinding, Menu, MenuItem, OsAction, actions};
use gpui_base::input;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSNumber, ns_string};

use crate::launcher::{Copy, Dismiss, NewPrompt, Save};

actions!(cuecard, [Open, Hide, Quit]);

/// Calls `on_press` for each press of ⌃⌥P in any app, until the result is dropped.
pub fn register_shortcut(
    on_press: impl Fn() + Send + Sync + 'static,
) -> global_hotkey::Result<GlobalHotKeyManager> {
    let manager = GlobalHotKeyManager::new()?;
    manager.register(HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT),
        Code::KeyP,
    ))?;
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            on_press();
        }
    }));
    Ok(manager)
}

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

/// The display you are typing on, whichever app that is in.
pub fn active_display() -> Option<DisplayId> {
    let number = NSScreen::mainScreen(MainThreadMarker::new()?)?
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?
        .downcast::<NSNumber>()
        .ok()?;
    Some(DisplayId::new(number.unsignedIntValue().into()))
}
