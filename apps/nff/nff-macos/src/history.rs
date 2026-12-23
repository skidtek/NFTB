//! Historique des captures : la base (dans Application Support) et sa fenêtre, une
//! liste de captures à annoter, copier, épingler (garder sans limite), afficher au premier plan, retrouver dans le Finder,
//! supprimer.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nff_core::Mode;
use nff_core::history::{Entry, NewEntry, Retention, Store};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSButton, NSColor,
    NSControlTextEditingDelegate, NSEvent, NSFont, NSImage, NSImageScaling, NSImageView,
    NSLayoutAttribute, NSMenu, NSMenuItem, NSResponder, NSScrollView, NSStackView, NSTableColumn,
    NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSIndexSet, NSInteger,
    NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};

use crate::{app, capture, prefs};

const ROW_HEIGHT: f64 = 76.0;
const THUMB: NSSize = NSSize {
    width: 104.0,
    height: 64.0,
};

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// `~/Library/Application Support/com.skstudio.nff`.
fn support_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Library/Application Support")
        .join(nff_core::BUNDLE_ID)
}

fn now() -> i64 {
    NSDate::now().timeIntervalSince1970() as i64
}

// --- Base ---------------------------------------------------------------------------

thread_local! {
    static STORE: OnceCell<Option<Store>> = const { OnceCell::new() };
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// Petites images déjà réduites, par capture.
    static THUMBS: RefCell<HashMap<i64, Retained<NSImage>>> = RefCell::new(HashMap::new());
}

fn with_store<R>(f: impl FnOnce(&Store) -> Result<R, String>) -> Option<R> {
    STORE.with(|cell| {
        let store = cell.get_or_init(|| {
            Store::open(&support_dir())
                .inspect_err(|error| tracing::warn!(%error, "historique indisponible"))
                .ok()
        });
        f(store.as_ref()?)
            .inspect_err(|error| tracing::warn!(%error, "historique"))
            .ok()
    })
}

/// Un nom de fichier libre dans l'historique (aussi celui du projet d'annotation).
pub fn free_name(name: &str) -> String {
    with_store(|s| Ok(s.free_name(name))).unwrap_or_else(|| name.to_owned())
}

/// Garde une capture (copie du PNG), sauf si l'historique est coupé. Rend son numéro.
pub fn add(png: &Path, mode: Mode, pixels: (usize, usize), points: NSSize) -> Option<i64> {
    if prefs::retention() == Retention::Off {
        return None;
    }
    insert(png, mode, pixels, points)
}

/// Garde une capture même si l'historique est coupé (on l'épingle exprès).
pub fn insert(png: &Path, mode: Mode, pixels: (usize, usize), points: NSSize) -> Option<i64> {
    let file = png.file_name()?.to_string_lossy().into_owned();
    let id = with_store(|s| {
        std::fs::copy(png, s.path(&file)).map_err(|e| e.to_string())?;
        s.add(NewEntry {
            created_at: now(),
            mode: mode.id(),
            width: pixels.0 as u32,
            height: pixels.1 as u32,
            points: (points.width, points.height),
            file: &file,
        })
    });
    purge();
    reload();
    id
}

pub fn set_saved(id: i64, path: &Path) {
    with_store(|s| s.set_saved(id, &path.to_string_lossy()));
    reload();
}

/// Épingle (jamais effacée) ou désépingle une capture.
pub fn set_pinned(id: i64, pinned: bool) {
    with_store(|s| s.set_pinned(id, pinned));
    reload();
}

/// Applique la durée de garde (au lancement, chaque heure, à chaque capture, au changement).
pub fn purge() {
    if let Some(cutoff) = prefs::retention().cutoff(now())
        && let Some(count @ 1..) = with_store(|s| s.purge_before(cutoff))
    {
        tracing::info!(count, "captures anciennes effacées de l'historique");
        reload();
    }
}

/// Combien de captures cette durée de garde effacerait tout de suite.
pub fn purgeable_count(retention: Retention) -> usize {
    retention
        .cutoff(now())
        .and_then(|cutoff| with_store(|s| s.purgeable(cutoff)))
        .map_or(0, |old| old.len())
}

pub fn count() -> usize {
    with_store(Store::count).unwrap_or_default()
}

pub fn pinned_count() -> usize {
    with_store(Store::list)
        .unwrap_or_default()
        .iter()
        .filter(|e| e.pinned)
        .count()
}

/// Retire une capture de l'historique ; sa copie va à la Corbeille.
pub fn remove(id: i64) {
    with_store(|s| {
        if let Some(entry) = s.get(id)? {
            toolbox_kit::dialogs::move_to_trash(&s.path(&entry.file).to_string_lossy());
        }
        s.remove(id)
    });
    THUMBS.with(|t| t.borrow_mut().remove(&id));
    reload();
}

/// Vide l'historique (copies à la Corbeille), sauf les captures épinglées. Les
/// fichiers enregistrés restent.
pub fn clear() {
    for entry in with_store(Store::list).unwrap_or_default() {
        if !entry.pinned {
            remove(entry.id);
        }
    }
    tracing::info!("historique vidé");
}

/// La capture la plus récente (épinglée ou non), et son image.
pub fn latest() -> Option<(Entry, PathBuf)> {
    let entry = with_store(Store::list)?
        .into_iter()
        .max_by_key(|e| (e.created_at, e.id))?;
    let path = path_of(&entry)?;
    Some((entry, path))
}

/// Développement : l'avant-dernière capture.
pub fn second_latest() -> Option<(Entry, PathBuf)> {
    let mut list = with_store(Store::list)?;
    list.sort_by_key(|e| std::cmp::Reverse((e.created_at, e.id)));
    let entry = list.into_iter().nth(1)?;
    let path = path_of(&entry)?;
    Some((entry, path))
}

fn path_of(entry: &Entry) -> Option<PathBuf> {
    with_store(|s| Ok(s.path(&entry.file)))
}

// --- Fenêtre ------------------------------------------------------------------------

struct Ui {
    window: Retained<NSWindow>,
    table: Retained<HistoryTable>,
    empty: Retained<NSTextField>,
    buttons: Vec<Retained<NSButton>>,
    entries: Vec<Entry>,
    _target: Retained<HistoryTarget>,
}

define_class!(
    // SAFETY: sous-classe de NSTableView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSTableView, objc2_app_kit::NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFHistoryTable"]
    struct HistoryTable;

    impl HistoryTable {
        // ↩ annote, ⌫ supprime ; le reste (flèches…) va à la liste.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                36 | 76 => annotate_selected(),
                51 | 117 => delete_selected(),
                // SAFETY: appel de l'implémentation de NSTableView, même signature.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }

        // ⌘C (menu Édition).
        #[unsafe(method(copy:))]
        fn copy_action(&self, _sender: Option<&AnyObject>) {
            copy_selected();
        }
    }
);

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFHistoryTarget"]
    struct HistoryTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for HistoryTarget {}

    // SAFETY: signature conforme à NSTableViewDataSource.
    unsafe impl NSTableViewDataSource for HistoryTarget {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            UI.with(|ui| ui.borrow().as_ref().map_or(0, |ui| ui.entries.len() as NSInteger))
        }
    }

    // SAFETY: NSControlTextEditingDelegate n'a que des méthodes facultatives.
    unsafe impl NSControlTextEditingDelegate for HistoryTarget {}

    // SAFETY: signatures conformes à NSTableViewDelegate.
    unsafe impl NSTableViewDelegate for HistoryTarget {
        #[unsafe(method(tableView:viewForTableColumn:row:))]
        // Retour d'objet : pointeur « autoreleased » (objc2 n'encode pas Retained ici).
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> *mut NSView {
            let entry = entry_at(row);
            entry.map_or(std::ptr::null_mut(), |e| {
                Retained::autorelease_return(row_view(MainThreadMarker::from(self), &e))
            })
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            update_buttons();
        }
    }

    impl HistoryTarget {
        #[unsafe(method(annotate:))]
        fn annotate(&self, _sender: Option<&AnyObject>) {
            annotate_selected();
        }

        #[unsafe(method(copyImage:))]
        fn copy_image(&self, _sender: Option<&AnyObject>) {
            copy_selected();
        }

        #[unsafe(method(pin:))]
        fn pin(&self, _sender: Option<&AnyObject>) {
            pin_selected();
        }

        #[unsafe(method(keepInFront:))]
        fn keep_in_front(&self, _sender: Option<&AnyObject>) {
            float_selected();
        }

        #[unsafe(method(reveal:))]
        fn reveal(&self, _sender: Option<&AnyObject>) {
            reveal_selected();
        }

        #[unsafe(method(remove:))]
        fn remove(&self, _sender: Option<&AnyObject>) {
            delete_selected();
        }
    }
);

impl HistoryTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

fn entry_at(row: NSInteger) -> Option<Entry> {
    let row = usize::try_from(row).ok()?;
    UI.with(|ui| {
        ui.borrow()
            .as_ref()
            .and_then(|ui| ui.entries.get(row).cloned())
    })
}

/// Les captures choisies ; un clic droit hors sélection vise la ligne cliquée.
fn chosen() -> Vec<Entry> {
    let table = UI.with(|ui| ui.borrow().as_ref().map(|ui| ui.table.clone()));
    let Some(table) = table else {
        return Vec::new();
    };
    let clicked = table.clickedRow();
    let rows: Vec<NSInteger> = if clicked >= 0 && !table.isRowSelected(clicked) {
        vec![clicked]
    } else {
        (0..table.numberOfRows())
            .filter(|row| table.isRowSelected(*row))
            .collect()
    };
    rows.into_iter().filter_map(entry_at).collect()
}

fn annotate_selected() {
    if let Some(entry) = chosen().first() {
        app::with(|a| a.annotate_capture(entry, path_of(entry)));
    }
}

fn copy_selected() {
    if let Some(entry) = chosen().first() {
        app::with(|a| a.copy_capture(entry, path_of(entry)));
    }
}

/// Épingle les captures choisies ; toutes déjà épinglées : les désépingle.
fn pin_selected() {
    let entries = chosen();
    if entries.is_empty() {
        return;
    }
    let pin = !entries.iter().all(|e| e.pinned);
    let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
    with_store(|s| ids.iter().try_for_each(|id| s.set_pinned(*id, pin)));
    reload();
    select(&ids);
    app::with(|a| {
        a.notify(if pin {
            "Épinglée : jamais effacée"
        } else {
            "Désépinglée"
        })
    });
}

/// La liste est triée autrement après un changement : la sélection suit les captures.
fn select(ids: &[i64]) {
    let found = UI.with(|ui| {
        let ui = ui.borrow();
        let ui = ui.as_ref()?;
        let rows: Vec<usize> = (0..ui.entries.len())
            .filter(|i| ids.contains(&ui.entries[*i].id))
            .collect();
        Some((ui.table.clone(), rows))
    });
    if let Some((table, rows)) = found {
        for (n, row) in rows.into_iter().enumerate() {
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), n > 0);
        }
        update_buttons();
    }
}

fn float_selected() {
    for entry in chosen() {
        app::with(|a| a.float_capture(&entry, path_of(&entry)));
    }
}

/// Le fichier enregistré s'il existe encore, sinon la copie de NFF.
fn reveal_selected() {
    let urls: Vec<Retained<NSURL>> = chosen()
        .iter()
        .filter_map(|entry| {
            entry
                .saved
                .as_ref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(|| path_of(entry))
        })
        .map(|path| NSURL::fileURLWithPath(&ns(&path.to_string_lossy())))
        .collect();
    if !urls.is_empty() {
        NSWorkspace::sharedWorkspace()
            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
    }
}

fn delete_selected() {
    let entries = chosen();
    if entries.is_empty() {
        return;
    }
    for entry in &entries {
        remove(entry.id);
    }
    let plural = if entries.len() > 1 { "s" } else { "" };
    app::with(|a| {
        a.notify(&format!("{} capture{plural} à la Corbeille", entries.len()));
    });
}

fn update_buttons() {
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            let any = ui.table.numberOfSelectedRows() > 0;
            let all_pinned = any
                && ui
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(row, _)| ui.table.isRowSelected(*row as NSInteger))
                    .all(|(_, e)| e.pinned);
            for button in &ui.buttons {
                button.setEnabled(any);
                if button.action() == Some(sel!(pin:)) {
                    button.setTitle(&ns(if all_pinned {
                        "Désépingler"
                    } else {
                        "Épingler"
                    }));
                }
            }
        }
    });
}

/// Relit la liste si la fenêtre existe (une capture est arrivée, partie…).
fn reload() {
    reload_sidebar();
    if UI.with(|ui| ui.borrow().is_none()) {
        return;
    }
    let entries = with_store(Store::list).unwrap_or_default();
    let table = UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        let ui = ui.as_mut()?;
        ui.empty.setHidden(!entries.is_empty());
        ui.entries = entries;
        Some(ui.table.clone())
    });
    // Hors de l'emprunt : la liste rappelle la source pendant `reloadData`.
    if let Some(table) = table {
        table.reloadData();
        update_buttons();
    }
}

pub fn open(mtm: MainThreadMarker) {
    if UI.with(|ui| ui.borrow().is_none()) {
        build(mtm);
    }
    reload();
    let window = UI.with(|ui| ui.borrow().as_ref().map(|ui| ui.window.clone()));
    if let Some(window) = window {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    }
    let first = UI.with(|ui| {
        ui.borrow().as_ref().and_then(|ui| {
            (ui.table.numberOfSelectedRows() == 0 && !ui.entries.is_empty())
                .then(|| ui.table.clone())
        })
    });
    if let Some(table) = first {
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
    }
    tracing::info!("historique ouvert");
}

fn build(mtm: MainThreadMarker) {
    let target = HistoryTarget::new(mtm);
    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(560.0, 520.0));
    // SAFETY: initialiseur désigné de NSWindow.
    let window: Retained<NSWindow> = unsafe {
        msg_send![
            NSWindow::alloc(mtm),
            initWithContentRect: frame,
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
    window.setTitle(&ns("Historique des captures"));
    window.setContentMinSize(NSSize::new(520.0, 300.0));
    window.setCollectionBehavior(objc2_app_kit::NSWindowCollectionBehavior::MoveToActiveSpace);

    let this = HistoryTable::alloc(mtm).set_ivars(());
    // SAFETY: initialiseur désigné de NSTableView.
    let table: Retained<HistoryTable> = unsafe { msg_send![super(this), initWithFrame: frame] };
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("capture"));
    column.setResizingMask(objc2_app_kit::NSTableColumnResizingOptions::AutoresizingMask);
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setRowHeight(ROW_HEIGHT);
    table.setAllowsMultipleSelection(true);
    table.setStyle(objc2_app_kit::NSTableViewStyle::Inset);
    let list: &NSTableView = &table;
    list.setAccessibilityLabel(Some(&ns("Captures, de la plus récente à la plus ancienne")));
    // SAFETY: la cible vit aussi longtemps que la fenêtre (gardée dans `Ui`).
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*target)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*target)));
        table.setTarget(Some(&target));
        table.setDoubleAction(Some(sel!(annotate:)));
    }
    let actions: [(&str, Sel); 6] = [
        ("Annoter", sel!(annotate:)),
        ("Copier", sel!(copyImage:)),
        ("Épingler", sel!(pin:)),
        ("Garder au premier plan", sel!(keepInFront:)),
        ("Afficher dans le Finder", sel!(reveal:)),
        ("Supprimer", sel!(remove:)),
    ];
    let menu = NSMenu::new(mtm);
    for (title, action) in actions {
        let item = toolbox_kit::menu_bar::menu_item(mtm, title, Some(action), "");
        // SAFETY: la cible vit aussi longtemps que la fenêtre.
        unsafe { item.setTarget(Some(&target)) };
        if title == "Supprimer" {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        menu.addItem(&item);
    }
    // SAFETY: menu construit ici, gardé par la liste.
    unsafe { table.setMenu(Some(&menu)) };

    // « Garder au premier plan » n'est qu'au clic droit : la barre reste courte.
    let buttons: Vec<Retained<NSButton>> = actions
        .iter()
        .filter(|(_, action)| *action != sel!(keepInFront:))
        .map(|(title, action)| {
            // SAFETY: la cible vit aussi longtemps que la fenêtre ; l'action existe.
            unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns(title),
                    Some(&target),
                    Some(*action),
                    mtm,
                )
            }
        })
        .collect();
    let refs: Vec<&NSView> = buttons.iter().map(|b| &**b as &NSView).collect();
    let bar = NSStackView::stackViewWithViews(&NSArray::from_slice(&refs), mtm);
    bar.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    bar.setSpacing(8.0);

    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setDocumentView(Some(&table));
    let empty = NSTextField::labelWithString(
        &ns("Aucune capture pour l'instant. Elles apparaîtront ici."),
        mtm,
    );
    empty.setTextColor(Some(&NSColor::secondaryLabelColor()));

    let content = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*bar as &NSView, &*empty, &*scroll]),
        mtm,
    );
    content.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    content.setAlignment(NSLayoutAttribute::Leading);
    content.setSpacing(10.0);
    content.setEdgeInsets(NSEdgeInsets {
        top: 14.0,
        left: 16.0,
        bottom: 0.0,
        right: 16.0,
    });
    scroll
        .widthAnchor()
        .constraintEqualToAnchor_constant(&content.widthAnchor(), -32.0)
        .setActive(true);
    window.setContentView(Some(&content));
    window.center();
    window.setFrameAutosaveName(&ns("nff.history"));
    UI.with(|ui| {
        *ui.borrow_mut() = Some(Ui {
            window,
            table,
            empty,
            buttons,
            entries: Vec::new(),
            _target: target,
        });
    });
}

/// Image réduite d'une capture, gardée en mémoire.
fn thumbnail(entry: &Entry) -> Option<Retained<NSImage>> {
    if let Some(image) = THUMBS.with(|t| t.borrow().get(&entry.id).cloned()) {
        return Some(image);
    }
    let cg = capture::load(&path_of(entry)?)?;
    let (w, h) = capture::pixel_size(&cg);
    // 2 pixels par point : nette sur Retina, sans garder l'image entière.
    let scale = (THUMB.width * 2.0 / w as f64)
        .min(THUMB.height * 2.0 / h as f64)
        .min(1.0);
    let points = NSSize::new(w as f64 * scale, h as f64 * scale);
    let small = capture::prepared(&cg, points, nff_core::ExportScale::One, false);
    let image = NSImage::initWithCGImage_size(
        NSImage::alloc(),
        small.as_deref().unwrap_or(&cg),
        NSSize::new(points.width / 2.0, points.height / 2.0),
    );
    THUMBS.with(|t| t.borrow_mut().insert(entry.id, image.clone()));
    Some(image)
}

fn date_text(seconds: i64) -> String {
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::MediumStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    formatter
        .stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds as f64))
        .to_string()
}

fn row_view(mtm: MainThreadMarker, entry: &Entry) -> Retained<NSView> {
    let image = thumbnail(entry)
        .or_else(|| NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("photo"), None))
        .unwrap_or_default();
    let picture = NSImageView::imageViewWithImage(&image, mtm);
    picture.setImageScaling(NSImageScaling::ScaleProportionallyDown);
    picture
        .widthAnchor()
        .constraintEqualToConstant(THUMB.width)
        .setActive(true);
    picture
        .heightAnchor()
        .constraintEqualToConstant(THUMB.height)
        .setActive(true);
    let name = NSTextField::labelWithString(&ns(entry.name()), mtm);
    name.setFont(Some(
        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
    ));
    name.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
    let mode = Mode::from_id(&entry.mode).map_or("Capture", Mode::short_title);
    let pinned = if entry.pinned { "Épinglée · " } else { "" };
    let saved = if entry.saved.is_some() {
        " · enregistrée"
    } else {
        ""
    };
    let detail = NSTextField::labelWithString(
        &ns(&format!("{pinned}{mode} · {}{saved}", entry.size_label())),
        mtm,
    );
    let date = NSTextField::labelWithString(&ns(&date_text(entry.created_at)), mtm);
    for field in [&detail, &date] {
        field.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    let texts = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*name as &NSView, &*detail, &*date]),
        mtm,
    );
    texts.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    texts.setAlignment(NSLayoutAttribute::Leading);
    texts.setSpacing(2.0);
    let row = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*picture as &NSView, &*texts]),
        mtm,
    );
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(12.0);
    Retained::into_super(row)
}

// --- Barre latérale de l'éditeur ----------------------------------------------------

struct Sidebar {
    table: Retained<NSTableView>,
    entries: Vec<Entry>,
    /// Nom (sans extension) de la capture ouverte dans l'éditeur.
    current: String,
    _target: Retained<SidebarTarget>,
}

thread_local! {
    static SIDEBAR: RefCell<Option<Sidebar>> = const { RefCell::new(None) };
    /// Capture à ouvrir au tour de boucle suivant (la liste qui l'a choisie
    /// disparaît avec l'ancienne fenêtre).
    static TO_OPEN: RefCell<Option<Entry>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFSidebarTarget"]
    struct SidebarTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SidebarTarget {}

    // SAFETY: signature conforme à NSTableViewDataSource.
    unsafe impl NSTableViewDataSource for SidebarTarget {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            SIDEBAR.with(|s| {
                s.borrow()
                    .as_ref()
                    .map_or(0, |s| s.entries.len() as NSInteger)
            })
        }
    }

    // SAFETY: NSControlTextEditingDelegate n'a que des méthodes facultatives.
    unsafe impl NSControlTextEditingDelegate for SidebarTarget {}

    // SAFETY: signatures conformes à NSTableViewDelegate.
    unsafe impl NSTableViewDelegate for SidebarTarget {
        #[unsafe(method(tableView:viewForTableColumn:row:))]
        // Retour d'objet : pointeur « autoreleased » (objc2 n'encode pas Retained ici).
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> *mut NSView {
            let entry = SIDEBAR.with(|s| {
                s.borrow().as_ref().and_then(|s| {
                    usize::try_from(row)
                        .ok()
                        .and_then(|r| s.entries.get(r).cloned())
                })
            });
            entry.map_or(std::ptr::null_mut(), |e| {
                Retained::autorelease_return(sidebar_row(MainThreadMarker::from(self), &e))
            })
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            let chosen = SIDEBAR.with(|s| {
                let s = s.borrow();
                let s = s.as_ref()?;
                let row = usize::try_from(s.table.selectedRow()).ok()?;
                let entry = s.entries.get(row)?;
                (entry.name() != s.current).then(|| entry.clone())
            });
            if let Some(entry) = chosen {
                TO_OPEN.with(|t| *t.borrow_mut() = Some(entry));
                toolbox_kit::system::on_main_thread(|| {
                    if let Some(entry) = TO_OPEN.with(|t| t.borrow_mut().take()) {
                        app::with(|a| a.annotate_capture(&entry, path_of(&entry)));
                    }
                });
            }
        }
    }
);

/// La liste des captures, pour la barre latérale de l'éditeur ; `current` : le
/// fichier ouvert (sa ligne est sélectionnée).
pub fn sidebar(mtm: MainThreadMarker, current: &str) -> Retained<NSView> {
    let target: Retained<SidebarTarget> = {
        let this = SidebarTarget::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    };
    let table = NSTableView::new(mtm);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("capture"));
    column.setResizingMask(objc2_app_kit::NSTableColumnResizingOptions::AutoresizingMask);
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setRowHeight(SIDEBAR_ROW);
    table.setStyle(objc2_app_kit::NSTableViewStyle::SourceList);
    table.setAccessibilityLabel(Some(&ns("Historique des captures")));
    // SAFETY: la cible vit aussi longtemps que la liste (gardée dans `SIDEBAR`).
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*target)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    }
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&table));
    SIDEBAR.with(|s| {
        *s.borrow_mut() = Some(Sidebar {
            table,
            entries: Vec::new(),
            current: current.to_owned(),
            _target: target,
        });
    });
    reload_sidebar();
    Retained::into_super(scroll)
}

/// L'éditeur montre une autre capture : sa ligne est sélectionnée.
pub fn set_sidebar_current(name: &str) {
    SIDEBAR.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.current = name.to_owned();
        }
    });
    reload_sidebar();
}

fn reload_sidebar() {
    let Some(table) = SIDEBAR.with(|s| s.borrow().as_ref().map(|s| s.table.clone())) else {
        return;
    };
    let entries = with_store(Store::list).unwrap_or_default();
    let row = SIDEBAR.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        s.entries = entries;
        s.entries.iter().position(|e| e.name() == s.current)
    });
    // Hors de l'emprunt : la liste rappelle la source pendant ces appels.
    table.reloadData();
    if let Some(row) = row {
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        table.scrollRowToVisible(row as NSInteger);
    }
}

const SIDEBAR_ROW: f64 = 64.0;

/// Une ligne compacte : image, nom, date.
fn sidebar_row(mtm: MainThreadMarker, entry: &Entry) -> Retained<NSView> {
    let image = thumbnail(entry)
        .or_else(|| NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("photo"), None))
        .unwrap_or_default();
    let picture = NSImageView::imageViewWithImage(&image, mtm);
    picture.setImageScaling(NSImageScaling::ScaleProportionallyDown);
    picture
        .widthAnchor()
        .constraintEqualToConstant(72.0)
        .setActive(true);
    picture
        .heightAnchor()
        .constraintEqualToConstant(48.0)
        .setActive(true);
    let name = NSTextField::labelWithString(&ns(entry.name()), mtm);
    name.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
    name.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    let pinned = if entry.pinned { "Épinglée · " } else { "" };
    let detail = NSTextField::labelWithString(
        &ns(&format!("{pinned}{}", date_text(entry.created_at))),
        mtm,
    );
    detail.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    detail.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    for field in [&name, &detail] {
        field.setContentCompressionResistancePriority_forOrientation(
            250.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
    }
    let texts =
        NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*name as &NSView, &*detail]), mtm);
    texts.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    texts.setAlignment(NSLayoutAttribute::Leading);
    texts.setSpacing(2.0);
    let row = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*picture as &NSView, &*texts]),
        mtm,
    );
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(8.0);
    row.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: 4.0,
        bottom: 0.0,
        right: 4.0,
    });
    Retained::into_super(row)
}
