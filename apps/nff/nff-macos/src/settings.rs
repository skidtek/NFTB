//! Réglages de NFF : onglets Général, Raccourcis, Enregistrement, Éditeur, Pipette,
//! Mesure et Historique.

use std::collections::HashMap;

use nff_core::history::Retention;
use nff_core::{APP_NAME, AfterCapture, Corner, ExportScale, FULL_NAME, Mode, SaveFolder};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSColorPanel, NSColorWell, NSControl,
    NSControlStateValueOff, NSControlStateValueOn, NSFont, NSGridCell, NSGridCellPlacement,
    NSGridView, NSLayoutAttribute, NSPopUpButton, NSSegmentedControl, NSStackView, NSTextField,
    NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRect, NSString};
use toolbox_kit::accent;
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::settings_window::{AppIdentity, SettingsWindow, Tab};
use toolbox_kit::shortcut_recorder::ShortcutRecorder;

use crate::{app, prefs};

/// Ce que les Réglages affichent.
pub struct SettingsState {
    pub login: LoginItem,
    pub icon_visible: bool,
    pub shortcuts: Vec<(Mode, Option<Shortcut>)>,
    pub messages: HashMap<&'static str, String>,
    pub save_folder: SaveFolder,
    pub after_capture: AfterCapture,
    pub share_service: Option<String>,
    pub bar_size: nff_core::BarSize,
    pub bar_click_launches: bool,
    pub thumbnail_timeout: i64,
    pub file_template: String,
    pub export_scale: ExportScale,
    pub convert_srgb: bool,
    pub hide_desktop_icons: bool,
    pub freeze_screen: bool,
    pub thumbnail_corner: Corner,
    pub capture_sound: Option<String>,
    pub scroll_speed: crate::scroll::Speed,
    pub scroll_max: usize,
    pub retention: Retention,
    pub history_count: usize,
    pub pinned_count: usize,
    pub float_opacity: u8,
    pub floats_in_captures: bool,
    pub wheel_zoom_key: crate::prefs::WheelZoomKey,
    pub color_format: nff_core::color::Format,
    pub keep_p3: bool,
    pub show_color_panel: bool,
    pub color_history_len: usize,
    pub measure_unit: nff_core::measure::Unit,
    pub measure_format: nff_core::measure::CopyFormat,
    pub edge_tolerance: u8,
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn mode_of(sender: &NSControl) -> Option<Mode> {
    Mode::from_id(&sender.identifier()?.to_string())
}

fn is_on(sender: &NSButton) -> bool {
    sender.state() == NSControlStateValueOn
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFSettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        #[unsafe(method(appearanceChanged:))]
        fn appearance_changed(&self, sender: &NSSegmentedControl) {
            let choice = Appearance::at(sender.selectedSegment());
            app::with(|a| a.set_appearance(choice));
        }

        #[unsafe(method(accentChanged:))]
        fn accent_changed(&self, sender: &NSPopUpButton) {
            match accent::from_popup(sender) {
                Some(choice) => app::with(|a| a.set_accent(choice)),
                // « Personnalisée » : la couleur vient du sélecteur, juste à côté.
                None => NSColorPanel::sharedColorPanel(self.mtm()).orderFront(None),
            }
        }

        #[unsafe(method(accentWellChanged:))]
        fn accent_well_changed(&self, sender: &NSColorWell) {
            if let Some(choice) = accent::from_well(sender) {
                app::with(|a| a.set_accent(choice));
            }
        }

        #[unsafe(method(barSizeChanged:))]
        fn bar_size_changed(&self, sender: &NSSegmentedControl) {
            if let Some(size) = nff_core::BarSize::ALL.get(sender.selectedSegment().max(0) as usize).copied() {
                app::with(|a| a.set_bar_size(size));
            }
        }

        #[unsafe(method(barClickChanged:))]
        fn bar_click_changed(&self, sender: &NSButton) {
            crate::prefs::set_bar_click_launches(is_on(sender));
        }

        #[unsafe(method(thumbTimeoutChanged:))]
        fn thumb_timeout_changed(&self, sender: &NSPopUpButton) {
            if let Some(seconds) = THUMB_TIMEOUTS.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                crate::prefs::set_thumbnail_timeout(seconds);
            }
        }

        // ↩ ou sortie du champ : nouveau modèle (vide : le modèle par défaut).
        #[unsafe(method(templateChanged:))]
        fn template_changed(&self, sender: &NSTextField) {
            let template = sender.stringValue().to_string();
            app::with(|a| a.set_file_template(&template));
        }

        #[unsafe(method(scaleChanged:))]
        fn scale_changed(&self, sender: &NSPopUpButton) {
            if let Some(scale) = ExportScale::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                prefs::set_export_scale(scale);
            }
        }

        #[unsafe(method(srgbChanged:))]
        fn srgb_changed(&self, sender: &NSButton) {
            prefs::set_convert_srgb(is_on(sender));
        }

        #[unsafe(method(freezeChanged:))]
        fn freeze_changed(&self, sender: &NSButton) {
            prefs::set_freeze_screen(is_on(sender));
        }

        #[unsafe(method(hideIconsChanged:))]
        fn hide_icons_changed(&self, sender: &NSButton) {
            prefs::set_hide_desktop_icons(is_on(sender));
        }

        #[unsafe(method(cornerChanged:))]
        fn corner_changed(&self, sender: &NSPopUpButton) {
            if let Some(corner) = Corner::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                prefs::set_thumbnail_corner(corner);
            }
        }

        // 0 : aucun son ; ensuite les sons du Mac (joué aussitôt, pour l'entendre).
        #[unsafe(method(soundChanged:))]
        fn sound_changed(&self, sender: &NSPopUpButton) {
            let name = (sender.indexOfSelectedItem() > 0)
                .then(|| sender.titleOfSelectedItem().map(|t| t.to_string()))
                .flatten();
            prefs::set_capture_sound(name.as_deref());
            if let Some(name) = name {
                toolbox_kit::sounds::play(&name);
            }
        }

        #[unsafe(method(scrollSpeedChanged:))]
        fn scroll_speed_changed(&self, sender: &NSPopUpButton) {
            if let Some(speed) = crate::scroll::Speed::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                prefs::set_scroll_speed(speed);
            }
        }

        #[unsafe(method(scrollMaxChanged:))]
        fn scroll_max_changed(&self, sender: &NSPopUpButton) {
            if let Some(max) = prefs::SCROLL_MAXIMA.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                prefs::set_scroll_max_height(max);
            }
        }

        #[unsafe(method(retentionChanged:))]
        fn retention_changed(&self, sender: &objc2_app_kit::NSSlider) {
            let retention = Retention::at(sender.doubleValue());
            app::with(|a| a.set_retention(retention));
        }

        #[unsafe(method(chooseRetention:))]
        fn choose_retention(&self, _sender: &NSButton) {
            app::with(|a| a.choose_retention());
        }

        #[unsafe(method(openHistory:))]
        fn open_history(&self, _sender: &NSButton) {
            app::with(app::App::open_history);
        }

        #[unsafe(method(clearHistory:))]
        fn clear_history(&self, _sender: &NSButton) {
            app::with(app::App::clear_history);
        }

        #[unsafe(method(floatOpacityChanged:))]
        fn float_opacity_changed(&self, sender: &NSPopUpButton) {
            if let Some(opacity) = prefs::FLOAT_OPACITIES.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                prefs::set_float_opacity(opacity);
            }
        }

        #[unsafe(method(floatsCapturedChanged:))]
        fn floats_captured_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_floats_in_captures(on));
        }

        #[unsafe(method(openColors:))]
        fn open_colors(&self, _sender: &NSButton) {
            app::with(app::App::open_colors);
        }

        #[unsafe(method(wheelZoomChanged:))]
        fn wheel_zoom_changed(&self, sender: &NSPopUpButton) {
            if let Some(key) = crate::prefs::WheelZoomKey::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                crate::prefs::set_wheel_zoom_key(key);
            }
        }

        #[unsafe(method(measureUnitChanged:))]
        fn measure_unit_changed(&self, sender: &NSPopUpButton) {
            let unit = if sender.indexOfSelectedItem() == 1 {
                nff_core::measure::Unit::Pixels
            } else {
                nff_core::measure::Unit::Points
            };
            app::with(|a| a.set_measure_unit(unit));
        }

        #[unsafe(method(measureFormatChanged:))]
        fn measure_format_changed(&self, sender: &NSPopUpButton) {
            if let Some(format) = nff_core::measure::CopyFormat::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                app::with(|a| a.set_measure_format(format));
            }
        }

        #[unsafe(method(toleranceChanged:))]
        fn tolerance_changed(&self, sender: &objc2_app_kit::NSSlider) {
            let value = sender.integerValue().clamp(0, 50) as u8;
            app::with(|a| a.set_edge_tolerance(value));
        }

        #[unsafe(method(colorFormatChanged:))]
        fn color_format_changed(&self, sender: &NSPopUpButton) {
            if let Some(format) = nff_core::color::Format::ALL.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                app::with(|a| a.set_color_format(format));
            }
        }

        #[unsafe(method(keepP3Changed:))]
        fn keep_p3_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_keep_p3(on));
        }

        #[unsafe(method(colorPanelChanged:))]
        fn color_panel_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_show_color_panel(on));
        }

        #[unsafe(method(clearColorHistory:))]
        fn clear_color_history(&self, _sender: &NSButton) {
            app::with(app::App::clear_color_history);
        }

        #[unsafe(method(iconVisibleChanged:))]
        fn icon_visible_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_icon_visible(on));
        }

        #[unsafe(method(launchAtLoginChanged:))]
        fn launch_at_login_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_launch_at_login(on));
        }

        #[unsafe(method(clearShortcut:))]
        fn clear_shortcut(&self, sender: &NSButton) {
            if let Some(mode) = mode_of(sender) {
                app::with(|a| a.change_shortcut(mode, None));
            }
        }

        #[unsafe(method(resetShortcut:))]
        fn reset_shortcut(&self, sender: &NSButton) {
            if let Some(mode) = mode_of(sender) {
                app::with(|a| a.reset_shortcut(mode));
            }
        }

        #[unsafe(method(folderChanged:))]
        fn folder_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            match SaveFolder::PRESETS.get(index).cloned() {
                Some(folder) => app::with(|a| a.set_save_folder(folder)),
                None => app::with(app::App::choose_other_folder),
            }
        }

        #[unsafe(method(afterChanged:))]
        fn after_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            let after = AfterCapture::MENU.get(index).copied().unwrap_or(AfterCapture::Share);
            app::with(|a| a.set_after_capture(after));
        }
    }
);

impl SettingsTarget {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

/// Délais proposés pour la vignette (0 : jamais).
const THUMB_TIMEOUTS: [i64; 5] = [3, 6, 10, 30, 0];

const GENERAL_TAB: usize = 0;
const SHORTCUTS_TAB: usize = 1;
const SAVING_TAB: usize = 2;
const EDITOR_TAB: usize = 3;
const COLOR_TAB: usize = 4;
const MEASURE_TAB: usize = 5;
const HISTORY_TAB: usize = 6;

pub struct SettingsUi {
    window: SettingsWindow,
}

impl SettingsUi {
    pub fn show(&self, mtm: MainThreadMarker) {
        self.window.show(mtm);
    }

    pub fn refresh(&self, mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) {
        self.window
            .replace_tab_view(GENERAL_TAB, &general(mtm, target, state));
        self.window
            .replace_tab_view(SHORTCUTS_TAB, &shortcuts(mtm, target, state));
        self.window
            .replace_tab_view(SAVING_TAB, &saving(mtm, target, state));
        self.window
            .replace_tab_view(EDITOR_TAB, &editor_tab(mtm, target, state));
        self.window
            .replace_tab_view(COLOR_TAB, &pipette(mtm, target, state));
        self.window
            .replace_tab_view(MEASURE_TAB, &measure_tab(mtm, target, state));
        self.window
            .replace_tab_view(HISTORY_TAB, &history_tab(mtm, target, state));
    }
}

pub fn window(mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) -> SettingsUi {
    let window = SettingsWindow::for_app(
        mtm,
        AppIdentity {
            name: FULL_NAME,
            initials: APP_NAME,
        },
        vec![
            Tab {
                label: "Général",
                symbol: "gearshape",
                view: general(mtm, target, state),
            },
            Tab {
                label: "Raccourcis",
                symbol: "keyboard",
                view: shortcuts(mtm, target, state),
            },
            Tab {
                label: "Enregistrement",
                symbol: "folder",
                view: saving(mtm, target, state),
            },
            Tab {
                label: "Éditeur",
                symbol: "pencil.tip.crop.circle",
                view: editor_tab(mtm, target, state),
            },
            Tab {
                label: "Pipette",
                symbol: "eyedropper",
                view: pipette(mtm, target, state),
            },
            Tab {
                label: "Mesure",
                symbol: "ruler",
                view: measure_tab(mtm, target, state),
            },
            Tab {
                label: "Historique",
                symbol: "clock",
                view: history_tab(mtm, target, state),
            },
        ],
    );
    SettingsUi { window }
}

// --- Briques ------------------------------------------------------------------------

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(NSTextField::labelWithString(
        &ns(text),
        mtm,
    )))
}

fn small(mtm: MainThreadMarker, text: &str, color: &NSColor) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    field.setTextColor(Some(color));
    field.setPreferredMaxLayoutWidth(340.0);
    field
}

fn wire(control: &NSControl, target: &SettingsTarget, action: Sel, id: &str) {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
    control.setIdentifier(Some(&ns(id)));
}

fn checkbox(
    mtm: MainThreadMarker,
    title: &str,
    on: bool,
    target: &SettingsTarget,
    action: Sel,
) -> Retained<NSButton> {
    // SAFETY: pas de cible ni d'action à la création ; `wire` les pose.
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, mtm) };
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    wire(&button, target, action, title);
    button
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &SettingsTarget,
    action: Sel,
    id: &str,
) -> Retained<NSButton> {
    // SAFETY: idem.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    wire(&button, target, action, id);
    button
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    vertical: bool,
    spacing: f64,
) -> Retained<NSView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    stack.setAlignment(if vertical {
        NSLayoutAttribute::Leading
    } else {
        NSLayoutAttribute::CenterY
    });
    stack.setSpacing(spacing);
    Retained::into_super(stack)
}

fn popup(
    mtm: MainThreadMarker,
    titles: &[String],
    selected: usize,
    target: &SettingsTarget,
    action: Sel,
) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for title in titles {
        popup.addItemWithTitle(&ns(title));
    }
    popup.selectItemAtIndex(selected as isize);
    wire(&popup, target, action, "popup");
    popup
}

/// Grille à deux colonnes avec marge.
fn form(mtm: MainThreadMarker, rows: Vec<[Retained<NSView>; 2]>) -> Retained<NSView> {
    let arrays: Vec<Retained<NSArray<NSView>>> = rows
        .iter()
        .map(|[a, b]| NSArray::from_slice(&[&**a, &**b]))
        .collect();
    let refs: Vec<&NSArray<NSView>> = arrays.iter().map(|r| &**r).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_slice(&refs), mtm);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid.setRowSpacing(12.0);
    grid.setColumnSpacing(10.0);
    let container = NSView::new(mtm);
    grid.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(&grid);
    let margin = 28.0;
    for constraint in [
        grid.leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), margin),
        grid.topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), margin),
        container
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&grid.trailingAnchor(), margin),
        container
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&grid.bottomAnchor(), margin),
    ] {
        constraint.setActive(true);
    }
    container.setFrameSize(container.fittingSize());
    container
}

fn empty(mtm: MainThreadMarker) -> Retained<NSView> {
    NSGridCell::emptyContentView(mtm)
}

/// « Fine | Standard | XL », pour la barre ⌃⇧1.
fn bar_size_control(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    size: nff_core::BarSize,
) -> Retained<NSView> {
    let labels: Vec<Retained<NSString>> = nff_core::BarSize::ALL
        .iter()
        .map(|s| ns(s.label()))
        .collect();
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let control = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            objc2_app_kit::NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(sel!(barSizeChanged:)),
            mtm,
        )
    };
    control.setSelectedSegment(size.index() as isize);
    let note = small(
        mtm,
        "Fine : discrète. Standard : comme ⌘⇧5. XL : le nom sous chaque icône.",
        &NSColor::secondaryLabelColor(),
    );
    stack(mtm, &[&control, &note], true, 4.0)
}

// --- Onglets ------------------------------------------------------------------------

fn general(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let appearance_control =
        appearance::control(mtm, appearance::load(), target, sel!(appearanceChanged:));
    let icon = checkbox(
        mtm,
        "Afficher l'icône dans la barre des menus",
        state.icon_visible,
        target,
        sel!(iconVisibleChanged:),
    );
    let icon_note = small(
        mtm,
        "Décochée, NFF reste joignable par ses raccourcis, par OFA, ou en le rouvrant depuis le Finder.",
        &NSColor::secondaryLabelColor(),
    );
    let bar_click = checkbox(
        mtm,
        "Un clic sur une icône lance le mode",
        state.bar_click_launches,
        target,
        sel!(barClickChanged:),
    );
    let bar_click_note = small(
        mtm,
        "Décochée, un clic sélectionne seulement le mode, comme ⌘⇧5 ; ↩ ou « Capturer » le lance.",
        &NSColor::secondaryLabelColor(),
    );
    let login = checkbox(
        mtm,
        "Ouvrir NFF à l'ouverture de session",
        state.login != LoginItem::Disabled,
        target,
        sel!(launchAtLoginChanged:),
    );
    let mut rows = vec![
        [
            label(mtm, "Apparence :"),
            Retained::into_super(Retained::into_super(appearance_control)),
        ],
        [
            label(mtm, "Barre de capture :"),
            bar_size_control(mtm, target, state.bar_size),
        ],
        [
            empty(mtm),
            stack(mtm, &[&bar_click, &bar_click_note], true, 4.0),
        ],
        [
            label(mtm, "Accentuation :"),
            accent::control(mtm, target, sel!(accentChanged:), sel!(accentWellChanged:)),
        ],
        [
            label(mtm, "Barre des menus :"),
            stack(mtm, &[&icon, &icon_note], true, 4.0),
        ],
        [
            label(mtm, "Démarrage :"),
            Retained::into_super(Retained::into_super(login)),
        ],
    ];
    if state.login == LoginItem::RequiresApproval {
        rows.push([
            empty(mtm),
            Retained::into_super(Retained::into_super(small(
                mtm,
                "À autoriser dans Réglages Système → Général → Ouverture.",
                &NSColor::systemOrangeColor(),
            ))),
        ]);
    }
    rows.push([
        label(mtm, "Nouveautés :"),
        toolbox_kit::whats_new::control(mtm, crate::news::NOTES),
    ]);
    rows.push([
        label(mtm, "Mises à jour :"),
        toolbox_kit::updates::control(mtm),
    ]);
    rows.push([
        label(mtm, "Diagnostic :"),
        toolbox_kit::diagnostic::control(mtm),
    ]);
    form(mtm, rows)
}

fn shortcuts(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let mut rows = Vec::new();
    for (mode, current) in &state.shortcuts {
        let recorder = ShortcutRecorder::with_optional(mtm, current.as_ref());
        recorder.setIdentifier(Some(&ns(mode.id())));
        recorder.set_identified_callbacks(
            |id| {
                if let Some(mode) = Mode::from_id(id) {
                    app::with(|a| a.suspend_shortcut(mode));
                }
            },
            |id, new| {
                if let Some(mode) = Mode::from_id(id) {
                    app::with(|a| a.change_shortcut(mode, Some(new)));
                }
            },
            |id| {
                if let Some(mode) = Mode::from_id(id) {
                    app::with(|a| a.resume_shortcut(mode));
                }
            },
        );
        let clear = button(mtm, "Effacer", target, sel!(clearShortcut:), mode.id());
        clear.setEnabled(current.is_some());
        let reset = button(mtm, "Par défaut", target, sel!(resetShortcut:), mode.id());
        let line = stack(mtm, &[&recorder, &clear, &reset], false, 8.0);
        let control = match state.messages.get(mode.id()) {
            Some(message) => {
                let note = small(mtm, message, &NSColor::systemRedColor());
                stack(mtm, &[&line, &note], true, 4.0)
            }
            None => line,
        };
        rows.push([label(mtm, &format!("{} :", mode.title())), control]);
    }
    rows.push([
        empty(mtm),
        Retained::into_super(Retained::into_super(small(
            mtm,
            "Actifs même quand NFF est en arrière-plan. Les valeurs par défaut évitent ⌘⇧3, ⌘⇧4 et ⌘⇧5 de macOS. Une combinaison déjà prise par un autre outil de la boîte à outils est refusée ; tous les raccourcis se retrouvent dans OFA.",
            &NSColor::secondaryLabelColor(),
        ))),
    ]);
    form(mtm, rows)
}

fn saving(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let mut folders: Vec<String> = SaveFolder::PRESETS.iter().map(SaveFolder::label).collect();
    let selected = SaveFolder::PRESETS
        .iter()
        .position(|f| *f == state.save_folder)
        .unwrap_or(folders.len());
    folders.push(match &state.save_folder {
        SaveFolder::Custom(_) => format!("{}…", state.save_folder.label()),
        _ => "Autre dossier…".to_owned(),
    });
    let folder = popup(mtm, &folders, selected, target, sel!(folderChanged:));
    let path = small(
        mtm,
        &state
            .save_folder
            .path(&std::env::var("HOME").unwrap_or_default()),
        &NSColor::secondaryLabelColor(),
    );

    let mut afters: Vec<String> = AfterCapture::MENU
        .iter()
        .map(|a| a.label().to_owned())
        .collect();
    afters.push(match &state.share_service {
        Some(service) => format!("Partager vers {service}"),
        None => "Partager (choisir le service dans la barre ⌃⇧1)".to_owned(),
    });
    let after_index = AfterCapture::MENU
        .iter()
        .position(|a| *a == state.after_capture)
        .unwrap_or(afters.len() - 1);
    let after = popup(mtm, &afters, after_index, target, sel!(afterChanged:));
    let timeouts: Vec<String> = THUMB_TIMEOUTS
        .iter()
        .map(|s| {
            if *s == 0 {
                "Jamais".to_owned()
            } else {
                format!("Après {s} s")
            }
        })
        .collect();
    let timeout_index = THUMB_TIMEOUTS
        .iter()
        .position(|s| *s == state.thumbnail_timeout)
        .unwrap_or(1);
    let timeout = popup(
        mtm,
        &timeouts,
        timeout_index,
        target,
        sel!(thumbTimeoutChanged:),
    );
    let timeout_note = small(
        mtm,
        "Quand la vignette disparaît seule, la capture est enregistrée (comme macOS). Copier ou Supprimer ne l'enregistrent pas.",
        &NSColor::secondaryLabelColor(),
    );
    let template = NSTextField::textFieldWithString(&ns(&state.file_template), mtm);
    wire(&template, target, sel!(templateChanged:), "template");
    template
        .widthAnchor()
        .constraintEqualToConstant(240.0)
        .setActive(true);
    let example = nff_core::geometry::file_name(&state.file_template, (2026, 11, 28), (22, 15, 3));
    let template_note = small(
        mtm,
        &format!(
            "Exemple : {example}. {{date}} et {{heure}} sont remplacées ; vide : le modèle par défaut."
        ),
        &NSColor::secondaryLabelColor(),
    );
    let scales: Vec<String> = ExportScale::ALL
        .iter()
        .map(|s| s.label().to_owned())
        .collect();
    let scale = popup(
        mtm,
        &scales,
        ExportScale::ALL
            .iter()
            .position(|s| *s == state.export_scale)
            .unwrap_or(0),
        target,
        sel!(scaleChanged:),
    );
    let srgb = checkbox(
        mtm,
        "Convertir en sRGB",
        state.convert_srgb,
        target,
        sel!(srgbChanged:),
    );
    let srgb_note = small(
        mtm,
        "Les mêmes couleurs sur tous les écrans. Décoché, l'image garde le profil de l'écran (Display P3).",
        &NSColor::secondaryLabelColor(),
    );
    let icons = checkbox(
        mtm,
        "Masquer les icônes du bureau (zone et écran)",
        state.hide_desktop_icons,
        target,
        sel!(hideIconsChanged:),
    );
    let freeze = checkbox(
        mtm,
        "Figer l'écran pendant la sélection",
        state.freeze_screen,
        target,
        sel!(freezeChanged:),
    );
    let freeze_note = small(
        mtm,
        "Un menu ouvert ou un survol reste dans la capture. Décoché, l'écran continue de bouger.",
        &NSColor::secondaryLabelColor(),
    );
    let sounds = toolbox_kit::sounds::available();
    let mut sound_titles = vec!["Aucun".to_owned()];
    sound_titles.extend(sounds.iter().cloned());
    let sound_index = state
        .capture_sound
        .as_ref()
        .and_then(|name| sounds.iter().position(|s| s == name))
        .map_or(0, |i| i + 1);
    let sound = popup(mtm, &sound_titles, sound_index, target, sel!(soundChanged:));
    let corners: Vec<String> = Corner::ALL.iter().map(|c| c.label().to_owned()).collect();
    let corner = popup(
        mtm,
        &corners,
        Corner::ALL
            .iter()
            .position(|c| *c == state.thumbnail_corner)
            .unwrap_or(0),
        target,
        sel!(cornerChanged:),
    );
    let speeds: Vec<String> = crate::scroll::Speed::ALL
        .iter()
        .map(|s| s.label().to_owned())
        .collect();
    let speed = popup(
        mtm,
        &speeds,
        crate::scroll::Speed::ALL
            .iter()
            .position(|s| *s == state.scroll_speed)
            .unwrap_or(1),
        target,
        sel!(scrollSpeedChanged:),
    );
    let maxima: Vec<String> = prefs::SCROLL_MAXIMA
        .iter()
        .map(|m| format!("Jusqu'à {} px de haut", m / 1000 * 1000))
        .map(|t| t.replace("000 px", " 000 px"))
        .collect();
    let max = popup(
        mtm,
        &maxima,
        prefs::SCROLL_MAXIMA
            .iter()
            .position(|m| *m == state.scroll_max)
            .unwrap_or(1),
        target,
        sel!(scrollMaxChanged:),
    );
    let scroll_note = small(
        mtm,
        "Pointez la fenêtre (clic) ou tracez la zone qui défile ; NFF fait défiler la page et assemble les images. Elle s'arrête seule en bas de la page, ou à ⎋, à un clic, ou au bouton Terminer. Demande la permission Accessibilité.",
        &NSColor::secondaryLabelColor(),
    );
    let note = small(
        mtm,
        "Les mêmes choix que le menu Options de la barre de capture (⌃⇧1).",
        &NSColor::secondaryLabelColor(),
    );
    form(
        mtm,
        vec![
            [
                label(mtm, "Enregistrer dans :"),
                stack(mtm, &[&folder, &path], true, 4.0),
            ],
            [
                label(mtm, "Après la capture :"),
                Retained::into_super(Retained::into_super(Retained::into_super(after))),
            ],
            [empty(mtm), Retained::into_super(Retained::into_super(note))],
            [
                label(mtm, "Nom du fichier :"),
                stack(mtm, &[&template, &template_note], true, 4.0),
            ],
            [
                label(mtm, "Image :"),
                stack(
                    mtm,
                    &[&scale, &srgb, &srgb_note, &freeze, &freeze_note, &icons],
                    true,
                    6.0,
                ),
            ],
            [
                label(mtm, "Capture défilante :"),
                stack(mtm, &[&speed, &max, &scroll_note], true, 6.0),
            ],
            [
                label(mtm, "Son :"),
                Retained::into_super(Retained::into_super(Retained::into_super(sound))),
            ],
            [
                label(mtm, "Vignette :"),
                Retained::into_super(Retained::into_super(Retained::into_super(corner))),
            ],
            [
                label(mtm, "La vignette disparaît :"),
                stack(mtm, &[&timeout, &timeout_note], true, 4.0),
            ],
        ],
    )
}

/// Onglet Éditeur : comment zoomer. (La taille à l'ouverture suit le dernier
/// choix fait dans l'éditeur, ⌘0 ou ⌘9 : pas besoin d'un réglage.)
fn editor_tab(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let wheel_titles: Vec<String> = crate::prefs::WheelZoomKey::ALL
        .iter()
        .map(|k| k.label().to_owned())
        .collect();
    let wheel_index = crate::prefs::WheelZoomKey::ALL
        .iter()
        .position(|k| *k == state.wheel_zoom_key)
        .unwrap_or(0);
    let wheel = popup(
        mtm,
        &wheel_titles,
        wheel_index,
        target,
        sel!(wheelZoomChanged:),
    );
    let wheel_note = small(
        mtm,
        "Zoom sous le pointeur, aussi au glisser à deux doigts du trackpad. Pincer zoome toujours. Se déplacer : molette, deux doigts, ou clic molette maintenu en bougeant la souris.",
        &NSColor::secondaryLabelColor(),
    );
    let opening = small(
        mtm,
        "L'éditeur s'ouvre comme vous l'avez laissé : en taille réelle (⌘0) ou ajusté à la fenêtre (⌘9).",
        &NSColor::secondaryLabelColor(),
    );
    form(
        mtm,
        vec![
            [
                label(mtm, "Zoomer :"),
                stack(mtm, &[&wheel, &wheel_note], true, 4.0),
            ],
            [
                empty(mtm),
                Retained::into_super(Retained::into_super(opening)),
            ],
        ],
    )
}

fn pipette(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    use nff_core::color::{Format, Rgb, Space};
    let example = Rgb::from_bytes(255, 159, 10);
    let titles: Vec<String> = Format::ALL
        .iter()
        .map(|f| format!("{} — {}", f.label(), example.format(*f, Space::Srgb)))
        .collect();
    let selected = Format::ALL
        .iter()
        .position(|f| *f == state.color_format)
        .unwrap_or(0);
    let format = popup(mtm, &titles, selected, target, sel!(colorFormatChanged:));
    let p3 = checkbox(
        mtm,
        "Garder Display P3 (sinon : converti en sRGB)",
        state.keep_p3,
        target,
        sel!(keepP3Changed:),
    );
    let p3_note = small(
        mtm,
        "Converti en sRGB, le code correspond à ce que montre le Colorimètre numérique réglé en sRGB, et à ce qu'affiche un navigateur. Display P3 donne color(display-p3 …) en CSS.",
        &NSColor::secondaryLabelColor(),
    );
    let panel = checkbox(
        mtm,
        "Montrer le panneau des formats après chaque prélèvement",
        state.show_color_panel,
        target,
        sel!(colorPanelChanged:),
    );
    let plural = if state.color_history_len > 1 { "s" } else { "" };
    let history_note = small(
        mtm,
        &format!(
            "{} couleur{plural} gardée{plural} (50 au plus).",
            state.color_history_len
        ),
        &NSColor::secondaryLabelColor(),
    );
    let clear = button(
        mtm,
        "Effacer l'historique",
        target,
        sel!(clearColorHistory:),
        "clear-colors",
    );
    clear.setEnabled(state.color_history_len > 0);
    form(
        mtm,
        vec![
            [
                label(mtm, "Format copié :"),
                Retained::into_super(Retained::into_super(Retained::into_super(format))),
            ],
            [
                label(mtm, "Espace :"),
                stack(mtm, &[&p3, &p3_note], true, 4.0),
            ],
            [
                label(mtm, "Après le prélèvement :"),
                Retained::into_super(Retained::into_super(panel)),
            ],
            [
                label(mtm, "Historique :"),
                stack(mtm, &[&clear, &history_note], true, 4.0),
            ],
            [
                label(mtm, "Palettes :"),
                Retained::into_super(Retained::into_super(button(
                    mtm,
                    "Palettes et contraste…",
                    target,
                    sel!(openColors:),
                    "colors",
                ))),
            ],
        ],
    )
}

fn measure_tab(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    use nff_core::measure::{CopyFormat, Unit};
    let units = ["Points (pt)".to_owned(), "Pixels (px)".to_owned()];
    let unit = popup(
        mtm,
        &units,
        usize::from(state.measure_unit == Unit::Pixels),
        target,
        sel!(measureUnitChanged:),
    );
    let unit_note = small(
        mtm,
        "Les deux sont toujours affichées (sur Retina, 1 pt = 2 px) ; celle-ci passe en premier et sert à la copie.",
        &NSColor::secondaryLabelColor(),
    );
    let formats: Vec<String> = CopyFormat::ALL
        .iter()
        .map(|f| f.text(240, 44, state.measure_unit))
        .collect();
    let format_index = CopyFormat::ALL
        .iter()
        .position(|f| *f == state.measure_format)
        .unwrap_or(0);
    let format = popup(
        mtm,
        &formats,
        format_index,
        target,
        sel!(measureFormatChanged:),
    );
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let slider = unsafe {
        objc2_app_kit::NSSlider::sliderWithValue_minValue_maxValue_target_action(
            f64::from(state.edge_tolerance),
            0.0,
            50.0,
            Some(target),
            Some(sel!(toleranceChanged:)),
            mtm,
        )
    };
    slider.setContinuous(false);
    slider
        .widthAnchor()
        .constraintEqualToConstant(220.0)
        .setActive(true);
    let value = NSTextField::labelWithString(&ns(&state.edge_tolerance.to_string()), mtm);
    let tolerance_note = small(
        mtm,
        "Plus haute, la détection englobe les dégradés et les ombres ; plus basse, elle s'arrête au moindre changement de couleur.",
        &NSColor::secondaryLabelColor(),
    );
    let keys = small(
        mtm,
        "Survol : cadre de l'élément. Glisser : mesure à la main, ajustable aux flèches (⇧ : 10 px). ⇧ maintenu : écart avec un second élément. Clic : copie. ⎋ : quitter.",
        &NSColor::secondaryLabelColor(),
    );
    form(
        mtm,
        vec![
            [
                label(mtm, "Unité :"),
                stack(mtm, &[&unit, &unit_note], true, 4.0),
            ],
            [
                label(mtm, "Texte copié :"),
                Retained::into_super(Retained::into_super(Retained::into_super(format))),
            ],
            [
                label(mtm, "Tolérance des bords :"),
                stack(
                    mtm,
                    &[&stack(mtm, &[&slider, &value], false, 8.0), &tolerance_note],
                    true,
                    4.0,
                ),
            ],
            [empty(mtm), Retained::into_super(Retained::into_super(keys))],
        ],
    )
}

/// Largeur de la réglette de conservation, en points.
const NOTCHES_WIDTH: f64 = 290.0;
/// Écart entre le bord de la réglette et son premier cran : la moitié du bouton de macOS 26.
const NOTCH_INSET: f64 = 10.0;
/// Marge vide qu'un libellé garde autour de son texte.
const LABEL_PADDING: f64 = 2.0;

/// Les durées, chacune centrée sous son cran. VoiceOver lit déjà la valeur de la réglette.
fn notch_labels(mtm: MainThreadMarker, color: &NSColor) -> Retained<NSView> {
    use objc2_foundation::{NSPoint, NSSize};
    let height = 14.0;
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(NOTCHES_WIDTH, height)),
    );
    view.widthAnchor()
        .constraintEqualToConstant(NOTCHES_WIDTH)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
    let step = (NOTCHES_WIDTH - 2.0 * NOTCH_INSET) / (Retention::NOTCHES.len() - 1) as f64;
    for (index, notch) in Retention::NOTCHES.iter().enumerate() {
        let text = NSTextField::labelWithString(&ns(&notch.short_label()), mtm);
        text.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        text.setTextColor(Some(color));
        text.setAccessibilityElement(false);
        text.sizeToFit();
        let size = text.frame().size;
        let middle = NOTCH_INSET + step * index as f64;
        let x = (middle - size.width / 2.0)
            .clamp(-LABEL_PADDING, NOTCHES_WIDTH + LABEL_PADDING - size.width);
        text.setFrameOrigin(NSPoint::new(x, height - size.height));
        view.addSubview(&text);
    }
    view
}

/// Onglet Historique : durée de garde, accès, et captures au premier plan.
fn history_tab(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let secondary = NSColor::secondaryLabelColor();
    // Réglette à crans, comme dans NFP, appliquée au relâchement (rien n'est effacé en route).
    let notches = Retention::NOTCHES.len();
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let slider = unsafe {
        objc2_app_kit::NSSlider::sliderWithValue_minValue_maxValue_target_action(
            state.retention.position(),
            0.0,
            (notches - 1) as f64,
            Some(target),
            Some(sel!(retentionChanged:)),
            mtm,
        )
    };
    // Clavier et souris vont de cran en cran.
    slider.setNumberOfTickMarks(notches as isize);
    slider.setAllowsTickMarkValuesOnly(true);
    slider.setContinuous(false);
    slider
        .widthAnchor()
        .constraintEqualToConstant(NOTCHES_WIDTH)
        .setActive(true);
    slider.setAccessibilityLabel(Some(&ns("Garder les captures")));
    slider.setAccessibilityValueDescription(Some(&ns(&state.retention.label())));
    let value = NSTextField::labelWithString(&ns(&state.retention.label()), mtm);
    value.setFont(Some(
        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
    ));
    let marks = notch_labels(mtm, &secondary);
    let other = button(
        mtm,
        "Autre durée…",
        target,
        sel!(chooseRetention:),
        "choose-retention",
    );
    let plural = if state.history_count > 1 { "s" } else { "" };
    let pinned_plural = if state.pinned_count > 1 { "s" } else { "" };
    let retention_note = small(
        mtm,
        &format!(
            "{} capture{plural} gardée{plural}, dont {} épinglée{pinned_plural}. Plus anciennes que cette durée, elles sont effacées de l'historique, sauf les épinglées ; les fichiers que vous avez enregistrés ne sont jamais supprimés. « Aucun » arrête l'ajout sans vider.",
            state.history_count, state.pinned_count
        ),
        &secondary,
    );
    let open = button(
        mtm,
        "Ouvrir l'historique",
        target,
        sel!(openHistory:),
        "open-history",
    );
    let clear = button(mtm, "Vider…", target, sel!(clearHistory:), "clear-history");
    clear.setEnabled(state.history_count > state.pinned_count);
    let opacities: Vec<String> = prefs::FLOAT_OPACITIES
        .iter()
        .map(|o| format!("{o} %"))
        .collect();
    let opacity = popup(
        mtm,
        &opacities,
        prefs::FLOAT_OPACITIES
            .iter()
            .position(|o| *o == state.float_opacity)
            .unwrap_or(0),
        target,
        sel!(floatOpacityChanged:),
    );
    let captured = checkbox(
        mtm,
        "Apparaissent dans les captures",
        state.floats_in_captures,
        target,
        sel!(floatsCapturedChanged:),
    );
    let pin_note = small(
        mtm,
        "« Garder au premier plan » : clic droit dans l'historique, ou après la capture. Glisser déplace l'image, la molette change sa taille, un double-clic la ferme. Elle disparaît quand NFF quitte.",
        &secondary,
    );
    form(
        mtm,
        vec![
            [
                label(mtm, "Garder :"),
                stack(
                    mtm,
                    &[
                        &stack(mtm, &[&slider, &value], false, 8.0),
                        &marks,
                        &other,
                        &retention_note,
                    ],
                    true,
                    6.0,
                ),
            ],
            [empty(mtm), stack(mtm, &[&open, &clear], false, 8.0)],
            [
                label(mtm, "Au premier plan, opacité :"),
                stack(mtm, &[&opacity, &captured, &pin_note], true, 6.0),
            ],
        ],
    )
}
