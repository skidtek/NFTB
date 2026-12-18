//! Lecture et écriture des réglages dans `NSUserDefaults` (clés de la spec).

use std::collections::{HashMap, HashSet};

use nfm_core::{BUNDLE_ID, CalendarOverride, Rgb, Settings};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSMutableDictionary, NSString, NSUserDefaults};
use toolbox_kit::toolbox;

const LEAD: &str = "alertLeadMinutes";
const ENABLED: &str = "enabledCalendarIds";
const SKIP_ALL_DAY: &str = "skipAllDay";
const SKIP_DECLINED: &str = "skipDeclined";
const SOUND: &str = "soundName";
const SHOW_LINK: &str = "showLinkInAlert";
const COUNTDOWN: &str = "showCountdownInMenuBar";
const SHOW_ICON: &str = "showMenuBarIcon";
const OVERRIDES: &str = "calendarOverrides";

// Champs d'une personnalisation d'agenda (toutes des chaînes).
const O_NAME: &str = "name";
const O_COLOR: &str = "color";
const O_SOUND: &str = "soundName";
const O_LEAD: &str = "alertLeadMinutes";

fn key(name: &str) -> Retained<NSString> {
    NSString::from_str(name)
}

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn bool_or(d: &NSUserDefaults, name: &str, default: bool) -> bool {
    if d.objectForKey(&key(name)).is_some() {
        d.boolForKey(&key(name))
    } else {
        default
    }
}

/// Charge les réglages ; toute clé absente prend sa valeur par défaut.
pub fn load() -> Settings {
    let d = defaults();
    let base = Settings::default();
    let lead = if d.objectForKey(&key(LEAD)).is_some() {
        d.integerForKey(&key(LEAD)) as i64
    } else {
        base.alert_lead_minutes
    };
    let enabled = d
        .stringArrayForKey(&key(ENABLED))
        .map(|ids| ids.iter().map(|id| id.to_string()).collect::<HashSet<_>>());
    Settings {
        alert_lead_minutes: lead,
        enabled_calendar_ids: enabled,
        skip_all_day: bool_or(&d, SKIP_ALL_DAY, base.skip_all_day),
        skip_declined: bool_or(&d, SKIP_DECLINED, base.skip_declined),
        sound_name: d
            .stringForKey(&key(SOUND))
            .map_or(base.sound_name, |s| s.to_string()),
        show_link_in_alert: bool_or(&d, SHOW_LINK, base.show_link_in_alert),
        show_countdown_in_menu_bar: bool_or(&d, COUNTDOWN, base.show_countdown_in_menu_bar),
        // Même interrupteur que « Icône séparée » dans OFA (domaine partagé) ;
        // le réglage local sert de valeur de départ.
        show_menu_bar_icon: toolbox::icon_visible(BUNDLE_ID)
            .unwrap_or_else(|| bool_or(&d, SHOW_ICON, base.show_menu_bar_icon)),
        calendar_overrides: load_overrides(&d),
    }
}

fn load_overrides(d: &NSUserDefaults) -> HashMap<String, CalendarOverride> {
    let Some(all) = d.dictionaryForKey(&key(OVERRIDES)) else {
        return HashMap::new();
    };
    let (ids, values) = all.to_vecs();
    ids.iter()
        .zip(values)
        .filter_map(|(id, value)| {
            let fields = value.downcast::<NSDictionary>().ok()?;
            let get = |name: &str| -> Option<String> {
                let value = fields.objectForKey(&key(name))?;
                Some(value.downcast::<NSString>().ok()?.to_string())
            };
            let o = CalendarOverride {
                name: get(O_NAME),
                color: get(O_COLOR).and_then(|hex| Rgb::from_hex(&hex)),
                sound_name: get(O_SOUND),
                alert_lead_minutes: get(O_LEAD).and_then(|m| m.parse().ok()),
            };
            (!o.is_empty()).then(|| (id.to_string(), o))
        })
        .collect()
}

/// Enregistre tous les réglages.
pub fn save(settings: &Settings) {
    let d = defaults();
    d.setInteger_forKey(settings.alert_lead_minutes as isize, &key(LEAD));
    match &settings.enabled_calendar_ids {
        Some(ids) => {
            let mut ids: Vec<_> = ids.iter().collect();
            ids.sort();
            let ids: Vec<Retained<NSString>> =
                ids.iter().map(|id| NSString::from_str(id)).collect();
            let array = NSArray::from_retained_slice(&ids);
            // SAFETY: un NSArray de NSString est une valeur de property list valide.
            unsafe { d.setObject_forKey(Some(&array), &key(ENABLED)) };
        }
        None => d.removeObjectForKey(&key(ENABLED)),
    }
    d.setBool_forKey(settings.skip_all_day, &key(SKIP_ALL_DAY));
    d.setBool_forKey(settings.skip_declined, &key(SKIP_DECLINED));
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { d.setObject_forKey(Some(&NSString::from_str(&settings.sound_name)), &key(SOUND)) };
    d.setBool_forKey(settings.show_link_in_alert, &key(SHOW_LINK));
    d.setBool_forKey(settings.show_countdown_in_menu_bar, &key(COUNTDOWN));
    d.setBool_forKey(settings.show_menu_bar_icon, &key(SHOW_ICON));
    toolbox::set_icon_visible(BUNDLE_ID, settings.show_menu_bar_icon);

    let all = NSMutableDictionary::<NSString, AnyObject>::new();
    for (id, o) in &settings.calendar_overrides {
        let fields = NSMutableDictionary::<NSString, AnyObject>::new();
        let put = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                fields.insert(&*key(name), &*NSString::from_str(&value));
            }
        };
        put(O_NAME, o.name.clone());
        put(O_COLOR, o.color.map(Rgb::to_hex));
        put(O_SOUND, o.sound_name.clone());
        put(O_LEAD, o.alert_lead_minutes.map(|m| m.to_string()));
        all.insert(&*key(id), &*fields);
    }
    // SAFETY: dictionnaire de dictionnaires de chaînes : property list valide.
    unsafe { d.setObject_forKey(Some(&all), &key(OVERRIDES)) };
}

/// Raccourci global « Rejoindre la prochaine réunion » (aucun par défaut).
const JOIN_SHORTCUT: &str = "joinNextShortcut";

pub fn load_join_shortcut() -> Option<toolbox_kit::hotkey::Shortcut> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&key(JOIN_SHORTCUT))
        .and_then(|text| toolbox_kit::hotkey::Shortcut::from_storage(&text.to_string()))
}

pub fn save_join_shortcut(shortcut: Option<&toolbox_kit::hotkey::Shortcut>) {
    let d = NSUserDefaults::standardUserDefaults();
    match shortcut {
        // SAFETY: un NSString est une valeur de property list valide.
        Some(s) => unsafe {
            d.setObject_forKey(
                Some(&NSString::from_str(&s.to_storage())),
                &key(JOIN_SHORTCUT),
            )
        },
        None => d.removeObjectForKey(&key(JOIN_SHORTCUT)),
    }
}
