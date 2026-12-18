//! Text for whoever started the exe.

use std::io::Write;

/// Prints `text`; false when there is nowhere to print it. The release exe is
/// a GUI app with no console of its own: output that is redirected (a pipe or
/// a file) is used as is, otherwise the parent's console (cmd, PowerShell) is
/// borrowed.
pub(crate) fn print(text: &str) -> bool {
    let Some(borrowed) = output() else { return false };
    // The shell's prompt is already on the line.
    let start = if borrowed { "\n" } else { "" };
    // Whoever reads may have stopped: nothing to do about that.
    let _ = writeln!(std::io::stdout(), "{start}{text}");
    if borrowed {
        press_enter();
    }
    true
}

/// Where the text goes: `Some(false)` to the process's own output,
/// `Some(true)` to the parent's console, `None` nowhere.
#[cfg(windows)]
fn output() -> Option<bool> {
    use windows::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE};
    // SAFETY: plain calls with constant arguments; a failed attach just leaves no console.
    unsafe {
        let has_output = GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|handle| !handle.is_invalid());
        if has_output {
            return Some(false);
        }
        AttachConsole(ATTACH_PARENT_PROCESS).is_ok().then_some(true)
    }
}

/// An interactive shell doesn't wait for a GUI app, so its prompt is already
/// showing above our text and the cursor looks stuck after it. An Enter in the
/// console's input makes the shell draw a fresh prompt below. Not when
/// something was typed meanwhile: the Enter would run it. Where the caller does
/// wait (a .bat file), the Enter reaches whatever reads input next.
#[cfg(windows)]
fn press_enter() {
    use windows::Win32::System::Console::{
        GetNumberOfConsoleInputEvents, GetStdHandle, WriteConsoleInputW, INPUT_RECORD, INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD,
        KEY_EVENT_RECORD_0, STD_INPUT_HANDLE,
    };
    let key = |down: bool| INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: down.into(),
                wRepeatCount: 1,
                wVirtualKeyCode: 0x0D,
                wVirtualScanCode: 0x1C,
                uChar: KEY_EVENT_RECORD_0 { UnicodeChar: '\r' as u16 },
                dwControlKeyState: 0,
            },
        },
    };
    let mut written = 0;
    // SAFETY: the records and `written` outlive the call. Best effort: if it
    // fails, the user presses Enter themselves.
    unsafe {
        let Ok(input) = GetStdHandle(STD_INPUT_HANDLE) else { return };
        let mut waiting = 0;
        if GetNumberOfConsoleInputEvents(input, &mut waiting).is_ok() && waiting == 0 {
            let _ = WriteConsoleInputW(input, &[key(true), key(false)], &mut written);
        }
    }
}

/// Elsewhere the process's own output is the console.
#[cfg(not(windows))]
fn output() -> Option<bool> {
    Some(false)
}

/// Elsewhere there is no prompt to bring back.
#[cfg(not(windows))]
fn press_enter() {}
