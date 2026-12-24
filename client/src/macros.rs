use serde::{Deserialize, Serialize};
use std::{sync::atomic::{AtomicBool, Ordering::SeqCst}, thread, time::Duration};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub enum Step { Wait(f32), Down(String), Up(String), Text(String) }
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Mac { pub category: String, pub name: String, pub key: u8, pub steps: Vec<Step> }

pub static STOP: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Z řádků /me a /do udělá sekvenci: čekání, T, text, Enter.
pub fn from_lines(text: &str) -> Vec<Step> {
    let k = |s: &str| s.to_string();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).flat_map(|l| vec![
        Step::Wait(1.0), Step::Down(k("T")), Step::Up(k("T")), Step::Wait(0.5),
        Step::Text(k(l)), Step::Down(k("Enter")), Step::Up(k("Enter")),
    ]).collect()
}

fn send(vk: u16, scan: u16, flags: u32) {
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
    if unsafe { SendInput(1, &i, std::mem::size_of::<INPUT>() as i32) } == 0 { crate::sys::log("SendInput selhal"); }
}
// Hry čtou scan kódy, proto se posílají spolu s virtuálním kódem.
fn key(name: &str, up: bool) {
    let n = name.trim().to_uppercase();
    let vk = match n.as_str() {
        "ENTER" => 0x0D, "ESC" => 0x1B, "TAB" => 0x09, "SPACE" => 0x20,
        _ if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => n.as_bytes()[0] as u16,
        _ => return,
    };
    let scan = unsafe { MapVirtualKeyW(vk as u32, 0) } as u16;
    send(vk, scan, if up { KEYEVENTF_KEYUP } else { 0 });
    thread::sleep(Duration::from_millis(40));
}
fn pause(secs: f32) {
    for _ in 0..(secs.clamp(0.0, 60.0) * 20.0) as u32 {
        if STOP.load(SeqCst) { return; }
        thread::sleep(Duration::from_millis(50));
    }
}

pub fn run(steps: Vec<Step>) {
    if BUSY.swap(true, SeqCst) { return; }
    STOP.store(false, SeqCst);
    thread::spawn(move || {
        let mut held: Vec<String> = Vec::new();
        for s in steps {
            if STOP.load(SeqCst) { break; }
            match s {
                Step::Wait(t) => pause(t),
                Step::Down(k) => { key(&k, false); held.push(k); }
                Step::Up(k) => { key(&k, true); held.retain(|h| h != &k); }
                Step::Text(t) => {
                    for u in t.encode_utf16() {
                        if STOP.load(SeqCst) { break; }
                        send(0, u, KEYEVENTF_UNICODE);
                        send(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
                        thread::sleep(Duration::from_millis(6));
                    }
                    pause(0.2);
                }
            }
        }
        for k in held { key(&k, true); }
        BUSY.store(false, SeqCst);
    });
}
