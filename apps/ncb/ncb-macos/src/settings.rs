//! Fenêtre Réglages : Général (permission, apparence, démarrage) et Zones
//! (pour l'instant : l'inventaire des icônes de la barre, en lecture seule).

use ncb_core::{FULL_NAME, Icon, Place};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControl, NSControlStateValueOff, NSControlStateValueOn,
    NSFont, NSGridCellPlacement, NSGridView, NSImage, NSImageView, NSLayoutAttribute,
    NSRunningApplication, NSSegmentedControl, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSSize, NSString};
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::settings_window::{self, AppIdentity, SettingsWindow, Tab};

use crate::{app, menu};

const IDENTITY: AppIdentity = AppIdentity {
    name: FULL_NAME,
    initials: "ncb",
};
const GENERAL: usize = 0;
const ZONES: usize = 1;
/// Taille de la liste des icônes.
const LIST_SIZE: NSSize = NSSize::new(520.0, 340.0);

/// Ce que les Réglages affichent.
pub struct SettingsState {
    pub trusted: bool,
    pub login: LoginItem,
    pub icon_visible: bool,
    /// `None` : pas encore lu.
    pub icons: Option<Vec<Icon>>,
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NCBSettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        #[unsafe(method(appearanceChanged:))]
        fn appearance_changed(&self, sender: &NSSegmentedControl) {
            let choice = Appearance::at(sender.selectedSegment());
            app::with(|a| a.set_appearance(choice));
        }

        #[unsafe(method(iconVisibleChanged:))]
        fn icon_visible_changed(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            app::with(|a| a.set_icon_visible(on));
        }

        #[unsafe(method(launchAtLoginChanged:))]
        fn launch_at_login_changed(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            app::with(|a| a.set_launch_at_login(on));
        }

        #[unsafe(method(askAccessibility:))]
        fn ask_accessibility(&self, _sender: &NSButton) {
            app::with(app::App::ask_accessibility);
        }

        #[unsafe(method(refreshInventory:))]
        fn refresh_inventory(&self, _sender: &NSButton) {
            app::with(app::App::refresh);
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

/// La fenêtre Réglages et de quoi la mettre à jour.
pub struct SettingsUi {
    window: SettingsWindow,
}

impl SettingsUi {
    pub fn show(&self, mtm: MainThreadMarker) {
        self.window.show(mtm);
    }

    /// Refait les onglets sur place (permission accordée, inventaire relu…).
    pub fn update(&self, mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) {
        self.window
            .replace_tab_view(GENERAL, &general(mtm, target, state));
        self.window
            .replace_tab_view(ZONES, &zones(mtm, target, state));
    }
}

pub fn build(mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) -> SettingsUi {
    let tabs = vec![
        Tab {
            label: "Général",
            symbol: "gearshape",
            view: general(mtm, target, state),
        },
        Tab {
            label: "Zones",
            symbol: "menubar.rectangle",
            view: zones(mtm, target, state),
        },
    ];
    SettingsUi {
        window: SettingsWindow::for_app(mtm, IDENTITY, tabs),
    }
}

// --- Petits outils -----------------------------------------------------------------

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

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

fn wire(control: &NSControl, target: &SettingsTarget, action: Sel) {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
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
    wire(&button, target, action);
    button
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &SettingsTarget,
    action: Sel,
) -> Retained<NSButton> {
    // SAFETY: idem.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    wire(&button, target, action);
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
    padded(mtm, &grid)
}

/// La vue avec une marge autour, à sa taille idéale.
fn padded(mtm: MainThreadMarker, view: &NSView) -> Retained<NSView> {
    let container = NSView::new(mtm);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(view);
    let margin = 28.0;
    for constraint in [
        view.leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), margin),
        view.topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), margin),
        container
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), margin),
        container
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), margin),
    ] {
        constraint.setActive(true);
    }
    container.setFrameSize(container.fittingSize());
    container
}

// --- Onglets ------------------------------------------------------------------------

fn general(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let access: Retained<NSView> = if state.trusted {
        Retained::into_super(Retained::into_super(small(
            mtm,
            "Autorisé : NCB reconnaît les icônes de la barre des menus.",
            &NSColor::secondaryLabelColor(),
        )))
    } else {
        let note = small(
            mtm,
            "NCB a besoin de l'accès Accessibilité pour reconnaître les icônes de la barre des menus, puis les ranger. Il ne lit rien d'autre et n'envoie rien. Sans cet accès, NCB ne peut rien faire.",
            &NSColor::labelColor(),
        );
        let ask = button(
            mtm,
            "Ouvrir Réglages Système…",
            target,
            sel!(askAccessibility:),
        );
        stack(mtm, &[&note, &ask], true, 8.0)
    };
    let appearance_control =
        appearance::control(mtm, appearance::load(), target, sel!(appearanceChanged:));
    let icon = checkbox(
        mtm,
        "Afficher l'icône NCB dans la barre des menus",
        state.icon_visible,
        target,
        sel!(iconVisibleChanged:),
    );
    let icon_note = small(
        mtm,
        "Décochée, NCB reste joignable par OFA, ou en le rouvrant depuis le Finder.",
        &NSColor::secondaryLabelColor(),
    );
    let login = checkbox(
        mtm,
        "Ouvrir NCB à l'ouverture de session",
        state.login != LoginItem::Disabled,
        target,
        sel!(launchAtLoginChanged:),
    );
    form(
        mtm,
        vec![
            [label(mtm, "Accessibilité :"), access],
            [
                label(mtm, "Apparence :"),
                Retained::into_super(Retained::into_super(appearance_control)),
            ],
            [
                label(mtm, "Barre des menus :"),
                stack(mtm, &[&icon, &icon_note], true, 4.0),
            ],
            [
                label(mtm, "Démarrage :"),
                Retained::into_super(Retained::into_super(login)),
            ],
            [
                label(mtm, "Nouveautés :"),
                toolbox_kit::whats_new::control(mtm, crate::news::NOTES),
            ],
            [
                label(mtm, "Mises à jour :"),
                toolbox_kit::updates::control(mtm),
            ],
            [
                label(mtm, "Diagnostic :"),
                toolbox_kit::diagnostic::control(mtm),
            ],
        ],
    )
}

/// Une ligne de l'inventaire : icône de l'app, nom de l'icône, app, place.
fn icon_row(mtm: MainThreadMarker, icon: &Icon) -> Retained<NSView> {
    let image = NSRunningApplication::runningApplicationWithProcessIdentifier(icon.pid)
        .and_then(|app| app.icon())
        .or_else(|| NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("app"), None));
    let view = NSImageView::new(mtm);
    if let Some(image) = image {
        view.setImage(Some(&image));
    }
    view.widthAnchor()
        .constraintEqualToConstant(20.0)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(20.0)
        .setActive(true);
    let name = NSTextField::labelWithString(&ns(&icon.label), mtm);
    let mut detail = icon.app_name.clone();
    if icon.place != Place::Visible {
        detail.push_str(" · ");
        detail.push_str(icon.place.label());
    }
    let color = if icon.place == Place::Visible {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::systemOrangeColor()
    };
    let detail = small(mtm, &detail, &color);
    let row = stack(mtm, &[&view, &name, &detail], false, 8.0);
    // VoiceOver : le nom de l'icône et celui de son app.
    row.setAccessibilityElement(true);
    row.setAccessibilityLabel(Some(&ns(&format!("{}, {}", icon.label, icon.app_name))));
    row
}

fn zones(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let (title, rows, empty_text): (String, Vec<Retained<NSView>>, &str) = match &state.icons {
        _ if !state.trusted => (
            "Accès Accessibilité requis (onglet Général).".to_owned(),
            Vec::new(),
            "Les icônes de la barre des menus s'afficheront ici.",
        ),
        None => ("Lecture de la barre des menus…".to_owned(), Vec::new(), ""),
        Some(icons) => (
            format!("{}, de gauche à droite.", menu::summary(icons)),
            icons.iter().map(|icon| icon_row(mtm, icon)).collect(),
            "Aucune icône trouvée dans la barre des menus.",
        ),
    };
    let header = NSTextField::labelWithString(&ns(&title), mtm);
    let list = settings_window::scrolling_list(mtm, &rows, empty_text, LIST_SIZE);
    let note = small(
        mtm,
        "Toutes les icônes restent visibles pour l'instant : le rangement en zones (Visible, Masquée, Toujours masquée) arrive avec les prochaines versions.",
        &NSColor::secondaryLabelColor(),
    );
    note.setPreferredMaxLayoutWidth(LIST_SIZE.width);
    let reread = button(mtm, "Relire la barre", target, sel!(refreshInventory:));
    reread.setEnabled(state.trusted);
    let top = stack(mtm, &[&header, &reread], false, 12.0);
    padded(mtm, &stack(mtm, &[&top, &list, &note], true, 10.0))
}
