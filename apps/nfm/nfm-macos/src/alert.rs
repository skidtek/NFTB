//! Alerte plein écran : un panneau sans bordure par écran, au-dessus de tout.

use std::ptr::NonNull;

use block2::RcBlock;
use nfm_core::{Meeting, Snooze, TextColor, Timestamp, label};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAnimatablePropertyContainer, NSAnimationContext,
    NSApplication, NSBackingStoreType, NSBox, NSBoxType, NSButton, NSCellImagePosition, NSColor,
    NSControlSize, NSCursor, NSEvent, NSFont, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSPanel, NSPopUpButton, NSScreen,
    NSScreenSaverWindowLevel, NSSound, NSStackView, NSTextAlignment, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{NSArray, NSDate, NSDateFormatter, NSPoint, NSRect, NSString};

/// Durée du fondu d'apparition.
const FADE_SECONDS: f64 = 0.2;

define_class!(
    // SAFETY: sous-classe de NSPanel sans état propre ni `Drop`, utilisée sur le
    // thread principal uniquement.
    #[unsafe(super(NSPanel, objc2_app_kit::NSWindow, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFMAlertPanel"]
    pub struct AlertPanel;

    impl AlertPanel {
        // Un panneau sans bordure refuse d'être key par défaut : il ne recevrait pas ⎋.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }
    }
);

const COPY_HINT: &str = "Cliquer pour copier le lien";
/// Largeur du lien affiché : ceux de Teams font plusieurs centaines de caractères.
const MAX_LINK_WIDTH: f64 = 640.0;
const COPIED: &str = "Lien copié";

struct CopyLinkIvars {
    url: String,
    hint: Retained<NSTextField>,
}

define_class!(
    // SAFETY: sous-classe de NSStackView sans `Drop`, utilisée sur le thread
    // principal uniquement.
    #[unsafe(super(NSStackView, NSView, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFMCopyLink"]
    #[ivars = CopyLinkIvars]
    /// Le lien de la réunion : un clic le copie, sans fermer l'alerte.
    struct CopyLink;

    impl CopyLink {
        // Les textes qu'elle contient ne doivent pas recevoir le clic à sa place.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: même signature que la méthode de NSView.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.map(|_| Retained::into_super(Retained::into_super(self.retain())))
        }

        // Sur un deuxième écran, le panneau n'est pas actif : un seul clic suffit.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // Le clic est gardé ici : `mouseUp:` ne viendrait pas sinon.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}

        // Au relâchement, comme un bouton : glisser hors du lien annule.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            if self.mouse_inRect(point, self.bounds()) {
                self.copy_link();
            }
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::pointingHandCursor());
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            self.copy_link();
            true
        }
    }
);

impl CopyLink {
    fn new(mtm: MainThreadMarker, url: String, max_width: f64) -> Retained<Self> {
        // Sur une ligne, coupé au milieu : le site et la fin restent lisibles.
        let text = NSTextField::labelWithString(&NSString::from_str(&url), mtm);
        text.setFont(Some(&NSFont::systemFontOfSize(22.0)));
        text.setTextColor(Some(&NSColor::secondaryLabelColor()));
        text.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        text.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        text.widthAnchor()
            .constraintLessThanOrEqualToConstant(max_width)
            .setActive(true);
        let hint = label(mtm, COPY_HINT, 15.0, false);
        let this = Self::alloc(mtm).set_ivars(CopyLinkIvars {
            url,
            hint: hint.clone(),
        });
        // SAFETY: `initWithFrame:` de NSView, appelé une seule fois sur un objet
        // fraîchement alloué.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        this.setAlignment(NSLayoutAttribute::CenterX);
        this.setSpacing(4.0);
        this.addArrangedSubview(&text);
        this.addArrangedSubview(&hint);
        this.setAccessibilityElement(true);
        // SAFETY: constante de rôle fournie par AppKit.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str("Copier le lien")));
        this
    }

    fn copy_link(&self) {
        let ivars = self.ivars();
        if !toolbox_kit::system::copy_text(&ivars.url) {
            tracing::warn!("lien non copié");
            return;
        }
        tracing::info!("lien copié");
        ivars.hint.setStringValue(&NSString::from_str(COPIED));
        ivars.hint.setTextColor(Some(&NSColor::labelColor()));
        self.setAccessibilityLabel(Some(&NSString::from_str(COPIED)));
    }
}

impl AlertPanel {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
        let panel: Retained<Self> = unsafe {
            msg_send![
                Self::alloc(mtm),
                initWithContentRect: frame,
                // Sans activer NFM : le panneau prend le clavier (↩, ⎋) même quand
                // macOS refuse de faire passer l'app au premier plan.
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        // SAFETY: on garde nous-mêmes la référence (Retained) ; AppKit ne doit pas
        // libérer la fenêtre à sa fermeture.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(NSScreenSaverWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setHidesOnDeactivate(false);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel
    }
}

/// Les fenêtres d'une alerte affichée. Elles se ferment quand cette valeur est détruite.
pub struct AlertWindows {
    panels: Vec<Retained<AlertPanel>>,
}

impl Drop for AlertWindows {
    fn drop(&mut self) {
        for panel in &self.panels {
            panel.orderOut(None);
            panel.close();
        }
    }
}

/// Affiche l'alerte de `meeting` sur tous les écrans, avec le son `sound` s'il y en a un.
pub fn show(
    mtm: MainThreadMarker,
    meeting: &Meeting,
    now: Timestamp,
    time: &NSDateFormatter,
    sound: Option<&str>,
    show_link: bool,
) -> AlertWindows {
    let main_frame = NSScreen::mainScreen(mtm).map(|s| s.frame());
    let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();

    let panels: Vec<_> = NSScreen::screens(mtm)
        .iter()
        .map(|screen| {
            let frame = screen.frame();
            let panel = AlertPanel::new(mtm, frame);
            panel.setContentView(Some(&content(
                mtm,
                meeting,
                now,
                time,
                frame.size.width,
                show_link,
            )));
            panel.setAlphaValue(if reduce_motion { 1.0 } else { 0.0 });
            panel
        })
        .collect();

    NSApplication::sharedApplication(mtm).activate();
    for panel in &panels {
        let is_main = main_frame.is_some_and(|f| f == panel.frame());
        if is_main {
            panel.makeKeyAndOrderFront(None);
        } else {
            panel.orderFrontRegardless();
        }
    }
    if !reduce_motion {
        fade_in(&panels);
    }
    if let Some(sound) = sound.and_then(|name| NSSound::soundNamed(&NSString::from_str(name))) {
        sound.play();
    }
    AlertWindows { panels }
}

fn fade_in(panels: &[Retained<AlertPanel>]) {
    let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passe un contexte valide pendant l'appel du bloc.
        unsafe { context.as_ref() }.setDuration(FADE_SECONDS);
        for panel in panels {
            panel.animator().setAlphaValue(1.0);
        }
    });
    NSAnimationContext::runAnimationGroup(&changes);
}

/// Le contenu d'un écran : fond Liquid Glass, puis les informations centrées.
fn content(
    mtm: MainThreadMarker,
    meeting: &Meeting,
    now: Timestamp,
    time: &NSDateFormatter,
    width: f64,
    show_link: bool,
) -> Retained<NSView> {
    let fmt = |ts: Timestamp| {
        time.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(ts as f64))
            .to_string()
    };
    let max_text_width = (width * 0.8).min(1_400.0);

    let calendar = row(
        mtm,
        &[
            &pastille(mtm, meeting),
            &label(mtm, &meeting.calendar_name, 22.0, false),
        ],
    );

    let title = if meeting.title.trim().is_empty() {
        "Sans titre"
    } else {
        meeting.title.trim()
    };
    let title = NSTextField::wrappingLabelWithString(&NSString::from_str(title), mtm);
    title.setFont(Some(&NSFont::systemFontOfSize_weight(72.0, unsafe {
        NSFontWeightBold
    })));
    title.setAlignment(NSTextAlignment::Center);
    title.setMaximumNumberOfLines(3);
    title.setPreferredMaxLayoutWidth(max_text_width);

    let when = format!(
        "{} – {}  ·  {}",
        fmt(meeting.start),
        fmt(meeting.end),
        label::starts_in(meeting.start, now)
    );
    let mut items: Vec<Retained<NSView>> = vec![
        Retained::into_super(calendar),
        Retained::into_super(Retained::into_super(title)),
        Retained::into_super(Retained::into_super(label(mtm, &when, 30.0, true))),
    ];
    // Le lien de la réunion, où qu'il soit dans l'invitation (URL, lieu ou notes) :
    // celui que le bouton « Rejoindre » ouvre.
    let link = meeting.video_link().filter(|_| show_link);
    let location = match &link {
        Some(link) => meeting.location_beside(link),
        None => meeting.location.as_deref(),
    };
    if let Some(location) = location {
        let location = label(mtm, location, 22.0, false);
        location.setPreferredMaxLayoutWidth(max_text_width);
        items.push(Retained::into_super(Retained::into_super(location)));
    }
    if let Some(link) = link {
        items.push(Retained::into_super(Retained::into_super(CopyLink::new(
            mtm,
            link.url,
            max_text_width.min(MAX_LINK_WIDTH),
        ))));
    }
    items.push(Retained::into_super(actions(mtm, meeting, now)));

    let refs: Vec<&NSView> = items.iter().map(|v| &**v).collect();
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&refs), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::CenterX);
    stack.setSpacing(20.0);
    // Plus d'air avant les boutons.
    if let Some(before_buttons) = items.get(items.len() - 2) {
        stack.setCustomSpacing_afterView(48.0, before_buttons);
    }

    let container = NSView::new(mtm);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(&stack);
    stack
        .centerXAnchor()
        .constraintEqualToAnchor(&container.centerXAnchor())
        .setActive(true);
    stack
        .centerYAnchor()
        .constraintEqualToAnchor(&container.centerYAnchor())
        .setActive(true);

    let glass = NSGlassEffectView::new(mtm);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    // Un voile à la couleur de fond système garde le texte lisible sur un bureau chargé.
    glass.setTintColor(Some(
        // Couleur adaptative : suit le passage du mode sombre au mode clair.
        &toolbox_kit::color::translucent_window_background(0.55),
    ));
    glass.setContentView(Some(&container));
    Retained::into_super(glass)
}

fn label(mtm: MainThreadMarker, text: &str, size: f64, medium: bool) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    // SAFETY: constantes de graisse fournies par AppKit.
    let weight = unsafe {
        if medium {
            NSFontWeightMedium
        } else {
            NSFontWeightRegular
        }
    };
    field.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setAlignment(NSTextAlignment::Center);
    field
}

/// Pastille ronde à la couleur de l'agenda.
fn pastille(mtm: MainThreadMarker, meeting: &Meeting) -> Retained<NSView> {
    let dot = NSBox::new(mtm);
    dot.setBoxType(NSBoxType::Custom);
    dot.setBorderWidth(0.0);
    dot.setCornerRadius(8.0);
    let color = match meeting.calendar_color {
        Some(c) => NSColor::colorWithSRGBRed_green_blue_alpha(c.r, c.g, c.b, 1.0),
        None => toolbox_kit::accent::color(),
    };
    dot.setFillColor(&color);
    dot.setTranslatesAutoresizingMaskIntoConstraints(false);
    dot.widthAnchor()
        .constraintEqualToConstant(16.0)
        .setActive(true);
    dot.heightAnchor()
        .constraintEqualToConstant(16.0)
        .setActive(true);
    Retained::into_super(dot)
}

fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(10.0);
    stack
}

/// La rangée d'actions : Rejoindre (↩), Dans 1 min (R), Plus tard ▾, Ignorer (⎋).
/// Chaque action remonte la chaîne des répondeurs jusqu'au délégué d'app.
fn actions(mtm: MainThreadMarker, meeting: &Meeting, now: Timestamp) -> Retained<NSStackView> {
    let mut views: Vec<Retained<NSView>> = Vec::new();

    if let Some(link) = meeting.video_link() {
        // Un simple lien web s'ouvre dans le navigateur : « Ouvrir le lien ».
        let (title, symbol, help) = if link.service.is_video() {
            (
                "Rejoindre",
                "video.fill",
                format!("Rejoindre sur {}", link.service.name()),
            )
        } else {
            (
                "Ouvrir le lien",
                "link",
                "Ouvrir le lien dans le navigateur".to_owned(),
            )
        };
        let join = button(mtm, title, symbol, sel!(joinMeeting:), "\r");
        join.setToolTip(Some(&NSString::from_str(&help)));
        join.setAccessibilityLabel(Some(&NSString::from_str(&help)));
        if let Some(color) = meeting.calendar_color {
            join.setBezelColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                color.r, color.g, color.b, 1.0,
            )));
            let text = match color.text_color() {
                TextColor::Black => NSColor::blackColor(),
                TextColor::White => NSColor::whiteColor(),
            };
            join.setContentTintColor(Some(&text));
        }
        views.push(Retained::into_super(Retained::into_super(join)));
    }

    let one_minute = button(
        mtm,
        "Dans 1 min",
        "clock.arrow.circlepath",
        sel!(snoozeOneMinute:),
        "r",
    );
    one_minute.setToolTip(Some(&NSString::from_str("Me rappeler dans 1 min (R)")));
    views.push(Retained::into_super(Retained::into_super(one_minute)));

    let later =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
    later.setControlSize(NSControlSize::Large);
    later.addItemWithTitle(&NSString::from_str("Plus tard"));
    let add_choice = |title: &str, action| {
        later.addItemWithTitle(&NSString::from_str(title));
        if let Some(item) = later.lastItem() {
            // Un NSPopUpButton se pose lui-même en cible de ses éléments : sans
            // effacer cette cible, l'action lui serait envoyée et ignorée.
            // SAFETY: sélecteur géré par le délégué d'app ; cible nulle = chaîne
            // des répondeurs, jusqu'au délégué.
            unsafe {
                item.setTarget(None);
                item.setAction(Some(action));
            }
        }
    };
    add_choice("Dans 5 min", sel!(snoozeFiveMinutes:));
    if Snooze::AtStart.until(meeting, now).is_some() {
        add_choice("À l'heure du début", sel!(snoozeAtStart:));
    }
    views.push(Retained::into_super(Retained::into_super(
        Retained::into_super(later),
    )));

    let dismiss = button(mtm, "Ignorer", "xmark", sel!(dismissAlert:), "\u{1b}");
    views.push(Retained::into_super(Retained::into_super(dismiss)));

    let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
    let stack = row(mtm, &refs);
    stack.setSpacing(14.0);
    stack
}

/// Bouton standard grande taille, avec icône SF Symbol et raccourci clavier.
fn button(
    mtm: MainThreadMarker,
    title: &str,
    symbol: &str,
    action: Sel,
    key: &str,
) -> Retained<NSButton> {
    // SAFETY: cible nulle = premier répondeur ; `action` est géré par le délégué d'app.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            None::<&AnyObject>,
            Some(action),
            mtm,
        )
    };
    button.setControlSize(NSControlSize::Large);
    button.setKeyEquivalent(&NSString::from_str(key));
    if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(title)),
    ) {
        button.setImage(Some(&image));
        button.setImagePosition(NSCellImagePosition::ImageLeading);
    }
    button
}
