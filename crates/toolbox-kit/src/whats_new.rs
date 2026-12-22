//! Fenêtre « Nouveautés » : une page par fonction ajoutée, avec sa capture d'écran.
//!
//! Chaque app décrit ses nouveautés dans une liste de [`Feature`], puis :
//! - au lancement, [`show_after_update`] ouvre la fenêtre une seule fois après une
//!   mise à jour, sans prendre le clavier à l'app où l'on travaille ;
//! - un élément de menu appelle [`show`] pour la rouvrir ;
//! - [`control`] donne la ligne des Réglages (case à cocher et bouton).

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBezierPath, NSBox, NSBoxType, NSButton,
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont, NSFontWeightBold,
    NSFontWeightSemibold, NSImage, NSImageScaling, NSImageView, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView, NSWindow, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSArray, NSData, NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSUserDefaults,
};

use crate::menu_bar::drawn_image;
use crate::release_notes;
use crate::settings_window::{AppIdentity, bundle_version};

/// Dernière version lancée, dans les préférences de chaque app.
const SEEN: &str = "whatsNewSeenVersion";
/// Montrer les nouveautés après une mise à jour (vrai par défaut).
const ENABLED: &str = "whatsNewAfterUpdate";
const ENABLED_LABEL: &str = "Montrer les nouveautés après une mise à jour";

/// Taille d'une capture dans la fenêtre, en points (fournir le double en pixels).
pub const IMAGE_SIZE: NSSize = NSSize {
    width: 480.0,
    height: 240.0,
};
const CORNER: f64 = 12.0;
const MARGIN: f64 = 24.0;
/// Place du texte : assez pour quatre lignes, la fenêtre garde sa taille.
const TEXT_HEIGHT: f64 = 68.0;

/// Une nouveauté : une page de la fenêtre.
pub struct Feature {
    /// Version où elle est apparue (« 0.3.0 »).
    pub version: &'static str,
    pub title: &'static str,
    /// Ce que ça fait et où le régler, en quatre lignes au plus.
    pub text: &'static str,
    /// Capture d'écran (PNG ou JPEG, 960 × 480 pixels), avec des données factices.
    pub image: &'static [u8],
    /// Description de la capture pour VoiceOver.
    pub image_label: &'static str,
}

/// Les nouveautés d'une app.
#[derive(Clone, Copy)]
pub struct Notes {
    pub identity: AppIdentity,
    pub features: &'static [Feature],
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn is_enabled() -> bool {
    defaults().objectForKey(&ns(ENABLED)).is_none() || defaults().boolForKey(&ns(ENABLED))
}

/// L'app a-t-elle déjà enregistré des préférences sur ce Mac ? À lire tout au début du
/// lancement, avant que l'app n'en écrive.
pub fn has_preferences() -> bool {
    objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .and_then(|id| defaults().persistentDomainForName(&id))
        .is_some_and(|domain| domain.count() > 0)
}

/// À appeler une fois au lancement : montre ce qui est apparu depuis la dernière
/// version lancée. `existing_user` : l'app a déjà servi sur ce Mac (utile pour une
/// mise à jour depuis une version qui ne notait pas encore son numéro).
pub fn show_after_update(mtm: MainThreadMarker, notes: Notes, existing_user: bool) {
    let version = bundle_version();
    let Some(current) = release_notes::parse_version(&version) else {
        return;
    };
    let seen = defaults()
        .stringForKey(&ns(SEEN))
        .and_then(|v| release_notes::parse_version(&v.to_string()));
    if seen != Some(current) {
        // SAFETY: un NSString est une valeur de property list valide.
        unsafe { defaults().setObject_forKey(Some(&ns(&version)), &ns(SEEN)) };
    }
    let pages = release_notes::unseen(&notes.versions(), seen, current, existing_user);
    if is_enabled() && !pages.is_empty() {
        tracing::info!(pages = pages.len(), "nouveautés montrées");
        // Au premier plan mais sans activer l'app : on ne coupe pas une saisie.
        open(mtm, notes, pages).orderFrontRegardless();
    }
}

/// Ouvre la fenêtre à la demande, avec toutes les nouveautés.
pub fn show(mtm: MainThreadMarker, notes: Notes) {
    let Some(current) = release_notes::parse_version(&bundle_version()) else {
        return;
    };
    let pages = release_notes::all(&notes.versions(), current);
    if !pages.is_empty() {
        let window = open(mtm, notes, pages);
        NSApplication::sharedApplication(mtm).activate();
        window.makeKeyAndOrderFront(None);
    }
}

/// Ligne « Nouveautés » des Réglages : la case à cocher et le bouton qui rouvre la
/// fenêtre.
pub fn control(mtm: MainThreadMarker, notes: Notes) -> Retained<NSView> {
    let target = target(mtm);
    target.ivars().notes.set(Some(notes));
    let enabled = enabled_checkbox(mtm, &target);
    let open = button(mtm, "Voir les nouveautés…", &target, sel!(openNotes:));
    Retained::into_super(stack(
        mtm,
        &[&enabled, &open],
        NSUserInterfaceLayoutOrientation::Vertical,
        6.0,
    ))
}

impl Notes {
    fn versions(&self) -> Vec<&'static str> {
        self.features.iter().map(|f| f.version).collect()
    }
}

// --- Fenêtre ------------------------------------------------------------------------

struct Ui {
    window: Retained<NSWindow>,
    notes: Notes,
    /// Rangs des nouveautés montrées, une par page.
    pages: Vec<usize>,
    page: Cell<usize>,
    version: Retained<NSTextField>,
    image: Retained<NSImageView>,
    title: Retained<NSTextField>,
    text: Retained<NSTextField>,
    position: Retained<NSTextField>,
    previous: Retained<NSButton>,
    next: Retained<NSButton>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Ivars {
    notes: Cell<Option<Notes>>,
}

define_class!(
    // SAFETY: NSObject sans `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKWhatsNewTarget"]
    #[ivars = Ivars]
    struct Target;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(previousPage:))]
        fn previous_page(&self, _sender: Option<&AnyObject>) {
            turn(-1);
        }

        #[unsafe(method(nextPage:))]
        fn next_page(&self, _sender: Option<&AnyObject>) {
            turn(1);
        }

        #[unsafe(method(enabledChanged:))]
        fn enabled_changed(&self, sender: &NSButton) {
            defaults().setBool_forKey(sender.state() == NSControlStateValueOn, &ns(ENABLED));
        }

        #[unsafe(method(openNotes:))]
        fn open_notes(&self, _sender: Option<&AnyObject>) {
            if let Some(notes) = self.ivars().notes.get() {
                show(self.mtm(), notes);
            }
        }
    }
);

/// La cible des boutons, partagée par la fenêtre et les Réglages.
fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                let this = Target::alloc(mtm).set_ivars(Ivars::default());
                // SAFETY: `init` de NSObject, appelé une seule fois.
                unsafe { msg_send![super(this), init] }
            })
            .clone()
    })
}

/// Page suivante ou précédente ; après la dernière, ferme la fenêtre.
fn turn(step: isize) {
    let finished = UI.with(|cell| {
        let ui = cell.borrow();
        let ui = ui.as_ref()?;
        match ui.page.get().checked_add_signed(step) {
            Some(page) if page < ui.pages.len() => {
                ui.page.set(page);
                ui.fill();
                None
            }
            _ => (step > 0).then(|| ui.window.clone()),
        }
    });
    if let Some(window) = finished {
        window.close();
    }
}

/// « Nouveautés de NFP », « Nouveautés d'OFA » : pour un sigle, lu lettre à lettre.
fn heading_of(initials: &str) -> String {
    let link = if initials.starts_with(['A', 'E', 'I', 'O', 'U', 'Y']) {
        "d'"
    } else {
        "de "
    };
    format!("Nouveautés {link}{initials}")
}

/// Prépare la fenêtre sur sa première page, sans l'afficher.
fn open(mtm: MainThreadMarker, notes: Notes, pages: Vec<usize>) -> Retained<NSWindow> {
    UI.with(|cell| {
        let mut ui = cell.borrow_mut();
        if let Some(old) = ui.take() {
            old.window.close();
        }
        let built = Ui::new(mtm, notes, pages);
        built.fill();
        built.window.center();
        let window = built.window.clone();
        *ui = Some(built);
        window
    })
}

impl Ui {
    fn new(mtm: MainThreadMarker, notes: Notes, pages: Vec<usize>) -> Self {
        let target = target(mtm);

        // En-tête : icône de l'app, « Nouveautés de NFP », version.
        let icon = NSImageView::new(mtm);
        icon.setImage(
            NSApplication::sharedApplication(mtm)
                .applicationIconImage()
                .as_deref(),
        );
        icon.setAccessibilityElement(false);
        fixed_size(&icon, 52.0, 52.0);
        // SAFETY: constantes de graisse fournies par AppKit.
        let (bold, semibold) = unsafe { (NSFontWeightBold, NSFontWeightSemibold) };
        let heading = label(mtm, &heading_of(notes.identity.initials));
        heading.setFont(Some(&NSFont::systemFontOfSize_weight(22.0, bold)));
        let version = label(mtm, "");
        version.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let names = stack(
            mtm,
            &[&heading, &version],
            NSUserInterfaceLayoutOrientation::Vertical,
            2.0,
        );
        let header = stack(
            mtm,
            &[&icon, &names],
            NSUserInterfaceLayoutOrientation::Horizontal,
            12.0,
        );

        // Capture, dans un cadre arrondi discret.
        let image = NSImageView::new(mtm);
        image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        fixed_size(&image, IMAGE_SIZE.width, IMAGE_SIZE.height);
        let frame = NSBox::new(mtm);
        frame.setBoxType(NSBoxType::Custom);
        frame.setCornerRadius(CORNER);
        frame.setBorderColor(&NSColor::separatorColor());
        frame.setFillColor(&NSColor::clearColor());
        frame.setContentViewMargins(NSSize::new(0.0, 0.0));
        fixed_size(&frame, IMAGE_SIZE.width, IMAGE_SIZE.height);
        frame.addSubview(&image);
        pin(&image, &frame);

        let title = label(mtm, "");
        title.setFont(Some(&NSFont::systemFontOfSize_weight(17.0, semibold)));
        let text = NSTextField::wrappingLabelWithString(&ns(""), mtm);
        text.setFont(Some(&NSFont::systemFontOfSize(NSFont::systemFontSize())));
        text.setSelectable(false);
        text.setPreferredMaxLayoutWidth(IMAGE_SIZE.width);
        // Le texte garde sa place, même court : les boutons ne bougent pas.
        let text_area = NSView::new(mtm);
        fixed_size(&text_area, IMAGE_SIZE.width, TEXT_HEIGHT);
        text.setTranslatesAutoresizingMaskIntoConstraints(false);
        text_area.addSubview(&text);
        for (a, b) in [
            (text.leadingAnchor(), text_area.leadingAnchor()),
            (text.trailingAnchor(), text_area.trailingAnchor()),
        ] {
            a.constraintEqualToAnchor(&b).setActive(true);
        }
        text.topAnchor()
            .constraintEqualToAnchor(&text_area.topAnchor())
            .setActive(true);

        // Pied : case à cocher, position, boutons.
        let enabled = enabled_checkbox(mtm, &target);
        let position = label(mtm, "");
        position.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let previous = button(mtm, "Précédent", &target, sel!(previousPage:));
        previous.setKeyEquivalent(&ns("\u{F702}")); // ←
        let next = button(mtm, "Suivant", &target, sel!(nextPage:));
        next.setKeyEquivalent(&ns("\r"));
        let spacer = NSView::new(mtm);
        spacer.setContentHuggingPriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let footer = stack(
            mtm,
            &[&position, &spacer, &previous, &next],
            NSUserInterfaceLayoutOrientation::Horizontal,
            8.0,
        );
        footer
            .widthAnchor()
            .constraintEqualToConstant(IMAGE_SIZE.width)
            .setActive(true);

        let content = stack(
            mtm,
            &[&header, &frame, &title, &text_area, &enabled, &footer],
            NSUserInterfaceLayoutOrientation::Vertical,
            14.0,
        );
        content.setCustomSpacing_afterView(18.0, &header);
        content.setCustomSpacing_afterView(6.0, &title);
        content.setEdgeInsets(NSEdgeInsets {
            top: 8.0,
            left: MARGIN,
            bottom: MARGIN,
            right: MARGIN,
        });

        content
            .widthAnchor()
            .constraintEqualToConstant(IMAGE_SIZE.width + 2.0 * MARGIN)
            .setActive(true);

        // SAFETY: initialiseur désigné de NSWindow, sur le thread principal.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, content.fittingSize()),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: on garde la fenêtre (Retained) ; AppKit ne doit pas la libérer.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns(&format!("Nouveautés de {}", notes.identity.name)));
        // Le grand titre de la page suffit ; celui de la fenêtre reste pour VoiceOver.
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setContentView(Some(&content));

        Self {
            window,
            notes,
            pages,
            page: Cell::new(0),
            version,
            image,
            title,
            text,
            position,
            previous,
            next,
        }
    }

    /// Affiche la page courante.
    fn fill(&self) {
        let page = self.page.get();
        let Some(feature) = self
            .pages
            .get(page)
            .and_then(|index| self.notes.features.get(*index))
        else {
            return;
        };
        self.version
            .setStringValue(&ns(&format!("Nouveau dans la version {}", feature.version)));
        self.image.setImage(rounded(feature.image).as_deref());
        self.image
            .setAccessibilityLabel(Some(&ns(feature.image_label)));
        self.title.setStringValue(&ns(feature.title));
        self.text.setStringValue(&ns(feature.text));
        let count = self.pages.len();
        self.position
            .setStringValue(&ns(&format!("{} sur {count}", page + 1)));
        self.position.setHidden(count < 2);
        self.previous.setHidden(count < 2);
        self.previous.setEnabled(page > 0);
        let last = page + 1 == count;
        self.next
            .setTitle(&ns(if last { "Terminé" } else { "Suivant" }));
    }
}

/// La capture, coins arrondis comme son cadre.
fn rounded(data: &[u8]) -> Option<Retained<NSImage>> {
    let picture = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(data))?;
    Some(drawn_image(
        IMAGE_SIZE.width,
        IMAGE_SIZE.height,
        move |rect| {
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, CORNER, CORNER).addClip();
            picture.drawInRect(rect);
        },
    ))
}

// --- Briques ------------------------------------------------------------------------

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&ns(text), mtm)
}

fn button(mtm: MainThreadMarker, title: &str, target: &Target, action: Sel) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app (TARGET) ; l'action existe.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm) }
}

fn enabled_checkbox(mtm: MainThreadMarker, target: &Target) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que l'app (TARGET) ; l'action existe.
    let checkbox = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &ns(ENABLED_LABEL),
            Some(target),
            Some(sel!(enabledChanged:)),
            mtm,
        )
    };
    checkbox.setState(if is_enabled() {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    checkbox
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    orientation: NSUserInterfaceLayoutOrientation,
    spacing: f64,
) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(orientation);
    stack.setAlignment(
        if orientation == NSUserInterfaceLayoutOrientation::Vertical {
            NSLayoutAttribute::Leading
        } else {
            NSLayoutAttribute::CenterY
        },
    );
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

fn pin(inner: &NSView, outer: &NSView) {
    inner
        .leadingAnchor()
        .constraintEqualToAnchor(&outer.leadingAnchor())
        .setActive(true);
    inner
        .topAnchor()
        .constraintEqualToAnchor(&outer.topAnchor())
        .setActive(true);
}
