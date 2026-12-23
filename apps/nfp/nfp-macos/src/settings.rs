//! Réglages de NFP : onglets Général, Raccourcis, Tableaux et Confidentialité.

use nfp_core::{
    APP_NAME, BarLayout, FULL_NAME, PINBOARD_COLORS, PanelBackground, Pinboard, Retention,
};
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSColorPanel, NSColorWell, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSGridCell, NSGridCellPlacement, NSGridView, NSImage,
    NSLayoutAttribute, NSMenuItem, NSPopUpButton, NSSegmentedControl, NSSlider, NSStackView,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRect, NSSize, NSString};
use toolbox_kit::accent;
use toolbox_kit::accessibility;
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::dialogs::{self, AppInfo};
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::settings_window::{AppIdentity, SettingsWindow, Tab, scrolling_list};
use toolbox_kit::shortcut_recorder::ShortcutRecorder;
use toolbox_kit::sounds;
use toolbox_kit::whats_new;

use crate::app::{self, App, OPEN_SHORTCUT, PastePrefs};
use crate::prefs::{self, MAX_ITEM_CHOICES, POLL_CHOICES};

/// Rang des onglets reconstruits quand leurs listes changent.
const BOARDS_TAB: usize = 2;
const PRIVACY_TAB: usize = 3;
/// Taille des listes défilantes (apps exclues, tableaux).
const LIST_SIZE: NSSize = NSSize {
    width: 420.0,
    height: 132.0,
};
const BOARDS_SIZE: NSSize = NSSize {
    width: 460.0,
    height: 220.0,
};
const NO_SOUND: &str = "Aucun";

/// Ce que les Réglages affichent, lu par l'app à l'ouverture et après chaque
/// changement de liste.
pub struct SettingsState {
    pub icon_visible: bool,
    pub shortcut: Option<Shortcut>,
    pub paste: PastePrefs,
    pub layout: BarLayout,
    pub background: PanelBackground,
    pub login: LoginItem,
    pub sound: Option<String>,
    pub space_previews: bool,
    pub retention: Retention,
    /// Apps exclues : (identifiant, nom affiché).
    pub excluded: Vec<AppInfo>,
    pub max_item_mb: i64,
    pub poll_ms: i64,
    pub hide_from_sharing: bool,
    pub link_previews: bool,
    pub ignore_passwords: bool,
    pub forget_cleared: bool,
    /// Tableaux et nombre d'éléments de chacun.
    pub boards: Vec<(Pinboard, i64)>,
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn identifier<T: NSUserInterfaceItemIdentification + Message>(sender: &T) -> String {
    sender
        .identifier()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

fn is_on(sender: &NSButton) -> bool {
    sender.state() == NSControlStateValueOn
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPSettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        // --- Général ---------------------------------------------------------------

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

        #[unsafe(method(appearanceChanged:))]
        fn appearance_changed(&self, sender: &NSSegmentedControl) {
            let choice = Appearance::at(sender.selectedSegment());
            app::with(|a| a.set_appearance(choice));
        }

        #[unsafe(method(iconVisibleChanged:))]
        fn icon_visible_changed(&self, sender: &NSButton) {
            let visible = is_on(sender);
            app::with(|a| a.set_icon_visible(visible));
        }

        #[unsafe(method(launchAtLoginChanged:))]
        fn launch_at_login_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_launch_at_login(on));
        }

        #[unsafe(method(layoutChanged:))]
        fn layout_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(layout) = BarLayout::ALL.get(index).copied() {
                app::with(|a| a.set_layout(layout));
            }
        }

        #[unsafe(method(backgroundChanged:))]
        fn background_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(background) = PanelBackground::ALL.get(index).copied() {
                app::with(|a| a.set_panel_background(background));
            }
        }

        #[unsafe(method(pasteModeChanged:))]
        fn paste_mode_changed(&self, sender: &NSPopUpButton) {
            let directly = sender.indexOfSelectedItem() == 0;
            app::with(|a| a.set_paste_prefs(PastePrefs { paste_directly: directly, ..a.paste_prefs() }));
        }

        #[unsafe(method(plainDefaultChanged:))]
        fn plain_default_changed(&self, sender: &NSButton) {
            let plain = is_on(sender);
            app::with(|a| a.set_paste_prefs(PastePrefs { plain_by_default: plain, ..a.paste_prefs() }));
        }

        #[unsafe(method(soundChanged:))]
        fn sound_changed(&self, sender: &NSPopUpButton) {
            let title = sender.titleOfSelectedItem().map(|t| t.to_string());
            let sound = title.filter(|t| t != NO_SOUND);
            if let Some(name) = &sound {
                sounds::play(name);
            }
            app::with(|a| a.set_sound_on_copy(sound.as_deref()));
        }

        #[unsafe(method(openAccessibility:))]
        fn open_accessibility(&self, _sender: Option<&AnyObject>) {
            accessibility::open_settings();
        }

        // --- Raccourcis ------------------------------------------------------------

        #[unsafe(method(resetShortcut:))]
        fn reset_shortcut(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.change_shortcut(OPEN_SHORTCUT));
        }

        #[unsafe(method(spacePreviewChanged:))]
        fn space_preview_changed(&self, sender: &NSButton) {
            prefs::set_space_previews(is_on(sender));
        }

        // --- Tableaux --------------------------------------------------------------

        #[unsafe(method(newBoard:))]
        fn new_board(&self, _sender: Option<&AnyObject>) {
            app::with(App::create_board_from_settings);
        }

        #[unsafe(method(boardRenamed:))]
        fn board_renamed(&self, sender: &NSTextField) {
            let Ok(id) = identifier(sender).parse::<i64>() else { return };
            let name = sender.stringValue().to_string();
            app::with(|a| a.rename_board(id, &name));
        }

        #[unsafe(method(boardRecolored:))]
        fn board_recolored(&self, sender: &NSPopUpButton) {
            let Ok(id) = identifier(sender).parse::<i64>() else { return };
            let index = sender.indexOfSelectedItem().max(0) as usize;
            app::with(|a| a.recolor_board(id, index));
        }

        #[unsafe(method(deleteBoard:))]
        fn delete_board(&self, sender: &NSButton) {
            let Ok(id) = identifier(sender).parse::<i64>() else { return };
            app::with(|a| a.delete_board_from_settings(id));
        }

        // --- Confidentialité -------------------------------------------------------

        #[unsafe(method(retentionChanged:))]
        fn retention_changed(&self, sender: &NSSlider) {
            let retention = Retention::at(sender.integerValue().max(0) as usize);
            app::with(|a| a.set_retention(retention));
        }

        #[unsafe(method(addExcludedApp:))]
        fn add_excluded_app(&self, sender: &NSMenuItem) {
            let bundle_id = identifier(sender);
            let name = sender.title().to_string();
            app::with(|a| a.exclude_app(AppInfo { bundle_id, name }));
        }

        #[unsafe(method(chooseExcludedApp:))]
        fn choose_excluded_app(&self, _sender: Option<&AnyObject>) {
            app::with(|a| {
                if let Some(info) = dialogs::choose_app(a.mtm(), "Exclure") {
                    a.exclude_app(info);
                }
            });
        }

        #[unsafe(method(removeExcludedApp:))]
        fn remove_excluded_app(&self, sender: &NSButton) {
            let bundle_id = identifier(sender);
            app::with(|a| a.include_app(&bundle_id));
        }

        #[unsafe(method(resetExcludedApps:))]
        fn reset_excluded_apps(&self, _sender: Option<&AnyObject>) {
            app::with(App::reset_excluded_apps);
        }

        #[unsafe(method(maxSizeChanged:))]
        fn max_size_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(mb) = MAX_ITEM_CHOICES.get(index).copied() {
                app::with(|a| a.set_max_item_mb(mb));
            }
        }

        #[unsafe(method(pollChanged:))]
        fn poll_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(ms) = POLL_CHOICES.get(index).copied() {
                prefs::set_poll_interval_ms(ms);
                tracing::info!(ms, "intervalle de surveillance");
            }
        }

        #[unsafe(method(hideSharingChanged:))]
        fn hide_sharing_changed(&self, sender: &NSButton) {
            let hidden = is_on(sender);
            app::with(|a| a.set_hide_from_sharing(hidden));
        }

        #[unsafe(method(linkPreviewsChanged:))]
        fn link_previews_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_link_previews(on));
        }

        #[unsafe(method(ignorePasswordsChanged:))]
        fn ignore_passwords_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_ignore_passwords(on));
        }

        #[unsafe(method(forgetClearedChanged:))]
        fn forget_cleared_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_forget_cleared(on));
        }

        #[unsafe(method(clearHistory:))]
        fn clear_history(&self, _sender: Option<&AnyObject>) {
            app::with(App::clear_history);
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

// --- Briques ------------------------------------------------------------------------

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(NSTextField::labelWithString(
        &ns(text),
        mtm,
    )))
}

/// Texte d'aide en petit, gris, sur plusieurs lignes.
fn note(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setPreferredMaxLayoutWidth(width);
    field
}

fn as_view(view: &NSView) -> Retained<NSView> {
    view.retain()
}

fn empty(mtm: MainThreadMarker) -> Retained<NSView> {
    NSGridCell::emptyContentView(mtm)
}

fn wire(control: &NSControl, target: &SettingsTarget, action: objc2::runtime::Sel) {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

fn popup(
    mtm: MainThreadMarker,
    titles: &[String],
    selected: usize,
    target: &SettingsTarget,
    action: objc2::runtime::Sel,
) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for title in titles {
        popup.addItemWithTitle(&ns(title));
    }
    popup.selectItemAtIndex(selected as isize);
    wire(&popup, target, action);
    popup
}

fn checkbox(
    mtm: MainThreadMarker,
    title: &str,
    on: bool,
    target: &SettingsTarget,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::checkboxWithTitle_target_action(&ns(title), Some(target), Some(action), mtm)
    };
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    button
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &SettingsTarget,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm) }
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    orientation: NSUserInterfaceLayoutOrientation,
    spacing: f64,
) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(orientation);
    if orientation == NSUserInterfaceLayoutOrientation::Vertical {
        stack.setAlignment(NSLayoutAttribute::Leading);
    } else {
        stack.setAlignment(NSLayoutAttribute::CenterY);
    }
    stack.setSpacing(spacing);
    stack
}

fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    Retained::into_super(stack(
        mtm,
        views,
        NSUserInterfaceLayoutOrientation::Horizontal,
        8.0,
    ))
}

fn column(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    Retained::into_super(stack(
        mtm,
        views,
        NSUserInterfaceLayoutOrientation::Vertical,
        6.0,
    ))
}

/// Une page : grille à deux colonnes (libellé à droite, contrôle à gauche), avec marge.
fn page(mtm: MainThreadMarker, rows: Vec<[Retained<NSView>; 2]>) -> Retained<NSView> {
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
    padded(mtm, &grid)
}

fn padded(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let container = NSView::new(mtm);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(content);
    let margin = 28.0;
    let activate =
        |constraint: Retained<objc2_app_kit::NSLayoutConstraint>| constraint.setActive(true);
    activate(
        content
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), margin),
    );
    activate(
        content
            .topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), margin),
    );
    activate(
        container
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&content.trailingAnchor(), margin),
    );
    activate(
        container
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&content.bottomAnchor(), margin),
    );
    container.setFrameSize(container.fittingSize());
    container
}

/// Pastille de couleur `#RRGGBB`.
fn color_dot(hex: &str) -> Option<Retained<NSImage>> {
    let (r, g, b) = nfp_core::capture::hex_rgb(hex)?;
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
        1.0,
    );
    toolbox_kit::color::tinted_symbol("circle.fill", "Couleur", &color)
}

// --- Fenêtre ------------------------------------------------------------------------

/// La fenêtre Réglages de NFP, et les contrôles qu'il faut mettre à jour.
pub struct SettingsUi {
    window: SettingsWindow,
    recorder: Retained<ShortcutRecorder>,
    message: Retained<NSTextField>,
    accessibility_status: Retained<NSTextField>,
    login_status: Retained<NSTextField>,
    icon_checkbox: Retained<NSButton>,
}

impl SettingsUi {
    pub fn show(&self, mtm: MainThreadMarker) {
        self.refresh_accessibility();
        self.window.show(mtm);
    }

    /// État de la permission Accessibilité (relu à chaque ouverture des Réglages).
    pub fn refresh_accessibility(&self) {
        let (text, color) = if accessibility::is_trusted(false) {
            (
                "Autorisée : NFP colle directement dans l'app active.",
                NSColor::secondaryLabelColor(),
            )
        } else {
            (
                "Non autorisée : NFP copie seulement (faites ⌘V).",
                NSColor::systemOrangeColor(),
            )
        };
        self.accessibility_status.setStringValue(&ns(text));
        self.accessibility_status.setTextColor(Some(&color));
    }

    /// Icône affichée ou regroupée dans OFA (le choix peut venir d'OFA).
    pub fn show_icon_visible(&self, visible: bool) {
        self.icon_checkbox.setState(if visible {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }

    /// État du lancement à l'ouverture de session.
    pub fn show_login(&self, login: LoginItem) {
        let text = match login {
            LoginItem::RequiresApproval => {
                "À autoriser dans Réglages Système → Général → Ouverture."
            }
            _ => "",
        };
        self.login_status.setStringValue(&ns(text));
        self.login_status.setHidden(text.is_empty());
    }

    /// Affiche le raccourci en vigueur et, s'il y a lieu, pourquoi le nouveau est refusé.
    pub fn show_shortcut(&self, shortcut: Option<&Shortcut>, error: Option<&str>) {
        self.recorder.set_optional(shortcut);
        self.message.setStringValue(&ns(error.unwrap_or(HINT)));
        let color = if error.is_some() {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.message.setTextColor(Some(&color));
    }

    /// Reconstruit les onglets Tableaux et Confidentialité (listes modifiées).
    pub fn refresh_lists(
        &self,
        mtm: MainThreadMarker,
        target: &SettingsTarget,
        state: &SettingsState,
    ) {
        self.window
            .replace_tab_view(BOARDS_TAB, &boards(mtm, target, state));
        self.window
            .replace_tab_view(PRIVACY_TAB, &privacy(mtm, target, state));
    }
}

/// Aide sous le champ de raccourci.
const HINT: &str =
    "Cliquez sur le raccourci, puis tapez la nouvelle combinaison (avec ⌘, ⌃ ou ⌥). ⎋ annule.";

pub fn window(mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) -> SettingsUi {
    let recorder = ShortcutRecorder::with_optional(mtm, state.shortcut.as_ref());
    recorder.set_callbacks(
        || app::with(App::suspend_hotkey),
        |new| app::with(|a| a.change_shortcut(new)),
        || app::with(App::resume_hotkey),
    );
    let message = note(mtm, HINT, 320.0);
    let accessibility_status = note(mtm, "", 320.0);
    let login_status = note(mtm, "", 320.0);
    login_status.setTextColor(Some(&NSColor::systemOrangeColor()));
    let icon_checkbox = checkbox(
        mtm,
        "Afficher l'icône dans la barre des menus",
        state.icon_visible,
        target,
        sel!(iconVisibleChanged:),
    );
    let tabs = vec![
        Tab {
            label: "Général",
            symbol: "gearshape",
            view: general(
                mtm,
                target,
                state,
                &accessibility_status,
                &login_status,
                &icon_checkbox,
            ),
        },
        Tab {
            label: "Raccourcis",
            symbol: "keyboard",
            view: shortcuts(mtm, target, state, &recorder, &message),
        },
        Tab {
            label: "Tableaux",
            symbol: "square.stack",
            view: boards(mtm, target, state),
        },
        Tab {
            label: "Confidentialité",
            symbol: "hand.raised",
            view: privacy(mtm, target, state),
        },
    ];
    let window = SettingsWindow::for_app(
        mtm,
        AppIdentity {
            name: FULL_NAME,
            initials: APP_NAME,
        },
        tabs,
    );
    let ui = SettingsUi {
        window,
        recorder,
        message,
        accessibility_status,
        login_status,
        icon_checkbox,
    };
    ui.refresh_accessibility();
    ui.show_login(state.login);
    ui
}

// --- Onglets ------------------------------------------------------------------------

fn general(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
    accessibility_status: &NSTextField,
    login_status: &NSTextField,
    icon_checkbox: &NSButton,
) -> Retained<NSView> {
    let icon_note = note(
        mtm,
        "Décochée, NFP reste joignable par son raccourci, par OFA, ou en le rouvrant depuis le Finder.",
        320.0,
    );
    let appearance = appearance::control(mtm, appearance::load(), target, sel!(appearanceChanged:));
    let login = checkbox(
        mtm,
        "Ouvrir NFP à l'ouverture de session",
        state.login != LoginItem::Disabled,
        target,
        sel!(launchAtLoginChanged:),
    );
    let layouts: Vec<String> = BarLayout::ALL
        .iter()
        .map(|l| l.label().to_owned())
        .collect();
    let layout_index = BarLayout::ALL
        .iter()
        .position(|l| *l == state.layout)
        .unwrap_or(0);
    let layout = popup(mtm, &layouts, layout_index, target, sel!(layoutChanged:));
    let backgrounds = PanelBackground::ALL.map(|b| b.label().to_owned());
    let background_index = PanelBackground::ALL
        .iter()
        .position(|b| *b == state.background)
        .unwrap_or(0);
    let background = popup(
        mtm,
        &backgrounds,
        background_index,
        target,
        sel!(backgroundChanged:),
    );
    let modes = ["Coller dans l'app active", "Copier seulement"].map(str::to_owned);
    let paste_mode = popup(
        mtm,
        &modes,
        if state.paste.paste_directly { 0 } else { 1 },
        target,
        sel!(pasteModeChanged:),
    );
    let plain = checkbox(
        mtm,
        "Coller en texte brut par défaut (⌥↩ fait l'inverse)",
        state.paste.plain_by_default,
        target,
        sel!(plainDefaultChanged:),
    );
    let mut sound_titles = vec![NO_SOUND.to_owned()];
    sound_titles.extend(sounds::available());
    let sound_index = state
        .sound
        .as_ref()
        .and_then(|s| sound_titles.iter().position(|t| t == s))
        .unwrap_or(0);
    let sound = popup(mtm, &sound_titles, sound_index, target, sel!(soundChanged:));
    let open_ax = button(
        mtm,
        "Ouvrir Réglages Système…",
        target,
        sel!(openAccessibility:),
    );

    page(
        mtm,
        vec![
            [label(mtm, "Apparence :"), as_view(&appearance)],
            [
                label(mtm, "Accentuation :"),
                accent::control(mtm, target, sel!(accentChanged:), sel!(accentWellChanged:)),
            ],
            [
                label(mtm, "Barre des menus :"),
                column(mtm, &[icon_checkbox, &icon_note]),
            ],
            [
                label(mtm, "Démarrage :"),
                column(mtm, &[&login, login_status]),
            ],
            [label(mtm, "Barres du bandeau :"), as_view(&layout)],
            [label(mtm, "Fond du bandeau :"), as_view(&background)],
            [label(mtm, "Après le choix :"), as_view(&paste_mode)],
            [empty(mtm), as_view(&plain)],
            [label(mtm, "Son à chaque copie :"), as_view(&sound)],
            [
                label(mtm, "Nouveautés :"),
                whats_new::control(mtm, crate::news::NOTES),
            ],
            [
                label(mtm, "Mises à jour :"),
                toolbox_kit::updates::control(mtm),
            ],
            [
                label(mtm, "Diagnostic :"),
                toolbox_kit::diagnostic::control(mtm),
            ],
            [
                label(mtm, "Accessibilité :"),
                column(mtm, &[accessibility_status, &open_ax]),
            ],
        ],
    )
}

/// Touches du bandeau, rappelées dans l'onglet Raccourcis.
const STRIP_KEYS: [(&str, &str); 9] = [
    ("← →", "Choisir un élément"),
    ("↩", "Coller dans l'app active"),
    ("⌥↩", "Coller en texte brut (ou formaté, selon le réglage)"),
    ("⌘1 à ⌘9", "Coller l'élément 1 à 9"),
    ("Espace, ⌘Y", "Aperçu Quick Look"),
    ("⌘P", "Épingler dans un tableau"),
    ("⌘⌫", "Retirer du tableau, ou supprimer de l'historique"),
    ("⌘[  ⌘]", "Tableau précédent / suivant"),
    ("⎋", "Effacer la recherche, puis fermer"),
];

fn shortcuts(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
    recorder: &ShortcutRecorder,
    message: &NSTextField,
) -> Retained<NSView> {
    let reset = button(
        mtm,
        &format!("Rétablir {OPEN_SHORTCUT}"),
        target,
        sel!(resetShortcut:),
    );
    let space = checkbox(
        mtm,
        "Espace ouvre l'aperçu quand la recherche est vide",
        state.space_previews,
        target,
        sel!(spacePreviewChanged:),
    );
    let space_note = note(
        mtm,
        "Sinon, Espace tape une espace dans la recherche ; ⌘Y ouvre toujours l'aperçu.",
        320.0,
    );
    let mut rows = vec![
        [
            label(mtm, "Ouvrir l'historique :"),
            row(mtm, &[recorder, &reset]),
        ],
        [empty(mtm), as_view(message)],
        [label(mtm, "Aperçu :"), column(mtm, &[&space, &space_note])],
    ];
    for (index, (keys, action)) in STRIP_KEYS.iter().enumerate() {
        let title = if index == 0 { "Dans le bandeau :" } else { "" };
        let keys_label = NSTextField::labelWithString(&ns(keys), mtm);
        keys_label.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            NSFont::systemFontSize(),
            0.0,
        )));
        keys_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let action = NSTextField::labelWithString(&ns(action), mtm);
        action.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let keys_box = NSStackView::new(mtm);
        keys_box.addArrangedSubview(&keys_label);
        keys_label
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(96.0)
            .setActive(true);
        rows.push([label(mtm, title), row(mtm, &[&keys_box, &action])]);
    }
    page(mtm, rows)
}

fn boards(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let color_titles: Vec<String> = PINBOARD_COLORS
        .iter()
        .map(|(n, _)| (*n).to_owned())
        .collect();
    let rows: Vec<Retained<NSView>> = state
        .boards
        .iter()
        .map(|(board, count)| {
            let id = board.id.to_string();
            let color_index = PINBOARD_COLORS
                .iter()
                .position(|(_, hex)| hex.eq_ignore_ascii_case(&board.color))
                .unwrap_or(0);
            let color = popup(
                mtm,
                &color_titles,
                color_index,
                target,
                sel!(boardRecolored:),
            );
            for (index, (_, hex)) in PINBOARD_COLORS.iter().enumerate() {
                if let Some(item) = color.itemAtIndex(index as isize) {
                    item.setImage(color_dot(hex).as_deref());
                }
            }
            color.setIdentifier(Some(&ns(&id)));
            let name = NSTextField::textFieldWithString(&ns(&board.name), mtm);
            name.setIdentifier(Some(&ns(&id)));
            wire(&name, target, sel!(boardRenamed:));
            name.widthAnchor()
                .constraintEqualToConstant(180.0)
                .setActive(true);
            let plural = if *count > 1 { "s" } else { "" };
            let size = NSTextField::labelWithString(&ns(&format!("{count} élément{plural}")), mtm);
            size.setTextColor(Some(&NSColor::secondaryLabelColor()));
            size.widthAnchor()
                .constraintEqualToConstant(80.0)
                .setActive(true);
            let delete = button(mtm, "Supprimer", target, sel!(deleteBoard:));
            delete.setIdentifier(Some(&ns(&id)));
            row(mtm, &[&color, &name, &size, &delete])
        })
        .collect();
    let list = scrolling_list(
        mtm,
        &rows,
        "Aucun tableau. Créez-en un ici ou avec ⌘P dans le bandeau.",
        BOARDS_SIZE,
    );
    let add = button(mtm, "Nouveau tableau", target, sel!(newBoard:));
    let explain = note(
        mtm,
        "Les tableaux gardent leurs éléments pour toujours : la rétention ne les purge jamais. \
         Supprimer un tableau laisse ses éléments dans l'historique.",
        BOARDS_SIZE.width,
    );
    padded(mtm, &column(mtm, &[&list, &add, &explain]))
}

fn privacy(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    // Rétention : curseur à crans, appliqué au relâchement (pas de purge en route).
    let notches = Retention::ALL.len();
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let slider = unsafe {
        NSSlider::sliderWithValue_minValue_maxValue_target_action(
            state.retention.index() as f64,
            0.0,
            (notches - 1) as f64,
            Some(target),
            Some(sel!(retentionChanged:)),
            mtm,
        )
    };
    slider.setNumberOfTickMarks(notches as isize);
    slider.setAllowsTickMarkValuesOnly(true);
    slider.setContinuous(false);
    slider
        .widthAnchor()
        .constraintEqualToConstant(260.0)
        .setActive(true);
    let value = NSTextField::labelWithString(&ns(state.retention.label()), mtm);
    value.setFont(Some(
        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
    ));
    let ends = note(
        mtm,
        &format!(
            "{}  ·  …  ·  {}. Les éléments épinglés ne sont jamais supprimés.",
            Retention::ALL[0].label(),
            Retention::ALL[notches - 1].label()
        ),
        320.0,
    );

    // Apps exclues.
    let rows: Vec<Retained<NSView>> = state
        .excluded
        .iter()
        .map(|app| {
            let name = NSTextField::labelWithString(&ns(&app.name), mtm);
            let id = NSTextField::labelWithString(&ns(&app.bundle_id), mtm);
            id.setTextColor(Some(&NSColor::tertiaryLabelColor()));
            id.setFont(Some(&NSFont::systemFontOfSize(
                NSFont::smallSystemFontSize(),
            )));
            let remove = button(mtm, "Retirer", target, sel!(removeExcludedApp:));
            remove.setIdentifier(Some(&ns(&app.bundle_id)));
            let texts = column(mtm, &[&name, &id]);
            texts
                .widthAnchor()
                .constraintEqualToConstant(LIST_SIZE.width - 110.0)
                .setActive(true);
            row(mtm, &[&texts, &remove])
        })
        .collect();
    let list = scrolling_list(mtm, &rows, "Aucune app exclue.", LIST_SIZE);
    let add = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
    add.addItemWithTitle(&ns("Ajouter une app"));
    if let Some(menu) = add.menu() {
        let excluded: Vec<&str> = state
            .excluded
            .iter()
            .map(|a| a.bundle_id.as_str())
            .collect();
        for app in dialogs::running_apps().into_iter().filter(|a| {
            !excluded.contains(&a.bundle_id.as_str()) && a.bundle_id != nfp_core::BUNDLE_ID
        }) {
            let item =
                toolbox_kit::menu_bar::menu_item(mtm, &app.name, Some(sel!(addExcludedApp:)), "");
            // SAFETY: la cible vit aussi longtemps que l'app.
            unsafe { item.setTarget(Some(target)) };
            item.setIdentifier(Some(&ns(&app.bundle_id)));
            menu.addItem(&item);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let other =
            toolbox_kit::menu_bar::menu_item(mtm, "Autre app…", Some(sel!(chooseExcludedApp:)), "");
        // SAFETY: idem.
        unsafe { other.setTarget(Some(target)) };
        menu.addItem(&other);
    }
    let reset = button(mtm, "Liste par défaut", target, sel!(resetExcludedApps:));
    let excluded_note = note(
        mtm,
        "Les mots de passe marqués par leur gestionnaire ne sont jamais enregistrés, quelle que soit l'app.",
        LIST_SIZE.width,
    );

    let passwords = checkbox(
        mtm,
        "Ignorer ce qui ressemble à un mot de passe",
        state.ignore_passwords,
        target,
        sel!(ignorePasswordsChanged:),
    );
    let cleared = checkbox(
        mtm,
        "Oublier une copie que son coffre efface",
        state.forget_cleared,
        target,
        sel!(forgetClearedChanged:),
    );
    let passwords_note = note(
        mtm,
        "Pour les extensions de navigateur (Bitwarden, 1Password…), qui ne signalent pas leurs copies. Ce tri ne peut pas être parfait : une clé ou un identifiant peut être ignoré, et un mot de passe fait de mots courants peut rester. Les éléments nommés ou épinglés ne sont jamais oubliés.",
        LIST_SIZE.width,
    );

    let sizes: Vec<String> = MAX_ITEM_CHOICES
        .iter()
        .map(|mb| format!("{mb} Mo"))
        .collect();
    let size_index = MAX_ITEM_CHOICES
        .iter()
        .position(|mb| *mb == state.max_item_mb)
        .unwrap_or(3);
    let size = popup(mtm, &sizes, size_index, target, sel!(maxSizeChanged:));
    let polls: Vec<String> = POLL_CHOICES
        .iter()
        .map(|ms| {
            if *ms == prefs::DEFAULT_POLL_MS {
                format!("Toutes les {ms} ms (recommandé)")
            } else {
                format!("Toutes les {ms} ms")
            }
        })
        .collect();
    let poll_index = POLL_CHOICES
        .iter()
        .position(|ms| *ms == state.poll_ms)
        .unwrap_or(1);
    let poll = popup(mtm, &polls, poll_index, target, sel!(pollChanged:));
    let hide = checkbox(
        mtm,
        "Masquer NFP des partages et enregistrements d'écran",
        state.hide_from_sharing,
        target,
        sel!(hideSharingChanged:),
    );
    let links = checkbox(
        mtm,
        "Afficher le titre et l'image des pages web",
        state.link_previews,
        target,
        sel!(linkPreviewsChanged:),
    );
    let links_note = note(
        mtm,
        "NFP charge alors les pages des liens affichés dans le bandeau : leurs sites voient une visite depuis ce Mac. Les adresses locales et celles qui semblent contenir un code secret ne sont pas chargées. Décocher efface les aperçus gardés.",
        LIST_SIZE.width,
    );
    let clear = button(mtm, "Vider l'historique…", target, sel!(clearHistory:));
    let clear_note = note(mtm, "Les tableaux et leurs éléments sont conservés.", 320.0);

    page(
        mtm,
        vec![
            [
                label(mtm, "Conserver l'historique :"),
                row(mtm, &[&slider, &value]),
            ],
            [empty(mtm), as_view(&ends)],
            [
                label(mtm, "Ignorer les copies de :"),
                column(mtm, &[&list, &row(mtm, &[&add, &reset]), &excluded_note]),
            ],
            [
                label(mtm, "Mots de passe :"),
                column(mtm, &[&passwords, &cleared, &passwords_note]),
            ],
            [label(mtm, "Taille maximale :"), as_view(&size)],
            [label(mtm, "Surveillance :"), as_view(&poll)],
            [
                label(mtm, "Aperçu des liens :"),
                column(mtm, &[&links, &links_note]),
            ],
            [label(mtm, "Partage d'écran :"), as_view(&hide)],
            [
                label(mtm, "Historique :"),
                column(mtm, &[&clear, &clear_note]),
            ],
        ],
    )
}
