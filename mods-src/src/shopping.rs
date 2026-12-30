//! Whether the wardrobe or a shop is open. What the player presses there is meant for that menu,
//! so the keys and the mouse wheel of the mods rest.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The menu fades out for a moment after it is closed.
const AFTER_MS: u64 = 500;

static UNTIL_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// To be said on each frame.
pub fn tell(open: bool) {
    if open {
        UNTIL_MS.store(now_ms() + AFTER_MS, Ordering::Release);
    }
}

pub fn open() -> bool {
    now_ms() < UNTIL_MS.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_lasts_a_moment_after_the_menu_closed() {
        assert!(!super::open());
        super::tell(true);
        super::tell(false);
        assert!(super::open());
        std::thread::sleep(std::time::Duration::from_millis(super::AFTER_MS + 100));
        assert!(!super::open());
    }
}