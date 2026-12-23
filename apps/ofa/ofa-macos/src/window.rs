//! Fenêtre One For All (spec : « Fenêtre One For All », J6) : une carte par
//! outil, en grille ou en liste, avec son état et ses mises à jour.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType,
    NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSEventModifierFlags, NSFont, NSFontWeightMedium, NSFontWeightSemibold,
    NSImage, NSImageScaling, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSMenu,
    NSMenuItem, NSPopUpButton, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView,
    NSSearchField, NSSearchToolbarItem, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView,
    NSStackViewDistribution, NSTextField, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode,
    NSToolbarItem, NSToolbarItemStyle, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
    NSWindowDelegate, NSWindowStyleMask, NSWindowToolbarStyle, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSNotification,
    NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSUserDefaults,
};
use ofa_core::github::Origin;
use ofa_core::state::ToolState;
use ofa_core::update::{self, Card, Section, Sort};
use ofa_core::{CATALOG, FULL_NAME};
use toolbox_kit::{accent, main_menu};

use crate::app;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn as_view<T: AsRef<NSView>>(view: &T) -> Retained<NSView> {
    use objc2::Message;
    view.as_ref().retain()
}

// --- Réglages de la fenêtre ---------------------------------------------------------

const SORT_KEY: &str = "windowSort";
const LAYOUT_KEY: &str = "windowLayout";

/// Disposition (réglage `windowLayout`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Grid,
    List,
}

impl Layout {
    fn code(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::List => "list",
        }
    }
}

fn pref(key: &str) -> String {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&ns(key))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn set_pref(key: &str, value: &str) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&ns(value)), &ns(key)) };
}

pub fn sort() -> Sort {
    Sort::from_code(&pref(SORT_KEY))
}

pub fn layout() -> Layout {
    if pref(LAYOUT_KEY) == Layout::List.code() {
        Layout::List
    } else {
        Layout::Grid
    }
}

// --- Barre d'outils -----------------------------------------------------------------

const ITEM_UPDATE_ALL: &str = "ofa.updateAll";
const ITEM_SORT: &str = "ofa.sort";
const ITEM_LAYOUT: &str = "ofa.layout";
const ITEM_REFRESH: &str = "ofa.refresh";
const ITEM_SEARCH: &str = "ofa.search";

fn default_items() -> Vec<&'static str> {
    vec![
        ITEM_UPDATE_ALL,
        "NSToolbarFlexibleSpaceItem",
        ITEM_SORT,
        ITEM_LAYOUT,
        ITEM_REFRESH,
        ITEM_SEARCH,
    ]
}

fn identifiers(ids: &[&str]) -> Retained<NSArray<NSString>> {
    let strings: Vec<Retained<NSString>> = ids.iter().map(|id| ns(id)).collect();
    NSArray::from_retained_slice(&strings)
}

// Une vue retournée (origine en haut) : le contenu se lit de haut en bas.
define_class!(
    // SAFETY: NSView sans état ni `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "OFAFlippedView"]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OFAWindowTarget"]
    struct WindowTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for WindowTarget {}

    // SAFETY: signatures conformes à NSToolbarDelegate.
    unsafe impl NSToolbarDelegate for WindowTarget {
        #[unsafe(method(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        // Retour d'objet : pointeur « autoreleased » (objc2 n'encode pas Retained ici).
        fn toolbar_item(&self, _toolbar: &NSToolbar, id: &NSString, live: bool) -> *mut NSToolbarItem {
            make_item(MainThreadMarker::from(self), self, &id.to_string(), live)
                .map_or(std::ptr::null_mut(), Retained::autorelease_return)
        }

        #[unsafe(method(toolbarDefaultItemIdentifiers:))]
        fn toolbar_default(&self, _toolbar: &NSToolbar) -> *mut NSArray<NSString> {
            Retained::autorelease_return(identifiers(&default_items()))
        }

        #[unsafe(method(toolbarAllowedItemIdentifiers:))]
        fn toolbar_allowed(&self, _toolbar: &NSToolbar) -> *mut NSArray<NSString> {
            Retained::autorelease_return(identifiers(&default_items()))
        }
    }

    // SAFETY: signatures conformes à NSWindowDelegate.
    unsafe impl NSWindowDelegate for WindowTarget {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            leave_window_mode(MainThreadMarker::from(self));
            app::with(app::App::window_closed);
        }

        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, _notification: &NSNotification) {
            relayout_if_needed();
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            app::with(|a| a.refresh_sources(false));
        }
    }

    impl WindowTarget {
        /// Ouvrir / Mettre à jour / Installer, selon la carte.
        #[unsafe(method(primaryAction:))]
        fn primary_action(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.card_primary_action(index));
        }

        #[unsafe(method(toolSettings:))]
        fn tool_settings(&self, sender: &AnyObject) {
            let index = tag_of(sender);
            app::with(|a| a.open_tool_settings(index));
        }

        #[unsafe(method(openGitHub:))]
        fn open_github(&self, sender: &AnyObject) {
            let index = tag_of(sender);
            if let Some(tool) = CATALOG.get(index) {
                toolbox_kit::system::open_url(&tool.source_url());
            }
        }

        #[unsafe(method(launchTool:))]
        fn launch_tool(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.launch_tool(index));
        }

        #[unsafe(method(quitTool:))]
        fn quit_tool(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.quit_tool(index));
        }

        #[unsafe(method(revealTool:))]
        fn reveal_tool(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            if let Some(url) = CATALOG.get(index).and_then(|t| {
                crate::tools::app_url(t.bundle_id)
            }) {
                NSWorkspace::sharedWorkspace()
                    .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
        }

        #[unsafe(method(toggleToolIcon:))]
        fn toggle_tool_icon(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.toggle_tool_icon(index));
        }

        #[unsafe(method(copyInstallCommand:))]
        fn copy_install_command(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.copy_build_command(index));
        }

        #[unsafe(method(cancelBuild:))]
        fn cancel_build(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.cancel_build(index));
        }

        #[unsafe(method(retryBuild:))]
        fn retry_build(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.retry_build(index));
        }

        #[unsafe(method(showLog:))]
        fn show_log(&self, sender: &AnyObject) {
            let index = tag_of(sender);
            app::with(|a| a.show_build_log(index));
        }

        #[unsafe(method(updateAll:))]
        fn update_all(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::update_all);
        }

        #[unsafe(method(updateSelf:))]
        fn update_self(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::update_self);
        }

        #[unsafe(method(refreshNow:))]
        fn refresh_now(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::check_now);
        }

        #[unsafe(method(sortChanged:))]
        fn sort_changed(&self, sender: &AnyObject) {
            let index = if let Some(popup) = sender.downcast_ref::<NSPopUpButton>() {
                popup.indexOfSelectedItem()
            } else {
                tag_of(sender) as isize
            };
            if let Some(sort) = Sort::ALL.get(index.max(0) as usize) {
                set_pref(SORT_KEY, sort.code());
                app::with(app::App::window_changed);
            }
        }

        #[unsafe(method(layoutChanged:))]
        fn layout_changed(&self, sender: &AnyObject) {
            let index = if let Some(control) = sender.downcast_ref::<NSSegmentedControl>() {
                control.selectedSegment()
            } else {
                tag_of(sender) as isize
            };
            let chosen = if index == 1 { Layout::List } else { Layout::Grid };
            set_pref(LAYOUT_KEY, chosen.code());
            app::with(app::App::window_changed);
        }

        #[unsafe(method(searchChanged:))]
        fn search_changed(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::window_changed);
        }

        #[unsafe(method(focusSearch:))]
        fn focus_search(&self, _sender: Option<&AnyObject>) {
            UI.with(|ui| {
                if let Some(ui) = ui.borrow().as_ref() {
                    ui.window.makeFirstResponder(Some(&ui.search));
                }
            });
        }
    }
);

fn tag_of(sender: &AnyObject) -> usize {
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        item.tag().max(0) as usize
    } else if let Some(control) = sender.downcast_ref::<objc2_app_kit::NSControl>() {
        control.tag().max(0) as usize
    } else {
        0
    }
}

impl WindowTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

fn symbol(name: &str, label: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), Some(&ns(label)))
}

/// Fabrique un élément de la barre d'outils (`live` : le vrai contrôle).
fn make_item(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    id: &str,
    live: bool,
) -> Option<Retained<NSToolbarItem>> {
    if id == ITEM_SEARCH {
        let item =
            NSSearchToolbarItem::initWithItemIdentifier(NSSearchToolbarItem::alloc(mtm), &ns(id));
        item.setLabel(&ns("Rechercher"));
        item.setPaletteLabel(&ns("Rechercher"));
        if live {
            UI.with(|ui| {
                if let Some(ui) = ui.borrow().as_ref() {
                    item.setSearchField(&ui.search);
                }
            });
        }
        return Some(Retained::into_super(item));
    }
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(id));
    let view = |pick: fn(&Ui) -> Retained<NSView>| {
        UI.with(|ui| ui.borrow().as_ref().map(pick))
            .filter(|_| live)
    };
    match id {
        ITEM_UPDATE_ALL => {
            item.setLabel(&ns("Tout mettre à jour"));
            item.setPaletteLabel(&ns("Tout mettre à jour"));
            item.setTitle(&ns("Tout mettre à jour"));
            item.setBordered(true);
            // L'action principale de la fenêtre, mise en valeur (HIG, Toolbars).
            item.setStyle(NSToolbarItemStyle::Prominent);
            item.setToolTip(Some(&ns("Mettre à jour tous les outils qui en ont besoin")));
            // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(sel!(updateAll:)));
            }
            item.setHidden(live && update_count() == 0);
        }
        ITEM_SORT => {
            item.setLabel(&ns("Tri"));
            item.setPaletteLabel(&ns("Tri"));
            if let Some(view) = view(|ui| as_view(&ui.sort)) {
                item.setView(Some(&view));
            }
        }
        ITEM_LAYOUT => {
            item.setLabel(&ns("Présentation"));
            item.setPaletteLabel(&ns("Présentation"));
            if let Some(view) = view(|ui| as_view(&ui.layout)) {
                item.setView(Some(&view));
            }
        }
        ITEM_REFRESH => {
            item.setLabel(&ns("Vérifier"));
            item.setPaletteLabel(&ns("Vérifier"));
            item.setImage(symbol("arrow.clockwise", "Vérifier").as_deref());
            item.setBordered(true);
            item.setToolTip(Some(&ns("Vérifier les mises à jour (⌘R)")));
            // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(sel!(refreshNow:)));
            }
        }
        _ => return None,
    }
    Some(item)
}

// --- État de la fenêtre -------------------------------------------------------------

struct Ui {
    window: Retained<NSWindow>,
    _target: Retained<WindowTarget>,
    stack: Retained<NSStackView>,
    search: Retained<NSSearchField>,
    sort: Retained<NSPopUpButton>,
    layout: Retained<NSSegmentedControl>,
    /// Colonnes de la grille affichée (on refait la grille si elles changent).
    columns: Cell<usize>,
    /// Ce que montre la fenêtre, pour la refaire à l'identique (redimensionnement).
    shown: RefCell<(Vec<Card>, Option<Card>, Option<String>)>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<WindowTarget>>> = const { RefCell::new(None) };
}

fn target(mtm: MainThreadMarker) -> Retained<WindowTarget> {
    TARGET.with(|t| {
        t.borrow_mut()
            .get_or_insert_with(|| WindowTarget::new(mtm))
            .clone()
    })
}

pub fn is_open() -> bool {
    UI.with(|ui| ui.borrow().as_ref().is_some_and(|ui| ui.window.isVisible()))
}

fn update_count() -> usize {
    UI.with(|ui| {
        ui.borrow()
            .as_ref()
            .map(|ui| update::updatable_count(&ui.shown.borrow().0))
            .unwrap_or_default()
    })
}

const MARGIN: f64 = 24.0;
const GAP: f64 = 16.0;
const MIN_CARD_WIDTH: f64 = 300.0;

/// Ouvre la fenêtre (ou la ramène devant).
pub fn open(mtm: MainThreadMarker, cards: &[Card], self_card: Option<&Card>, notice: Option<&str>) {
    let exists = UI.with(|ui| ui.borrow().is_some());
    if !exists {
        build(mtm);
    }
    enter_window_mode(mtm);
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            let app = NSApplication::sharedApplication(mtm);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            ui.window.makeKeyAndOrderFront(None);
        }
    });
    show(mtm, cards, self_card, notice);
}

fn build(mtm: MainThreadMarker) {
    let target = target(mtm);
    // SAFETY: initialiseur désigné de NSWindow.
    let window: Retained<NSWindow> = unsafe {
        msg_send![
            NSWindow::alloc(mtm),
            initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(1040.0, 720.0)),
            styleMask: NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: on garde la référence ; AppKit ne doit pas la libérer à la fermeture.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns(FULL_NAME));
    window.setContentMinSize(NSSize::new(420.0, 360.0));
    window.setCollectionBehavior(objc2_app_kit::NSWindowCollectionBehavior::MoveToActiveSpace);

    // Contenu : une pile verticale dans une vue défilante.
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(GAP);
    stack.setEdgeInsets(NSEdgeInsets {
        top: MARGIN,
        left: MARGIN,
        bottom: MARGIN,
        right: MARGIN,
    });
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    let document: Retained<FlippedView> = {
        let this = FlippedView::alloc(mtm).set_ivars(());
        // SAFETY: initialiseur désigné de NSView.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    };
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(&stack);
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(true);
    scroll.setBackgroundColor(&NSColor::windowBackgroundColor());
    scroll.setDocumentView(Some(&document));
    let clip = scroll.contentView();
    for constraint in [
        stack
            .topAnchor()
            .constraintEqualToAnchor(&document.topAnchor()),
        stack
            .leadingAnchor()
            .constraintEqualToAnchor(&document.leadingAnchor()),
        stack
            .trailingAnchor()
            .constraintEqualToAnchor(&document.trailingAnchor()),
        stack
            .bottomAnchor()
            .constraintEqualToAnchor(&document.bottomAnchor()),
        document
            .topAnchor()
            .constraintEqualToAnchor(&clip.topAnchor()),
        document
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor()),
        document
            .widthAnchor()
            .constraintEqualToAnchor(&clip.widthAnchor()),
    ] {
        constraint.setActive(true);
    }
    window.setContentView(Some(&scroll));

    // Contrôles de la barre d'outils.
    let search = NSSearchField::new(mtm);
    search.setPlaceholderString(Some(&ns("Rechercher un outil")));
    search.setSendsSearchStringImmediately(true);
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        search.setTarget(Some(&target));
        search.setAction(Some(sel!(searchChanged:)));
    }
    let sort_popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for choice in Sort::ALL {
        sort_popup.addItemWithTitle(&ns(choice.label()));
    }
    sort_popup.selectItemAtIndex(Sort::ALL.iter().position(|s| *s == sort()).unwrap_or(0) as isize);
    sort_popup.setToolTip(Some(&ns("Trier les outils")));
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        sort_popup.setTarget(Some(&target));
        sort_popup.setAction(Some(sel!(sortChanged:)));
    }
    let images: Vec<Retained<NSImage>> = [("square.grid.2x2", "Grille"), ("list.bullet", "Liste")]
        .iter()
        .filter_map(|(name, label)| symbol(name, label))
        .collect();
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let layout_control = unsafe {
        NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
            &NSArray::from_retained_slice(&images),
            NSSegmentSwitchTracking::SelectOne,
            Some(&target),
            Some(sel!(layoutChanged:)),
            mtm,
        )
    };
    layout_control.setToolTip_forSegment(Some(&ns("Grille (⌘1)")), 0);
    layout_control.setToolTip_forSegment(Some(&ns("Liste (⌘2)")), 1);
    layout_control.setSelectedSegment(if layout() == Layout::List { 1 } else { 0 });

    UI.with(|ui| {
        *ui.borrow_mut() = Some(Ui {
            window: window.clone(),
            _target: target.clone(),
            stack,
            search,
            sort: sort_popup,
            layout: layout_control,
            columns: Cell::new(0),
            shown: RefCell::default(),
        });
    });

    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("ofa.window"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    toolbar.setAllowsUserCustomization(true);
    toolbar.setAutosavesConfiguration(true);
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setToolbar(Some(&toolbar));
    window.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    window.center();
    window.setFrameAutosaveName(&ns("ofa.window"));
}

/// Remplit la fenêtre avec ces cartes (rien si elle n'existe pas).
pub fn show(mtm: MainThreadMarker, cards: &[Card], self_card: Option<&Card>, notice: Option<&str>) {
    UI.with(|ui| {
        let ui = ui.borrow();
        let Some(ui) = ui.as_ref() else { return };
        *ui.shown.borrow_mut() = (
            cards.to_vec(),
            self_card.cloned(),
            notice.map(str::to_owned),
        );
        fill(mtm, ui);
    });
}

fn columns_for(ui: &Ui) -> usize {
    if layout() == Layout::List {
        return 1;
    }
    let width = ui
        .window
        .contentView()
        .map_or(1040.0, |v| v.frame().size.width)
        - 2.0 * MARGIN;
    (((width + GAP) / (MIN_CARD_WIDTH + GAP)).floor() as usize).max(1)
}

fn relayout_if_needed() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    UI.with(|ui| {
        let ui = ui.borrow();
        let Some(ui) = ui.as_ref() else { return };
        if columns_for(ui) != ui.columns.get() {
            fill(mtm, ui);
        }
    });
}

fn fill(mtm: MainThreadMarker, ui: &Ui) {
    let (cards, self_card, notice) = ui.shown.borrow().clone();
    let target = target(mtm);
    let columns = columns_for(ui);
    ui.columns.set(columns);
    // Résumé sur deux lignes : sa largeur = carte − marges − icône.
    let width = ui
        .window
        .contentView()
        .map_or(1040.0, |v| v.frame().size.width)
        - 2.0 * MARGIN;
    let card_width = (width - (columns as f64 - 1.0) * GAP) / columns as f64;
    SUMMARY_WIDTH.with(|w| {
        w.set(match layout() {
            Layout::Grid => card_width - 2.0 * 16.0 - 48.0 - 12.0,
            Layout::List => (card_width * 0.45).max(200.0),
        })
    });
    for view in ui.stack.arrangedSubviews().iter() {
        ui.stack.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
    PROGRESS.with(|p| p.borrow_mut().clear());
    let add = |view: &NSView| {
        ui.stack.addArrangedSubview(view);
        view.widthAnchor()
            .constraintEqualToAnchor_constant(&ui.stack.widthAnchor(), -2.0 * MARGIN)
            .setActive(true);
    };

    if let Some(update) = self_card.as_ref().and_then(|c| c.update.map(|u| (c, u))) {
        add(&banner(mtm, &target, update.0, &update.1));
    }
    if let Some(text) = notice {
        let note = NSTextField::wrappingLabelWithString(&ns(&text), mtm);
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        add(&note);
    }

    let query = ui.search.stringValue().to_string();
    let sections = update::arrange(&cards, &query, sort(), crate::app::show_undiscovered());
    if sections.is_empty() {
        let text = if query.trim().is_empty() {
            "Aucun outil à afficher.".to_owned()
        } else {
            format!("Aucun outil ne correspond à « {} ».", query.trim())
        };
        let empty = NSTextField::labelWithString(&ns(&text), mtm);
        empty.setTextColor(Some(&NSColor::secondaryLabelColor()));
        add(&empty);
    }
    for (section, group) in &sections {
        add(&section_header(mtm, *section, group.len()));
        for row in group.chunks(columns) {
            let views: Vec<Retained<NSView>> = row
                .iter()
                .map(|card| match layout() {
                    Layout::Grid => grid_card(mtm, &target, card),
                    Layout::List => list_row(mtm, &target, card),
                })
                .collect();
            let mut refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
            // Dernière rangée incomplète : des cases vides gardent la largeur des cartes.
            let fillers: Vec<Retained<NSView>> =
                (row.len()..columns).map(|_| NSView::new(mtm)).collect();
            refs.extend(fillers.iter().map(|v| &**v));
            let line = NSStackView::stackViewWithViews(&NSArray::from_slice(&refs), mtm);
            line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
            line.setDistribution(NSStackViewDistribution::FillEqually);
            line.setAlignment(NSLayoutAttribute::Top);
            line.setSpacing(GAP);
            add(&line);
            // Cartes d'une rangée à la même hauteur.
            for view in &views {
                view.heightAnchor()
                    .constraintEqualToAnchor(&line.heightAnchor())
                    .setActive(true);
            }
        }
    }

    // Titre et sous-titre de la fenêtre, et « Tout mettre à jour (n) ».
    let count = update::update_count(&cards)
        + usize::from(self_card.as_ref().is_some_and(|c| c.update.is_some()));
    let installed = cards.iter().filter(|c| c.state.is_installed()).count();
    let subtitle = match count {
        0 => format!("{installed} outils installés · à jour"),
        1 => format!("{installed} outils installés · 1 mise à jour"),
        n => format!("{installed} outils installés · {n} mises à jour"),
    };
    ui.window.setSubtitle(&ns(&subtitle));
    if let Some(toolbar) = ui.window.toolbar() {
        for item in toolbar.items().iter() {
            let id = item.itemIdentifier().to_string();
            if id == ITEM_UPDATE_ALL {
                let doable = update::updatable_count(&cards);
                item.setTitle(&ns(&format!("Tout mettre à jour ({doable})")));
                item.setHidden(doable == 0);
            } else if id == ITEM_REFRESH {
                let mut tip = "Vérifier les mises à jour (⌘R)".to_owned();
                if let Some(last) = crate::github::last_check() {
                    tip.push_str(&format!(" — GitHub vérifié le {}", date_text(last, true)));
                }
                item.setToolTip(Some(&ns(&tip)));
            }
        }
    }
    ui.sort
        .selectItemAtIndex(Sort::ALL.iter().position(|s| *s == sort()).unwrap_or(0) as isize);
    ui.layout
        .setSelectedSegment(if layout() == Layout::List { 1 } else { 0 });
}

// --- Morceaux de carte --------------------------------------------------------------

fn label(mtm: MainThreadMarker, text: &str, size: f64, color: &NSColor) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(size)));
    field.setTextColor(Some(color));
    field
}

fn hstack(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setAlignment(NSLayoutAttribute::CenterY);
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

/// Un espace extensible dans une pile.
fn spacer(mtm: MainThreadMarker) -> Retained<NSView> {
    let view = NSView::new(mtm);
    view.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    view.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
    view
}

/// « MISES À JOUR · 2 », en tête de section.
fn section_header(mtm: MainThreadMarker, section: Section, count: usize) -> Retained<NSView> {
    let text = format!("{} · {count}", section.title().to_uppercase());
    let field = label(mtm, &text, 11.0, &NSColor::secondaryLabelColor());
    // SAFETY: constante de graisse fournie par AppKit.
    field.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe {
        NSFontWeightSemibold
    })));
    field.setAccessibilityRoleDescription(Some(&ns("section")));
    as_view(&field)
}

/// Icône de l'app : celle du bundle installé, sinon le `.icns` du dépôt.
fn app_icon(card: &Card, size: f64) -> Retained<NSImage> {
    let workspace = NSWorkspace::sharedWorkspace();
    let image = crate::tools::app_url(card.tool.bundle_id)
        .and_then(|url| url.path())
        .map(|path| workspace.iconForFile(&path))
        .or_else(|| {
            let dir = crate::source::folder()
                .join(card.tool.folder())
                .join(card.tool.initials.to_lowercase());
            std::fs::read_dir(dir)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "icns"))
                .and_then(|p| {
                    NSImage::initWithContentsOfFile(NSImage::alloc(), &ns(&p.to_string_lossy()))
                })
        })
        .or_else(|| symbol("app.dashed", card.tool.initials))
        .unwrap_or_default();
    image.setSize(NSSize::new(size, size));
    image
}

fn icon_view(mtm: MainThreadMarker, card: &Card, size: f64) -> Retained<NSImageView> {
    let view = NSImageView::imageViewWithImage(&app_icon(card, size), mtm);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor()
        .constraintEqualToConstant(size)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(size)
        .setActive(true);
    // Décorative : la carte entière porte le nom pour VoiceOver.
    view.setAccessibilityElement(false);
    view
}

/// « ● En marche » : pastille de couleur et état en clair (jamais la couleur seule).
fn status_view(mtm: MainThreadMarker, card: &Card) -> Retained<NSView> {
    use ofa_core::build::BuildState;
    let (text, color) = match (&card.build, card.update.is_some(), card.state) {
        (Some(BuildState::Queued), _, _) => ("En attente", NSColor::systemGrayColor()),
        (Some(BuildState::Running { .. }), _, _) => ("Installation…", accent::color()),
        (Some(BuildState::Failed { .. }), _, _) => ("Échec", NSColor::systemRedColor()),
        (None, true, _) => ("Mise à jour disponible", accent::color()),
        (None, false, ToolState::Running) => ("En marche", NSColor::systemGreenColor()),
        (None, false, ToolState::Stopped) => ("Arrêté", NSColor::systemGrayColor()),
        (None, false, ToolState::NotInstalled) => ("Non installé", NSColor::tertiaryLabelColor()),
    };
    let dot = toolbox_kit::color::tinted_symbol("circle.fill", text, &color).map(|image| {
        image.setSize(NSSize::new(8.0, 8.0));
        NSImageView::imageViewWithImage(&image, mtm)
    });
    let name = label(mtm, text, 12.0, &NSColor::secondaryLabelColor());
    match dot {
        Some(dot) => as_view(&hstack(mtm, &[&dot, &name], 5.0)),
        None => as_view(&name),
    }
}

pub fn date_text(seconds: i64, with_time: bool) -> String {
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::MediumStyle);
    formatter.setTimeStyle(if with_time {
        NSDateFormatterStyle::ShortStyle
    } else {
        NSDateFormatterStyle::NoStyle
    });
    let date = NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    formatter.stringFromDate(&date).to_string()
}

/// Bouton principal : Ouvrir, Mettre à jour ou Installer.
fn primary_button(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    card: &Card,
    index: usize,
) -> Retained<NSButton> {
    let download = crate::github::origin() == Origin::Download;
    let (title, tip) = match (card.update.is_some(), card.state.is_installed()) {
        (true, _) if !card.can_update() => (
            "Voir sur GitHub",
            "Le dossier source n'est pas un clone de NFTB : OFA ne peut pas récupérer cette version",
        ),
        (true, _) if download => (
            "Mettre à jour",
            "Télécharger cette version et l'installer, sans toucher aux autres outils",
        ),
        (true, _) if card.needs_fetch() => (
            "Mettre à jour",
            "Récupérer la version publiée (git pull), la compiler et l'installer",
        ),
        (true, _) => ("Mettre à jour", "Compiler et installer la nouvelle version"),
        (false, true) => ("Ouvrir", "Ouvrir l'outil (ses Réglages s'il tourne déjà)"),
        (false, false) if download => (
            "Installer",
            "Télécharger l'outil depuis GitHub et l'installer",
        ),
        (false, false) => ("Installer", "Compiler et installer l'outil depuis le dépôt"),
    };
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns(title),
            Some(target),
            Some(sel!(primaryAction:)),
            mtm,
        )
    };
    button.setTag(index as isize);
    button.setToolTip(Some(&ns(tip)));
    if card.update.is_some() || !card.state.is_installed() {
        // Action qui change quelque chose : dans la couleur d'accentuation.
        button.setBezelColor(Some(&accent::color()));
    }
    button
}

/// Menu « … » de la carte.
fn more_button(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    card: &Card,
    index: usize,
) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
    popup.setBezelStyle(NSBezelStyle::Push);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    // Premier élément d'un menu déroulant : ce que montre le bouton (l'icône seule).
    let title_item = NSMenuItem::new(mtm);
    title_item.setTitle(&ns(""));
    title_item.setImage(symbol("ellipsis", "Plus d'actions").as_deref());
    menu.addItem(&title_item);
    let item = |title: &str, action: objc2::runtime::Sel| {
        let entry = toolbox_kit::menu_bar::menu_item(mtm, title, Some(action), "");
        // SAFETY: la cible vit aussi longtemps que l'app.
        unsafe { entry.setTarget(Some(target)) };
        entry.setTag(index as isize);
        entry
    };
    if card.state.is_installed() {
        if card.state == ToolState::Running {
            menu.addItem(&item("Quitter", sel!(quitTool:)));
        } else {
            menu.addItem(&item("Lancer", sel!(launchTool:)));
        }
        menu.addItem(&item("Afficher dans le Finder", sel!(revealTool:)));
        let icon = item(
            "Icône séparée dans la barre des menus",
            sel!(toggleToolIcon:),
        );
        icon.setState(if crate::tools::icon_visible(card.tool) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&icon);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    menu.addItem(&item("Voir sur GitHub", sel!(openGitHub:)));
    menu.addItem(&item(
        "Copier la commande de compilation",
        sel!(copyInstallCommand:),
    ));
    if crate::builder::log_path(card.tool).is_file() {
        menu.addItem(&item("Journal d'installation", sel!(showLog:)));
    }
    popup.setMenu(Some(&menu));
    popup.setToolTip(Some(&ns("Plus d'actions")));
    popup.setTranslatesAutoresizingMaskIntoConstraints(false);
    popup
        .widthAnchor()
        .constraintEqualToConstant(52.0)
        .setActive(true);
    popup.setAccessibilityLabel(Some(&ns("Plus d'actions")));
    popup
}

fn settings_button(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    index: usize,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns("Réglages…"),
            Some(target),
            Some(sel!(toolSettings:)),
            mtm,
        )
    };
    button.setTag(index as isize);
    button
}

fn github_link(mtm: MainThreadMarker, target: &WindowTarget, index: usize) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns("GitHub ↗"),
            Some(target),
            Some(sel!(openGitHub:)),
            mtm,
        )
    };
    button.setBordered(false);
    button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    button.setTag(index as isize);
    button.setToolTip(Some(&ns("Voir le code source sur GitHub")));
    button
}

/// Cadre arrondi d'une carte ; bordure dans la couleur d'accentuation s'il y a une
/// mise à jour.
fn frame(mtm: MainThreadMarker, content: &NSView, card: &Card, padding: f64) -> Retained<NSView> {
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    frame.setCornerRadius(10.0);
    frame.setBorderWidth(1.0);
    frame.setFillColor(&NSColor::controlBackgroundColor());
    let border = if card.update.is_some() {
        accent::color()
    } else {
        NSColor::separatorColor()
    };
    frame.setBorderColor(&border);
    frame.setContentViewMargins(NSSize::new(0.0, 0.0));
    let holder = NSView::new(mtm);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.addSubview(content);
    for constraint in [
        content
            .topAnchor()
            .constraintEqualToAnchor_constant(&holder.topAnchor(), padding),
        content
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&holder.leadingAnchor(), padding),
        holder
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&content.trailingAnchor(), padding),
        holder
            .bottomAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&content.bottomAnchor(), padding),
    ] {
        constraint.setActive(true);
    }
    frame.setContentView(Some(&holder));
    // VoiceOver : la carte est un groupe nommé, ses boutons restent atteignables.
    frame.setAccessibilityElement(true);
    // SAFETY: constante AppKit fournie par le système.
    frame.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityGroupRole }));
    frame.setAccessibilityLabel(Some(&ns(&card.accessibility_label())));
    Retained::into_super(frame)
}

fn index_of(card: &Card) -> usize {
    CATALOG
        .iter()
        .position(|t| t.bundle_id == card.tool.bundle_id)
        .unwrap_or(0)
}

fn names(mtm: MainThreadMarker, card: &Card, size: f64) -> Retained<NSTextField> {
    let text = format!("{}  {}", card.tool.initials, card.tool.full_name);
    let field = NSTextField::labelWithString(&ns(&text), mtm);
    // SAFETY: constante de graisse fournie par AppKit.
    field.setFont(Some(&NSFont::systemFontOfSize_weight(size, unsafe {
        NSFontWeightSemibold
    })));
    field.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    field.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
    field
}

thread_local! {
    /// Largeur disponible pour le résumé dans la disposition en cours.
    static SUMMARY_WIDTH: Cell<f64> = const { Cell::new(240.0) };
}

fn summary(mtm: MainThreadMarker, card: &Card, lines: isize) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(card.tool.summary), mtm);
    field.setPreferredMaxLayoutWidth(SUMMARY_WIDTH.with(Cell::get));
    field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setMaximumNumberOfLines(lines);
    // Retour à la ligne, et « … » seulement à la dernière ligne visible.
    field.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
    if let Some(cell) = field.cell() {
        cell.setTruncatesLastVisibleLine(true);
    }
    field.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
    field
}

fn version_label(mtm: MainThreadMarker, card: &Card) -> Retained<NSTextField> {
    let color = if card.update.is_some() {
        accent::color()
    } else {
        NSColor::secondaryLabelColor()
    };
    let field = label(mtm, &card.version_label(), 11.0, &color);
    // SAFETY: constante de graisse fournie par AppKit.
    field.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        11.0,
        unsafe { NSFontWeightMedium },
    )));
    field
}

/// Ce qui change et quand : « 2 changements depuis votre version · Modifié le 28 nov. 2026 ».
fn detail_text(card: &Card) -> Option<String> {
    let update = card.update.map(|u| u.detail());
    let date = card
        .source
        .last_change
        .map(|t| format!("Modifié le {}", date_text(t, false)));
    match (update, date) {
        (Some(u), Some(d)) => Some(format!("{u} · {d}")),
        (Some(u), None) => Some(u),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
}

fn grid_card(mtm: MainThreadMarker, target: &WindowTarget, card: &Card) -> Retained<NSView> {
    let index = index_of(card);
    let version = version_label(mtm, card);
    let link = github_link(mtm, target, index);
    let header = hstack(mtm, &[&version, &spacer(mtm), &link], 8.0);

    let icon = icon_view(mtm, card, 48.0);
    let text = vstack(mtm, &[&names(mtm, card, 15.0), &summary(mtm, card, 2)], 3.0);
    let identity = hstack(mtm, &[&icon, &text], 12.0);
    identity.setAlignment(NSLayoutAttribute::Top);

    let mut rows: Vec<Retained<NSView>> =
        vec![as_view(&header), as_view(&identity), status_view(mtm, card)];
    if let Some(detail) = detail_text(card) {
        let color = if card.update.is_some() {
            accent::color()
        } else {
            NSColor::tertiaryLabelColor()
        };
        rows.push(as_view(&label(mtm, &detail, 11.0, &color)));
    }
    rows.push(spacer(mtm));
    if let Some(state) = &card.build {
        rows.push(build_row(mtm, target, card, state, index));
        let refs: Vec<&NSView> = rows.iter().map(|v| &**v).collect();
        let content = vstack(mtm, &refs, 10.0);
        for row in &rows {
            row.widthAnchor()
                .constraintEqualToAnchor(&content.widthAnchor())
                .setActive(true);
        }
        return frame(mtm, &content, card, 16.0);
    }
    let primary = primary_button(mtm, target, card, index);
    let mut actions: Vec<Retained<NSView>> = vec![as_view(&primary)];
    if card.state.is_installed() {
        actions.push(as_view(&settings_button(mtm, target, index)));
    }
    actions.push(spacer(mtm));
    actions.push(as_view(&more_button(mtm, target, card, index)));
    let action_refs: Vec<&NSView> = actions.iter().map(|v| &**v).collect();
    rows.push(as_view(&hstack(mtm, &action_refs, 8.0)));

    let refs: Vec<&NSView> = rows.iter().map(|v| &**v).collect();
    let content = vstack(mtm, &refs, 10.0);
    for row in &rows {
        row.widthAnchor()
            .constraintEqualToAnchor(&content.widthAnchor())
            .setActive(true);
    }
    frame(mtm, &content, card, 16.0)
}

fn list_row(mtm: MainThreadMarker, target: &WindowTarget, card: &Card) -> Retained<NSView> {
    let index = index_of(card);
    let icon = icon_view(mtm, card, 32.0);
    let text = vstack(mtm, &[&names(mtm, card, 13.0), &summary(mtm, card, 1)], 2.0);
    let status = status_view(mtm, card);
    let version = version_label(mtm, card);
    let info = vstack(mtm, &[&status, &version], 2.0);
    info.setAlignment(NSLayoutAttribute::Trailing);
    let mut views: Vec<Retained<NSView>> =
        vec![as_view(&icon), as_view(&text), spacer(mtm), as_view(&info)];
    if let Some(state) = &card.build {
        let row = build_row(mtm, target, card, state, index);
        row.widthAnchor()
            .constraintEqualToConstant(320.0)
            .setActive(true);
        views.push(row);
    } else {
        views.push(as_view(&primary_button(mtm, target, card, index)));
        if card.state.is_installed() {
            views.push(as_view(&settings_button(mtm, target, index)));
        }
        views.push(as_view(&more_button(mtm, target, card, index)));
    }
    let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
    let row = hstack(mtm, &refs, 12.0);
    frame(mtm, &row, card, 10.0)
}

/// Bandeau « One For All 0.2.0 est disponible » + « Mettre à jour ».
fn banner(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    card: &Card,
    update: &update::Update,
) -> Retained<NSView> {
    let text = match update {
        update::Update::Version { to, .. } => format!("{FULL_NAME} {to} est disponible."),
        update::Update::Published { to, .. } => {
            format!("{FULL_NAME} {to} est disponible.")
        }
        update::Update::Changes(_) => format!("{FULL_NAME} : {}.", update.detail().to_lowercase()),
    };
    let message = label(mtm, &text, 13.0, &NSColor::labelColor());
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns(if card.can_update() {
                "Mettre à jour"
            } else {
                "Voir sur GitHub"
            }),
            Some(target),
            Some(sel!(updateSelf:)),
            mtm,
        )
    };
    button.setBezelColor(Some(&accent::color()));
    let icon = symbol("arrow.down.circle", "Mise à jour")
        .map(|i| NSImageView::imageViewWithImage(&i, mtm));
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if let Some(icon) = icon {
        icon.setContentTintColor(Some(&accent::color()));
        views.push(as_view(&icon));
    }
    views.extend([as_view(&message), spacer(mtm)]);
    match &card.build {
        Some(state) => {
            let row = build_row(mtm, target, card, state, CATALOG.len());
            row.widthAnchor()
                .constraintEqualToConstant(320.0)
                .setActive(true);
            views.push(row);
        }
        None => views.push(as_view(&button)),
    }
    let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
    let row = hstack(mtm, &refs, 10.0);
    frame(mtm, &row, card, 12.0)
}

// --- Compilation sur la carte -------------------------------------------------------

/// Une barre affichée : (outil, barre, libellé, bouton Annuler).
type ProgressViews = (
    String,
    Retained<NSProgressIndicator>,
    Retained<NSTextField>,
    Retained<NSButton>,
);

thread_local! {
    /// Barres de progression affichées, pour les faire avancer sans refaire la fenêtre.
    static PROGRESS: RefCell<Vec<ProgressViews>> = const { RefCell::new(Vec::new()) };
}

fn small_button(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    title: &str,
    action: objc2::runtime::Sel,
    index: usize,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm)
    };
    button.setTag(index as isize);
    button
}

/// À la place des boutons : la progression (ou l'attente), ou l'échec et quoi faire.
fn build_row(
    mtm: MainThreadMarker,
    target: &WindowTarget,
    card: &Card,
    state: &ofa_core::build::BuildState,
    index: usize,
) -> Retained<NSView> {
    use ofa_core::build::BuildState;
    if let BuildState::Failed { .. } = state {
        let message = NSTextField::wrappingLabelWithString(&ns(&state.label()), mtm);
        message.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        message.setTextColor(Some(&NSColor::systemRedColor()));
        message.setMaximumNumberOfLines(4);
        message.setPreferredMaxLayoutWidth(SUMMARY_WIDTH.with(Cell::get) + 48.0);
        message.setSelectable(true);
        let retry = small_button(mtm, target, "Réessayer", sel!(retryBuild:), index);
        retry.setBezelColor(Some(&accent::color()));
        let mut actions: Vec<Retained<NSView>> = vec![as_view(&retry)];
        // Un prérequis manquant n'a pas de journal : pas de bouton qui n'ouvre rien.
        if crate::builder::log_path(card.tool).is_file() {
            actions.push(as_view(&small_button(
                mtm,
                target,
                "Voir le journal",
                sel!(showLog:),
                index,
            )));
        }
        actions.push(spacer(mtm));
        let refs: Vec<&NSView> = actions.iter().map(|v| &**v).collect();
        let buttons = hstack(mtm, &refs, 8.0);
        let column = vstack(mtm, &[&message, &buttons], 6.0);
        buttons
            .widthAnchor()
            .constraintEqualToAnchor(&column.widthAnchor())
            .setActive(true);
        return as_view(&column);
    }
    let bar = NSProgressIndicator::new(mtm);
    bar.setStyle(NSProgressIndicatorStyle::Bar);
    bar.setIndeterminate(matches!(state, BuildState::Queued));
    bar.setMinValue(0.0);
    bar.setMaxValue(1.0);
    bar.setDoubleValue(state.progress());
    if matches!(state, BuildState::Queued) {
        // SAFETY: l'expéditeur est facultatif ; appel sur le thread principal.
        unsafe { bar.startAnimation(None) };
    }
    let text = label(mtm, &state.label(), 11.0, &NSColor::secondaryLabelColor());
    let cancel = small_button(mtm, target, "Annuler", sel!(cancelBuild:), index);
    cancel.setToolTip(Some(&ns("Arrêter l'installation")));
    let line = hstack(mtm, &[&bar, &cancel], 8.0);
    let column = vstack(mtm, &[&text, &line], 4.0);
    line.widthAnchor()
        .constraintEqualToAnchor(&column.widthAnchor())
        .setActive(true);
    PROGRESS.with(|p| {
        p.borrow_mut()
            .push((card.tool.bundle_id.to_owned(), bar, text, cancel));
    });
    as_view(&column)
}

/// Fait avancer la barre d'un outil sur place (sa sortie arrive cinq fois par seconde).
pub fn update_build(bundle_id: &str, state: &ofa_core::build::BuildState, can_cancel: bool) {
    PROGRESS.with(|p| {
        for (id, bar, text, cancel) in p.borrow().iter() {
            if id == bundle_id {
                bar.setIndeterminate(false);
                bar.setDoubleValue(state.progress());
                text.setStringValue(&ns(&state.label()));
                cancel.setEnabled(can_cancel);
            }
        }
    });
}

// --- Mode fenêtre : Dock et barre des menus -------------------------------------------

/// Fenêtre ouverte : OFA devient une app ordinaire (Dock, barre des menus) avec
/// un menu Présentation ; fermée, il redevient une app de barre des menus.
fn enter_window_mode(mtm: MainThreadMarker) {
    let target = target(mtm);
    let view = NSMenu::new(mtm);
    let item = |title: &str, action: objc2::runtime::Sel, key: &str, tag: isize| {
        let entry = toolbox_kit::menu_bar::menu_item(mtm, title, Some(action), key);
        // SAFETY: la cible vit aussi longtemps que l'app.
        unsafe { entry.setTarget(Some(&*target)) };
        entry.setTag(tag);
        entry
    };
    view.addItem(&item("Grille", sel!(layoutChanged:), "1", 0));
    view.addItem(&item("Liste", sel!(layoutChanged:), "2", 1));
    view.addItem(&NSMenuItem::separatorItem(mtm));
    for (i, choice) in Sort::ALL.iter().enumerate() {
        view.addItem(&item(
            &format!("Trier par {}", choice.label().to_lowercase()),
            sel!(sortChanged:),
            "",
            i as isize,
        ));
    }
    view.addItem(&NSMenuItem::separatorItem(mtm));
    view.addItem(&item("Rechercher", sel!(focusSearch:), "f", 0));
    view.addItem(&item(
        "Vérifier les mises à jour",
        sel!(refreshNow:),
        "r",
        0,
    ));
    let update_all = item("Tout mettre à jour", sel!(updateAll:), "u", 0);
    update_all
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
    view.addItem(&update_all);
    main_menu::add_menu(mtm, "Présentation", &view);
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Regular);
}

fn leave_window_mode(mtm: MainThreadMarker) {
    main_menu::remove_menu(mtm, "Présentation");
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}
