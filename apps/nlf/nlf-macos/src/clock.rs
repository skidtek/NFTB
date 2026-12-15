//! L'instant présent, lu sur les deux horloges de macOS.
//!
//! En développement, `NLF_DEV_SPEED=60` fait passer une heure en une minute.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use nlf_core::{Now, Wall};
use toolbox_kit::system;

/// Accélération du temps (1 hors développement).
pub fn speed() -> i64 {
    static SPEED: OnceLock<i64> = OnceLock::new();
    *SPEED.get_or_init(|| {
        std::env::var("NLF_DEV_SPEED")
            .ok()
            .and_then(|v| v.parse().ok())
            .map_or(1, |v: i64| v.clamp(1, 3600))
    })
}

pub fn mono() -> i64 {
    system::continuous_millis() * speed()
}

pub fn now() -> Now {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Now {
        mono: mono(),
        wall: Wall {
            unix,
            offset: system::utc_offset(),
        },
    }
}
