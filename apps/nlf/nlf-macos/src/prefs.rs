//! Réglages de NLF mémorisés dans NSUserDefaults. Chaque valeur a un défaut sobre
//! (spec : « Réglages »).

use nlf_core::{Config, Durations, Rhythm};
use objc2::rc::Retained;
use objc2_foundation::{NSString, NSUserDefaults};

const RHYTHM: &str = "rhythm";
const FOCUS: &str = "customFocusMinutes";
const SHORT: &str = "customBreakMinutes";
const LONG: &str = "customLongBreakMinutes";
const CYCLE: &str = "sessionsBeforeLongBreak";
const AUTO_BREAK: &str = "startBreakAutomatically";
const AUTO_FOCUS: &str = "startFocusAutomatically";
const EXTEND: &str = "extendMinutes";
const SCALE_BREAK: &str = "scaleBreakAfterExtension";
const PAUSE_ON_SLEEP: &str = "pauseOnSleep";
const CONFIRM: &str = "confirmCancelAfterMinutes";
const SECONDS: &str = "secondsInMenuBar";
const PANEL_AT_END: &str = "openPanelAtEnd";
const DECOR: &str = "decor";
const ACCENT_FRUIT: &str = "fruitsInAccentColor";

/// Sessions avant la longue pause (0 : jamais).
pub const CYCLE_CHOICES: [i64; 8] = [2, 3, 4, 5, 6, 7, 8, 0];
/// Durées de « +5 », en minutes.
pub const EXTEND_CHOICES: [i64; 6] = [1, 2, 3, 5, 10, 15];
/// Confirmation de l'annulation après tant de minutes de focus (0 : toujours ;
/// -1 : jamais).
pub const CONFIRM_CHOICES: [i64; 5] = [0, 1, 5, 10, -1];

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn integer_or(key: &str, default: i64) -> i64 {
    let d = defaults();
    if d.objectForKey(&ns(key)).is_some() {
        d.integerForKey(&ns(key)) as i64
    } else {
        default
    }
}

fn set_integer(key: &str, value: i64) {
    defaults().setInteger_forKey(value as isize, &ns(key));
}

fn flag_or(key: &str, default: bool) -> bool {
    let d = defaults();
    if d.objectForKey(&ns(key)).is_some() {
        d.boolForKey(&ns(key))
    } else {
        default
    }
}

fn set_flag(key: &str, value: bool) {
    defaults().setBool_forKey(value, &ns(key));
}

/// La valeur réglée si elle fait partie des choix, sinon le défaut.
fn choice(key: &str, choices: &[i64], default: i64) -> i64 {
    let value = integer_or(key, default);
    if choices.contains(&value) {
        value
    } else {
        default
    }
}

pub fn rhythm() -> Rhythm {
    defaults()
        .stringForKey(&ns(RHYTHM))
        .and_then(|code| Rhythm::from_code(&code.to_string()))
        .unwrap_or(Rhythm::Classic)
}

pub fn set_rhythm(rhythm: Rhythm) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&ns(rhythm.code())), &ns(RHYTHM)) };
}

/// Durées du rythme personnalisé (celles du rythme classique tant qu'il n'est pas réglé).
pub fn custom() -> Durations {
    let classic = Durations::CLASSIC;
    Durations {
        focus: integer_or(FOCUS, classic.focus),
        short_break: integer_or(SHORT, classic.short_break),
        long_break: integer_or(LONG, classic.long_break),
    }
    .clamped()
}

pub fn set_custom(durations: Durations) {
    let d = durations.clamped();
    set_integer(FOCUS, d.focus);
    set_integer(SHORT, d.short_break);
    set_integer(LONG, d.long_break);
}

pub fn durations() -> Durations {
    rhythm().durations(custom())
}

pub fn cycle() -> i64 {
    choice(CYCLE, &CYCLE_CHOICES, 4)
}

pub fn set_cycle(value: i64) {
    set_integer(CYCLE, value);
}

pub fn extend() -> i64 {
    choice(EXTEND, &EXTEND_CHOICES, 5)
}

pub fn set_extend(value: i64) {
    set_integer(EXTEND, value);
}

pub fn confirm_after() -> i64 {
    choice(CONFIRM, &CONFIRM_CHOICES, 5)
}

pub fn set_confirm_after(value: i64) {
    set_integer(CONFIRM, value);
}

pub fn auto_break() -> bool {
    flag_or(AUTO_BREAK, true)
}

pub fn set_auto_break(on: bool) {
    set_flag(AUTO_BREAK, on);
}

pub fn auto_focus() -> bool {
    flag_or(AUTO_FOCUS, false)
}

pub fn set_auto_focus(on: bool) {
    set_flag(AUTO_FOCUS, on);
}

pub fn scale_break() -> bool {
    flag_or(SCALE_BREAK, true)
}

pub fn set_scale_break(on: bool) {
    set_flag(SCALE_BREAK, on);
}

pub fn pause_on_sleep() -> bool {
    flag_or(PAUSE_ON_SLEEP, false)
}

pub fn set_pause_on_sleep(on: bool) {
    set_flag(PAUSE_ON_SLEEP, on);
}

/// Secondes affichées dans la barre des menus. Non par défaut : macOS redessine
/// l'icône à chaque changement, ce qui coûte près de 3 % de processeur.
pub fn seconds() -> bool {
    flag_or(SECONDS, false)
}

pub fn set_seconds(on: bool) {
    set_flag(SECONDS, on);
}

/// Le panneau s'ouvre à la fin d'un décompte.
pub fn panel_at_end() -> bool {
    flag_or(PANEL_AT_END, true)
}

pub fn set_panel_at_end(on: bool) {
    set_flag(PANEL_AT_END, on);
}

/// Décor du panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decor {
    Tree,
    Plain,
}

impl Decor {
    pub const ALL: [Self; 2] = [Self::Tree, Self::Plain];

    fn code(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Plain => "plain",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Oranger",
            Self::Plain => "Sobre",
        }
    }
}

pub fn decor() -> Decor {
    let code = defaults().stringForKey(&ns(DECOR)).map(|s| s.to_string());
    Decor::ALL
        .into_iter()
        .find(|d| Some(d.code()) == code.as_deref())
        .unwrap_or(Decor::Tree)
}

pub fn set_decor(decor: Decor) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&ns(decor.code())), &ns(DECOR)) };
}

/// Oranges dans la couleur d'accentuation plutôt qu'orange.
pub fn accent_fruit() -> bool {
    flag_or(ACCENT_FRUIT, false)
}

pub fn set_accent_fruit(on: bool) {
    set_flag(ACCENT_FRUIT, on);
}

/// Réglages lus par le minuteur.
pub fn config() -> Config {
    Config {
        durations: durations(),
        cycle: u32::try_from(cycle()).ok().filter(|n| *n > 0),
        auto_break: auto_break(),
        auto_focus: auto_focus(),
        extend: extend(),
        scale_break: scale_break(),
        pause_on_sleep: pause_on_sleep(),
        // Réglable avec la Récolte (J4).
        day_start: 0,
    }
}
