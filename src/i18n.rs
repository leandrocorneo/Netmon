use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

const AUTO: u8 = 0;
const PT: u8 = 1;
const EN: u8 = 2;
const LANG_PORTUGUESE: u16 = 0x16;

pub const CODES: [&str; 3] = ["auto", "pt", "en"];

static MODE: AtomicU8 = AtomicU8::new(AUTO);

fn parse(lang: &str) -> u8 {
    match lang.trim().to_ascii_lowercase().as_str() {
        "pt" | "pt-br" | "pt_br" | "portuguese" | "portugues" | "português" => PT,
        "en" | "en-us" | "en_us" | "english" => EN,
        _ => AUTO,
    }
}

pub fn set(lang: &str) {
    MODE.store(parse(lang), Ordering::Relaxed);
}

pub fn pt() -> bool {
    match MODE.load(Ordering::Relaxed) {
        PT => true,
        EN => false,
        _ => (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == LANG_PORTUGUESE,
    }
}

pub fn tr(pt_text: &'static str, en_text: &'static str) -> &'static str {
    if pt() {
        pt_text
    } else {
        en_text
    }
}

pub fn choices() -> Vec<String> {
    vec![
        tr("Automático (Windows)", "Automatic (Windows)").into(),
        "Português".into(),
        "English".into(),
    ]
}

pub fn choice_index(lang: &str) -> usize {
    parse(lang) as usize
}
