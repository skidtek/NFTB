//! Réglages de NFF mémorisés dans NSUserDefaults (spec : tableau « Réglages »).

use nff_core::history::Retention;
use nff_core::palette::Palettes;
use nff_core::{AfterCapture, BarSize, Corner, ExportScale, Mode, SaveFolder};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSString, NSUserDefaults};
use toolbox_kit::hotkey::Shortcut;

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn string(key: &str) -> Option<String> {
    defaults().stringForKey(&ns(key)).map(|s| s.to_string())
}

fn set_string(key: &str, value: &str) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&ns(value)), &ns(key)) };
}

fn shortcut_key(mode: Mode) -> String {
    format!("shortcut.{}", mode.id())
}

/// Le raccourci par défaut d'un mode tel que la spec le fixe (positions QWERTY).
pub fn spec_shortcut(mode: Mode) -> Shortcut {
    let d = mode.default_shortcut();
    Shortcut {
        key_code: d.key_code,
        modifiers: d.modifiers,
        key: std::borrow::Cow::Borrowed(d.key),
    }
}

/// Le raccourci par défaut sur le clavier de l'utilisateur : une lettre est
/// cherchée là où elle est vraiment (sur AZERTY, M n'est pas à la place du M
/// QWERTY). Les chiffres gardent leur touche (même position partout).
pub fn default_shortcut(mode: Mode) -> Shortcut {
    let mut shortcut = spec_shortcut(mode);
    let letter = shortcut
        .key
        .chars()
        .next()
        .filter(char::is_ascii_alphabetic);
    if let Some(code) = letter.and_then(toolbox_kit::hotkey::key_code_for) {
        shortcut.key_code = code;
    }
    shortcut
}

/// Raccourci mémorisé d'un mode ; chaîne vide = aucun ; absent = celui par défaut.
pub fn shortcut(mode: Mode) -> Option<Shortcut> {
    match string(&shortcut_key(mode)) {
        Some(text) if text.is_empty() => None,
        Some(text) => Shortcut::from_storage(&text).or_else(|| Some(default_shortcut(mode))),
        None => Some(default_shortcut(mode)),
    }
}

pub fn set_shortcut(mode: Mode, shortcut: Option<&Shortcut>) {
    set_string(
        &shortcut_key(mode),
        &shortcut.map(Shortcut::to_storage).unwrap_or_default(),
    );
}

const SAVE_FOLDER: &str = "saveFolder";
const AFTER_CAPTURE: &str = "afterCapture";
const SHARE_SERVICE: &str = "shareService";

pub fn save_folder() -> SaveFolder {
    string(SAVE_FOLDER).map_or_else(SaveFolder::default, |code| SaveFolder::from_code(&code))
}

pub fn set_save_folder(folder: &SaveFolder) {
    set_string(SAVE_FOLDER, &folder.code());
}

pub fn after_capture() -> AfterCapture {
    string(AFTER_CAPTURE).map_or_else(AfterCapture::default, |code| AfterCapture::from_code(&code))
}

pub fn set_after_capture(after: AfterCapture) {
    set_string(AFTER_CAPTURE, after.code());
}

/// Service de partage choisi (son titre, ex. « AirDrop »).
pub fn share_service() -> Option<String> {
    string(SHARE_SERVICE).filter(|s| !s.is_empty())
}

pub fn set_share_service(title: &str) {
    set_string(SHARE_SERVICE, title);
}

const BAR_MODE: &str = "barMode";

/// Mode sélectionné dans la barre de capture (le dernier utilisé ; Zone par défaut).
pub fn bar_mode() -> Mode {
    string(BAR_MODE)
        .and_then(|id| Mode::from_id(&id))
        .filter(|m| *m != Mode::Bar)
        .unwrap_or(Mode::Area)
}

pub fn set_bar_mode(mode: Mode) {
    set_string(BAR_MODE, mode.id());
}

const BAR_SIZE: &str = "barSize";
const BAR_CLICK_LAUNCHES: &str = "barClickLaunches";

/// Un clic sur une icône de la barre lance le mode (vrai par défaut) ; sinon il
/// le sélectionne seulement, comme ⌘⇧5, et ↩ ou « Capturer » le lance.
pub fn bar_click_launches() -> bool {
    bool_or(BAR_CLICK_LAUNCHES, true)
}

pub fn set_bar_click_launches(on: bool) {
    defaults().setBool_forKey(on, &ns(BAR_CLICK_LAUNCHES));
}

const NUMBER_ITEM_OFFERED: &str = "editorNumberItemOffered";

/// Le champ Numéro a déjà été ajouté une fois à une barre de
/// l'éditeur enregistrée avant lui : on ne le remet pas si on l'a retiré.
pub fn number_item_offered() -> bool {
    bool_or(NUMBER_ITEM_OFFERED, false)
}

pub fn set_number_item_offered() {
    defaults().setBool_forKey(true, &ns(NUMBER_ITEM_OFFERED));
}

const ROTATE_ITEM_OFFERED: &str = "editorRotateItemOffered";

/// Même principe pour les boutons de rotation.
pub fn rotate_item_offered() -> bool {
    bool_or(ROTATE_ITEM_OFFERED, false)
}

pub fn set_rotate_item_offered() {
    defaults().setBool_forKey(true, &ns(ROTATE_ITEM_OFFERED));
}

/// Taille de la barre de capture (Standard par défaut).
pub fn bar_size() -> BarSize {
    string(BAR_SIZE).map_or_else(BarSize::default, |code| BarSize::from_code(&code))
}

pub fn set_bar_size(size: BarSize) {
    set_string(BAR_SIZE, size.code());
}

// --- Pipette ----------------------------------------------------------------------

const COLOR_FORMAT: &str = "colorDefaultFormat";
const KEEP_P3: &str = "colorKeepDisplayP3";
const COLOR_PANEL: &str = "colorShowPanel";
const COLOR_HISTORY: &str = "colorHistory";

fn bool_or(key: &str, default: bool) -> bool {
    let d = defaults();
    if d.objectForKey(&ns(key)).is_some() {
        d.boolForKey(&ns(key))
    } else {
        default
    }
}

/// Format copié par défaut (HEX par défaut).
pub fn color_format() -> nff_core::color::Format {
    string(COLOR_FORMAT).map_or_else(Default::default, |c| nff_core::color::Format::from_code(&c))
}

pub fn set_color_format(format: nff_core::color::Format) {
    set_string(COLOR_FORMAT, format.code());
}

/// Garder Display P3 au lieu de convertir en sRGB (faux par défaut).
pub fn keep_p3() -> bool {
    bool_or(KEEP_P3, false)
}

pub fn set_keep_p3(on: bool) {
    defaults().setBool_forKey(on, &ns(KEEP_P3));
}

/// Montrer le panneau des formats après chaque prélèvement (vrai par défaut).
pub fn show_color_panel() -> bool {
    bool_or(COLOR_PANEL, true)
}

pub fn set_show_color_panel(on: bool) {
    defaults().setBool_forKey(on, &ns(COLOR_PANEL));
}

/// Les 50 dernières couleurs (HEX sRGB), la plus récente d'abord.
pub fn color_history() -> Vec<String> {
    defaults()
        .stringArrayForKey(&ns(COLOR_HISTORY))
        .map(|list| list.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

pub fn set_color_history(history: &[String]) {
    let items: Vec<Retained<NSString>> = history.iter().map(|h| ns(h)).collect();
    let array = NSArray::from_retained_slice(&items);
    // SAFETY: un NSArray de NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&array), &ns(COLOR_HISTORY)) };
}

const THUMBNAIL_TIMEOUT: &str = "thumbnailTimeoutS";
const EDITOR_ACTUAL_SIZE: &str = "editorOpensAtActualSize";
const WHEEL_ZOOM_KEY: &str = "editorWheelZoomKey";

/// Touche qui fait zoomer la molette (ou le glisser à deux doigts) dans l'éditeur.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WheelZoomKey {
    Option,
    Command,
    /// La molette zoome toujours ; on se déplace au trackpad ou au clic molette.
    Always,
}

impl WheelZoomKey {
    pub const ALL: [Self; 3] = [Self::Option, Self::Command, Self::Always];

    pub fn code(self) -> &'static str {
        match self {
            Self::Option => "option",
            Self::Command => "command",
            Self::Always => "always",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Option => "⌥ Option + molette",
            Self::Command => "⌘ Commande + molette",
            Self::Always => "Molette seule",
        }
    }
}

/// ⌥ par défaut.
pub fn wheel_zoom_key() -> WheelZoomKey {
    let code = string(WHEEL_ZOOM_KEY).unwrap_or_default();
    WheelZoomKey::ALL
        .into_iter()
        .find(|k| k.code() == code)
        .unwrap_or(WheelZoomKey::Option)
}

pub fn set_wheel_zoom_key(key: WheelZoomKey) {
    set_string(WHEEL_ZOOM_KEY, key.code());
}

/// L'éditeur s'ouvre en taille réelle (100 %, texte net) ; sinon ajusté à la
/// fenêtre. Taille réelle par défaut.
pub fn editor_actual_size() -> bool {
    let d = defaults();
    d.objectForKey(&ns(EDITOR_ACTUAL_SIZE)).is_none() || d.boolForKey(&ns(EDITOR_ACTUAL_SIZE))
}

pub fn set_editor_actual_size(on: bool) {
    defaults().setBool_forKey(on, &ns(EDITOR_ACTUAL_SIZE));
}
const FILE_TEMPLATE: &str = "fileNameTemplate";

/// Secondes avant que la vignette disparaisse (0 : jamais). 6 par défaut.
pub fn thumbnail_timeout() -> i64 {
    let d = defaults();
    if d.objectForKey(&ns(THUMBNAIL_TIMEOUT)).is_some() {
        (d.integerForKey(&ns(THUMBNAIL_TIMEOUT)) as i64).clamp(0, 30)
    } else {
        6
    }
}

pub fn set_thumbnail_timeout(seconds: i64) {
    defaults().setInteger_forKey(seconds as isize, &ns(THUMBNAIL_TIMEOUT));
}

/// Modèle du nom de fichier (spec : `fileNameTemplate`).
pub fn file_template() -> String {
    string(FILE_TEMPLATE)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| nff_core::geometry::DEFAULT_TEMPLATE.to_owned())
}

// --- Mesure -----------------------------------------------------------------------

const MEASURE_UNIT: &str = "measureUnit";
const MEASURE_FORMAT: &str = "measureFormat";
const EDGE_TOLERANCE: &str = "edgeTolerance";

pub fn measure_unit() -> nff_core::measure::Unit {
    string(MEASURE_UNIT).map_or_else(Default::default, |c| nff_core::measure::Unit::from_code(&c))
}

pub fn set_measure_unit(unit: nff_core::measure::Unit) {
    set_string(MEASURE_UNIT, unit.code());
}

pub fn measure_format() -> nff_core::measure::CopyFormat {
    string(MEASURE_FORMAT).map_or_else(Default::default, |c| {
        nff_core::measure::CopyFormat::from_code(&c)
    })
}

pub fn set_measure_format(format: nff_core::measure::CopyFormat) {
    set_string(MEASURE_FORMAT, format.code());
}

/// Tolérance de la détection des bords (0 à 50, 8 par défaut).
pub fn edge_tolerance() -> u8 {
    let d = defaults();
    if d.objectForKey(&ns(EDGE_TOLERANCE)).is_some() {
        d.integerForKey(&ns(EDGE_TOLERANCE)).clamp(0, 50) as u8
    } else {
        nff_core::measure::DEFAULT_TOLERANCE
    }
}

pub fn set_edge_tolerance(value: u8) {
    defaults().setInteger_forKey(isize::from(value.min(50)), &ns(EDGE_TOLERANCE));
}

pub fn set_file_template(template: &str) {
    set_string(FILE_TEMPLATE, template.trim());
}

// --- Sortie, vignette et son (J6) ---------------------------------------------------

const EXPORT_SCALE: &str = "exportScale";
const CONVERT_SRGB: &str = "convertToSRGB";
const HIDE_ICONS: &str = "hideDesktopIcons";
const THUMBNAIL_CORNER: &str = "thumbnailCorner";
const CAPTURE_SOUND: &str = "captureSound";

pub fn export_scale() -> ExportScale {
    string(EXPORT_SCALE).map_or_else(Default::default, |c| ExportScale::from_code(&c))
}

pub fn set_export_scale(scale: ExportScale) {
    set_string(EXPORT_SCALE, scale.code());
}

/// Images converties en sRGB (vrai par défaut) : les mêmes couleurs partout.
pub fn convert_srgb() -> bool {
    bool_or(CONVERT_SRGB, true)
}

pub fn set_convert_srgb(on: bool) {
    defaults().setBool_forKey(on, &ns(CONVERT_SRGB));
}

const FREEZE_SCREEN: &str = "freezeScreen";

/// Écran figé au raccourci, pendant qu'on choisit la zone ou la fenêtre (vrai par
/// défaut) : un menu ouvert reste dans la capture.
pub fn freeze_screen() -> bool {
    bool_or(FREEZE_SCREEN, true)
}

pub fn set_freeze_screen(on: bool) {
    defaults().setBool_forKey(on, &ns(FREEZE_SCREEN));
}

pub fn hide_desktop_icons() -> bool {
    bool_or(HIDE_ICONS, false)
}

pub fn set_hide_desktop_icons(on: bool) {
    defaults().setBool_forKey(on, &ns(HIDE_ICONS));
}

pub fn thumbnail_corner() -> Corner {
    string(THUMBNAIL_CORNER).map_or_else(Default::default, |c| Corner::from_code(&c))
}

pub fn set_thumbnail_corner(corner: Corner) {
    set_string(THUMBNAIL_CORNER, corner.code());
}

/// Son joué à la capture (`None` par défaut : silencieux).
pub fn capture_sound() -> Option<String> {
    string(CAPTURE_SOUND).filter(|s| !s.is_empty())
}

pub fn set_capture_sound(name: Option<&str>) {
    set_string(CAPTURE_SOUND, name.unwrap_or_default());
}

// --- Historique, premier plan et palettes (J6) ------------------------------------------

const RETENTION: &str = "historyRetention";
const FLOAT_OPACITY: &str = "floatOpacity";
const FLOATS_CAPTURED: &str = "floatsInCaptures";
const PALETTES: &str = "palettes";

pub fn retention() -> Retention {
    string(RETENTION).map_or_else(Default::default, |c| Retention::from_code(&c))
}

pub fn set_retention(retention: Retention) {
    set_string(RETENTION, &retention.code());
}

/// Opacités proposées pour une capture au premier plan (%).
pub const FLOAT_OPACITIES: [u8; 4] = [100, 75, 50, 25];

/// Opacité d'une nouvelle capture au premier plan : la dernière choisie (100 % par défaut).
pub fn float_opacity() -> u8 {
    let value = defaults().integerForKey(&ns(FLOAT_OPACITY));
    FLOAT_OPACITIES
        .into_iter()
        .find(|o| isize::from(*o) == value)
        .unwrap_or(100)
}

pub fn set_float_opacity(opacity: u8) {
    defaults().setInteger_forKey(isize::from(opacity), &ns(FLOAT_OPACITY));
}

/// Elles apparaissent dans les captures (faux par défaut, comme la vignette).
pub fn floats_in_captures() -> bool {
    bool_or(FLOATS_CAPTURED, false)
}

pub fn set_floats_in_captures(on: bool) {
    defaults().setBool_forKey(on, &ns(FLOATS_CAPTURED));
}

pub fn palettes() -> Palettes {
    string(PALETTES)
        .and_then(|json| Palettes::from_json(&json))
        .unwrap_or_default()
}

pub fn set_palettes(palettes: &Palettes) {
    set_string(PALETTES, &palettes.to_json());
}

// --- Capture défilante (J7) ---------------------------------------------------------

const SCROLL_SPEED: &str = "scrollSpeed";
const SCROLL_MAX: &str = "scrollMaxHeight";

/// Hauteurs maximales proposées (pixels).
pub const SCROLL_MAXIMA: [usize; 3] = [10_000, 20_000, 40_000];

pub fn scroll_speed() -> crate::scroll::Speed {
    string(SCROLL_SPEED).map_or_else(Default::default, |c| crate::scroll::Speed::from_code(&c))
}

pub fn set_scroll_speed(speed: crate::scroll::Speed) {
    set_string(SCROLL_SPEED, speed.code());
}

/// Au-delà, la capture s'arrête (20 000 px par défaut).
pub fn scroll_max_height() -> usize {
    let value = defaults().integerForKey(&ns(SCROLL_MAX)).max(0) as usize;
    SCROLL_MAXIMA
        .into_iter()
        .find(|m| *m == value)
        .unwrap_or(20_000)
}

pub fn set_scroll_max_height(max: usize) {
    defaults().setInteger_forKey(max as isize, &ns(SCROLL_MAX));
}

const EDITOR_SIDEBAR: &str = "editorShowsHistory";

/// Barre latérale Historique dans l'éditeur (visible par défaut).
pub fn editor_shows_history() -> bool {
    bool_or(EDITOR_SIDEBAR, true)
}

pub fn set_editor_shows_history(on: bool) {
    defaults().setBool_forKey(on, &ns(EDITOR_SIDEBAR));
}
