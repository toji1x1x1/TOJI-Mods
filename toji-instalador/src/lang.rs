//! The language of this program: Portuguese, English or Spanish. The window's own texts are in
//! `ui/app.js`; here are those that come from the work itself.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Lang {
    Pt,
    En,
    Es,
}

static NOW: AtomicU8 = AtomicU8::new(Lang::Pt as u8);

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Pt => "pt",
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        [Lang::Pt, Lang::En, Lang::Es].into_iter().find(|l| l.code() == code.trim())
    }

    /// The low ten bits of what Windows calls a language are the language without its country.
    fn of_windows(id: u16) -> Lang {
        match id & 0x3FF {
            0x16 => Lang::Pt,
            0x0A => Lang::Es,
            _ => Lang::En,
        }
    }

    pub fn windows() -> Lang {
        Lang::of_windows(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
    }
}

pub fn now() -> Lang {
    match NOW.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Es,
        _ => Lang::Pt,
    }
}

pub fn set(lang: Lang) {
    NOW.store(lang as u8, Ordering::Relaxed);
}

/// `format!` with the text in the three languages: Portuguese, English, Spanish.
macro_rules! t {
    ($pt:literal, $en:literal, $es:literal $(, $arg:expr)* $(,)?) => {
        match $crate::lang::now() {
            $crate::lang::Lang::Pt => format!($pt $(, $arg)*),
            $crate::lang::Lang::En => format!($en $(, $arg)*),
            $crate::lang::Lang::Es => format!($es $(, $arg)*),
        }
    };
}
pub(crate) use t;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_decides_until_the_player_does() {
        assert_eq!(Lang::of_windows(0x0416), Lang::Pt); // Brazil
        assert_eq!(Lang::of_windows(0x0816), Lang::Pt); // Portugal
        assert_eq!(Lang::of_windows(0x080A), Lang::Es); // Mexico
        assert_eq!(Lang::of_windows(0x0C0A), Lang::Es); // Spain
        assert_eq!(Lang::of_windows(0x0409), Lang::En);
        assert_eq!(Lang::of_windows(0x0407), Lang::En, "any other language");
        assert_eq!(Lang::from_code("es\r\n"), Some(Lang::Es));
        assert_eq!(Lang::from_code("fr"), None);
    }
}