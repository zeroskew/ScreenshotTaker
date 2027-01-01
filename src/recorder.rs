//! The field of the settings which takes the pressed keys as a hotkey.

use crate::{
    theme::colors,
    widgets::{Icon, icon},
};
use eframe::egui::{self, Align2, Event, EventFilter, FontId, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

/// The text of a hotkey as the config has it. None for keys which are no good as one: alone they would be lost for typing, or the
/// system needs them.
fn hotkey(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Option<String> {
    let function = key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    let alone = function || ["PrintScreen", "Pause", "ScrollLock"].contains(&key);
    if !(alone || ctrl || alt || win) || ["Tab", "Escape"].contains(&key) || alt && key == "F4" {
        return None;
    }
    let mut out = String::new();
    for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+"), (win, "Super+")] {
        if on {
            out += name;
        }
    }
    out += key;
    out.parse::<global_hotkey::hotkey::HotKey>().ok().map(|_| out)
}

fn from_event(e: &Event, now: egui::Modifiers) -> Option<String> {
    let (m, keys) = match e {
        Event::Key { key, physical_key, pressed: true, modifiers, .. } => (*modifiers, [Some(*key), *physical_key]),
        // egui makes these out of the keys
        Event::Copy => (now, [Some(Key::C), None]),
        Event::Cut => (now, [Some(Key::X), None]),
        Event::Paste(_) => (now, [Some(Key::V), None]),
        _ => return None,
    };
    // With Shift the first one can be a character that is no key, like a question mark
    keys.into_iter().flatten().find_map(|key| {
        let name = match key {
            Key::Equals => "=",
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::Backtick => "`",
            k => k.name(),
        };
        hotkey(m.ctrl, m.alt, m.shift, false, name)
    })
}

/// Returns true while it waits for keys.
pub fn recorder(ui: &mut Ui, text: &mut String, name: &str, label: Id) -> bool {
    let c = colors(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(200.0, 30.0), Sense::click());
    let r = r.labelled_by(label);
    if r.clicked() {
        r.request_focus();
    }
    let active = r.has_focus();
    if active {
        // The arrow keys would go to the next field
        let filter = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let (keys, clear) = ui.input(|i| {
            let clear = i.modifiers.is_none() && (i.key_pressed(Key::Backspace) || i.key_pressed(Key::Delete));
            (i.events.iter().filter_map(|e| from_event(e, i.modifiers)).next_back(), clear)
        });
        #[cfg(windows)]
        let keys = hook::take().or(keys);
        if let Some(keys) = keys {
            *text = keys;
        } else if clear {
            text.clear();
        }
    }

    let edge = if active { c.accent } else if r.hovered() { c.muted } else { c.line };
    ui.painter().rect(rect, 5.0, c.field, Stroke::new(1.0, edge), StrokeKind::Inside);
    let clear = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(22.0));
    if !text.is_empty() {
        let x = ui.interact(clear, r.id.with("clear"), Sense::click()).on_hover_text("Remove");
        x.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Remove hotkey: {name}")));
        if x.hovered() || x.has_focus() {
            ui.painter().rect_filled(clear, 4.0, c.hover);
        }
        if x.clicked() {
            text.clear();
        }
    }

    let (shown, color) = match (text.is_empty(), active) {
        (true, true) => ("Press the keys…".to_string(), c.muted),
        (true, false) => ("None".to_string(), c.muted),
        _ => (if cfg!(windows) { text.replace("Super+", "Win+") } else { text.clone() }, c.text),
    };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {shown}")));
    ui.painter().text(pos2(rect.left() + 9.0, rect.center().y), Align2::LEFT_CENTER, shown, FontId::proportional(14.0), color);
    if !text.is_empty() {
        icon(ui.painter(), Rect::from_center_size(clear.center(), Vec2::splat(10.0)), Icon::Close, c.muted);
    }
    active
}

/// Windows gives a hotkey only to the program that registered it, which is the icon here, and never tells a window that
/// PrintScreen was pressed. A hook sees the keys before that.
#[cfg(windows)]
pub mod hook {
    use eframe::egui::Context;
    use std::cell::RefCell;
    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Input::{KeyboardAndMouse::*, RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices},
            WindowsAndMessaging::{
                CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, HHOOK, KBDLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx,
                WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
            },
        },
    };

    struct State {
        ctx: Context,
        keys: Option<String>,
        /// The Windows key is held. The system doesn't know, or it would open the start menu
        win: bool,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    /// Takes the keys as long as it exists. Windows calls it on the thread of the window.
    pub struct Hook(HHOOK);

    impl Hook {
        pub fn new(ctx: &Context) -> Option<Self> {
            // winit asks for raw input, which egui doesn't use. With it Windows leaves out the hooks of the same program
            let keyboard = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_REMOVE, hwndTarget: std::ptr::null_mut() };
            unsafe { RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) };
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(pressed), GetModuleHandleW(std::ptr::null()), 0) };
            if hook.is_null() {
                return None;
            }
            STATE.set(Some(State { ctx: ctx.clone(), keys: None, win: false }));
            Some(Self(hook))
        }
    }

    impl Drop for Hook {
        fn drop(&mut self) {
            unsafe { UnhookWindowsHookEx(self.0) };
            STATE.set(None);
        }
    }

    pub fn take() -> Option<String> {
        STATE.with_borrow_mut(|s| s.as_mut()?.keys.take())
    }

    unsafe extern "system" fn pressed(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        unsafe {
            let here = || GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()) == GetCurrentThreadId();
            if code >= 0 && here() {
                let key = (*(data as *const KBDLLHOOKSTRUCT)).vkCode as VIRTUAL_KEY;
                let down = [WM_KEYDOWN, WM_SYSKEYDOWN].contains(&(message as u32));
                if STATE.with_borrow_mut(|s| s.as_mut().is_some_and(|s| handle(s, key, down))) {
                    return 1;
                }
            }
            CallNextHookEx(std::ptr::null_mut(), code, message, data)
        }
    }

    /// Returns true when nobody else should get the key.
    fn handle(s: &mut State, key: VIRTUAL_KEY, down: bool) -> bool {
        if [VK_LWIN, VK_RWIN].contains(&key) {
            // One that was held before belongs to the system
            let ours = down || s.win;
            s.win = down;
            return ours;
        }
        if !down {
            return false;
        }
        let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k as i32) } < 0;
        let Some(keys) = name(key).and_then(|n| super::hotkey(held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT), s.win, &n)) else { return false };
        s.keys = Some(keys);
        s.ctx.request_repaint();
        true
    }

    /// The names which global-hotkey turns into the same key again.
    pub fn name(key: VIRTUAL_KEY) -> Option<String> {
        Some(match key {
            VK_0..=VK_9 | VK_A..=VK_Z => char::from(key as u8).to_string(),
            VK_F1..=VK_F24 => format!("F{}", key - VK_F1 + 1),
            VK_NUMPAD0..=VK_NUMPAD9 => format!("Num{}", key - VK_NUMPAD0),
            _ => match key {
                VK_SNAPSHOT => "PrintScreen",
                // Ctrl+Pause comes as Cancel
                VK_PAUSE | VK_CANCEL => "Pause",
                VK_SCROLL => "ScrollLock",
                VK_INSERT => "Insert",
                VK_DELETE => "Delete",
                VK_HOME => "Home",
                VK_END => "End",
                VK_PRIOR => "PageUp",
                VK_NEXT => "PageDown",
                VK_LEFT => "Left",
                VK_RIGHT => "Right",
                VK_UP => "Up",
                VK_DOWN => "Down",
                VK_SPACE => "Space",
                VK_RETURN => "Enter",
                VK_BACK => "Backspace",
                VK_ADD => "NumAdd",
                VK_SUBTRACT => "NumSubtract",
                VK_MULTIPLY => "NumMultiply",
                VK_DIVIDE => "NumDivide",
                VK_DECIMAL => "NumDecimal",
                VK_OEM_PLUS => "=",
                VK_OEM_MINUS => "-",
                VK_OEM_COMMA => ",",
                VK_OEM_PERIOD => ".",
                VK_OEM_1 => ";",
                VK_OEM_2 => "/",
                VK_OEM_3 => "`",
                VK_OEM_4 => "[",
                VK_OEM_5 => "\\",
                VK_OEM_6 => "]",
                VK_OEM_7 => "'",
                _ => return None,
            }
            .into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_for_typing_need_a_modifier() {
        let key = |ctrl, alt, shift, key| hotkey(ctrl, alt, shift, false, key);
        assert_eq!(key(false, false, false, "PrintScreen").as_deref(), Some("PrintScreen"));
        assert_eq!(key(true, false, true, "F9").as_deref(), Some("Ctrl+Shift+F9"));
        assert_eq!(hotkey(false, false, true, true, "S").as_deref(), Some("Shift+Super+S"));
        assert_eq!(key(false, false, true, "A"), None);
        assert_eq!(key(false, true, false, "Tab"), None);
        assert_eq!(key(false, true, false, "F4"), None);
        assert_eq!(key(true, false, false, "Banana"), None);
    }

    #[cfg(windows)]
    #[test]
    fn all_names_are_valid() {
        let names: Vec<_> = (0..=255).filter_map(hook::name).collect();
        assert!(names.len() > 90, "{}", names.len());
        for n in names {
            assert!(format!("Ctrl+{n}").parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{n}");
        }
    }
}
