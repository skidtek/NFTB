//! Éditeur d'annotations : une fenêtre AppKit standard, sa barre d'outils et la
//! toile. Chaque annotation reste un objet modifiable ; le projet (image d'origine
//! et objets en JSON) est enregistré à chaque changement, pour être rouvert
//! par ⌃⇧L (dernière capture).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use nff_core::annotate::{
    Document, Frame, History, Item, Numbering, Point, Rgba, Shape, Tool, Turn,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSButton, NSClipView,
    NSColorWell, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags,
    NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPopUpButton, NSResponder, NSScrollView,
    NSSegmentSwitchTracking, NSSegmentedControl, NSSharingServicePickerDelegate,
    NSSharingServicePickerToolbarItemDelegate, NSStackView, NSStepper, NSTextField, NSToolbar,
    NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarItem, NSToolbarItemStyle, NSView, NSWindow,
    NSWindowDelegate, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::render::{self, Base};

/// Épaisseurs proposées (points).
const WIDTHS: [(f64, &str); 3] = [(2.0, "Fin"), (4.0, "Moyen"), (8.0, "Épais")];
/// Marge autour de l'image dans la toile.
const MARGIN: f64 = 16.0;
/// Paliers de zoom des boutons − et + (et ⌘− ⌘+).
const ZOOM_STEPS: [f64; 13] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 8.0,
];

/// Palier suivant (`up`) ou précédent à partir du zoom courant.
fn zoom_step(current: f64, up: bool) -> f64 {
    if up {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|z| *z > current + 0.001)
            .unwrap_or(8.0)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|z| *z < current - 0.001)
            .unwrap_or(0.1)
    }
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// Raccourci ⌘ traité : l'export se fait hors de l'emprunt de l'éditeur.
enum Command {
    Done,
    Copy,
    Save,
}

/// Ce que fait la souris en cours.
enum Drag {
    None,
    /// Tracé d'un nouvel objet (ou du recadrage) depuis `start`.
    Creating {
        start: Point,
    },
    /// Déplacement de l'objet sélectionné ; `recorded` : état d'avant mémorisé.
    Moving {
        last: Point,
        recorded: bool,
    },
    Resizing {
        recorded: bool,
    },
    /// Un coin de la sélection de recadrage suit la souris ; `fixed` : coin opposé.
    CropCorner {
        fixed: Point,
    },
}

struct State {
    doc: Document,
    history: History,
    tool: Tool,
    color: Rgba,
    width: f64,
    filled: bool,
    /// Suite des pastilles, une par couleur (champ Numéro, ⌥↓ pour 1).
    numbering: Numbering,
    selected: Option<usize>,
    drag: Drag,
    /// Objet en cours de tracé (ou recadrage en cours).
    live: Option<Item>,
    /// Sélection de recadrage tracée, en attente de ↩ (ou du bouton Recadrer).
    crop_selection: Option<Frame>,
    image: Retained<NSImage>,
    cg: CFRetained<CGImage>,
    /// L'image telle que capturée ; `cg` et `image` en sont la version tournée.
    original: CFRetained<CGImage>,
    /// Rotation de `cg` : la refaire quand le document en demande une autre.
    turns: u8,
    scale: f64,
    project: PathBuf,
    /// Texte en cours de saisie.
    text: Option<TextEdit>,
}

/// Champ de saisie d'un texte, où il ira, et le texte posé qu'il modifie
/// (retiré du document le temps de la saisie, avec sa place).
struct TextEdit {
    field: Retained<NSTextField>,
    origin: Point,
    original: Option<(usize, Item)>,
}

struct Editor {
    window: Retained<NSWindow>,
    canvas: Retained<Canvas>,
    scroll: Retained<NSScrollView>,
    tools: Retained<NSSegmentedControl>,
    color: Retained<NSColorWell>,
    zoom_control: Retained<NSSegmentedControl>,
    /// Fin d'un pincement : le pourcentage affiché suit.
    _magnify: toolbox_kit::system::Observer,
    state: State,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<EditorTarget>>> = const { RefCell::new(None) };
    /// Contrôles de la barre d'outils, par identifiant d'élément.
    static TOOLBAR_VIEWS: RefCell<Vec<(&'static str, Retained<NSView>)>> = const { RefCell::new(Vec::new()) };
    /// Champ et flèches du prochain numéro de pastille.
    static NUMBER_CONTROLS: RefCell<Option<(Retained<NSTextField>, Retained<NSStepper>)>> = const { RefCell::new(None) };
}

// --- Barre d'outils : identifiants et libellés --------------------------------------

const ITEM_TOOLS: &str = "nff.tools";
const ITEM_COLOR: &str = "nff.color";
const ITEM_WIDTH: &str = "nff.width";
const ITEM_FILLED: &str = "nff.filled";
const ITEM_CROP: &str = "nff.crop";
const ITEM_NUMBER: &str = "nff.number";
const ITEM_ROTATE: &str = "nff.rotate";
const ITEM_ZOOM: &str = "nff.zoom";
const ITEM_HISTORY: &str = "nff.history";
const ITEM_SHARE: &str = "nff.share";
const ITEM_COPY: &str = "nff.copy";
const ITEM_SAVE: &str = "nff.save";
const ITEM_SIDEBAR: &str = "nff.sidebar";

/// Libellé (barre personnalisée, palette) et symbole de remplacement de chaque élément.
fn item_info(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        ITEM_TOOLS => ("Outils", "pencil.and.outline"),
        ITEM_COLOR => ("Couleur", "paintpalette"),
        ITEM_WIDTH => ("Épaisseur", "lineweight"),
        ITEM_FILLED => ("Rempli", "square.fill"),
        ITEM_CROP => ("Recadrer", "crop"),
        ITEM_NUMBER => ("Numéro", "number"),
        ITEM_ROTATE => ("Pivoter", "rotate.right"),
        ITEM_ZOOM => ("Zoom", "plus.magnifyingglass"),
        ITEM_HISTORY => ("Annuler / Rétablir", "arrow.uturn.backward"),
        ITEM_SHARE => ("Partager", "square.and.arrow.up"),
        ITEM_COPY => ("Copier", "doc.on.doc"),
        ITEM_SAVE => ("Enregistrer", "square.and.arrow.down"),
        ITEM_SIDEBAR => ("Historique", "sidebar.left"),
        _ => return None,
    })
}

/// Barre par défaut : trois groupes (dessin · affichage et historique · sortie).
fn default_items() -> Vec<&'static str> {
    // Espaces : identifiants système (NSToolbarFlexibleSpaceItemIdentifier…).
    vec![
        ITEM_SIDEBAR,
        ITEM_TOOLS,
        ITEM_COLOR,
        ITEM_WIDTH,
        ITEM_FILLED,
        ITEM_NUMBER,
        ITEM_CROP,
        "NSToolbarFlexibleSpaceItem",
        ITEM_ROTATE,
        ITEM_ZOOM,
        ITEM_HISTORY,
        "NSToolbarSpaceItem",
        ITEM_SHARE,
        ITEM_COPY,
        ITEM_SAVE,
    ]
}

fn identifiers(ids: &[&str]) -> Retained<NSArray<NSString>> {
    let strings: Vec<Retained<NSString>> = ids.iter().map(|id| ns(id)).collect();
    NSArray::from_retained_slice(&strings)
}

/// Fabrique un élément de la barre. `live` : pour la barre (le vrai contrôle) ;
/// sinon pour la palette de personnalisation (une icône et un libellé).
fn make_item(
    mtm: MainThreadMarker,
    target: &EditorTarget,
    id: &str,
    live: bool,
) -> Option<Retained<NSToolbarItem>> {
    let (label, symbol) = item_info(id)?;
    if id == ITEM_SHARE {
        // Le bouton Partager standard de macOS (AirDrop, Mail, Messages…).
        let share = objc2_app_kit::NSSharingServicePickerToolbarItem::initWithItemIdentifier(
            objc2_app_kit::NSSharingServicePickerToolbarItem::alloc(mtm),
            &ns(id),
        );
        share.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));
        share.setLabel(&ns(label));
        share.setPaletteLabel(&ns(label));
        share.setToolTip(Some(&ns("Partager l'image annotée")));
        share.setVisibilityPriority(objc2_app_kit::NSToolbarItemVisibilityPriorityHigh);
        return Some(Retained::into_super(share));
    }
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(id));
    item.setLabel(&ns(label));
    item.setPaletteLabel(&ns(label));
    let view = live
        .then(|| {
            TOOLBAR_VIEWS.with(|v| {
                v.borrow()
                    .iter()
                    .find(|(k, _)| *k == id)
                    .map(|(_, view)| view.clone())
            })
        })
        .flatten();
    match (id, view) {
        (_, Some(view)) => item.setView(Some(&view)),
        (ITEM_SIDEBAR, None) => {
            item.setImage(
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &ns(symbol),
                    Some(&ns(label)),
                )
                .as_deref(),
            );
            item.setBordered(true);
            item.setToolTip(Some(&ns("Afficher ou masquer l'historique (⌃⌘S)")));
            // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(sel!(toggleHistory:)));
            }
        }
        (ITEM_ROTATE, None) => {
            item.setImage(
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &ns(symbol),
                    Some(&ns("Pivoter à droite")),
                )
                .as_deref(),
            );
            item.setBordered(true);
            item.setToolTip(Some(&ns("Pivoter à droite (⌘R) ; ⌥ clic : à gauche (⌘L)")));
            // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(sel!(rotateClicked:)));
            }
        }
        (ITEM_COPY | ITEM_SAVE, None) => {
            item.setImage(
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &ns(symbol),
                    Some(&ns(label)),
                )
                .as_deref(),
            );
            item.setBordered(true);
            // SAFETY: la cible vit aussi longtemps que l'app ; les actions existent.
            unsafe {
                item.setTarget(Some(target));
                item.setAction(Some(if id == ITEM_SAVE {
                    sel!(saveImage:)
                } else {
                    sel!(copyImage:)
                }));
            }
            if id == ITEM_SAVE {
                // L'action principale, mise en valeur et à droite (HIG, Toolbars).
                item.setStyle(NSToolbarItemStyle::Prominent);
                item.setToolTip(Some(&ns("Enregistrer l'image annotée (⌘S)")));
            } else {
                item.setToolTip(Some(&ns("Copier l'image annotée (⌘C)")));
            }
        }
        (_, None) => item.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &ns(symbol),
                Some(&ns(label)),
            )
            .as_deref(),
        ),
    }
    // Fenêtre étroite : la sortie et les outils restent, épaisseur et « Rempli »
    // passent les premiers dans le menu de débordement.
    item.setVisibilityPriority(match id {
        ITEM_SAVE | ITEM_COPY | ITEM_TOOLS | ITEM_HISTORY => {
            objc2_app_kit::NSToolbarItemVisibilityPriorityHigh
        }
        ITEM_WIDTH | ITEM_FILLED => objc2_app_kit::NSToolbarItemVisibilityPriorityLow,
        _ => objc2_app_kit::NSToolbarItemVisibilityPriorityStandard,
    });
    // « Recadrer » n'apparaît qu'avec une sélection de recadrage.
    if live && id == ITEM_CROP {
        item.setHidden(true);
    }
    // Le numéro n'apparaît qu'avec l'outil Numéros.
    if live && id == ITEM_NUMBER {
        let numbering = with_editor(|e| e.state.tool == Tool::Number).unwrap_or(false);
        item.setHidden(!numbering);
    }
    Some(item)
}

/// Champ du prochain numéro de pastille, avec ses flèches (⌥ + flèche du bas : 1).
fn number_control(mtm: MainThreadMarker, target: &EditorTarget) -> Retained<NSView> {
    let field = NSTextField::textFieldWithString(&ns("1"), mtm);
    field.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    field.setToolTip(Some(&ns(
        "Numéro de la prochaine pastille, pour la couleur en cours (chaque couleur a sa suite)",
    )));
    let stepper = NSStepper::new(mtm);
    stepper.setMinValue(1.0);
    stepper.setMaxValue(999.0);
    stepper.setIntValue(1);
    stepper.setAutorepeat(true);
    stepper.setToolTip(Some(&ns(
        "Numéro suivant ou précédent ; ⌥ + flèche du bas : repartir de 1",
    )));
    // SAFETY: la cible vit aussi longtemps que l'éditeur (TARGET).
    unsafe {
        field.setTarget(Some(target));
        field.setAction(Some(sel!(numberTyped:)));
        stepper.setTarget(Some(target));
        stepper.setAction(Some(sel!(numberStepped:)));
    }
    field
        .widthAnchor()
        .constraintEqualToConstant(40.0)
        .setActive(true);
    let row = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*field as &NSView, &*stepper]),
        mtm,
    );
    row.setSpacing(2.0);
    NUMBER_CONTROLS.with(|c| *c.borrow_mut() = Some((field, stepper)));
    Retained::into_super(row)
}

/// Garde le texte en cours de saisie, avant de quitter.
pub fn keep_text() {
    with_editor(Editor::commit_text);
}

fn with_editor<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR
        .try_with(|cell| {
            cell.try_borrow_mut()
                .ok()
                .and_then(|mut e| e.as_mut().map(f))
        })
        .ok()
        .flatten()
}

/// Dossier des projets : `~/Library/Application Support/com.skstudio.nff/projects/`.
fn projects_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Application Support")
        .join(nff_core::BUNDLE_ID)
        .join("projects")
}

// --- Toile --------------------------------------------------------------------------

define_class!(
    // SAFETY: sous-classe de NSView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFEditorCanvas"]
    struct Canvas;

    impl Canvas {
        // La molette est interceptée (zoom ⌥) puis rendue à AppKit : le
        // « défilement réactif » de macOS (bords préparés d'avance, suivi fluide du
        // trackpad) reste possible. Sans cette déclaration, AppKit le coupe.
        #[unsafe(method(isCompatibleWithResponsiveScrolling))]
        fn compatible_with_responsive_scrolling() -> bool {
            true
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // VoiceOver : la toile est une image décrite (nombre d'objets, sélection).
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method(accessibilityRole))]
        fn accessibility_role(&self) -> *mut NSString {
            Retained::autorelease_return(ns("AXImage"))
        }

        #[unsafe(method(accessibilityLabel))]
        fn accessibility_label(&self) -> *mut NSString {
            let label = with_editor(|e| e.accessibility_label())
                .unwrap_or_else(|| "Capture annotée".to_owned());
            Retained::autorelease_return(ns(&label))
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let started = std::time::Instant::now();
            let done = with_editor(|e| e.draw(dirty)).is_some();
            // Dessin demandé pendant une modification : on le refait juste après,
            // sinon la toile garderait ce qu'elle montrait avant.
            if !done {
                toolbox_kit::system::on_main_thread(|| {
                    with_editor(|e| e.canvas.setNeedsDisplay(true));
                });
            }
            if std::env::var_os("NFF_DEV_PAN").is_some() {
                tracing::info!(
                    ms = started.elapsed().as_secs_f64() * 1000.0,
                    hauteur = dirty.size.height.round(),
                    largeur = dirty.size.width.round(),
                    "dessin"
                );
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let clicks = event.clickCount();
            with_editor(|e| e.mouse_down(p, clicks));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
            with_editor(|e| e.mouse_dragged(p, shift));
            // Tracé au bord d'une image zoomée : la vue suit.
            self.autoscroll(event);
        }

        // ⌥ (réglable) + molette ou glisser à deux doigts : zoom sous le pointeur.
        // Sinon : défilement normal (haut/bas, ⇧ ou deux doigts pour le côté).
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            if !with_editor(|e| e.wheel_zoom(event, p)).unwrap_or(false) {
                // SAFETY: implémentation de NSResponder, même signature.
                let () = unsafe { msg_send![super(self), scrollWheel: event] };
            }
        }

        // Clic molette maintenu + déplacement de la souris : l'image suit la main.
        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                objc2_app_kit::NSCursor::closedHandCursor().push();
            }
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                with_editor(|e| e.pan(event.deltaX(), event.deltaY()));
            }
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                objc2_app_kit::NSCursor::pop_class();
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            with_editor(Editor::mouse_up);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = with_editor(|e| e.key(event)).unwrap_or(false);
            if !handled {
                // SAFETY: appel de l'implémentation de NSResponder, même signature.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        // ⌘Z, ⇧⌘Z, ⌘C, ⌘S.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            match with_editor(|e| e.command(event)).flatten() {
                Some(Command::Done) => return Bool::YES,
                Some(Command::Copy) => {
                    copy_export();
                    return Bool::YES;
                }
                Some(Command::Save) => {
                    save_export();
                    return Bool::YES;
                }
                None => {}
            }
            // SAFETY: appel de l'implémentation de NSView, même signature.
            unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

// --- Vue de défilement centrée -------------------------------------------------------

define_class!(
    // SAFETY: sous-classe de NSClipView sans état ni `Drop`, thread principal.
    #[unsafe(super(NSClipView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFCenteringClipView"]
    struct CenteringClip;

    impl CenteringClip {
        // Image plus petite que la fenêtre : centrée plutôt que collée en haut à gauche.
        #[unsafe(method(constrainBoundsRect:))]
        fn constrain_bounds_rect(&self, proposed: NSRect) -> NSRect {
            // SAFETY: implémentation de NSClipView, même signature.
            let mut rect: NSRect = unsafe { msg_send![super(self), constrainBoundsRect: proposed] };
            if let Some(document) = self.documentView() {
                let frame = document.frame();
                if rect.size.width > frame.size.width {
                    rect.origin.x = frame.origin.x + (frame.size.width - rect.size.width) / 2.0;
                }
                if rect.size.height > frame.size.height {
                    rect.origin.y = frame.origin.y + (frame.size.height - rect.size.height) / 2.0;
                }
            }
            rect
        }
    }
);

// --- Cible de la barre d'outils -----------------------------------------------------

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFEditorTarget"]
    struct EditorTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for EditorTarget {}

    // SAFETY: signatures conformes à NSToolbarDelegate.
    unsafe impl NSToolbarDelegate for EditorTarget {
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

    // SAFETY: NSSharingServicePickerDelegate n'a que des méthodes facultatives.
    unsafe impl NSSharingServicePickerDelegate for EditorTarget {}

    // SAFETY: signature conforme à NSSharingServicePickerToolbarItemDelegate.
    unsafe impl NSSharingServicePickerToolbarItemDelegate for EditorTarget {
        // L'image annotée, exportée en PNG à l'instant du clic.
        #[unsafe(method(itemsForSharingServicePickerToolbarItem:))]
        fn items_for_sharing(
            &self,
            _item: &objc2_app_kit::NSSharingServicePickerToolbarItem,
        ) -> *mut NSArray {
            Retained::autorelease_return(share_items())
        }
    }

    // SAFETY: signature conforme à NSMenuDelegate.
    unsafe impl NSMenuDelegate for EditorTarget {
        // Menu Fichier : « Partager » refait avec l'image du moment.
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            refresh_share_menu(MainThreadMarker::from(self), menu);
        }
    }

    // SAFETY: signature conforme à NSWindowDelegate.
    unsafe impl NSWindowDelegate for EditorTarget {
        // Éditeur fermé : NFF redevient une app de barre des menus.
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &objc2_foundation::NSNotification) {
            // Un texte en cours de saisie est gardé.
            with_editor(Editor::commit_text);
            leave_editor_mode(MainThreadMarker::from(self));
        }
    }

    impl EditorTarget {
        #[unsafe(method(toggleHistory:))]
        fn toggle_history(&self, _sender: Option<&AnyObject>) {
            toggle_sidebar();
        }

        #[unsafe(method(toolChanged:))]
        fn tool_changed(&self, sender: &NSSegmentedControl) {
            if let Some(tool) = Tool::ALL.get(sender.selectedSegment().max(0) as usize).copied() {
                with_editor(|e| e.set_tool(tool));
            }
        }

        #[unsafe(method(colorChanged:))]
        fn color_changed(&self, sender: &NSColorWell) {
            let Some(c) = sender.color().colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace()) else {
                return;
            };
            let color = Rgba { r: c.redComponent(), g: c.greenComponent(), b: c.blueComponent(), a: 1.0 };
            with_editor(|e| e.set_color(color));
        }

        #[unsafe(method(widthChanged:))]
        fn width_changed(&self, sender: &NSPopUpButton) {
            if let Some((width, _)) = WIDTHS.get(sender.indexOfSelectedItem().max(0) as usize).copied() {
                with_editor(|e| e.set_width(width));
            }
        }

        #[unsafe(method(restartNumbers:))]
        fn restart_numbers(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::restart_numbers);
        }

        #[unsafe(method(numberStepped:))]
        fn number_stepped(&self, sender: &NSStepper) {
            let wanted = sender.intValue().max(1) as u32;
            // ⌥ + flèche du bas : retour à 1, quel que soit le numéro.
            let option = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option);
            with_editor(|e| {
                let current = e.current_number();
                e.set_next_number(if option && wanted < current { 1 } else { wanted });
            });
        }

        #[unsafe(method(numberTyped:))]
        fn number_typed(&self, sender: &NSTextField) {
            let typed = sender.stringValue().to_string();
            with_editor(|e| match typed.trim().parse::<u32>() {
                Ok(value) => e.set_next_number(value),
                // Saisie illisible : le champ reprend le numéro en cours.
                Err(_) => e.show_number(),
            });
        }

        #[unsafe(method(filledChanged:))]
        fn filled_changed(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            with_editor(|e| e.state.filled = on);
        }

        #[unsafe(method(undoEdit:))]
        fn undo_edit(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::undo);
        }

        #[unsafe(method(redoEdit:))]
        fn redo_edit(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::redo);
        }

        #[unsafe(method(copyImage:))]
        fn copy_image(&self, _sender: Option<&AnyObject>) {
            copy_export();
        }

        #[unsafe(method(saveImage:))]
        fn save_image(&self, _sender: Option<&AnyObject>) {
            save_export();
        }

        #[unsafe(method(historyClicked:))]
        fn history_clicked(&self, sender: &NSSegmentedControl) {
            if sender.selectedSegment() == 0 {
                with_editor(Editor::undo);
            } else {
                with_editor(Editor::redo);
            }
        }

        #[unsafe(method(rotateLeft:))]
        fn rotate_left(&self, _sender: Option<&AnyObject>) {
            with_editor(|e| e.rotate(Turn::Left));
        }

        #[unsafe(method(rotateRight:))]
        fn rotate_right(&self, _sender: Option<&AnyObject>) {
            with_editor(|e| e.rotate(Turn::Right));
        }

        // Bouton de la barre : à droite ; à gauche avec ⌥ (comme Photos).
        #[unsafe(method(rotateClicked:))]
        fn rotate_clicked(&self, _sender: Option<&AnyObject>) {
            let option = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option);
            with_editor(|e| e.rotate(if option { Turn::Left } else { Turn::Right }));
        }

        #[unsafe(method(zoomIn:))]
        fn zoom_in(&self, _sender: Option<&AnyObject>) {
            with_editor(|e| e.set_zoom(zoom_step(e.zoom(), true)));
        }

        #[unsafe(method(zoomOut:))]
        fn zoom_out(&self, _sender: Option<&AnyObject>) {
            with_editor(|e| e.set_zoom(zoom_step(e.zoom(), false)));
        }

        #[unsafe(method(zoomActual:))]
        fn zoom_actual(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::actual_size);
        }

        #[unsafe(method(zoomFit:))]
        fn zoom_fit(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::fit_remembered);
        }

        #[unsafe(method(chooseTool:))]
        fn choose_tool(&self, sender: &NSMenuItem) {
            if let Some(tool) = Tool::ALL.get(sender.tag().max(0) as usize).copied() {
                with_editor(|e| e.set_tool(tool));
            }
        }

        #[unsafe(method(zoomClicked:))]
        fn zoom_clicked(&self, sender: &NSSegmentedControl) {
            let segment = sender.selectedSegment();
            with_editor(|e| match segment {
                0 => e.set_zoom(zoom_step(e.zoom(), false)),
                2 => e.set_zoom(zoom_step(e.zoom(), true)),
                _ if (e.zoom() - 1.0).abs() < 0.001 => e.fit_remembered(),
                _ => e.actual_size(),
            });
        }

        #[unsafe(method(applyCrop:))]
        fn apply_crop(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::apply_crop);
        }

        #[unsafe(method(textCommitted:))]
        fn text_committed(&self, _sender: Option<&AnyObject>) {
            with_editor(Editor::commit_text);
        }
    }
);

fn target(mtm: MainThreadMarker) -> Retained<EditorTarget> {
    TARGET.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                let this = EditorTarget::alloc(mtm).set_ivars(());
                // SAFETY: `init` de NSObject, appelé une seule fois.
                unsafe { msg_send![super(this), init] }
            })
            .clone()
    })
}

// --- Ouverture ----------------------------------------------------------------------

/// Ouvre l'éditeur sur une capture : un projet est créé (image d'origine copiée).
pub fn open_shot(
    mtm: MainThreadMarker,
    cg: &CGImage,
    points: NSSize,
    png: &Path,
) -> Result<(), String> {
    let stem = png
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "NFF".into());
    let dir = projects_dir().join(&stem);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::copy(png, dir.join("image.png")).map_err(|e| e.to_string())?;
    let doc = Document::new(points.width, points.height);
    std::fs::write(dir.join("annotations.json"), doc.to_json()).map_err(|e| e.to_string())?;
    show(mtm, CFRetained::from(cg), doc, dir);
    Ok(())
}

/// Rouvre le dernier projet, avec ses objets modifiables (⌃⇧L).
pub fn open_last(mtm: MainThreadMarker) -> Result<(), String> {
    let mut projects: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(projects_dir())
        .map_err(|_| "aucune capture annotée pour l'instant".to_owned())?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let json = entry.path().join("annotations.json");
            Some((json.metadata().ok()?.modified().ok()?, entry.path()))
        })
        .collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.0));
    let (_, dir) = projects
        .into_iter()
        .next()
        .ok_or("aucune capture annotée pour l'instant")?;
    open_project(mtm, dir)
}

fn open_project(mtm: MainThreadMarker, dir: PathBuf) -> Result<(), String> {
    let json = std::fs::read_to_string(dir.join("annotations.json")).map_err(|e| e.to_string())?;
    let doc = Document::from_json(&json).ok_or("projet illisible")?;
    let cg = crate::capture::load(&dir.join("image.png")).ok_or("image du projet illisible")?;
    show(mtm, cg, doc, dir);
    Ok(())
}

/// Rouvre une capture de l'historique : avec ses annotations s'il y en a, sinon
/// l'image nue.
pub fn open_capture(mtm: MainThreadMarker, png: &Path, points: NSSize) -> Result<(), String> {
    if let Some(stem) = png.file_stem() {
        let dir = projects_dir().join(stem);
        if dir.join("annotations.json").is_file() {
            return open_project(mtm, dir);
        }
    }
    let cg = crate::capture::load(png).ok_or("image illisible")?;
    open_shot(mtm, &cg, points, png)
}

fn show(mtm: MainThreadMarker, cg: CFRetained<CGImage>, doc: Document, project: PathBuf) {
    let points = NSSize::new(doc.width, doc.height);
    let original = cg;
    let turns = doc.turns;
    let cg = render::turned(&original, turns).unwrap_or_else(|| original.clone());
    let image = NSImage::initWithCGImage_size(NSImage::alloc(), &cg, points);
    let scale = CGImage::width(Some(&cg)) as f64 / doc.width.max(1.0);
    // Éditeur déjà ouvert : la nouvelle image prend la place de l'autre dans la même
    // fenêtre (passer d'une capture à l'autre dans l'historique est instantané).
    let name = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let reused = with_editor(|e| {
        // Texte en cours de saisie : gardé dans le projet qu'on quitte.
        e.commit_text();
        let st = &mut e.state;
        st.doc = doc.clone();
        st.history = History::default();
        st.selected = None;
        st.drag = Drag::None;
        st.live = None;
        st.crop_selection = None;
        st.image = image.clone();
        st.cg = cg.clone();
        st.original = original.clone();
        st.turns = turns;
        st.scale = scale;
        st.project = project.clone();
        e.window.setTitle(&ns(&name));
        e.window.clone()
    });
    if let Some(window) = reused {
        crate::history::set_sidebar_current(&name);
        with_editor(|e| {
            e.set_crop_selection(None);
            e.show_from_start();
        });
        // Rouvert après une fermeture : ses menus et son icône du Dock reviennent.
        enter_editor_mode(mtm, &target(mtm));
        bring_to_front(mtm, &window);
        insist_on_front();
        return;
    }
    let previous: Option<NSRect> = None;
    let target = target(mtm);
    let (window, canvas, scroll, tools, color, zoom_control) =
        build_window(mtm, &target, points, &project);
    // SAFETY: constante AppKit fournie par le système.
    let magnify = toolbox_kit::system::observe(
        &toolbox_kit::system::default_center(),
        unsafe { objc2_app_kit::NSScrollViewDidEndLiveMagnifyNotification },
        Some(scroll.as_ref()),
        || {
            with_editor(|e| e.show_zoom());
        },
    );
    let state = State {
        doc,
        history: History::default(),
        tool: Tool::Arrow,
        color: Rgba::RED,
        width: 4.0,
        filled: false,
        numbering: Numbering::default(),
        selected: None,
        drag: Drag::None,
        live: None,
        crop_selection: None,
        image,
        cg,
        original,
        turns,
        scale,
        project,
        text: None,
    };
    EDITOR.with(|cell| {
        *cell.borrow_mut() = Some(Editor {
            window: window.clone(),
            canvas: canvas.clone(),
            scroll,
            tools,
            color,
            zoom_control,
            _magnify: magnify,
            state,
        });
    });
    if let Some(frame) = previous {
        window.setFrame_display(frame, false);
    }
    enter_editor_mode(mtm, &target);
    bring_to_front(mtm, &window);
    insist_on_front();
    window.makeFirstResponder(Some(&canvas));
    window.layoutIfNeeded();
    with_editor(|e| {
        e.sync_canvas(true);
        if crate::prefs::editor_actual_size() {
            e.set_zoom(1.0);
        }
        e.scroll_to_top();
    });
    // Développement : défilement simulé (mesure de la fluidité du dessin).
    if std::env::var_os("NFF_DEV_PAN").is_some() {
        std::mem::forget(toolbox_kit::system::after(1.0, dev_pan));
    }
}

/// Ce que construit `build_window` : fenêtre, toile, vue défilante, outils,
/// nuancier, zoom.
type Parts = (
    Retained<NSWindow>,
    Retained<Canvas>,
    Retained<NSScrollView>,
    Retained<NSSegmentedControl>,
    Retained<NSColorWell>,
    Retained<NSSegmentedControl>,
);

/// Segmenté d'icônes (symboles), avec libellé d'accessibilité et info-bulle.
fn symbol_segments(
    mtm: MainThreadMarker,
    target: &EditorTarget,
    segments: &[(&str, &str)],
    tracking: NSSegmentSwitchTracking,
    action: objc2::runtime::Sel,
) -> Retained<NSSegmentedControl> {
    let images: Vec<Retained<NSImage>> = segments
        .iter()
        .map(|(symbol, tip)| {
            NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), Some(&ns(tip)))
                .unwrap_or_default()
        })
        .collect();
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    let control = unsafe {
        NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
            &NSArray::from_retained_slice(&images),
            tracking,
            Some(target),
            Some(action),
            mtm,
        )
    };
    for (i, (_, tip)) in segments.iter().enumerate() {
        control.setToolTip_forSegment(Some(&ns(tip)), i as isize);
    }
    control
}

fn new_canvas(mtm: MainThreadMarker) -> Retained<Canvas> {
    let canvas = Canvas::alloc(mtm).set_ivars(());
    // SAFETY: initialiseur désigné de NSView.
    let canvas: Retained<Canvas> = unsafe { msg_send![super(canvas), initWithFrame: NSRect::ZERO] };
    // Depuis macOS 14 une vue ne coupe plus son dessin à ses bords : on le demande.
    canvas.setClipsToBounds(true);
    canvas
}

fn build_window(
    mtm: MainThreadMarker,
    target: &EditorTarget,
    points: NSSize,
    project: &Path,
) -> Parts {
    // Outils : icônes, info-bulle avec la touche.
    let tool_segments: Vec<(&str, String)> = Tool::ALL
        .iter()
        .map(|t| {
            (
                t.symbol(),
                format!("{} ({})", t.label(), t.key().to_ascii_uppercase()),
            )
        })
        .collect();
    let tool_refs: Vec<(&str, &str)> = tool_segments
        .iter()
        .map(|(s, t)| (*s, t.as_str()))
        .collect();
    let tools = symbol_segments(
        mtm,
        target,
        &tool_refs,
        NSSegmentSwitchTracking::SelectOne,
        sel!(toolChanged:),
    );
    tools.setSelectedSegment(
        Tool::ALL
            .iter()
            .position(|t| *t == Tool::Arrow)
            .unwrap_or(0) as isize,
    );

    let color = NSColorWell::new(mtm);
    // Pastille compacte (un clic ouvre le nuancier), comme dans les barres d'Apple.
    color.setColorWellStyle(objc2_app_kit::NSColorWellStyle::Minimal);
    color.setColor(&render::ns_color(Rgba::RED));
    color.setToolTip(Some(&ns("Couleur des annotations")));
    // SAFETY: idem.
    unsafe {
        color.setTarget(Some(target));
        color.setAction(Some(sel!(colorChanged:)));
    }
    let width =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for (_, label) in WIDTHS {
        width.addItemWithTitle(&ns(label));
    }
    width.selectItemAtIndex(1);
    width.setToolTip(Some(&ns("Épaisseur du trait")));
    // SAFETY: idem.
    unsafe {
        width.setTarget(Some(target));
        width.setAction(Some(sel!(widthChanged:)));
    }
    // SAFETY: idem.
    let (filled, crop) = unsafe {
        (
            NSButton::checkboxWithTitle_target_action(
                &ns("Rempli"),
                Some(target),
                Some(sel!(filledChanged:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns("Recadrer"),
                Some(target),
                Some(sel!(applyCrop:)),
                mtm,
            ),
        )
    };
    let number = number_control(mtm, target);
    filled.setState(NSControlStateValueOff);
    filled.setToolTip(Some(&ns("Formes pleines ; flou devient pixellisation")));
    // ↩ applique le recadrage : bouton par défaut de la fenêtre.
    crop.setKeyEquivalent(&ns("\r"));
    crop.setToolTip(Some(&ns("Appliquer le recadrage (↩) ; ⎋ abandonne")));

    let history = symbol_segments(
        mtm,
        target,
        &[
            ("arrow.uturn.backward", "Annuler (⌘Z)"),
            ("arrow.uturn.forward", "Rétablir (⇧⌘Z)"),
        ],
        NSSegmentSwitchTracking::Momentary,
        sel!(historyClicked:),
    );
    // Zoom : −, pourcentage (clic : 100 % ↔ ajusté), +.
    let zoom = symbol_segments(
        mtm,
        target,
        &[
            ("minus.magnifyingglass", "Zoom arrière (⌘−)"),
            ("", "Taille réelle ou ajustée (⌘0, ⌘9)"),
            ("plus.magnifyingglass", "Zoom avant (⌘+)"),
        ],
        NSSegmentSwitchTracking::Momentary,
        sel!(zoomClicked:),
    );
    zoom.setLabel_forSegment(&ns("100 %"), 1);
    zoom.setWidth_forSegment(58.0, 1);

    TOOLBAR_VIEWS.with(|v| {
        *v.borrow_mut() = vec![
            (
                ITEM_TOOLS,
                Retained::into_super(Retained::into_super(tools.clone())),
            ),
            (
                ITEM_COLOR,
                Retained::into_super(Retained::into_super(color.clone())),
            ),
            (
                ITEM_WIDTH,
                Retained::into_super(Retained::into_super(Retained::into_super(width))),
            ),
            (
                ITEM_FILLED,
                Retained::into_super(Retained::into_super(filled)),
            ),
            (ITEM_CROP, Retained::into_super(Retained::into_super(crop))),
            (ITEM_NUMBER, number),
            (
                ITEM_ZOOM,
                Retained::into_super(Retained::into_super(zoom.clone())),
            ),
            (
                ITEM_HISTORY,
                Retained::into_super(Retained::into_super(history)),
            ),
        ];
    });

    let canvas = new_canvas(mtm);
    // La toile dans une vue défilante zoomable (pincement, ⌘0, ⌘9, ⌘+, ⌘−),
    // centrée quand elle est plus petite que la fenêtre.
    let clip = CenteringClip::alloc(mtm).set_ivars(());
    // SAFETY: initialiseur désigné de NSClipView (NSView).
    let clip: Retained<CenteringClip> =
        unsafe { msg_send![super(clip), initWithFrame: NSRect::ZERO] };
    let scroll = NSScrollView::new(mtm);
    scroll.setContentView(&clip);
    scroll.setDocumentView(Some(&canvas));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setAllowsMagnification(true);
    scroll.setMinMagnification(0.05);
    scroll.setMaxMagnification(8.0);
    scroll.setBackgroundColor(&objc2_app_kit::NSColor::underPageBackgroundColor());

    // Taille : l'image entière si elle tient, sinon 80 % de l'écran.
    let screen =
        toolbox_kit::floating_panel::screen_under_mouse(mtm).map(|s| s.visibleFrame().size);
    let max = screen.unwrap_or(NSSize::new(1440.0, 900.0));
    let size = NSSize::new(
        (points.width + 2.0 * MARGIN).clamp(1240.0_f64.min(max.width * 0.8), max.width * 0.8),
        (points.height + 2.0 * MARGIN).clamp(420.0, max.height * 0.8),
    );
    // SAFETY: initialiseur désigné de NSWindow.
    let window: Retained<NSWindow> = unsafe {
        msg_send![
            NSWindow::alloc(mtm),
            initWithContentRect: NSRect::new(NSPoint::ZERO, size),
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
    // S'ouvre sur l'espace où l'on travaille, pas sur celui où NFF a ouvert une fenêtre avant.
    window.setCollectionBehavior(objc2_app_kit::NSWindowCollectionBehavior::MoveToActiveSpace);
    let name = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    window.setTitle(&ns(&name));
    window.setSubtitle(&ns("Annoter"));
    // Historique à gauche (masquable, ⌃⌘S), l'image à droite.
    let sidebar = crate::history::sidebar(mtm, &name);
    sidebar
        .widthAnchor()
        .constraintGreaterThanOrEqualToConstant(200.0)
        .setActive(true);
    let split = objc2_app_kit::NSSplitView::new(mtm);
    split.setVertical(true);
    split.setDividerStyle(objc2_app_kit::NSSplitViewDividerStyle::Thin);
    split.addSubview(&sidebar);
    split.addSubview(&scroll);
    // La barre latérale garde sa largeur quand la fenêtre change de taille.
    split.setHoldingPriority_forSubviewAtIndex(260.0, 0);
    split.setHoldingPriority_forSubviewAtIndex(240.0, 1);
    sidebar.setHidden(!crate::prefs::editor_shows_history());
    window.setContentView(Some(&split));
    if !sidebar.isHidden() {
        split.setPosition_ofDividerAtIndex(260.0, 0);
    }
    window.setContentMinSize(NSSize::new(640.0, 360.0));
    // Vraie barre d'outils macOS, personnalisable (clic droit > Personnaliser).
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("nff.editor.2"));
    toolbar.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));
    toolbar.setAllowsUserCustomization(true);
    toolbar.setAutosavesConfiguration(true);
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setToolbar(Some(&toolbar));
    // Une barre personnalisée avant l'arrivée du numéro ne le contient pas :
    // on l'ajoute une fois, devant « Recadrer ».
    if !crate::prefs::number_item_offered() {
        crate::prefs::set_number_item_offered();
        let items = toolbar.items();
        let ids: Vec<String> = items
            .iter()
            .map(|item| item.itemIdentifier().to_string())
            .collect();
        if !ids.iter().any(|id| id == ITEM_NUMBER) {
            let at = ids
                .iter()
                .position(|id| id == ITEM_CROP)
                .unwrap_or(ids.len());
            toolbar.insertItemWithItemIdentifier_atIndex(&ns(ITEM_NUMBER), at as isize);
        }
    }
    // De même pour la rotation, devant le zoom.
    if !crate::prefs::rotate_item_offered() {
        crate::prefs::set_rotate_item_offered();
        let ids: Vec<String> = toolbar
            .items()
            .iter()
            .map(|item| item.itemIdentifier().to_string())
            .collect();
        if !ids.iter().any(|id| id == ITEM_ROTATE) {
            let at = ids
                .iter()
                .position(|id| id == ITEM_ZOOM)
                .unwrap_or(ids.len());
            toolbar.insertItemWithItemIdentifier_atIndex(&ns(ITEM_ROTATE), at as isize);
        }
    }
    window.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));
    window.center();
    (window, canvas, scroll, tools, color, zoom)
}

/// Montre ou cache l'historique à gauche ; le choix est retenu.
fn toggle_sidebar() {
    let Some(window) = with_editor(|e| e.window.clone()) else {
        return;
    };
    let Some(split) = window
        .contentView()
        .and_then(|v| v.downcast::<objc2_app_kit::NSSplitView>().ok())
    else {
        return;
    };
    let Some(sidebar) = split.subviews().iter().next() else {
        return;
    };
    let show = sidebar.isHidden();
    sidebar.setHidden(!show);
    split.adjustSubviews();
    if show {
        split.setPosition_ofDividerAtIndex(260.0, 0);
    }
    crate::prefs::set_editor_shows_history(show);
}

fn dev_pan() {
    thread_local! {
        static STEPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    thread_local! {
        static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    }
    let now = std::time::Instant::now();
    if let Some(last) = LAST.with(|l| l.replace(Some(now))) {
        tracing::info!(
            ms = now.duration_since(last).as_secs_f64() * 1000.0,
            "intervalle"
        );
    }
    let n = STEPS.with(|s| s.replace(s.get() + 1));
    if n < 60 {
        with_editor(|e| e.pan(0.0, -40.0));
        std::mem::forget(toolbox_kit::system::after(0.03, dev_pan));
    }
}

// --- Barre des menus de l'éditeur ---------------------------------------------------

/// Éditeur ouvert : NFF passe au premier plan comme une app ordinaire (icône du
/// Dock, barre des menus) avec ses menus Fichier, Présentation et Outils.
fn enter_editor_mode(mtm: MainThreadMarker, target: &EditorTarget) {
    use toolbox_kit::main_menu;
    // Menus déjà là : l'éditeur était ouvert.
    if EDITOR_MODE.with(|m| m.replace(true)) {
        return;
    }
    let item =
        |title: &str, action: objc2::runtime::Sel, key: &str, modifiers: NSEventModifierFlags| {
            let item = toolbox_kit::menu_bar::menu_item(mtm, title, Some(action), key);
            item.setKeyEquivalentModifierMask(modifiers);
            // SAFETY: la cible vit aussi longtemps que l'app.
            unsafe { item.setTarget(Some(target)) };
            item
        };
    let cmd = NSEventModifierFlags::Command;
    let file = NSMenu::new(mtm);
    file.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));
    file.addItem(&item(
        "Enregistrer l'image annotée",
        sel!(saveImage:),
        "s",
        cmd,
    ));
    file.addItem(&item(
        "Copier l'image annotée",
        sel!(copyImage:),
        "c",
        cmd | NSEventModifierFlags::Option,
    ));
    let view = NSMenu::new(mtm);
    view.addItem(&item(
        "Afficher ou masquer l'historique",
        sel!(toggleHistory:),
        "s",
        cmd | NSEventModifierFlags::Control,
    ));
    view.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
    view.addItem(&item("Zoom avant", sel!(zoomIn:), "+", cmd));
    view.addItem(&item("Zoom arrière", sel!(zoomOut:), "-", cmd));
    view.addItem(&item("Taille réelle", sel!(zoomActual:), "0", cmd));
    view.addItem(&item("Ajuster à la fenêtre", sel!(zoomFit:), "9", cmd));
    let tools = NSMenu::new(mtm);
    for (i, tool) in Tool::ALL.iter().enumerate() {
        // Touche affichée dans le titre : un raccourci sans modificateur
        // intercepterait la frappe dans le champ Texte.
        let entry = item(
            &format!("{} ({})", tool.label(), tool.key().to_ascii_uppercase()),
            sel!(chooseTool:),
            "",
            NSEventModifierFlags::empty(),
        );
        entry.setTag(i as isize);
        tools.addItem(&entry);
    }
    tools.addItem(&NSMenuItem::separatorItem(mtm));
    tools.addItem(&item(
        "Recommencer les numéros à 1 (⌥↓)",
        sel!(restartNumbers:),
        "",
        NSEventModifierFlags::empty(),
    ));
    tools.addItem(&NSMenuItem::separatorItem(mtm));
    tools.addItem(&item("Pivoter à gauche", sel!(rotateLeft:), "l", cmd));
    tools.addItem(&item("Pivoter à droite", sel!(rotateRight:), "r", cmd));
    main_menu::add_menu(mtm, "Fichier", &file);
    main_menu::add_menu(mtm, "Présentation", &view);
    main_menu::add_menu(mtm, "Outils", &tools);
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Regular);
}

thread_local! {
    /// Les menus de l'éditeur sont en place.
    static EDITOR_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FRONT_RETRY: RefCell<Option<toolbox_kit::system::Timer>> = const { RefCell::new(None) };
}

/// Met l'éditeur devant, sur l'espace actif. Lancée depuis la barre ou un
/// raccourci, NFF n'est pas l'app active : `activate()` (coopératif) serait
/// ignoré et la fenêtre resterait cachée derrière l'app courante. L'éditeur
/// répond à une demande explicite : on prend donc la main.
/// Le passage en app ordinaire n'est pas immédiat : on insiste un instant après.
fn insist_on_front() {
    FRONT_RETRY.with(|t| {
        *t.borrow_mut() = Some(toolbox_kit::system::after(0.15, || {
            let mtm = MainThreadMarker::new().expect("thread principal");
            if let Some(window) = with_editor(|e| e.window.clone()) {
                bring_to_front(mtm, &window);
            }
        }));
    });
}

fn bring_to_front(mtm: MainThreadMarker, window: &NSWindow) {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    window.orderFrontRegardless();
    window.makeKeyAndOrderFront(None);
}

fn leave_editor_mode(mtm: MainThreadMarker) {
    EDITOR_MODE.with(|m| m.set(false));
    for title in ["Fichier", "Présentation", "Outils"] {
        toolbox_kit::main_menu::remove_menu(mtm, title);
    }
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}

/// Ce que l'on partage : l'image annotée, en PNG dans le cache (nom lisible).
fn share_items() -> Retained<NSArray> {
    let url = (|| {
        let (image, size) = exported()?;
        let png = crate::capture::png(&image, size)?;
        let name = with_editor(|e| {
            e.state
                .project
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .flatten()
        .unwrap_or_else(|| "NFF".into());
        let dir = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Library/Caches")
            .join(nff_core::BUNDLE_ID)
            .join("shared");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{name} (annotée).png"));
        std::fs::write(&path, png.to_vec()).ok()?;
        Some(objc2_foundation::NSURL::fileURLWithPath(&ns(
            &path.to_string_lossy()
        )))
    })();
    match url {
        Some(url) => NSArray::from_retained_slice(&[Retained::into_super(url).into()]),
        None => NSArray::new(),
    }
}

/// Étiquette de l'entrée « Partager » du menu Fichier.
const SHARE_TAG: isize = 77;

thread_local! {
    /// Le sélecteur derrière l'entrée « Partager » du menu (gardé en vie).
    static SHARE_PICKER: RefCell<Option<Retained<objc2_app_kit::NSSharingServicePicker>>> = const { RefCell::new(None) };
}

fn refresh_share_menu(mtm: MainThreadMarker, menu: &NSMenu) {
    if let Some(old) = menu.itemWithTag(SHARE_TAG) {
        menu.removeItem(&old);
    }
    // SAFETY: des URL de fichiers sont des éléments de partage valides.
    let picker = unsafe {
        objc2_app_kit::NSSharingServicePicker::initWithItems(
            objc2_app_kit::NSSharingServicePicker::alloc(),
            &share_items(),
        )
    };
    let item = picker.standardShareMenuItem(mtm);
    item.setTag(SHARE_TAG);
    menu.addItem(&item);
    SHARE_PICKER.with(|p| *p.borrow_mut() = Some(picker));
}

/// Nom d'un objet, pour VoiceOver.
fn shape_name(shape: &Shape) -> &'static str {
    match shape {
        Shape::Arrow { .. } => "flèche",
        Shape::Line { .. } => "ligne",
        Shape::Rect { .. } => "rectangle",
        Shape::Ellipse { .. } => "ellipse",
        Shape::Text { .. } => "texte",
        Shape::Highlight { .. } => "surlignage",
        Shape::Blur { pixelate: true, .. } => "pixellisation",
        Shape::Blur { .. } => "flou",
        Shape::Number { .. } => "numéro",
    }
}

// --- Export -------------------------------------------------------------------------

fn exported() -> Option<(CFRetained<CGImage>, NSSize)> {
    with_editor(|e| {
        // Un texte en cours de saisie fait partie de l'image.
        e.commit_text();
        let s = &e.state;
        let base = Base {
            image: &s.image,
            cg: &s.cg,
            scale: s.scale,
        };
        let size = s
            .doc
            .crop
            .map_or(NSSize::new(s.doc.width, s.doc.height), |c| {
                NSSize::new(c.width, c.height)
            });
        render::export(&base, &s.doc).map(|image| (image, size))
    })
    .flatten()
}

/// ⌘C (sans sélection) ou « Copier » : l'image annotée dans le presse-papiers.
fn copy_export() {
    let Some((image, size)) = exported() else {
        return;
    };
    let ns_image = NSImage::initWithCGImage_size(NSImage::alloc(), &image, size);
    let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let object: &objc2::runtime::ProtocolObject<dyn objc2_app_kit::NSPasteboardWriting> =
        objc2::runtime::ProtocolObject::from_ref(&*ns_image);
    pasteboard.writeObjects(&NSArray::from_slice(&[object]));
    crate::app::with(|a| a.notify("Image annotée copiée"));
}

/// ⌘S ou « Enregistrer » : le PNG annoté dans le dossier choisi.
fn save_export() {
    let Some((image, size)) = exported() else {
        return;
    };
    let Some(png) = crate::capture::png(&image, size) else {
        return;
    };
    let name = with_editor(|e| {
        e.state
            .project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    })
    .flatten()
    .unwrap_or_else(|| "NFF".into());
    crate::app::with(|a| a.save_png(&png.to_vec(), &format!("{name} (annotée).png")));
}

// --- Interactions -------------------------------------------------------------------

impl Editor {
    /// Partie de l'image affichée : le recadrage appliqué, sinon toute l'image.
    fn visible(&self) -> Frame {
        let doc = &self.state.doc;
        doc.crop.unwrap_or(Frame {
            x: 0.0,
            y: 0.0,
            width: doc.width,
            height: doc.height,
        })
    }

    /// Zoom courant (points d'écran par point de l'image).
    fn zoom(&self) -> f64 {
        self.scroll.magnification()
    }

    /// La toile couvre exactement la partie affichée, en coordonnées de l'image :
    /// un point de la toile est un point du document. `fit` : zoom ajusté.
    fn sync_canvas(&self, fit: bool) {
        let area = self.visible();
        let size = NSSize::new(area.width, area.height);
        let origin = NSPoint::new(area.x, area.y);
        let changed = self.canvas.frame().size != size || self.canvas.bounds().origin != origin;
        if changed {
            self.canvas.setFrameSize(size);
            self.canvas.setBoundsOrigin(origin);
        }
        if fit || changed {
            self.fit();
        }
        if changed {
            // La vue défilante se recentre sur la nouvelle taille.
            let clip = self.scroll.contentView();
            let origin = clip.constrainBoundsRect(clip.bounds()).origin;
            clip.scrollToPoint(origin);
            self.scroll.reflectScrolledClipView(&clip);
        }
    }

    /// Zoom ajusté à la fenêtre, sans dépasser 100 % (une petite capture reste nette).
    /// Élément de la barre d'outils (absent si la personne l'a retiré).
    fn toolbar_item(&self, id: &str) -> Option<Retained<NSToolbarItem>> {
        self.window
            .toolbar()?
            .items()
            .iter()
            .find(|item| item.itemIdentifier().to_string() == id)
    }

    /// 100 %, retenu pour la prochaine ouverture.
    fn actual_size(&mut self) {
        crate::prefs::set_editor_actual_size(true);
        self.set_zoom(1.0);
    }

    /// Ajusté à la fenêtre, retenu pour la prochaine ouverture.
    fn fit_remembered(&mut self) {
        crate::prefs::set_editor_actual_size(false);
        self.fit();
    }

    fn fit(&self) {
        let area = self.visible();
        let room = self.scroll.contentView().frame().size;
        let zoom = ((room.width - 2.0 * MARGIN) / area.width)
            .min((room.height - 2.0 * MARGIN) / area.height)
            .clamp(0.05, 1.0);
        self.set_zoom(zoom);
    }

    fn set_zoom(&self, zoom: f64) {
        let bounds = self.canvas.bounds();
        let center = NSPoint::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        self.scroll
            .setMagnification_centeredAtPoint(zoom.clamp(0.05, 8.0), center);
        self.show_zoom();
    }

    /// Molette ou deux doigts avec la touche de zoom : zoom centré sous le pointeur.
    fn wheel_zoom(&self, event: &NSEvent, at: NSPoint) -> bool {
        use crate::prefs::WheelZoomKey;
        let flags = event.modifierFlags();
        let wanted = match crate::prefs::wheel_zoom_key() {
            WheelZoomKey::Option => flags.contains(NSEventModifierFlags::Option),
            WheelZoomKey::Command => flags.contains(NSEventModifierFlags::Command),
            WheelZoomKey::Always => true,
        };
        if !wanted {
            return false;
        }
        // Trackpad : deltas fins en points ; molette : crans.
        // Sens physique, quel que soit le « défilement naturel » : molette vers
        // l'avant ou doigts vers le haut = zoom avant.
        let delta = if event.isDirectionInvertedFromDevice() {
            -event.scrollingDeltaY()
        } else {
            event.scrollingDeltaY()
        };
        let rate = if event.hasPreciseScrollingDeltas() {
            0.01
        } else {
            0.1
        };
        if delta == 0.0 {
            return true;
        }
        let zoom = (self.zoom() * (delta * rate).exp()).clamp(0.05, 8.0);
        self.scroll.setMagnification_centeredAtPoint(zoom, at);
        self.show_zoom();
        true
    }

    /// Déplace la vue de (dx, dy) points d'écran, comme une main qui tire l'image.
    fn scroll_to_top(&self) {
        let clip = self.scroll.contentView();
        let mut bounds = clip.bounds();
        // Par le haut et par la gauche : on lit une capture comme une page.
        bounds.origin.x = f64::MIN;
        bounds.origin.y = if clip.isFlipped() { f64::MIN } else { f64::MAX };
        let origin = clip.constrainBoundsRect(bounds).origin;
        clip.scrollToPoint(origin);
        self.scroll.reflectScrolledClipView(&clip);
    }

    fn pan(&self, dx: f64, dy: f64) {
        let clip = self.scroll.contentView();
        let zoom = self.zoom().max(0.01);
        let mut bounds = clip.bounds();
        bounds.origin.x -= dx / zoom;
        // Vue retournée (origine en haut) : descendre la souris remonte l'origine.
        bounds.origin.y -= if clip.isFlipped() { dy } else { -dy } / zoom;
        let origin = clip.constrainBoundsRect(bounds).origin;
        clip.scrollToPoint(origin);
        self.scroll.reflectScrolledClipView(&clip);
    }

    /// Ce que VoiceOver lit de la toile.
    fn accessibility_label(&self) -> String {
        let count = self.state.doc.items.len();
        let plural = if count > 1 { "s" } else { "" };
        let mut label = format!("Capture annotée, {count} objet{plural}");
        if let Some(item) = self
            .state
            .selected
            .and_then(|i| self.state.doc.items.get(i))
        {
            label.push_str(&format!(", sélection : {}", shape_name(&item.shape)));
        }
        if self.state.doc.crop.is_some() {
            label.push_str(", recadrée");
        }
        label.push_str(match self.state.doc.turns {
            1 => ", pivotée à droite",
            2 => ", retournée",
            3 => ", pivotée à gauche",
            _ => "",
        });
        label
    }

    /// Pourcentage affiché entre − et +.
    fn show_zoom(&self) {
        let percent = (self.zoom() * 100.0).round();
        self.zoom_control
            .setLabel_forSegment(&ns(&format!("{percent} %")), 1);
    }

    fn draw(&self, dirty: NSRect) {
        let Some(context) = objc2_app_kit::NSGraphicsContext::currentContext() else {
            return;
        };
        context.saveGraphicsState();
        // Agrandie d'un facteur entier (capture 1× sur écran Retina, zoom 200 %…) :
        // pixels nets, sans lissage. Sinon : interpolation haute.
        let backing = self.window.backingScaleFactor();
        let factor = self.zoom() * backing / self.state.scale.max(0.01);
        let crisp = factor >= 1.99 && (factor - factor.round()).abs() < 0.01;
        context.setImageInterpolation(if crisp {
            objc2_app_kit::NSImageInterpolation::None
        } else {
            objc2_app_kit::NSImageInterpolation::High
        });
        let st = &self.state;
        let base = Base {
            image: &st.image,
            cg: &st.cg,
            scale: st.scale,
        };
        render::draw_document(&base, &st.doc, st.live.as_ref(), st.selected, Some(dirty));
        if let Some(selection) = st.crop_selection {
            render::draw_crop_selection(self.visible(), selection, self.zoom());
        }
        context.restoreGraphicsState();
    }

    /// Sélection de recadrage : bouton « Recadrer » visible tant qu'elle existe.
    fn set_crop_selection(&mut self, selection: Option<Frame>) {
        self.state.crop_selection = selection;
        if let Some(item) = self.toolbar_item(ITEM_CROP) {
            item.setHidden(selection.is_none());
        }
    }

    /// ↩ ou « Recadrer » : la sélection devient le recadrage (annulable par ⌘Z).
    fn apply_crop(&mut self) {
        let Some(selection) = self.state.crop_selection else {
            return;
        };
        let selection = selection.intersection(&self.visible());
        self.set_crop_selection(None);
        if selection.width >= 8.0 && selection.height >= 8.0 {
            self.record();
            self.state.doc.crop = Some(selection);
            self.persist();
        }
        self.redraw();
    }

    /// Une toile neuve à la place de l'ancienne : macOS garde le dernier dessin d'une
    /// vue et l'étire à sa nouvelle taille en attendant le suivant. Une autre image
    /// ne doit jamais hériter de ce dessin.
    fn renew_canvas(&mut self) {
        let canvas = new_canvas(MainThreadMarker::from(&*self.canvas));
        self.scroll.setDocumentView(Some(&canvas));
        self.window.makeFirstResponder(Some(&canvas));
        let old = std::mem::replace(&mut self.canvas, canvas);
        // C'est peut-être elle qui traite la touche ou le clic en cours : elle vit
        // jusqu'à la fin de l'événement.
        let _ = Retained::autorelease_ptr(old);
    }

    /// Montre l'image du début, au zoom retenu (100 % ou ajusté).
    fn show_from_start(&mut self) {
        self.renew_canvas();
        self.sync_canvas(true);
        if crate::prefs::editor_actual_size() {
            self.set_zoom(1.0);
        }
        // Une image plus grande que la fenêtre (capture défilante) s'ouvre en haut à gauche.
        self.scroll_to_top();
        self.canvas.setNeedsDisplay(true);
    }

    /// Un quart de tour de l'image et de tout ce qu'elle porte (annulable par ⌘Z).
    fn rotate(&mut self, turn: Turn) {
        self.commit_text();
        let selection = self
            .state
            .crop_selection
            .map(|c| turn.frame(c, self.state.doc.width, self.state.doc.height));
        self.state.drag = Drag::None;
        self.state.live = None;
        self.record();
        self.state.doc.rotate(turn);
        self.set_crop_selection(selection);
        self.persist();
        self.redraw();
    }

    /// L'image suit la rotation du document (rotation, annulation, rétablissement).
    fn sync_rotation(&mut self) {
        let turns = self.state.doc.turns;
        if self.state.turns == turns {
            return;
        }
        let st = &mut self.state;
        let Some(cg) = render::turned(&st.original, turns) else {
            tracing::warn!("rotation impossible");
            return;
        };
        st.turns = turns;
        st.image = NSImage::initWithCGImage_size(
            NSImage::alloc(),
            &cg,
            NSSize::new(st.doc.width, st.doc.height),
        );
        st.cg = cg;
        self.show_from_start();
    }

    fn redraw(&mut self) {
        self.sync_rotation();
        // Recadrage appliqué, annulé ou rétabli : la toile suit.
        self.sync_canvas(false);
        self.canvas.setNeedsDisplay(true);
        // Pastille posée, supprimée, annulée : le prochain numéro suit.
        self.show_number();
    }

    /// Enregistre le projet (objets en JSON) après chaque changement.
    fn persist(&self) {
        let path = self.state.project.join("annotations.json");
        if let Err(error) = std::fs::write(path, self.state.doc.to_json()) {
            tracing::warn!(%error, "projet non enregistré");
        }
    }

    fn record(&mut self) {
        self.state.history.record(&self.state.doc);
    }

    fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        if tool != Tool::Crop {
            self.set_crop_selection(None);
        }
        self.state.tool = tool;
        self.state.selected = None;
        if let Some(item) = self.toolbar_item(ITEM_NUMBER) {
            item.setHidden(tool != Tool::Number);
        }
        if let Some(i) = Tool::ALL.iter().position(|t| *t == tool) {
            self.tools.setSelectedSegment(i as isize);
        }
        self.redraw();
    }

    /// La prochaine pastille de la couleur en cours porte 1 (⌥↓, menu Outils).
    fn restart_numbers(&mut self) {
        if self.state.tool != Tool::Number {
            self.set_tool(Tool::Number);
        }
        self.set_next_number(1);
    }

    /// Numéro de la prochaine pastille de la couleur en cours.
    fn current_number(&self) -> u32 {
        self.state
            .numbering
            .next(&self.state.doc, self.state.color)
            .1
    }

    /// Numéro choisi (champ, flèches) : la couleur en cours repart de là.
    fn set_next_number(&mut self, value: u32) {
        self.state
            .numbering
            .set_next(&self.state.doc, self.state.color, value);
        self.show_number();
    }

    /// Le champ et les flèches affichent le prochain numéro.
    fn show_number(&self) {
        let value = self.current_number();
        NUMBER_CONTROLS.with(|c| {
            if let Some((field, stepper)) = c.borrow().as_ref() {
                field.setStringValue(&ns(&value.to_string()));
                stepper.setIntValue(value as i32);
            }
        });
    }

    fn set_color(&mut self, color: Rgba) {
        self.state.color = color;
        self.show_number();
        if let Some(i) = self.state.selected {
            self.record();
            self.state.doc.items[i].color = color;
            self.persist();
            self.redraw();
        }
    }

    fn set_width(&mut self, width: f64) {
        self.state.width = width;
        if let Some(i) = self.state.selected {
            self.record();
            self.state.doc.items[i].width = width;
            self.persist();
            self.redraw();
        }
    }

    fn item(&self, shape: Shape) -> Item {
        Item {
            shape,
            color: self.state.color,
            width: self.state.width,
        }
    }

    fn mouse_down(&mut self, view: NSPoint, clicks: isize) {
        let p = Point::new(view.x, view.y);
        self.commit_text();
        // Texte déjà posé : double clic (ou clic avec l'outil Texte) pour le modifier.
        let wants_edit =
            self.state.tool == Tool::Text || (self.state.tool == Tool::Select && clicks >= 2);
        if wants_edit
            && let Some(i) = self
                .state
                .doc
                .hit(p)
                .filter(|&i| matches!(self.state.doc.items[i].shape, Shape::Text { .. }))
        {
            self.edit_text(i);
            self.redraw();
            return;
        }
        match self.state.tool {
            Tool::Select => {
                let st = &mut self.state;
                let near_handle = st
                    .selected
                    .and_then(|i| st.doc.items.get(i))
                    .and_then(Item::handle)
                    .is_some_and(|h| (h.x - p.x).abs() <= 8.0 && (h.y - p.y).abs() <= 8.0);
                if near_handle {
                    st.drag = Drag::Resizing { recorded: false };
                } else {
                    st.selected = st.doc.hit(p);
                    st.drag = if st.selected.is_some() {
                        Drag::Moving {
                            last: p,
                            recorded: false,
                        }
                    } else {
                        Drag::None
                    };
                }
                // La couleur de l'objet sélectionné s'affiche dans le nuancier.
                if let Some(item) = self
                    .state
                    .selected
                    .and_then(|i| self.state.doc.items.get(i))
                {
                    self.color.setColor(&render::ns_color(item.color));
                }
            }
            Tool::Text => self.begin_text(view, p),
            Tool::Number => {
                self.record();
                let (series, value) = self.state.numbering.next(&self.state.doc, self.state.color);
                let item = self.item(Shape::Number {
                    center: p,
                    value,
                    series,
                });
                self.state.doc.items.push(item);
                self.persist();
            }
            Tool::Highlight => {
                self.state.drag = Drag::Creating { start: p };
                self.state.live = Some(self.item(Shape::Highlight { points: vec![p] }));
            }
            Tool::Crop => {
                // Un coin de la sélection : on l'ajuste ; ailleurs : nouvelle sélection.
                let reach = 10.0 / self.zoom();
                let grabbed = self.state.crop_selection.and_then(|sel| {
                    let corners = sel.corners();
                    corners
                        .iter()
                        .position(|c| (c.x - p.x).abs() <= reach && (c.y - p.y).abs() <= reach)
                        .map(|i| corners[(i + 2) % 4])
                });
                self.state.drag = match grabbed {
                    Some(fixed) => Drag::CropCorner { fixed },
                    None => Drag::Creating { start: p },
                };
            }
            _ => self.state.drag = Drag::Creating { start: p },
        }
        self.redraw();
    }

    fn mouse_dragged(&mut self, view: NSPoint, shift: bool) {
        let mut p = Point::new(view.x, view.y);
        match self.state.drag {
            Drag::None => {}
            Drag::Creating { start } => {
                // ⇧ : ligne ou flèche à 45°, rectangle ou ellipse carrés.
                if shift {
                    let (dx, dy) = (p.x - start.x, p.y - start.y);
                    if matches!(self.state.tool, Tool::Line | Tool::Arrow) {
                        let angle = dy.atan2(dx);
                        let snapped = (angle / std::f64::consts::FRAC_PI_4).round()
                            * std::f64::consts::FRAC_PI_4;
                        let length = dx.hypot(dy);
                        p = Point::new(
                            start.x + length * snapped.cos(),
                            start.y + length * snapped.sin(),
                        );
                    } else {
                        let side = dx.abs().max(dy.abs());
                        p = Point::new(start.x + side * dx.signum(), start.y + side * dy.signum());
                    }
                }
                let frame = Frame::between(start, p);
                let filled = self.state.filled;
                let shape = match self.state.tool {
                    Tool::Arrow => Some(Shape::Arrow { from: start, to: p }),
                    Tool::Line => Some(Shape::Line { from: start, to: p }),
                    Tool::Rect => Some(Shape::Rect { frame, filled }),
                    Tool::Ellipse => Some(Shape::Ellipse { frame, filled }),
                    Tool::Blur => Some(Shape::Blur {
                        frame,
                        pixelate: self.state.filled,
                    }),
                    Tool::Highlight => {
                        if let Some(Item {
                            shape: Shape::Highlight { points },
                            ..
                        }) = self.state.live.as_mut()
                        {
                            points.push(p);
                        }
                        None
                    }
                    Tool::Crop => {
                        let area = self.visible();
                        self.set_crop_selection(Some(frame.intersection(&area)));
                        None
                    }
                    _ => None,
                };
                if let Some(shape) = shape {
                    self.state.live = Some(self.item(shape));
                }
            }
            Drag::Moving { last, recorded } => {
                if !recorded {
                    self.record();
                }
                if let Some(i) = self.state.selected {
                    self.state.doc.items[i].translate(p.x - last.x, p.y - last.y);
                }
                self.state.drag = Drag::Moving {
                    last: p,
                    recorded: true,
                };
            }
            Drag::Resizing { recorded } => {
                if !recorded {
                    self.record();
                }
                if let Some(i) = self.state.selected {
                    self.state.doc.items[i].resize_to(p);
                }
                self.state.drag = Drag::Resizing { recorded: true };
            }
            Drag::CropCorner { fixed } => {
                let area = self.visible();
                self.set_crop_selection(Some(Frame::between(fixed, p).intersection(&area)));
            }
        }
        self.redraw();
    }

    fn mouse_up(&mut self) {
        let drag = std::mem::replace(&mut self.state.drag, Drag::None);
        if let Drag::Creating { .. } = drag {
            // Un simple clic avec l'outil Recadrage efface la sélection.
            if self
                .state
                .crop_selection
                .is_some_and(|c| c.width < 8.0 || c.height < 8.0)
            {
                self.set_crop_selection(None);
            }
            if let Some(item) = self.state.live.take() {
                let big_enough = match &item.shape {
                    Shape::Highlight { points } => points.len() > 1,
                    _ => {
                        let b = item.bounds();
                        b.width >= 6.0 || b.height >= 6.0
                    }
                };
                if big_enough {
                    self.record();
                    self.state.doc.items.push(item);
                }
            }
        }
        self.persist();
        self.redraw();
    }

    /// Clic avec l'outil Texte : un champ s'ouvre à cet endroit ; ↩ valide.
    fn begin_text(&mut self, view: NSPoint, p: Point) {
        self.open_text_field(view, p, "", None);
    }

    /// Rouvre un texte posé dans un champ, à sa place ; ↩ valide, vide l'efface.
    fn edit_text(&mut self, i: usize) {
        let item = self.state.doc.items.remove(i);
        let Shape::Text {
            origin, ref text, ..
        } = item.shape
        else {
            self.state.doc.items.insert(i, item);
            return;
        };
        let text = text.clone();
        self.state.selected = None;
        self.open_text_field(
            NSPoint::new(origin.x, origin.y),
            origin,
            &text,
            Some((i, item)),
        );
    }

    fn open_text_field(
        &mut self,
        view: NSPoint,
        p: Point,
        text: &str,
        original: Option<(usize, Item)>,
    ) {
        let mtm = MainThreadMarker::from(&*self.canvas);
        let field = NSTextField::textFieldWithString(&ns(text), mtm);
        field.setPlaceholderString(Some(&ns("Texte, puis ↩")));
        field.sizeToFit();
        let width = (field.frame().size.width + 24.0).max(260.0);
        field.setFrame(NSRect::new(view, NSSize::new(width, 26.0)));
        let target = target(mtm);
        // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
        unsafe {
            field.setTarget(Some(&target));
            field.setAction(Some(sel!(textCommitted:)));
        }
        self.canvas.addSubview(&field);
        self.window.makeFirstResponder(Some(&field));
        self.state.text = Some(TextEdit {
            field,
            origin: p,
            original,
        });
    }

    fn commit_text(&mut self) {
        let Some(TextEdit {
            field,
            origin,
            original,
        }) = self.state.text.take()
        else {
            return;
        };
        let text = field.stringValue().to_string();
        field.removeFromSuperview();
        let empty = text.trim().is_empty();
        match original {
            // Texte modifié : il reprend sa place (taille, couleur gardées) ;
            // vidé, il disparaît. Une seule étape d'annulation.
            Some((i, mut item)) => {
                let i = i.min(self.state.doc.items.len());
                let unchanged =
                    matches!(&item.shape, Shape::Text { text: before, .. } if *before == text);
                self.state.doc.items.insert(i, item.clone());
                if !unchanged {
                    self.record();
                    if empty {
                        self.state.doc.items.remove(i);
                    } else {
                        if let Shape::Text { text: t, .. } = &mut item.shape {
                            *t = text;
                        }
                        self.state.doc.items[i] = item;
                    }
                    self.persist();
                }
            }
            None if !empty => {
                self.record();
                let size = 12.0 + self.state.width * 3.0;
                let item = self.item(Shape::Text { origin, text, size });
                self.state.doc.items.push(item);
                self.persist();
            }
            None => {}
        }
        self.window.makeFirstResponder(Some(&self.canvas));
        self.redraw();
    }

    fn undo(&mut self) {
        if let Some(previous) = self.state.history.undo(&self.state.doc) {
            if previous.turns != self.state.doc.turns {
                self.set_crop_selection(None);
            }
            self.state.doc = previous;
            self.state.selected = None;
            self.persist();
            self.redraw();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.state.history.redo(&self.state.doc) {
            if next.turns != self.state.doc.turns {
                self.set_crop_selection(None);
            }
            self.state.doc = next;
            self.state.selected = None;
            self.persist();
            self.redraw();
        }
    }

    /// Touches simples : lettres des outils, ⌫ supprime, ⎋ désélectionne.
    fn key(&mut self, event: &NSEvent) -> bool {
        const DELETE: u16 = 51;
        const FORWARD_DELETE: u16 = 117;
        const ESCAPE: u16 = 53;
        const RETURN: u16 = 36;
        const ENTER: u16 = 76;
        const LEFT: u16 = 123;
        const RIGHT: u16 = 124;
        const DOWN: u16 = 125;
        const UP: u16 = 126;
        match event.keyCode() {
            // ⌥↓ avec l'outil Numéros : la prochaine pastille repart de 1.
            DOWN if self.state.tool == Tool::Number
                && event.modifierFlags().contains(NSEventModifierFlags::Option) =>
            {
                self.set_next_number(1);
                true
            }
            // Flèches : l'objet sélectionné bouge d'1 pt (10 avec ⇧), comme partout sur Mac.
            code @ (LEFT | RIGHT | DOWN | UP) if self.state.selected.is_some() => {
                let step = if event.modifierFlags().contains(NSEventModifierFlags::Shift) {
                    10.0
                } else {
                    1.0
                };
                let (dx, dy) = match code {
                    LEFT => (-step, 0.0),
                    RIGHT => (step, 0.0),
                    UP => (0.0, -step),
                    _ => (0.0, step),
                };
                self.record();
                if let Some(i) = self.state.selected {
                    self.state.doc.items[i].translate(dx, dy);
                }
                self.persist();
                self.redraw();
                true
            }
            RETURN | ENTER if self.state.crop_selection.is_some() => {
                self.apply_crop();
                true
            }
            ESCAPE if self.state.crop_selection.is_some() => {
                self.set_crop_selection(None);
                self.redraw();
                true
            }
            DELETE | FORWARD_DELETE => {
                if let Some(i) = self.state.selected.take() {
                    self.record();
                    self.state.doc.items.remove(i);
                    self.persist();
                    self.redraw();
                }
                true
            }
            ESCAPE => {
                if self.state.selected.take().is_none() && self.state.doc.crop.is_some() {
                    self.record();
                    self.state.doc.crop = None;
                    self.persist();
                }
                self.redraw();
                true
            }
            _ => {
                let typed = event
                    .charactersIgnoringModifiers()
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                match typed.chars().next().and_then(Tool::from_key) {
                    Some(tool) => {
                        self.set_tool(tool);
                        true
                    }
                    None => false,
                }
            }
        }
    }

    /// ⌘Z, ⇧⌘Z, ⌘C, ⌘S.
    fn command(&mut self, event: &NSEvent) -> Option<Command> {
        let flags = event.modifierFlags();
        if !flags.contains(NSEventModifierFlags::Command) || self.state.text.is_some() {
            return None;
        }
        let key = event
            .charactersIgnoringModifiers()
            .map(|c| c.to_string().to_lowercase())
            .unwrap_or_default();
        match key.as_str() {
            "z" if flags.contains(NSEventModifierFlags::Shift) => {
                self.redo();
                Some(Command::Done)
            }
            "z" => {
                self.undo();
                Some(Command::Done)
            }
            "0" => {
                self.actual_size();
                Some(Command::Done)
            }
            "9" => {
                self.fit_remembered();
                Some(Command::Done)
            }
            "+" | "=" => {
                self.set_zoom(zoom_step(self.zoom(), true));
                Some(Command::Done)
            }
            "-" => {
                self.set_zoom(zoom_step(self.zoom(), false));
                Some(Command::Done)
            }
            "c" => Some(Command::Copy),
            "s" => Some(Command::Save),
            _ => None,
        }
    }
}

/// Développement : ferme l'éditeur comme le bouton rouge.
pub fn dev_close() {
    if let Some(window) = with_editor(|e| e.window.clone()) {
        window.close();
    }
}

/// Développement : `left`, `right`, `undo` ou `redo`.
pub fn dev_rotate(what: &str) {
    with_editor(|e| match what {
        "left" => e.rotate(Turn::Left),
        "right" => e.rotate(Turn::Right),
        "undo" => e.undo(),
        "redo" => e.redo(),
        _ => {}
    });
}

/// Développement : un objet de chaque sorte, pour vérifier le rendu et l'export.
pub fn add_demo_items() {
    with_editor(|e| {
        let (w, h) = (e.state.doc.width, e.state.doc.height);
        let at = |x: f64, y: f64| Point::new(w * x, h * y);
        let frame = |x: f64, y: f64, fw: f64, fh: f64| Frame::between(at(x, y), at(x + fw, y + fh));
        let shapes = [
            Shape::Arrow {
                from: at(0.05, 0.1),
                to: at(0.3, 0.3),
            },
            Shape::Line {
                from: at(0.05, 0.4),
                to: at(0.3, 0.4),
            },
            Shape::Rect {
                frame: frame(0.35, 0.05, 0.2, 0.2),
                filled: false,
            },
            Shape::Ellipse {
                frame: frame(0.6, 0.05, 0.2, 0.2),
                filled: false,
            },
            Shape::Text {
                origin: at(0.05, 0.5),
                text: "Annotation".into(),
                size: 24.0,
            },
            Shape::Highlight {
                points: vec![at(0.35, 0.5), at(0.5, 0.52), at(0.65, 0.5)],
            },
            Shape::Blur {
                frame: frame(0.35, 0.6, 0.2, 0.2),
                pixelate: false,
            },
            Shape::Blur {
                frame: frame(0.6, 0.6, 0.2, 0.2),
                pixelate: true,
            },
            Shape::Number {
                center: at(0.85, 0.3),
                value: 1,
                series: 0,
            },
            Shape::Number {
                center: at(0.85, 0.45),
                value: 2,
                series: 0,
            },
        ];
        for shape in shapes {
            let item = e.item(shape);
            e.state.doc.items.push(item);
        }
        e.persist();
        // NFF_DEV_EDITOR_DEMO=crop : une sélection de recadrage en attente ;
        // =cropped : la même, appliquée.
        let demo = std::env::var("NFF_DEV_EDITOR_DEMO").unwrap_or_default();
        if demo.starts_with("crop") {
            e.set_tool(Tool::Crop);
            e.set_crop_selection(Some(frame(0.3, 0.02, 0.55, 0.6)));
            if demo == "cropped" {
                e.apply_crop();
            }
        }
        e.redraw();
    });
}
