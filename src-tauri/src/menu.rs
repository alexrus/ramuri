//! The macOS app menu: the standard app / Edit / View / Window submenus, plus
//! "Settings…" in the app submenu (no keyboard shortcut, by user decision),
//! a custom "Quit BranchKite" (⌘Q, confirms while terminals run) and a File
//! submenu with "New Terminal" (⌘T) and "Close" (⌘W).

use tauri::menu::{
    AboutMetadata, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::{quit, windows};

/// Menu id of the "Settings…" item.
pub const SETTINGS_ID: &str = "settings";
/// Menu id of "Quit BranchKite" (⌘Q), which confirms while terminals run.
pub const QUIT_ID: &str = "quit";
/// Menu id of File → "New Terminal" (⌘T).
pub const NEW_TERMINAL_ID: &str = "new-terminal";
/// Menu id of File → "Close" (⌘W).
pub const CLOSE_ID: &str = "close";

/// One menu entry: a custom item handled in [`on_menu_event`], or a
/// predefined one with native behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Custom {
        id: &'static str,
        text: String,
        accelerator: Option<&'static str>,
    },
    About,
    Separator,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Fullscreen,
    Minimize,
    Maximize,
}

fn custom(id: &'static str, text: impl Into<String>, accelerator: Option<&'static str>) -> Entry {
    Entry::Custom {
        id,
        text: text.into(),
        accelerator,
    }
}

/// The menu as data: `(submenu title, entries)` in menu-bar order.
fn layout(app_name: &str) -> Vec<(String, Vec<Entry>)> {
    use Entry::*;
    vec![
        (
            app_name.to_owned(),
            vec![
                About,
                Separator,
                custom(SETTINGS_ID, "Settings…", None),
                Separator,
                Services,
                Separator,
                Hide,
                HideOthers,
                ShowAll,
                Separator,
                custom(QUIT_ID, format!("Quit {app_name}"), Some("CmdOrCtrl+Q")),
            ],
        ),
        (
            "File".to_owned(),
            vec![
                custom(NEW_TERMINAL_ID, "New Terminal", Some("CmdOrCtrl+T")),
                custom(CLOSE_ID, "Close", Some("CmdOrCtrl+W")),
            ],
        ),
        (
            "Edit".to_owned(),
            vec![Undo, Redo, Separator, Cut, Copy, Paste, SelectAll],
        ),
        ("View".to_owned(), vec![Fullscreen]),
        ("Window".to_owned(), vec![Minimize, Maximize]),
    ]
}

/// Builds the app menu. Predefined items keep native behavior (copy / paste
/// in the webviews, Hide, Minimize); Quit, New Terminal and Close are custom.
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let pkg = app.package_info();
    let menu = Menu::new(app)?;
    for (title, entries) in layout(&pkg.name) {
        let submenu = Submenu::new(app, title, true)?;
        for entry in entries {
            let item: Box<dyn IsMenuItem<R>> = match entry {
                Entry::Custom {
                    id,
                    text,
                    accelerator,
                } => Box::new(MenuItem::with_id(app, id, text, true, accelerator)?),
                Entry::About => {
                    let about = AboutMetadata {
                        name: Some(pkg.name.clone()),
                        version: Some(pkg.version.to_string()),
                        ..Default::default()
                    };
                    Box::new(PredefinedMenuItem::about(app, None, Some(about))?)
                }
                Entry::Separator => Box::new(PredefinedMenuItem::separator(app)?),
                Entry::Services => Box::new(PredefinedMenuItem::services(app, None)?),
                Entry::Hide => Box::new(PredefinedMenuItem::hide(app, None)?),
                Entry::HideOthers => Box::new(PredefinedMenuItem::hide_others(app, None)?),
                Entry::ShowAll => Box::new(PredefinedMenuItem::show_all(app, None)?),
                Entry::Undo => Box::new(PredefinedMenuItem::undo(app, None)?),
                Entry::Redo => Box::new(PredefinedMenuItem::redo(app, None)?),
                Entry::Cut => Box::new(PredefinedMenuItem::cut(app, None)?),
                Entry::Copy => Box::new(PredefinedMenuItem::copy(app, None)?),
                Entry::Paste => Box::new(PredefinedMenuItem::paste(app, None)?),
                Entry::SelectAll => Box::new(PredefinedMenuItem::select_all(app, None)?),
                Entry::Fullscreen => Box::new(PredefinedMenuItem::fullscreen(app, None)?),
                Entry::Minimize => Box::new(PredefinedMenuItem::minimize(app, None)?),
                Entry::Maximize => Box::new(PredefinedMenuItem::maximize(app, None)?),
            };
            submenu.append(item.as_ref())?;
        }
        menu.append(&submenu)?;
    }
    Ok(menu)
}

/// Handles clicks on the custom menu items.
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    match event.id().as_ref() {
        SETTINGS_ID => {
            if let Err(err) = windows::open_settings(app) {
                eprintln!("BranchKite: could not open Settings: {err}");
            }
        }
        QUIT_ID => quit::request_quit(app),
        NEW_TERMINAL_ID => {
            // Terminals live in the main window only.
            windows::show_main(app);
            emit_to_main(app, "menu-new-terminal");
        }
        CLOSE_ID => {
            let target = close_target(
                windows::is_focused(app, windows::SETTINGS),
                windows::is_visible(app, windows::MAIN),
                windows::is_focused(app, windows::MAIN),
            );
            match target {
                CloseTarget::Settings => {
                    if let Some(settings) = app.get_webview_window(windows::SETTINGS) {
                        if let Err(err) = settings.close() {
                            eprintln!("BranchKite: could not close Settings: {err}");
                        }
                    }
                }
                CloseTarget::Main => emit_to_main(app, "menu-close"),
                CloseTarget::Nothing => {}
            }
        }
        _ => {}
    }
}

/// What File → Close (⌘W) acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseTarget {
    /// Close the Settings window.
    Settings,
    /// Let the main window's UI close its selected terminal or hide itself.
    Main,
    /// No window the user can see is focused: do nothing (a hidden main
    /// window must not close, or ask to close, a terminal nobody sees).
    Nothing,
}

/// The window ⌘W acts on: the focused one, and `main` only while visible.
pub fn close_target(settings_focused: bool, main_visible: bool, main_focused: bool) -> CloseTarget {
    if settings_focused {
        CloseTarget::Settings
    } else if main_visible && main_focused {
        CloseTarget::Main
    } else {
        CloseTarget::Nothing
    }
}

/// Sends a payload-less menu event to the main window's UI.
fn emit_to_main<R: Runtime>(app: &AppHandle<R>, event: &str) {
    if let Err(err) = app.emit_to(windows::MAIN, event, ()) {
        eprintln!("BranchKite: could not send {event}: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `muda` builds native menus on the main thread only, which `cargo test`
    // threads are not; the layout is the testable part.
    fn entry_id(e: &Entry) -> Option<&'static str> {
        match e {
            Entry::Custom { id, .. } => Some(*id),
            _ => None,
        }
    }

    #[test]
    fn close_target_settings_when_settings_focused() {
        assert_eq!(close_target(true, true, false), CloseTarget::Settings);
        assert_eq!(close_target(true, false, false), CloseTarget::Settings);
    }

    #[test]
    fn close_target_main_only_when_visible_and_focused() {
        assert_eq!(close_target(false, true, true), CloseTarget::Main);
    }

    #[test]
    fn close_target_nothing_when_main_hidden_or_unfocused() {
        assert_eq!(close_target(false, false, false), CloseTarget::Nothing);
        assert_eq!(close_target(false, false, true), CloseTarget::Nothing);
        assert_eq!(close_target(false, true, false), CloseTarget::Nothing);
    }

    #[test]
    fn menu_has_custom_quit_and_file_items() {
        let menu = layout("BranchKite");
        let all: Vec<&Entry> = menu.iter().flat_map(|(_, e)| e).collect();

        let ids: Vec<&str> = all.iter().filter_map(|e| entry_id(e)).collect();
        for id in [QUIT_ID, NEW_TERMINAL_ID, CLOSE_ID] {
            assert!(ids.contains(&id), "missing {id} in {ids:?}");
        }
        // `Entry` has no predefined Quit / Close Window: ⌘Q and ⌘W belong to
        // the custom items. The app submenu ends with the custom Quit and the
        // Window submenu keeps only Minimize / Maximize.
        let app_menu = &menu[0].1;
        assert_eq!(app_menu.last().map(entry_id), Some(Some(QUIT_ID)));
        let window = &menu.iter().find(|(t, _)| t == "Window").expect("Window").1;
        assert_eq!(window, &[Entry::Minimize, Entry::Maximize]);

        let titles: Vec<&str> = menu.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(titles, ["BranchKite", "File", "Edit", "View", "Window"]);
        assert!(all.contains(&&custom(QUIT_ID, "Quit BranchKite", Some("CmdOrCtrl+Q"))));
        assert!(all.contains(&&custom(
            NEW_TERMINAL_ID,
            "New Terminal",
            Some("CmdOrCtrl+T")
        )));
        assert!(all.contains(&&custom(CLOSE_ID, "Close", Some("CmdOrCtrl+W"))));
    }
}
