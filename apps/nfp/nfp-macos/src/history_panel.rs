//! Le bandeau d'historique : une rangée de cartes en bas de l'écran actif,
//! pilotée entièrement au clavier, ouverte par ⌘⇧V.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use nfp_core::capture::{file_name, hex_rgb, link_domain};
use nfp_core::{
    Bar, BarLayout, ItemSummary, Kind, LinkPreview, PINBOARD_COLORS, PanelBackground, Pinboard,
    Query,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBox, NSBoxType, NSButton, NSButtonType, NSCellImagePosition,
    NSClickGestureRecognizer, NSColor, NSControl, NSControlSize, NSControlStateValueOff,
    NSControlStateValueOn, NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSFont,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGlassEffectView,
    NSGlassEffectViewStyle, NSImage, NSImageScaling, NSImageView, NSLayoutAttribute,
    NSLineBreakMode, NSMenu, NSMenuItem, NSPopUpButton, NSSearchField, NSSearchFieldDelegate,
    NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTextField, NSTextFieldDelegate,
    NSTextView, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
    NSViewBoundsDidChangeNotification, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSCopying, NSData, NSEdgeInsets, NSNotification, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString,
};
use toolbox_kit::floating_panel::{FloatingPanel, screen_under_mouse};
use toolbox_kit::horizontal_scroll::HorizontalScrollView;
use toolbox_kit::system::{self, Observer};

use crate::app;
use crate::drag::{BarBox, CardView, TabButton};
use crate::menu::{ago, kind_symbol};

/// Hauteur du bandeau et taille d'une carte, en points.
const STRIP_HEIGHT: f64 = 362.0;
const CARD: f64 = 216.0;
const CARD_GAP: f64 = 14.0;
const MARGIN: f64 = 16.0;

/// Filtres de type proposés, dans l'ordre du contrôle segmenté.
/// Hauteur de la zone des onglets et largeur minimale avant défilement.
const TAB_HEIGHT: f64 = 34.0;
const TAB_MIN_WIDTH: f64 = 160.0;

/// Largeur du champ de recherche : normale, et compacte (barres côte à côte).
const SEARCH_WIDTH: f64 = 300.0;
const SEARCH_WIDTH_COMPACT: f64 = 190.0;

/// Symbole de chaque filtre de type, pour la version compacte (icônes seules).
const KIND_SYMBOLS: [&str; 6] = [
    "square.grid.2x2",
    "text.alignleft",
    "photo",
    "link",
    "doc",
    "paintpalette",
];

const KIND_FILTERS: [(&str, Option<Kind>); 6] = [
    ("Tout", None),
    ("Texte", Some(Kind::Text)),
    ("Images", Some(Kind::Image)),
    ("Liens", Some(Kind::Link)),
    ("Fichiers", Some(Kind::File)),
    ("Couleurs", Some(Kind::Color)),
];

/// Ce qu'une carte affiche, préparé par l'app à partir de la base.
#[derive(Clone)]
pub struct CardData {
    pub summary: ItemSummary,
    /// Titre et image de la page, pour un lien déjà chargé (option).
    pub link: Option<LinkPreview>,
    /// PNG réduit, pour les images.
    pub thumbnail: Option<Vec<u8>>,
    /// Chemin du premier fichier, pour son icône.
    pub file_path: Option<String>,
}

/// Une action demandée au clavier ou à la souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAction {
    /// Les critères de recherche ont changé.
    QueryChanged,
    /// Valider la carte sélectionnée (↩), en texte brut si `plain` (⌥↩).
    Validate {
        plain: bool,
    },
    /// Valider directement la carte n (⌘1 à ⌘9 : 0 à 8).
    ValidateIndex(usize),
    /// Approche de la fin des cartes chargées : charger la suite.
    LoadMore,
    /// Le bandeau a défilé (charger la suite si on approche de la fin).
    Scrolled,
    /// ⌘P : choisir le tableau où épingler la carte sélectionnée.
    ShowPinMenu,
    /// Épingler (ou retirer, si elle y est déjà) la carte sélectionnée dans ce tableau.
    TogglePin(i64),
    /// Ouvrir l'éditeur de nouveau tableau ; `pin` : y épingler la carte sélectionnée.
    NewBoard {
        pin: bool,
    },
    /// Renommer / recolorer le tableau affiché.
    EditBoard,
    /// Changer la couleur du tableau affiché (rang dans PINBOARD_COLORS).
    RecolorBoard(usize),
    /// Supprimer le tableau affiché (ses éléments restent dans l'historique).
    DeleteBoard,
    SubmitEditor,
    CancelEditor,
    /// ⌘⌫ : retirer la carte du tableau, ou la supprimer de l'historique.
    RemoveSelected,
    /// ⌘R : donner un nom à la carte sélectionnée.
    RenameCard,
    /// ⌘[ / ⌘] : onglet précédent / suivant.
    SwitchTab(isize),
    /// Une carte a été déposée sur l'onglet d'un tableau.
    DropOnBoard {
        item: i64,
        board: i64,
    },
    /// Entrer / sortir du mode édition de la disposition.
    ToggleEditMode,
    /// Nouvelle disposition des barres (glisser-déposer ou menu).
    ArrangeBars(BarLayout),
    /// Espace (recherche vide) ou ⌘Y : ouvrir / fermer l'aperçu Quick Look.
    ToggleQuickLook,
}

/// Identifiant du champ de nom de l'éditeur de tableau.
const EDITOR_FIELD: &str = "nfp.board-name";

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPPanelTarget"]
    pub struct PanelTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for PanelTarget {}

    // SAFETY: signatures conformes à NSControlTextEditingDelegate.
    unsafe impl NSControlTextEditingDelegate for PanelTarget {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            app::with(|a| a.panel_action(PanelAction::QueryChanged));
        }

        // Le champ de recherche garde le clavier : on lui prend les flèches,
        // ↩, ⌥↩ et ⎋ pour piloter les cartes.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, control: &NSControl, _text_view: &NSTextView, command: Sel) -> bool {
            let in_editor = control.identifier().is_some_and(|id| id.to_string() == EDITOR_FIELD);
            let action = if in_editor {
                // Champ de nom de l'éditeur : ↩ valide, ⎋ annule.
                if command == sel!(insertNewline:) {
                    Some(PanelAction::SubmitEditor)
                } else if command == sel!(cancelOperation:) {
                    Some(PanelAction::CancelEditor)
                } else {
                    None
                }
            } else if command == sel!(moveLeft:) || command == sel!(moveUp:) {
                app::with(|a| a.history().move_selection(-1));
                None
            } else if command == sel!(moveRight:) || command == sel!(moveDown:) {
                app::with(|a| a.history().move_selection(1));
                None
            } else if command == sel!(insertNewline:) {
                Some(PanelAction::Validate { plain: false })
            } else if command == sel!(insertNewlineIgnoringFieldEditor:) {
                Some(PanelAction::Validate { plain: true })
            } else if command == sel!(cancelOperation:) {
                // ⎋ efface d'abord la recherche, puis ferme.
                app::with(|a| {
                    let panel = a.history();
                    if panel.search_text().is_empty() {
                        panel.dismiss();
                    } else {
                        panel.clear_search();
                        a.panel_action(PanelAction::QueryChanged);
                    }
                });
                None
            } else {
                None
            };
            let handled = action.is_some()
                || (!in_editor
                    && [sel!(moveLeft:), sel!(moveUp:), sel!(moveRight:), sel!(moveDown:), sel!(cancelOperation:)]
                        .contains(&command));
            if let Some(action) = action {
                app::with(|a| a.panel_action(action));
            }
            handled
        }
    }

    // SAFETY: aucune méthode obligatoire.
    unsafe impl NSTextFieldDelegate for PanelTarget {}
    // SAFETY: aucune méthode obligatoire.
    unsafe impl NSSearchFieldDelegate for PanelTarget {}

    impl PanelTarget {
        #[unsafe(method(filterChanged:))]
        fn filter_changed(&self, _sender: Option<&AnyObject>) {
            app::with(|a| {
                a.history().update_board_menu();
                a.panel_action(PanelAction::QueryChanged);
                a.history().focus_search();
            });
        }

        #[unsafe(method(toggleEditMode:))]
        fn toggle_edit_mode(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::ToggleEditMode));
        }

        #[unsafe(method(layoutChosen:))]
        fn layout_chosen(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(layout) = BarLayout::ALL.get(index).copied() {
                app::with(|a| a.panel_action(PanelAction::ArrangeBars(layout)));
            }
        }

        #[unsafe(method(tabClicked:))]
        fn tab_clicked(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| {
                a.history().select_tab(index);
                a.panel_action(PanelAction::QueryChanged);
                a.history().focus_search();
            });
        }

        #[unsafe(method(copyCard:))]
        fn copy_card(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::Validate { plain: false }));
        }

        #[unsafe(method(copyCardPlain:))]
        fn copy_card_plain(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::Validate { plain: true }));
        }

        #[unsafe(method(renameCard:))]
        fn rename_card(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::RenameCard));
        }

        #[unsafe(method(removeCard:))]
        fn remove_card(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::RemoveSelected));
        }

        #[unsafe(method(newBoard:))]
        fn new_board(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::NewBoard { pin: false }));
        }

        #[unsafe(method(newBoardAndPin:))]
        fn new_board_and_pin(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::NewBoard { pin: true }));
        }

        #[unsafe(method(togglePin:))]
        fn toggle_pin(&self, sender: &NSMenuItem) {
            let board = sender.tag() as i64;
            app::with(|a| a.panel_action(PanelAction::TogglePin(board)));
        }

        #[unsafe(method(editBoard:))]
        fn edit_board(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::EditBoard));
        }

        #[unsafe(method(recolorBoard:))]
        fn recolor_board(&self, sender: &NSMenuItem) {
            let index = sender.tag() as usize;
            app::with(|a| a.panel_action(PanelAction::RecolorBoard(index)));
        }

        #[unsafe(method(deleteBoard:))]
        fn delete_board(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::DeleteBoard));
        }

        #[unsafe(method(submitEditor:))]
        fn submit_editor(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::SubmitEditor));
        }

        #[unsafe(method(cancelEditor:))]
        fn cancel_editor(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.panel_action(PanelAction::CancelEditor));
        }

        #[unsafe(method(cardClicked:))]
        fn card_clicked(&self, sender: &NSClickGestureRecognizer) {
            if let Some(index) = card_index(sender) {
                app::with(|a| a.history().select(index));
            }
        }

        #[unsafe(method(cardDoubleClicked:))]
        fn card_double_clicked(&self, sender: &NSClickGestureRecognizer) {
            if let Some(index) = card_index(sender) {
                app::with(|a| a.panel_action(PanelAction::ValidateIndex(index)));
            }
        }
    }
);

fn card_index(recognizer: &NSClickGestureRecognizer) -> Option<usize> {
    recognizer.view()?.identifier()?.to_string().parse().ok()
}

impl PanelTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

/// Codes de touches : ⌫ (effacement arrière), Espace, ⎋.
const KEY_DELETE: u16 = 51;
const KEY_SPACE: u16 = 49;
const KEY_ESCAPE: u16 = 53;

/// Raccourcis du bandeau : ⌘1 à ⌘9, ⌘P, ⌘[ ⌘], ⌘⌫, ⌘Y, et Espace pour l'aperçu.
fn key_handler(event: &NSEvent) -> bool {
    let flags = event.modifierFlags();
    let plain = !flags.intersects(
        NSEventModifierFlags::Command
            | NSEventModifierFlags::Control
            | NSEventModifierFlags::Option,
    );
    if plain && let Some(handled) = plain_key(event) {
        return handled;
    }
    if !flags.contains(NSEventModifierFlags::Command)
        || flags.contains(NSEventModifierFlags::Control)
    {
        return false;
    }
    // ⌘[ et ⌘] : caractère produit (sur AZERTY, « [ » demande ⌥).
    let typed = event
        .characters()
        .map(|c| c.to_string())
        .unwrap_or_default();
    let action = match typed.as_str() {
        "[" => Some(PanelAction::SwitchTab(-1)),
        "]" => Some(PanelAction::SwitchTab(1)),
        _ => None,
    };
    let action = action.or_else(|| {
        if flags.contains(NSEventModifierFlags::Option) {
            return None;
        }
        if event.keyCode() == KEY_DELETE {
            return Some(PanelAction::RemoveSelected);
        }
        let key = event
            .charactersIgnoringModifiers()
            .map(|c| c.to_string().to_lowercase());
        match key.as_deref() {
            Some("p") => Some(PanelAction::ShowPinMenu),
            Some("r") => Some(PanelAction::RenameCard),
            Some("y") => Some(PanelAction::ToggleQuickLook),
            _ => None,
        }
    });
    if let Some(action) = action {
        app::with(|a| a.panel_action(action));
        return true;
    }
    if flags.contains(NSEventModifierFlags::Option) {
        return false;
    }
    let digit = event
        .charactersIgnoringModifiers()
        .and_then(|c| c.to_string().chars().next())
        .and_then(|c| c.to_digit(10));
    match digit {
        Some(n @ 1..=9) => {
            app::with(|a| a.panel_action(PanelAction::ValidateIndex(n as usize - 1)));
            true
        }
        _ => false,
    }
}

/// Touches sans modificateur vues avant le champ de recherche : ⎋ ferme d'abord
/// l'aperçu ; Espace l'ouvre si la recherche est vide (sinon c'est une espace).
/// `None` : laisser la touche au champ.
fn plain_key(event: &NSEvent) -> Option<bool> {
    let mtm = MainThreadMarker::new()?;
    let mut handled = None;
    app::with(|a| {
        let preview_open = toolbox_kit::quick_look::is_visible(mtm);
        match event.keyCode() {
            KEY_ESCAPE if preview_open => {
                toolbox_kit::quick_look::close(mtm);
                handled = Some(true);
            }
            KEY_SPACE
                if !a.history().editor_visible()
                    && a.history().search_text().is_empty()
                    && (preview_open || crate::prefs::space_previews()) =>
            {
                a.panel_action(PanelAction::ToggleQuickLook);
                handled = Some(true);
            }
            _ => {}
        }
    });
    handled
}

/// Pastille de couleur `#RRGGBB`, pour les onglets et les menus.
fn color_dot(hex: &str) -> Option<Retained<NSImage>> {
    let (r, g, b) = hex_rgb(hex)?;
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
        1.0,
    );
    toolbox_kit::color::tinted_symbol("circle.fill", "Couleur", &color)
}

fn push_button(
    mtm: MainThreadMarker,
    title: &str,
    target: &PanelTarget,
    action: Sel,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm) }
}

fn small_button(
    mtm: MainThreadMarker,
    symbol_name: &str,
    tip: &str,
    target: &PanelTarget,
    action: Sel,
) -> Retained<NSButton> {
    let button = push_button(mtm, "", target, action);
    button.setImage(symbol(symbol_name, tip).as_deref());
    button.setToolTip(Some(&ns(tip)));
    button.setControlSize(NSControlSize::Large);
    button
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn symbol(name: &str, label: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), Some(&ns(label)))
}

fn label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    weight_semibold: bool,
    secondary: bool,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(text), mtm);
    // SAFETY: constantes de graisse fournies par AppKit.
    let weight = unsafe {
        if weight_semibold {
            NSFontWeightSemibold
        } else {
            NSFontWeightRegular
        }
    };
    field.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    if secondary {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field
}

fn hstack(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(spacing);
    stack
}

fn vstack(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(spacing);
    stack
}

fn fixed_size(view: &NSView, width: f64, height: f64) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
}

fn flexible_space(mtm: MainThreadMarker) -> Retained<NSView> {
    let spacer = NSView::new(mtm);
    spacer.setContentHuggingPriority_forOrientation(
        1.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    spacer
}

/// Titre de la page d'un lien, si son aperçu est chargé.
fn page_title(data: &CardData) -> Option<&str> {
    data.link.as_ref()?.title.as_deref()
}

pub struct HistoryPanel {
    mtm: MainThreadMarker,
    panel: Retained<FloatingPanel>,
    search: Retained<NSSearchField>,
    kinds: Retained<NSSegmentedControl>,
    apps: Retained<NSPopUpButton>,
    count: Retained<NSTextField>,
    search_width: Retained<objc2_app_kit::NSLayoutConstraint>,
    search_spacer: Retained<NSView>,
    tabs_spacer: Retained<NSView>,
    bars_spacer: Retained<NSView>,
    tabs_row: Retained<NSStackView>,
    search_row: Retained<NSStackView>,
    strip: Retained<NSStackView>,
    empty: Retained<NSTextField>,
    clip: Retained<objc2_app_kit::NSClipView>,
    _scroll_observer: Observer,
    target: Retained<PanelTarget>,
    cards: RefCell<Vec<Retained<CardView>>>,
    /// Ce que montrent les cartes des liens, pour les redessiner avec leur aperçu.
    links: RefCell<HashMap<usize, CardData>>,
    selected: Cell<usize>,
    /// Identifiants d'app du menu « Toutes les apps », dans l'ordre.
    app_ids: RefCell<Vec<String>>,
    app_icons: RefCell<HashMap<String, Retained<NSImage>>>,
    // Tableaux : onglets (0 = Historique), puis un par tableau.
    /// Boutons-onglets (0 = Historique) : cibles de dépôt des cartes.
    tab_bar: Retained<NSStackView>,
    tab_buttons: RefCell<Vec<Retained<TabButton>>>,
    selected_tab: Cell<usize>,
    board_menu: Retained<NSPopUpButton>,
    boards: RefCell<Vec<Pinboard>>,
    // Éditeur de tableau (nom + couleur), à la place des onglets.
    editor_row: Retained<NSStackView>,
    editor_title: Retained<NSTextField>,
    editor_name: Retained<NSTextField>,
    editor_color: Retained<NSPopUpButton>,
    editor_submit: Retained<NSButton>,
    // Disposition des barres et mode édition.
    tabs_box: Retained<BarBox>,
    search_box: Retained<BarBox>,
    bars: Retained<NSStackView>,
    edit_row: Retained<NSStackView>,
    layout_popup: Retained<NSPopUpButton>,
    layout: Cell<BarLayout>,
    editing: Cell<bool>,
    // Fond : verre sous tout le bandeau, et plaque sous les barres (voir `apply_background`).
    content: Retained<NSStackView>,
    header: Retained<NSStackView>,
    plate: Retained<NSBox>,
    glass: Retained<NSGlassEffectView>,
    background: Cell<PanelBackground>,
}

impl HistoryPanel {
    pub fn new(mtm: MainThreadMarker, on_close: fn()) -> Self {
        let target = PanelTarget::new(mtm);
        let panel = FloatingPanel::new(mtm);
        panel.set_key_handler(key_handler);
        panel.set_on_close(on_close);
        panel.set_hidden_from_screen_sharing(true);

        let search = NSSearchField::new(mtm);
        search.setPlaceholderString(Some(&ns("Rechercher dans l'historique")));
        search.setSendsSearchStringImmediately(true);
        search.setControlSize(NSControlSize::Large);
        // SAFETY: la cible vit aussi longtemps que le panneau (champ de HistoryPanel).
        unsafe { search.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
        let search_width = search.widthAnchor().constraintEqualToConstant(SEARCH_WIDTH);
        search_width.setActive(true);

        let labels: Vec<Retained<NSString>> = KIND_FILTERS.iter().map(|(l, _)| ns(l)).collect();
        // SAFETY: `filterChanged:` est implémenté par la cible.
        let kinds = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&labels),
                NSSegmentSwitchTracking::SelectOne,
                Some(&target),
                Some(sel!(filterChanged:)),
                mtm,
            )
        };
        kinds.setControlSize(NSControlSize::Large);

        let apps =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        apps.setControlSize(NSControlSize::Large);
        // SAFETY: `filterChanged:` est implémenté par la cible.
        unsafe {
            apps.setTarget(Some(&target));
            apps.setAction(Some(sel!(filterChanged:)));
        }

        let count = label(mtm, "", 13.0, false, true);
        let customize = small_button(
            mtm,
            "rectangle.3.group",
            "Personnaliser la disposition",
            &target,
            sel!(toggleEditMode:),
        );
        // Espaces élastiques internes : utiles empilées (pleine largeur), retirés
        // côte à côte pour que les deux barres se suivent sans trou.
        let search_spacer = flexible_space(mtm);
        let top = hstack(
            mtm,
            &[&search, &kinds, &apps, &search_spacer, &count, &customize],
            12.0,
        );

        let strip = NSStackView::new(mtm);
        strip.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        strip.setSpacing(CARD_GAP);
        strip.setEdgeInsets(NSEdgeInsets {
            top: 4.0,
            left: 4.0,
            bottom: 4.0,
            right: 4.0,
        });
        strip.setAlignment(NSLayoutAttribute::CenterY);

        // Défile aussi à la molette d'une souris classique.
        let scroll = HorizontalScrollView::new(mtm);
        strip.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.setDocumentView(Some(&strip));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        // SAFETY: constante de notification fournie par AppKit.
        let scrolled = unsafe { NSViewBoundsDidChangeNotification };
        let scroll_observer =
            system::observe(&system::default_center(), scrolled, Some(&clip), || {
                app::with(|a| a.panel_action(PanelAction::Scrolled));
            });
        strip
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor())
            .setActive(true);
        strip
            .topAnchor()
            .constraintEqualToAnchor(&clip.topAnchor())
            .setActive(true);
        strip
            .bottomAnchor()
            .constraintEqualToAnchor(&clip.bottomAnchor())
            .setActive(true);
        scroll
            .heightAnchor()
            .constraintEqualToConstant(CARD + 16.0)
            .setActive(true);

        let empty = label(mtm, "", 15.0, false, true);
        empty.setHidden(true);

        // Onglets : Historique, puis les tableaux ; ＋ pour en créer, ⋯ pour gérer.
        // Chaque onglet de tableau accepte qu'on y dépose une carte.
        let tab_bar = hstack(mtm, &[], 6.0);
        // Les onglets défilent horizontalement quand ils sont trop nombreux : la
        // zone montre tout ce qui tient, puis cède la place aux autres contrôles.
        let tab_scroll = HorizontalScrollView::new(mtm);
        tab_bar.setTranslatesAutoresizingMaskIntoConstraints(false);
        tab_scroll.setDocumentView(Some(&tab_bar));
        let tab_clip = tab_scroll.contentView();
        tab_bar
            .leadingAnchor()
            .constraintEqualToAnchor(&tab_clip.leadingAnchor())
            .setActive(true);
        tab_bar
            .topAnchor()
            .constraintEqualToAnchor(&tab_clip.topAnchor())
            .setActive(true);
        tab_bar
            .bottomAnchor()
            .constraintEqualToAnchor(&tab_clip.bottomAnchor())
            .setActive(true);
        tab_scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        tab_scroll
            .heightAnchor()
            .constraintEqualToConstant(TAB_HEIGHT)
            .setActive(true);
        tab_scroll
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(TAB_MIN_WIDTH)
            .setActive(true);
        // Préférence : montrer tous les onglets s'il reste de la place. Sa priorité
        // reste sous le seuil de « taille idéale » des piles (50) : sinon la rangée
        // refuserait de rétrécir et déborderait du bandeau.
        let fit_tabs = tab_scroll
            .widthAnchor()
            .constraintEqualToAnchor(&tab_bar.widthAnchor());
        fit_tabs.setPriority(40.0);
        fit_tabs.setActive(true);
        tab_scroll.setContentCompressionResistancePriority_forOrientation(
            100.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let add = small_button(mtm, "plus", "Nouveau tableau", &target, sel!(newBoard:));
        let board_menu =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
        board_menu.setControlSize(NSControlSize::Large);
        board_menu.setToolTip(Some(&ns("Gérer le tableau affiché")));
        let tabs_spacer = flexible_space(mtm);
        let tabs_row = hstack(mtm, &[&tab_scroll, &add, &board_menu, &tabs_spacer], 8.0);
        tabs_row.setClippingResistancePriority_forOrientation(
            250.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        // Côte à côte, l'espace restant va au bout de la ligne, après les deux barres.
        let bars_spacer = flexible_space(mtm);

        // Éditeur de tableau, affiché à la place des onglets.
        let editor_title = label(mtm, "Nouveau tableau", 13.0, true, false);
        let editor_name = NSTextField::textFieldWithString(&ns(""), mtm);
        editor_name.setPlaceholderString(Some(&ns("Nom du tableau")));
        editor_name.setIdentifier(Some(&ns(EDITOR_FIELD)));
        editor_name
            .widthAnchor()
            .constraintEqualToConstant(240.0)
            .setActive(true);
        // SAFETY: la cible vit aussi longtemps que le panneau.
        unsafe { editor_name.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
        let editor_color =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        for (name, hex) in PINBOARD_COLORS {
            editor_color.addItemWithTitle(&ns(name));
            if let (Some(item), Some(dot)) = (editor_color.lastItem(), color_dot(hex)) {
                item.setImage(Some(&dot));
            }
        }
        let editor_submit = push_button(mtm, "Créer", &target, sel!(submitEditor:));
        editor_submit.setKeyEquivalent(&ns("\r"));
        let editor_cancel = push_button(mtm, "Annuler", &target, sel!(cancelEditor:));
        let editor_row = hstack(
            mtm,
            &[
                &editor_title,
                &editor_name,
                &editor_color,
                &editor_submit,
                &editor_cancel,
                &flexible_space(mtm),
            ],
            10.0,
        );
        editor_row.setHidden(true);

        // Les deux barres, chacune dans un cadre déplaçable en mode édition.
        let tabs_box = BarBox::new(mtm, Bar::Tabs, &tabs_row);
        let search_box = BarBox::new(mtm, Bar::Search, &top);
        let bars = vstack(mtm, &[], 10.0);

        // Rangée du mode édition : consigne, menu « Disposition », Terminé.
        let edit_hint = label(
            mtm,
            "Faites glisser une barre sur l'autre : sur un bord pour les mettre côte à côte, en haut ou en bas pour les empiler.",
            12.0,
            false,
            true,
        );
        let layout_popup =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        for layout in BarLayout::ALL {
            layout_popup.addItemWithTitle(&ns(layout.label()));
        }
        // SAFETY: `layoutChosen:` est implémenté par la cible.
        unsafe {
            layout_popup.setTarget(Some(&target));
            layout_popup.setAction(Some(sel!(layoutChosen:)));
        }
        let done = push_button(mtm, "Terminé", &target, sel!(toggleEditMode:));
        let edit_icon = NSImageView::new(mtm);
        edit_icon.setImage(symbol("rectangle.3.group", "Disposition").as_deref());
        let edit_row = hstack(
            mtm,
            &[
                &edit_icon,
                &edit_hint,
                &flexible_space(mtm),
                &label(mtm, "Disposition :", 12.0, false, false),
                &layout_popup,
                &done,
            ],
            10.0,
        );
        edit_row.setHidden(true);

        // Tout ce qui n'est pas une carte, sur une plaque que `apply_background` peint.
        let header = vstack(mtm, &[&edit_row, &editor_row, &bars, &empty], 12.0);
        header.setAlignment(NSLayoutAttribute::Width);
        header.setDetachesHiddenViews(true);
        header.setTranslatesAutoresizingMaskIntoConstraints(false);
        let plate = NSBox::new(mtm);
        plate.setBoxType(NSBoxType::Custom);
        plate.setCornerRadius(20.0);
        plate.setBorderColor(&NSColor::separatorColor());
        plate.setContentViewMargins(NSSize::new(0.0, 0.0));
        plate.addSubview(&header);
        for (inner, outer) in [
            (header.topAnchor(), plate.topAnchor()),
            (header.bottomAnchor(), plate.bottomAnchor()),
        ] {
            inner.constraintEqualToAnchor(&outer).setActive(true);
        }
        for (inner, outer) in [
            (header.leadingAnchor(), plate.leadingAnchor()),
            (header.trailingAnchor(), plate.trailingAnchor()),
        ] {
            inner.constraintEqualToAnchor(&outer).setActive(true);
        }
        let content = vstack(mtm, &[&plate, &scroll], 12.0);
        content.setAlignment(NSLayoutAttribute::Width);
        plate
            .widthAnchor()
            .constraintEqualToAnchor(&scroll.widthAnchor())
            .setActive(true);
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(26.0);

        Self {
            mtm,
            panel,
            search,
            kinds,
            apps,
            count,
            search_width,
            search_spacer,
            tabs_spacer,
            bars_spacer,
            tabs_row: tabs_row.clone(),
            search_row: top.clone(),
            strip,
            empty,
            clip,
            _scroll_observer: scroll_observer,
            target,
            cards: RefCell::default(),
            links: RefCell::default(),
            selected: Cell::new(0),
            app_ids: RefCell::default(),
            app_icons: RefCell::default(),
            tab_bar,
            tab_buttons: RefCell::default(),
            selected_tab: Cell::new(0),
            board_menu,
            boards: RefCell::default(),
            editor_row,
            editor_title,
            editor_name,
            editor_color,
            editor_submit,
            tabs_box,
            search_box,
            bars,
            edit_row,
            layout_popup,
            layout: Cell::new(BarLayout::default()),
            editing: Cell::new(false),
            content,
            header,
            plate,
            glass,
            background: Cell::default(),
        }
    }

    // --- Tableaux ---------------------------------------------------------------

    /// Met à jour les onglets ; `select` : tableau à afficher (`None` = Historique).
    pub fn set_pinboards(&self, boards: &[Pinboard], select: Option<i64>) {
        for old in self.tab_buttons.borrow_mut().drain(..) {
            old.removeFromSuperview();
        }
        let mut buttons = Vec::with_capacity(boards.len() + 1);
        let entries =
            std::iter::once((None, "Historique".to_owned(), symbol("clock", "Historique"))).chain(
                boards
                    .iter()
                    .map(|b| (Some(b.id), b.name.clone(), color_dot(&b.color))),
            );
        for (index, (board, title, image)) in entries.enumerate() {
            let button = TabButton::new(self.mtm, board);
            button.setTitle(&ns(&title));
            button.setImage(image.as_deref());
            button.setImagePosition(NSCellImagePosition::ImageLeading);
            button.setButtonType(NSButtonType::PushOnPushOff);
            button.setBezelStyle(NSBezelStyle::Push);
            button.setControlSize(NSControlSize::Large);
            button.setTag(index as isize);
            if board.is_some() {
                button.setToolTip(Some(&ns("Déposez une carte ici pour l'épingler")));
            }
            // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
            unsafe {
                button.setTarget(Some(&self.target));
                button.setAction(Some(sel!(tabClicked:)));
            }
            self.tab_bar.addArrangedSubview(&button);
            buttons.push(button);
        }
        *self.tab_buttons.borrow_mut() = buttons;
        *self.boards.borrow_mut() = boards.to_vec();
        let selected = select
            .and_then(|id| boards.iter().position(|b| b.id == id))
            .map_or(0, |i| i + 1);
        self.select_tab(selected);
    }

    /// Affiche l'onglet `index` (0 = Historique).
    pub fn select_tab(&self, index: usize) {
        let buttons = self.tab_buttons.borrow();
        let index = index.min(buttons.len().saturating_sub(1));
        for (i, button) in buttons.iter().enumerate() {
            button.setState(if i == index {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
        // L'onglet choisi (⌘[ ⌘]) reste visible dans la zone défilante.
        if let Some(button) = buttons.get(index) {
            button.scrollRectToVisible(button.bounds());
        }
        drop(buttons);
        self.selected_tab.set(index);
        self.update_board_menu();
    }

    /// Le tableau affiché, s'il y en a un.
    pub fn current_board(&self) -> Option<Pinboard> {
        let tab = self.selected_tab.get();
        (tab > 0)
            .then(|| self.boards.borrow().get(tab - 1).cloned())
            .flatten()
    }

    pub fn boards(&self) -> Vec<Pinboard> {
        self.boards.borrow().clone()
    }

    /// ⌘[ / ⌘] : onglet précédent / suivant, en boucle.
    pub fn switch_tab(&self, delta: isize) {
        let count = self.tab_buttons.borrow().len().max(1) as isize;
        let next = (self.selected_tab.get() as isize + delta).rem_euclid(count);
        self.select_tab(next as usize);
    }

    /// Le menu ⋯ agit sur le tableau affiché ; inactif sur l'Historique.
    pub fn update_board_menu(&self) {
        let menu = &self.board_menu;
        menu.removeAllItems();
        menu.addItemWithTitle(&ns("⋯"));
        let Some(board) = self.current_board() else {
            menu.setEnabled(false);
            return;
        };
        menu.setEnabled(true);
        let add = |title: &str, action: Sel, tag: isize| {
            menu.addItemWithTitle(&ns(title));
            if let Some(item) = menu.lastItem() {
                item.setTag(tag);
                // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
                unsafe {
                    item.setTarget(Some(&self.target));
                    item.setAction(Some(action));
                }
            }
            menu.lastItem()
        };
        add(
            &format!("Renommer « {} »…", board.name),
            sel!(editBoard:),
            0,
        );
        if let Some(menu_ref) = menu.menu() {
            menu_ref.addItem(&NSMenuItem::separatorItem(self.mtm));
        }
        for (index, (name, hex)) in PINBOARD_COLORS.iter().enumerate() {
            if let Some(item) = add(name, sel!(recolorBoard:), index as isize) {
                if let Some(dot) = color_dot(hex) {
                    item.setImage(Some(&dot));
                }
                if hex.eq_ignore_ascii_case(&board.color) {
                    item.setState(NSControlStateValueOn);
                }
            }
        }
        if let Some(menu_ref) = menu.menu() {
            menu_ref.addItem(&NSMenuItem::separatorItem(self.mtm));
        }
        add(
            &format!("Supprimer « {} »", board.name),
            sel!(deleteBoard:),
            0,
        );
    }

    /// Montre l'éditeur (nouveau tableau ou renommage) à la place des onglets.
    /// `color_index` : `None` pour une carte (un nom seulement, pas de couleur).
    pub fn show_editor(
        &self,
        title: &str,
        placeholder: &str,
        name: &str,
        color_index: Option<usize>,
        submit: &str,
    ) {
        self.editor_title.setStringValue(&ns(title));
        self.editor_name
            .setPlaceholderString(Some(&ns(placeholder)));
        self.editor_name.setStringValue(&ns(name));
        self.editor_color.setHidden(color_index.is_none());
        self.editor_color
            .selectItemAtIndex(color_index.unwrap_or(0) as isize);
        self.editor_submit.setTitle(&ns(submit));
        self.tabs_box.setHidden(true);
        self.editor_row.setHidden(false);
        self.panel.makeFirstResponder(Some(&self.editor_name));
    }

    pub fn hide_editor(&self) {
        self.editor_row.setHidden(true);
        self.tabs_box.setHidden(false);
        self.focus_search();
    }

    pub fn editor_visible(&self) -> bool {
        !self.editor_row.isHidden()
    }

    /// Nom saisi et rang de la couleur choisie.
    pub fn editor_values(&self) -> (String, usize) {
        (
            self.editor_name.stringValue().to_string(),
            self.editor_color.indexOfSelectedItem().max(0) as usize,
        )
    }

    /// Menu des tableaux pour la carte sélectionnée (cochés s'ils la contiennent).
    /// `context` ajoute Copier / Retirer / Supprimer pour le clic droit.
    pub fn pin_menu(&self, pinned_in: &[i64], context: bool) -> Retained<NSMenu> {
        let mtm = self.mtm;
        let menu = NSMenu::new(mtm);
        let add = |title: &str, image: Option<Retained<NSImage>>, action: Sel, tag: isize| {
            let item = NSMenuItem::new(mtm);
            item.setTitle(&ns(title));
            item.setImage(image.as_deref());
            item.setTag(tag);
            // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
            unsafe {
                item.setTarget(Some(&self.target));
                item.setAction(Some(action));
            }
            menu.addItem(&item);
            item
        };
        if context {
            add("Copier", symbol("doc.on.doc", "Copier"), sel!(copyCard:), 0);
            add(
                "Copier en texte brut",
                symbol("textformat", "Texte brut"),
                sel!(copyCardPlain:),
                0,
            );
            let rename = add(
                "Renommer…",
                symbol("pencil", "Renommer"),
                sel!(renameCard:),
                0,
            );
            rename.setKeyEquivalent(&ns("r"));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
            &ns("Épingler dans"),
            mtm,
        ));
        for board in self.boards.borrow().iter() {
            let item = add(
                &board.name,
                color_dot(&board.color),
                sel!(togglePin:),
                board.id as isize,
            );
            if pinned_in.contains(&board.id) {
                item.setState(NSControlStateValueOn);
            }
        }
        add(
            "Nouveau tableau…",
            symbol("plus", "Nouveau tableau"),
            sel!(newBoardAndPin:),
            0,
        );
        if context {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            match self.current_board() {
                Some(board) => {
                    add(
                        &format!("Retirer de « {} »", board.name),
                        symbol("pin.slash", "Retirer"),
                        sel!(removeCard:),
                        0,
                    );
                }
                None => {
                    add(
                        "Supprimer de l'historique",
                        symbol("trash", "Supprimer"),
                        sel!(removeCard:),
                        0,
                    );
                }
            }
        }
        menu
    }

    /// ⌘P : le menu des tableaux, sous la carte sélectionnée.
    pub fn show_pin_menu(&self, pinned_in: &[i64]) {
        let Some(card) = self.cards.borrow().get(self.selected.get()).cloned() else {
            return;
        };
        self.pin_menu(pinned_in, false)
            .popUpMenuPositioningItem_atLocation_inView(
                None,
                NSPoint::new(12.0, 12.0),
                Some(&card),
            );
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    /// Remet les filtres à zéro et met à jour la liste des apps d'origine.
    pub fn reset(&self, source_apps: &[(String, String)]) {
        self.clear_search();
        self.kinds.setSelectedSegment(0);
        self.apps.removeAllItems();
        self.apps.addItemWithTitle(&ns("Toutes les apps"));
        for (bundle_id, name) in source_apps {
            self.apps.addItemWithTitle(&ns(name));
            if let Some(item) = self.apps.lastItem()
                && let Some(icon) = self.app_icon(bundle_id)
            {
                let small = icon.copy();
                small.setSize(NSSize::new(16.0, 16.0));
                item.setImage(Some(&small));
            }
        }
        *self.app_ids.borrow_mut() = source_apps.iter().map(|(id, _)| id.clone()).collect();
        self.apps.selectItemAtIndex(0);
    }

    /// Montre le bandeau en bas de l'écran où se trouve le pointeur.
    pub fn present(&self) {
        let Some(screen) = screen_under_mouse(self.mtm) else {
            return;
        };
        let visible = screen.visibleFrame();
        let frame = NSRect::new(
            NSPoint::new(visible.origin.x + MARGIN, visible.origin.y + MARGIN),
            NSSize::new(visible.size.width - 2.0 * MARGIN, self.height()),
        );
        self.panel.present(frame);
        self.focus_search();
    }

    // --- Disposition des barres -------------------------------------------------

    /// Hauteur du bandeau : plus basse quand les barres sont côte à côte, plus
    /// haute en mode édition (rangée de consignes).
    fn height(&self) -> f64 {
        let mut height = STRIP_HEIGHT;
        if self.layout.get().side_by_side() {
            height -= 50.0;
        }
        if self.editing.get() {
            height += 46.0;
        }
        height
    }

    /// Réajuste la hauteur du bandeau ouvert, en gardant son bas en place.
    fn fit_height(&self) {
        if self.panel.isVisible() {
            let frame = self.panel.frame();
            let resized = NSRect::new(frame.origin, NSSize::new(frame.size.width, self.height()));
            self.panel.setFrame_display(resized, true);
        }
    }

    /// Installe le fond du bandeau. Le verre dépoli suffit à détacher les barres ;
    /// sinon elles reçoivent une plaque aussi opaque que les cartes, pour rester
    /// lisibles sur n'importe quel écran.
    pub fn apply_background(&self, background: PanelBackground) {
        self.background.set(background);
        let insets = |vertical: f64, horizontal: f64| NSEdgeInsets {
            top: vertical,
            left: horizontal,
            bottom: vertical,
            right: horizontal,
        };
        // Marges du bandeau et de la plaque : leur somme verticale reste à MARGIN,
        // donc la hauteur ne change pas d'un fond à l'autre.
        let (outer, inner) = match background {
            PanelBackground::Frosted => (insets(MARGIN, MARGIN + 4.0), insets(0.0, 0.0)),
            PanelBackground::Clear => (insets(8.0, MARGIN), insets(8.0, 12.0)),
            PanelBackground::None => (insets(6.0, 0.0), insets(10.0, MARGIN)),
        };
        self.content.setEdgeInsets(outer);
        self.header.setEdgeInsets(inner);
        if background == PanelBackground::Frosted {
            self.plate.setFillColor(&NSColor::clearColor());
            self.plate.setBorderWidth(0.0);
        } else {
            self.plate.setFillColor(&self.card_fill());
            self.plate.setBorderWidth(1.0);
        }

        // Une vue n'a qu'un parent : retirer le contenu du verre avant de le replacer.
        let floating = background == PanelBackground::None;
        self.glass.setContentView(None);
        if floating {
            self.panel.setContentView(Some(&self.content));
        } else {
            self.panel.setContentView(Some(&self.glass));
            self.glass
                .setStyle(if background == PanelBackground::Clear {
                    NSGlassEffectViewStyle::Clear
                } else {
                    NSGlassEffectViewStyle::Regular
                });
            self.glass.setContentView(Some(&self.content));
        }
        // L'ombre d'une fenêtre sans fond suit ses cartes et resterait en place
        // pendant le défilement.
        self.panel.setHasShadow(!floating);
        for (index, card) in self.cards.borrow().iter().enumerate() {
            card.setFillColor(&self.card_fill());
            self.set_border(card, index == self.selected.get());
        }
    }

    fn card_fill(&self) -> Retained<NSColor> {
        toolbox_kit::color::translucent_window_background(self.background.get().card_opacity())
    }

    /// Contour d'une carte : accentué si choisie ; sans fond, un filet la détache de l'écran.
    fn set_border(&self, card: &CardView, selected: bool) {
        if selected {
            card.setBorderWidth(3.0);
            card.setBorderColor(&toolbox_kit::accent::color());
        } else if self.background.get() == PanelBackground::None {
            card.setBorderWidth(1.0);
            card.setBorderColor(&NSColor::separatorColor());
        } else {
            card.setBorderWidth(0.0);
        }
    }

    /// Place les deux barres selon `layout`.
    pub fn apply_layout(&self, layout: BarLayout) {
        self.tabs_box.removeFromSuperview();
        self.search_box.removeFromSuperview();
        let side = layout.side_by_side();
        self.set_compact(side);
        self.bars.setOrientation(if side {
            NSUserInterfaceLayoutOrientation::Horizontal
        } else {
            NSUserInterfaceLayoutOrientation::Vertical
        });
        self.bars.setAlignment(if side {
            NSLayoutAttribute::CenterY
        } else {
            NSLayoutAttribute::Width
        });
        let (first, second) = match layout.first() {
            Bar::Tabs => (&self.tabs_box, &self.search_box),
            Bar::Search => (&self.search_box, &self.tabs_box),
        };
        self.bars_spacer.removeFromSuperview();
        self.bars.addArrangedSubview(first);
        self.bars.addArrangedSubview(second);
        if side {
            self.bars.addArrangedSubview(&self.bars_spacer);
        }
        self.layout.set(layout);
        if let Some(index) = BarLayout::ALL.iter().position(|l| *l == layout) {
            self.layout_popup.selectItemAtIndex(index as isize);
        }
        self.fit_height();
    }

    /// Barre de recherche compacte pour partager la ligne avec les onglets :
    /// filtres en icônes (libellé en info-bulle), champ plus étroit, sans compteur.
    fn set_compact(&self, compact: bool) {
        for (index, (title, _)) in KIND_FILTERS.iter().enumerate() {
            let segment = index as isize;
            if compact {
                self.kinds.setLabel_forSegment(&ns(""), segment);
                self.kinds
                    .setImage_forSegment(symbol(KIND_SYMBOLS[index], title).as_deref(), segment);
                self.kinds.setToolTip_forSegment(Some(&ns(title)), segment);
            } else {
                self.kinds.setImage_forSegment(None, segment);
                self.kinds.setLabel_forSegment(&ns(title), segment);
                self.kinds.setToolTip_forSegment(None, segment);
            }
            // Largeur automatique selon le contenu.
            self.kinds.setWidth_forSegment(0.0, segment);
        }
        self.search_width.setConstant(if compact {
            SEARCH_WIDTH_COMPACT
        } else {
            SEARCH_WIDTH
        });
        self.count.setHidden(compact);
        self.search_spacer.setHidden(compact);
        self.tabs_spacer.setHidden(compact);
        // Côte à côte, chaque rangée épouse son contenu (le cadre suit) ;
        // empilées, elles s'étirent sur toute la largeur.
        let hugging = if compact { 750.0 } else { 250.0 };
        let horizontal_axis = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
        self.tabs_row
            .setHuggingPriority_forOrientation(hugging, horizontal_axis);
        self.search_row
            .setHuggingPriority_forOrientation(hugging, horizontal_axis);
        // Les onglets cèdent la place à la recherche s'il y a beaucoup de tableaux.
        let horizontal = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
        self.tabs_box
            .setContentCompressionResistancePriority_forOrientation(
                if compact { 200.0 } else { 750.0 },
                horizontal,
            );
        self.search_box
            .setContentCompressionResistancePriority_forOrientation(760.0, horizontal);
    }

    /// Entre ou sort du mode édition de la disposition.
    pub fn set_edit_mode(&self, editing: bool) {
        self.editing.set(editing);
        self.tabs_box.set_editing(editing);
        self.search_box.set_editing(editing);
        self.edit_row.setHidden(!editing);
        self.fit_height();
        if !editing {
            self.focus_search();
        }
    }

    pub fn layout(&self) -> BarLayout {
        self.layout.get()
    }

    pub fn editing(&self) -> bool {
        self.editing.get()
    }

    /// Cadres des deux barres dans la fenêtre (diagnostic de mise en page).
    pub fn bar_frames(&self) -> String {
        self.panel.layoutIfNeeded();
        let frame = |b: &BarBox| {
            let f = b.convertRect_toView(b.bounds(), None);
            format!(
                "x={:.0} y={:.0} l={:.0} h={:.0}",
                f.origin.x, f.origin.y, f.size.width, f.size.height
            )
        };
        format!(
            "onglets [{}] recherche [{}]",
            frame(&self.tabs_box),
            frame(&self.search_box)
        )
    }

    pub fn dismiss(&self) {
        self.panel.dismiss();
    }

    /// Masque le bandeau des partages d'écran (réglage `hideFromScreenSharing`).
    pub fn set_hidden_from_screen_sharing(&self, hidden: bool) {
        self.panel.set_hidden_from_screen_sharing(hidden);
    }

    /// Le bandeau devient le contrôleur de l'aperçu Quick Look.
    pub fn set_preview_source(&self, source: &toolbox_kit::quick_look::PreviewSource) {
        self.panel.set_preview_source(source);
    }

    /// Niveau de fenêtre du bandeau (l'aperçu se place juste au-dessus).
    pub fn window_level(&self) -> isize {
        self.panel.level()
    }

    pub fn focus_search(&self) {
        self.panel.makeFirstResponder(Some(&self.search));
    }

    pub fn search_text(&self) -> String {
        self.search.stringValue().to_string()
    }

    pub fn clear_search(&self) {
        self.search.setStringValue(&ns(""));
    }

    /// Les critères saisis : texte, type, app d'origine.
    pub fn query(&self) -> Query {
        let kind = KIND_FILTERS
            .get(self.kinds.selectedSegment().max(0) as usize)
            .and_then(|(_, k)| *k);
        let app_index = self.apps.indexOfSelectedItem();
        let source_bundle_id = (app_index > 0)
            .then(|| self.app_ids.borrow().get(app_index as usize - 1).cloned())
            .flatten();
        Query {
            text: self.search_text(),
            kind,
            source_bundle_id,
            pinboard: self.current_board().map(|b| b.id),
        }
    }

    /// Remplace les cartes et sélectionne la première.
    pub fn set_cards(&self, cards: &[CardData], total: i64, now: i64) {
        for old in self.cards.borrow_mut().drain(..) {
            old.removeFromSuperview();
        }
        self.links.borrow_mut().clear();
        self.append_cards(cards, now);

        let plural = if total > 1 { "s" } else { "" };
        self.count
            .setStringValue(&ns(&format!("{total} élément{plural}")));
        let query = self.query();
        let empty = cards.is_empty();
        self.empty.setHidden(!empty);
        if empty {
            let message = if total == 0 {
                "L'historique est vide : copiez quelque chose, il apparaîtra ici.".to_owned()
            } else if query.text.is_empty() {
                "Aucun élément pour ce filtre.".to_owned()
            } else {
                format!("Aucun résultat pour « {} ».", query.text)
            };
            self.empty.setStringValue(&ns(&message));
        }
        self.selected.set(0);
        self.set_highlight(0, true);
        if let Some(first) = self.cards.borrow().first() {
            first.scrollRectToVisible(first.bounds());
        }
    }

    /// Ajoute des cartes à la suite (chargement progressif), sans toucher aux autres.
    pub fn append_cards(&self, cards: &[CardData], now: i64) {
        let start = self.cards.borrow().len();
        let mut built = Vec::with_capacity(cards.len());
        for (offset, data) in cards.iter().enumerate() {
            let card = self.card(start + offset, data, now);
            if data.summary.kind == Kind::Link {
                self.links.borrow_mut().insert(start + offset, data.clone());
            }
            self.strip.addArrangedSubview(&card);
            built.push(card);
        }
        self.cards.borrow_mut().extend(built);
    }

    /// Rangs des cartes visibles, même en partie.
    pub fn visible_cards(&self) -> std::ops::Range<usize> {
        let visible = self.clip.bounds();
        let step = CARD + CARD_GAP;
        let first = (visible.origin.x / step).floor().max(0.0) as usize;
        let last = ((visible.origin.x + visible.size.width) / step)
            .ceil()
            .max(0.0) as usize;
        let count = self.cards.borrow().len();
        first.min(count)..last.min(count)
    }

    /// L'aperçu d'un lien est arrivé : remplace sa carte sur place.
    pub fn set_link_preview(&self, index: usize, link: LinkPreview) {
        let Some(data) = self.links.borrow_mut().get_mut(&index).map(|data| {
            data.link = Some(link);
            data.clone()
        }) else {
            return;
        };
        let card = self.card(index, &data, app::now());
        let Some(slot) = self.cards.borrow().get(index).cloned() else {
            return;
        };
        self.strip
            .insertArrangedSubview_atIndex(&card, index as isize);
        slot.removeFromSuperview();
        self.cards.borrow_mut()[index] = card;
        self.set_highlight(index, index == self.selected.get());
    }

    /// Vrai quand le défilement approche de la dernière carte chargée.
    pub fn scrolled_near_end(&self) -> bool {
        let visible = self.clip.bounds();
        let content = self.strip.frame().size.width;
        visible.origin.x + visible.size.width >= content - 3.0 * CARD
    }

    pub fn selected(&self) -> usize {
        self.selected.get()
    }

    pub fn select(&self, index: usize) {
        let previous = self.selected.get();
        let Some(card) = self.cards.borrow().get(index).cloned() else {
            return;
        };
        self.set_highlight(previous, false);
        self.selected.set(index);
        self.set_highlight(index, true);
        card.scrollRectToVisible(card.bounds());
        // L'aperçu ouvert suit la sélection (après coup : l'app peut être occupée).
        if previous != index && toolbox_kit::quick_look::is_visible(self.mtm) {
            system::on_main_thread(|| app::with(app::App::refresh_preview));
        }
    }

    /// Avance ou recule d'une carte ; demande la suite quand on approche de la fin.
    pub fn move_selection(&self, delta: isize) {
        let len = self.cards.borrow().len();
        if len == 0 {
            return;
        }
        let next = (self.selected.get() as isize + delta).clamp(0, len as isize - 1) as usize;
        self.select(next);
        if next + 6 >= len {
            app::with(|a| a.panel_action(PanelAction::LoadMore));
        }
    }

    fn set_highlight(&self, index: usize, on: bool) {
        if let Some(card) = self.cards.borrow().get(index) {
            self.set_border(card, on);
        }
    }

    fn app_icon(&self, bundle_id: &str) -> Option<Retained<NSImage>> {
        if let Some(icon) = self.app_icons.borrow().get(bundle_id) {
            return Some(icon.clone());
        }
        let workspace = NSWorkspace::sharedWorkspace();
        let url = workspace.URLForApplicationWithBundleIdentifier(&ns(bundle_id))?;
        let path = url.path()?;
        let icon = workspace.iconForFile(&path);
        self.app_icons
            .borrow_mut()
            .insert(bundle_id.to_owned(), icon.clone());
        Some(icon)
    }

    /// Une carte : app d'origine et date en haut, aperçu au centre, type et raccourci en bas.
    fn card(&self, index: usize, data: &CardData, now: i64) -> Retained<CardView> {
        let mtm = self.mtm;
        let item = &data.summary;
        let inner = CARD - 24.0;

        let icon_view = NSImageView::new(mtm);
        if let Some(icon) = item
            .source_bundle_id
            .as_deref()
            .and_then(|id| self.app_icon(id))
        {
            icon_view.setImage(Some(&icon));
        }
        fixed_size(&icon_view, 16.0, 16.0);
        let source = item.source_name.as_deref().unwrap_or("App inconnue");
        // Une carte renommée montre son nom à la place de l'app (l'icône reste).
        let heading = item.title.as_deref().unwrap_or(source);
        let header = hstack(
            mtm,
            &[
                &icon_view,
                &label(mtm, heading, 12.0, true, false),
                &flexible_space(mtm),
                &label(mtm, &ago(item.last_copied_at, now), 11.0, false, true),
            ],
            6.0,
        );
        header
            .widthAnchor()
            .constraintEqualToConstant(inner)
            .setActive(true);

        let body = self.body(data, inner);
        fixed_size(&body, inner, 138.0);

        // Avec le titre de la page, le domaine passe en bas : on voit toujours où
        // mène le lien.
        let kind_label = match page_title(data) {
            Some(_) => link_domain(&item.preview).unwrap_or(item.kind.label()),
            None => item.kind.label(),
        };
        let kind_icon = NSImageView::new(mtm);
        if let Some(image) = symbol(kind_symbol(item.kind), item.kind.label()) {
            kind_icon.setImage(Some(&image));
        }
        kind_icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        fixed_size(&kind_icon, 14.0, 14.0);
        let shortcut = if index < 9 {
            format!("⌘{}", index + 1)
        } else {
            String::new()
        };
        let footer = hstack(
            mtm,
            &[
                &kind_icon,
                &label(mtm, kind_label, 11.0, false, true),
                &flexible_space(mtm),
                &label(mtm, &shortcut, 11.0, true, true),
            ],
            5.0,
        );
        footer
            .widthAnchor()
            .constraintEqualToConstant(inner)
            .setActive(true);

        let column = vstack(mtm, &[&header, &body, &footer], 8.0);
        column.setTranslatesAutoresizingMaskIntoConstraints(false);

        let card = CardView::new(mtm, index);
        card.setBoxType(NSBoxType::Custom);
        card.setCornerRadius(16.0);
        self.set_border(&card, false);
        // Couleur adaptative : suit le passage du mode sombre au mode clair.
        card.setFillColor(&self.card_fill());
        card.setContentViewMargins(NSSize::new(0.0, 0.0));
        fixed_size(&card, CARD, CARD);
        if let Some(content) = card.contentView() {
            content.addSubview(&column);
            column
                .centerXAnchor()
                .constraintEqualToAnchor(&content.centerXAnchor())
                .setActive(true);
            column
                .centerYAnchor()
                .constraintEqualToAnchor(&content.centerYAnchor())
                .setActive(true);
        }

        // VoiceOver : type, app d'origine, début du contenu.
        let start: String = item.preview.chars().take(80).collect();
        let named = item
            .title
            .as_deref()
            .map_or(String::new(), |t| format!("{t}, "));
        let page = page_title(data).map_or(String::new(), |t| format!("{t}, "));
        card.setAccessibilityLabel(Some(&ns(&format!(
            "{named}{}, {source}, {page}{start}",
            item.kind.label()
        ))));
        card.setIdentifier(Some(&ns(&index.to_string())));
        for (clicks, action) in [(1, sel!(cardClicked:)), (2, sel!(cardDoubleClicked:))] {
            // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
            let recognizer = unsafe {
                NSClickGestureRecognizer::initWithTarget_action(
                    NSClickGestureRecognizer::alloc(mtm),
                    Some(&self.target),
                    Some(action),
                )
            };
            recognizer.setNumberOfClicksRequired(clicks);
            card.addGestureRecognizer(&recognizer);
        }
        card
    }

    /// L'aperçu selon le type.
    fn body(&self, data: &CardData, width: f64) -> Retained<NSView> {
        let mtm = self.mtm;
        let item = &data.summary;
        let wrapping = |text: &str, size: f64, lines: isize| {
            let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
            field.setFont(Some(&NSFont::systemFontOfSize(size)));
            field.setMaximumNumberOfLines(lines);
            // `ByTruncatingTail` couperait dès la première ligne : passer à la ligne,
            // et ne mettre « … » qu'à la dernière.
            field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            if let Some(cell) = field.cell() {
                cell.setTruncatesLastVisibleLine(true);
            }
            field.setPreferredMaxLayoutWidth(width);
            field
        };
        match item.kind {
            Kind::Image => {
                let image_view = NSImageView::new(mtm);
                image_view.setImageScaling(NSImageScaling::ScaleProportionallyDown);
                let image = data
                    .thumbnail
                    .as_deref()
                    .and_then(|png| {
                        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
                    })
                    .or_else(|| symbol("photo", "Image"));
                image_view.setImage(image.as_deref());
                Retained::into_super(Retained::into_super(image_view))
            }
            Kind::Color => {
                let swatch = NSBox::new(mtm);
                swatch.setBoxType(NSBoxType::Custom);
                swatch.setCornerRadius(12.0);
                swatch.setBorderWidth(1.0);
                swatch.setBorderColor(&NSColor::separatorColor());
                let (fill, code) = match hex_rgb(&item.preview) {
                    Some((r, g, b)) => (
                        NSColor::colorWithSRGBRed_green_blue_alpha(
                            f64::from(r) / 255.0,
                            f64::from(g) / 255.0,
                            f64::from(b) / 255.0,
                            1.0,
                        ),
                        item.preview.trim().to_uppercase(),
                    ),
                    None => (toolbox_kit::accent::color(), "Couleur".to_owned()),
                };
                swatch.setFillColor(&fill);
                fixed_size(&swatch, width, 92.0);
                let code_label = label(mtm, &code, 15.0, false, false);
                // SAFETY: constante de graisse fournie par AppKit.
                code_label.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                    15.0,
                    unsafe { NSFontWeightMedium },
                )));
                Retained::into_super(vstack(mtm, &[&swatch, &code_label], 10.0))
            }
            Kind::Link if page_title(data).is_some() => {
                let title = page_title(data).unwrap_or_default();
                let link = data.link.as_ref();
                let image = link.and_then(|l| l.image.as_deref()).and_then(|png| {
                    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
                });
                let has_picture = image.is_some() && link.is_some_and(|l| !l.is_icon);
                let image_view = NSImageView::new(mtm);
                image_view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                image_view.setImage(image.or_else(|| symbol("globe", "Page web")).as_deref());
                let heading = wrapping(title, 12.0, if has_picture { 2 } else { 3 });
                // SAFETY: constante de graisse fournie par AppKit.
                heading.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe {
                    NSFontWeightSemibold
                })));
                if has_picture {
                    let size = crate::thumbnail::LINK_IMAGE;
                    fixed_size(&image_view, size.width, size.height);
                    Retained::into_super(vstack(mtm, &[&image_view, &heading], 7.0))
                } else {
                    fixed_size(&image_view, 32.0, 32.0);
                    let url = wrapping(&item.preview, 11.0, 2);
                    url.setTextColor(Some(&NSColor::linkColor()));
                    Retained::into_super(vstack(mtm, &[&image_view, &heading, &url], 7.0))
                }
            }
            Kind::Link => {
                let domain = link_domain(&item.preview).unwrap_or("Lien");
                let link_icon = NSImageView::new(mtm);
                if let Some(image) = symbol("link", "Lien") {
                    link_icon.setImage(Some(&image));
                }
                fixed_size(&link_icon, 18.0, 18.0);
                let title = hstack(
                    mtm,
                    &[&link_icon, &label(mtm, domain, 16.0, true, false)],
                    6.0,
                );
                let url = wrapping(&item.preview, 12.0, 4);
                url.setTextColor(Some(&NSColor::linkColor()));
                Retained::into_super(vstack(mtm, &[&title, &url], 8.0))
            }
            Kind::File => {
                let icon = NSImageView::new(mtm);
                let image = data
                    .file_path
                    .as_deref()
                    .map(|p| NSWorkspace::sharedWorkspace().iconForFile(&ns(p)))
                    .or_else(|| symbol("doc", "Fichier"));
                icon.setImage(image.as_deref());
                fixed_size(&icon, 72.0, 72.0);
                let name = data
                    .file_path
                    .as_deref()
                    .map(file_name)
                    .unwrap_or(&item.preview);
                let title = wrapping(name, 13.0, 3);
                let column = vstack(mtm, &[&icon, &title], 8.0);
                column.setAlignment(NSLayoutAttribute::CenterX);
                Retained::into_super(column)
            }
            Kind::Text | Kind::RichText => {
                let text: String = item.preview.chars().take(400).collect();
                let field = wrapping(&text, 13.0, 7);
                if item.kind == Kind::RichText {
                    // SAFETY: constante de graisse fournie par AppKit.
                    field.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe {
                        NSFontWeightMedium
                    })));
                }
                let column = vstack(mtm, &[&field], 0.0);
                Retained::into_super(column)
            }
        }
    }
}
