//! Barre de capture (⌃⇧1), sur le modèle de celle de ⌘⇧5 dans macOS : des icônes
//! seules groupées par familles, un clic sélectionne le mode, « Capturer » (ou ↩)
//! le lance ; menu Options pour la sortie. Elle n'apparaît jamais dans les captures.

use std::cell::{Cell, RefCell};

use nff_core::{AfterCapture, BarMetrics, BarSize, Mode, SaveFolder};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezelStyle, NSBox, NSBoxType, NSButton, NSButtonType, NSColor, NSControlSize,
    NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSFont, NSFontWeightRegular,
    NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSImageSymbolConfiguration,
    NSLayoutAttribute, NSMenu, NSMenuItem, NSPopUpButton, NSSharingService, NSStackView,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use toolbox_kit::accent;
use toolbox_kit::floating_panel::{FloatingPanel, screen_under_mouse};
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::menu_bar::{menu_item, section_header, separator};

use crate::{app, prefs};

/// Écart entre la barre et le bas de l'écran (comme ⌘⇧5).
const BOTTOM_MARGIN: f64 = 72.0;

/// Les modes de la barre, groupés : capture d'image, puis outils.
const GROUPS: [&[Mode]; 2] = [
    &[Mode::Screen, Mode::Window, Mode::Area, Mode::Scroll],
    &[Mode::Text, Mode::Color, Mode::Measure, Mode::Last],
];

/// Codes de touches : ↩, ←, →.
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;
const KEY_LEFT: u16 = 123;
const KEY_RIGHT: u16 = 124;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn symbol(name: &str, label: &str, size: f64) -> Option<Retained<NSImage>> {
    let image =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), Some(&ns(label)))?;
    // SAFETY: constante de graisse fournie par AppKit.
    let weight = unsafe { NSFontWeightRegular };
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
    image.imageWithSymbolConfiguration(&config)
}

/// Modes dans l'ordre de la barre (pour les flèches).
fn as_view(view: &NSView) -> Retained<NSView> {
    use objc2::Message;
    view.retain()
}

fn bar_order() -> Vec<Mode> {
    GROUPS.iter().flat_map(|g| g.iter().copied()).collect()
}

/// Raccourcis de la barre : ↩ capture, ← → changent de mode (⎋ ferme, géré par le panneau).
fn key_handler(event: &NSEvent) -> bool {
    let action = match event.keyCode() {
        KEY_RETURN | KEY_ENTER => Some(0),
        KEY_LEFT => Some(-1),
        KEY_RIGHT => Some(1),
        _ => None,
    };
    let Some(step) = action else { return false };
    app::with(|a| {
        if step == 0 {
            a.capture_from_bar();
        } else {
            a.move_bar_selection(step);
        }
    });
    true
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFBarTarget"]
    pub struct BarTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for BarTarget {}

    impl BarTarget {
        /// Clic sur une icône : sélectionne le mode (comme ⌘⇧5).
        #[unsafe(method(selectMode:))]
        fn select_mode(&self, sender: &NSButton) {
            if let Some(mode) = bar_order().get(sender.tag().max(0) as usize).copied() {
                app::with(|a| a.select_bar_mode(mode));
            }
        }

        #[unsafe(method(captureNow:))]
        fn capture_now(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::capture_from_bar);
        }

        #[unsafe(method(chooseFolder:))]
        fn choose_folder(&self, sender: &NSMenuItem) {
            if let Some(folder) = SaveFolder::PRESETS.get(sender.tag().max(0) as usize).cloned() {
                app::with(|a| a.set_save_folder(folder));
            }
        }

        #[unsafe(method(chooseOtherFolder:))]
        fn choose_other_folder(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::choose_other_folder);
        }

        #[unsafe(method(chooseAfter:))]
        fn choose_after(&self, sender: &NSMenuItem) {
            if let Some(after) = AfterCapture::MENU.get(sender.tag().max(0) as usize).copied() {
                app::with(|a| a.set_after_capture(after));
            }
        }

        #[unsafe(method(chooseShare:))]
        fn choose_share(&self, sender: &NSMenuItem) {
            let title = sender.title().to_string();
            app::with(|a| a.set_share_service(&title));
        }

        #[unsafe(method(chooseSize:))]
        fn choose_size(&self, sender: &NSMenuItem) {
            if let Some(size) = BarSize::ALL.get(sender.tag().max(0) as usize).copied() {
                app::with(|a| a.set_bar_size(size));
            }
        }

        #[unsafe(method(closeBar:))]
        fn close_bar(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.run_mode_close_bar());
        }
    }
);

impl BarTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct CaptureBar {
    mtm: MainThreadMarker,
    panel: Retained<FloatingPanel>,
    target: Retained<BarTarget>,
    /// Les contrôles de la barre, reconstruits quand la taille change.
    parts: RefCell<Parts>,
    size: Cell<BarSize>,
    selected: Cell<Mode>,
}

struct Parts {
    /// Un bouton par mode, dans l'ordre de `bar_order()`.
    buttons: Vec<Retained<NSButton>>,
    options: Retained<NSPopUpButton>,
    capture: Retained<NSButton>,
}

/// Bouton d'icône, style « barre d'accessoires » : transparent au repos (fond au
/// survol), sélection neutre comme ⌘⇧5.
fn icon_button(
    mtm: MainThreadMarker,
    name: &str,
    label: &str,
    metrics: &BarMetrics,
    target: &BarTarget,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que la barre ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithImage_target_action(
            &symbol(name, label, metrics.symbol_size).unwrap_or_default(),
            Some(target),
            Some(action),
            mtm,
        )
    };
    button.setBezelStyle(NSBezelStyle::AccessoryBar);
    button.setButtonType(NSButtonType::PushOnPushOff);
    button.setShowsBorderOnlyWhileMouseInside(true);
    button.setBezelColor(Some(&NSColor::tertiaryLabelColor()));
    button.setContentTintColor(Some(&NSColor::labelColor()));
    button.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageOnly);
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    button
        .widthAnchor()
        .constraintEqualToConstant(metrics.button_width)
        .setActive(true);
    button
        .heightAnchor()
        .constraintEqualToConstant(metrics.button_height)
        .setActive(true);
    button
}

/// Séparateur vertical entre deux groupes.
fn divider(mtm: MainThreadMarker, height: f64) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    line.widthAnchor()
        .constraintEqualToConstant(1.0)
        .setActive(true);
    line.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
    line
}

/// Construit la barre à la taille `size` : le verre et ses contrôles.
fn build(mtm: MainThreadMarker, target: &BarTarget, size: BarSize) -> (Retained<NSView>, Parts) {
    let metrics = size.metrics();
    let control_size = match size {
        BarSize::Fine => NSControlSize::Small,
        BarSize::Standard => NSControlSize::Regular,
        BarSize::Xl => NSControlSize::Large,
    };
    let close = icon_button(
        mtm,
        "xmark.circle.fill",
        "Fermer",
        &metrics,
        target,
        sel!(closeBar:),
    );
    close.setButtonType(NSButtonType::MomentaryPushIn);
    close.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    close.setToolTip(Some(&ns("Fermer (⎋)")));

    // (vue, est-ce un séparateur ?)
    let mut views: Vec<(Retained<NSView>, bool)> = vec![(as_view(&close), false)];
    let mut buttons = Vec::new();
    for group in GROUPS {
        views.push((as_view(&divider(mtm, metrics.divider_height)), true));
        for mode in group {
            let button = icon_button(
                mtm,
                mode.symbol(),
                mode.title(),
                &metrics,
                target,
                sel!(selectMode:),
            );
            button.setTag(buttons.len() as isize);
            // XL : le nom sous l'icône, à part, pour que la sélection ne couvre que l'icône.
            let view = if metrics.labels {
                let name =
                    objc2_app_kit::NSTextField::labelWithString(&ns(mode.short_title()), mtm);
                name.setFont(Some(&NSFont::systemFontOfSize(11.0)));
                name.setTextColor(Some(&NSColor::secondaryLabelColor()));
                let column = NSStackView::stackViewWithViews(
                    &NSArray::from_slice(&[as_view(&button).as_ref(), as_view(&name).as_ref()]),
                    mtm,
                );
                column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
                column.setAlignment(NSLayoutAttribute::CenterX);
                column.setSpacing(2.0);
                as_view(&column)
            } else {
                as_view(&button)
            };
            views.push((view, false));
            buttons.push(button);
        }
    }
    views.push((as_view(&divider(mtm, metrics.divider_height)), true));

    let options =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
    options.setBezelStyle(NSBezelStyle::AccessoryBar);
    options.setControlSize(control_size);
    options.setFont(Some(&NSFont::systemFontOfSize(metrics.text_size)));
    options.setToolTip(Some(&ns("Où enregistrer, et quoi faire après la capture")));
    views.push((as_view(&options), false));

    // SAFETY: la cible vit aussi longtemps que la barre ; l'action existe.
    let capture = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns("Capturer"),
            Some(target),
            Some(sel!(captureNow:)),
            mtm,
        )
    };
    capture.setControlSize(control_size);
    capture.setFont(Some(&NSFont::systemFontOfSize(metrics.text_size)));
    capture.setToolTip(Some(&ns("Lancer le mode sélectionné (↩)")));
    views.push((as_view(&capture), false));

    let refs: Vec<&NSView> = views.iter().map(|(v, _)| &**v).collect();
    let row = NSStackView::stackViewWithViews(&NSArray::from_slice(&refs), mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::CenterY);
    row.setSpacing(metrics.spacing);
    // Écarts de part et d'autre des séparateurs, comme les groupes de ⌘⇧5.
    for pair in views.windows(2) {
        if pair[0].1 || pair[1].1 {
            row.setCustomSpacing_afterView(metrics.group_gap, &pair[0].0);
        }
    }
    // Marges explicites : le verre ne tient pas compte des marges de la pile.
    let padded = NSView::new(mtm);
    row.setTranslatesAutoresizingMaskIntoConstraints(false);
    padded.addSubview(&row);
    for constraint in [
        row.leadingAnchor()
            .constraintEqualToAnchor_constant(&padded.leadingAnchor(), metrics.inset_x),
        padded
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&row.trailingAnchor(), metrics.inset_x),
        row.topAnchor()
            .constraintEqualToAnchor_constant(&padded.topAnchor(), metrics.inset_y),
        padded
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&row.bottomAnchor(), metrics.inset_y),
    ] {
        constraint.setActive(true);
    }

    // Verre de macOS 26 (Liquid Glass), comme le bandeau de NFP.
    let background = NSGlassEffectView::new(mtm);
    background.setStyle(NSGlassEffectViewStyle::Regular);
    background.setCornerRadius(metrics.corner_radius);
    background.setContentView(Some(&padded));
    (
        Retained::into_super(background),
        Parts {
            buttons,
            options,
            capture,
        },
    )
}

impl CaptureBar {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let panel = FloatingPanel::new(mtm);
        // Jamais dans un partage d'écran ni dans une capture (sauf en développement,
        // pour vérifier son dessin : NFF_DEV_CAPTURABLE=1).
        panel.set_hidden_from_screen_sharing(std::env::var_os("NFF_DEV_CAPTURABLE").is_none());
        panel.set_key_handler(key_handler);
        panel.set_on_close(|| app::with(|a| a.bar_closed()));
        let target = BarTarget::new(mtm);
        let size = prefs::bar_size();
        let (content, parts) = build(mtm, &target, size);
        panel.setContentView(Some(&content));
        let bar = Self {
            mtm,
            panel,
            target,
            parts: RefCell::new(parts),
            size: Cell::new(size),
            selected: Cell::new(prefs::bar_mode()),
        };
        bar.rebuild_options();
        bar
    }

    /// Nouvelle taille (Réglages ou menu Options) : la barre est reconstruite, et
    /// réaffichée si elle était ouverte.
    pub fn set_size(&self, size: BarSize, shortcuts: &[(Mode, Option<Shortcut>)]) {
        if self.size.replace(size) == size {
            return;
        }
        let was_visible = self.is_visible();
        let (content, parts) = build(self.mtm, &self.target, size);
        self.panel.setContentView(Some(&content));
        *self.parts.borrow_mut() = parts;
        self.rebuild_options();
        if was_visible {
            self.show(shortcuts);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn toggle(&self, shortcuts: &[(Mode, Option<Shortcut>)]) {
        if self.is_visible() {
            self.dismiss();
        } else {
            self.show(shortcuts);
        }
    }

    pub fn dismiss(&self) {
        self.panel.dismiss();
    }

    pub fn selected(&self) -> Mode {
        self.selected.get()
    }

    /// Sélectionne un mode (clic, flèches) ; il est mémorisé pour la prochaine fois.
    pub fn select(&self, mode: Mode) {
        self.selected.set(mode);
        prefs::set_bar_mode(mode);
        for (button, m) in self.parts.borrow().buttons.iter().zip(bar_order()) {
            button.setState(if m == mode {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
    }

    /// ← → : mode précédent ou suivant.
    pub fn move_selection(&self, step: isize) {
        let order = bar_order();
        let index = order
            .iter()
            .position(|m| *m == self.selected())
            .unwrap_or(0) as isize;
        let next = (index + step).rem_euclid(order.len() as isize) as usize;
        self.select(order[next]);
    }

    /// Montre la barre en bas de l'écran sous le pointeur, menu Options à jour.
    pub fn show(&self, shortcuts: &[(Mode, Option<Shortcut>)]) {
        for (button, mode) in self.parts.borrow().buttons.iter().zip(bar_order()) {
            let key = shortcuts
                .iter()
                .find(|(m, _)| *m == mode)
                .and_then(|(_, s)| s.as_ref())
                .map(|s| format!(" — {s}"))
                .unwrap_or_default();
            button.setToolTip(Some(&ns(&format!("{}{key}", mode.title()))));
        }
        // Bouton par défaut dans la couleur d'accentuation, comme ⌘⇧5.
        self.parts
            .borrow()
            .capture
            .setBezelColor(Some(&accent::color()));
        self.parts.borrow().capture.setKeyEquivalent(&ns("\r"));
        self.select(self.selected());
        self.rebuild_options();
        let Some(screen) = screen_under_mouse(self.mtm) else {
            return;
        };
        let Some(content) = self.panel.contentView() else {
            return;
        };
        let size: NSSize = content.fittingSize();
        let visible = screen.visibleFrame();
        let frame = NSRect::new(
            NSPoint::new(
                visible.origin.x + (visible.size.width - size.width) / 2.0,
                visible.origin.y + BOTTOM_MARGIN,
            ),
            size,
        );
        self.panel.present(frame);
    }

    /// Menu Options : Enregistrer dans…, Après la capture…, Partager vers ▸.
    fn rebuild_options(&self) {
        let mtm = self.mtm;
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        // Premier élément d'un menu déroulant : le titre du bouton.
        menu.addItem(&menu_item(mtm, "Options", None, ""));

        let folder = prefs::save_folder();
        menu.addItem(&section_header(mtm, "Enregistrer dans"));
        for (index, preset) in SaveFolder::PRESETS.iter().enumerate() {
            let item = self.item(&preset.label(), sel!(chooseFolder:), index);
            item.setState(if *preset == folder {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu.addItem(&item);
        }
        let other_title = match &folder {
            SaveFolder::Custom(_) => format!("{}…", folder.label()),
            _ => "Autre dossier…".to_owned(),
        };
        let other = self.item(&other_title, sel!(chooseOtherFolder:), 0);
        other.setState(if matches!(folder, SaveFolder::Custom(_)) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&other);

        menu.addItem(&separator(mtm));
        let after = prefs::after_capture();
        menu.addItem(&section_header(mtm, "Après la capture"));
        for (index, choice) in AfterCapture::MENU.iter().enumerate() {
            let item = self.item(choice.label(), sel!(chooseAfter:), index);
            item.setState(if *choice == after {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu.addItem(&item);
        }
        let share = menu_item(mtm, "Partager vers", None, "");
        let services = NSMenu::new(mtm);
        let chosen = prefs::share_service().filter(|_| after == AfterCapture::Share);
        for service in share_services() {
            let title = service.title().to_string();
            let item = self.item(&title, sel!(chooseShare:), 0);
            item.setImage(Some(&service.image()));
            item.setState(if chosen.as_deref() == Some(title.as_str()) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            services.addItem(&item);
        }
        share.setSubmenu(Some(&services));
        share.setState(if after == AfterCapture::Share {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&share);
        // Taille de la barre, au choix (aussi dans Réglages → Général).
        menu.addItem(&separator(mtm));
        let size_item = menu_item(mtm, "Taille de la barre", None, "");
        let sizes = NSMenu::new(mtm);
        for (index, size) in BarSize::ALL.iter().enumerate() {
            let item = self.item(size.label(), sel!(chooseSize:), index);
            item.setState(if *size == self.size.get() {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            sizes.addItem(&item);
        }
        size_item.setSubmenu(Some(&sizes));
        menu.addItem(&size_item);
        self.parts.borrow().options.setMenu(Some(&menu));
    }

    fn item(&self, title: &str, action: objc2::runtime::Sel, tag: usize) -> Retained<NSMenuItem> {
        let item = menu_item(self.mtm, title, Some(action), "");
        // SAFETY: la cible vit aussi longtemps que la barre.
        unsafe { item.setTarget(Some(&self.target)) };
        item.setTag(tag as isize);
        item
    }
}

/// Les services de partage de macOS qui acceptent une image (AirDrop, Mail…).
fn share_services() -> Vec<Retained<NSSharingService>> {
    let Some(image) = symbol("photo", "Capture", 16.0) else {
        return Vec::new();
    };
    let items = NSArray::from_slice(&[AsRef::<AnyObject>::as_ref(&*image)]);
    // SAFETY: une image est un élément de partage valide. API marquée dépréciée,
    // mais seule façon de lister les services pour un menu à nous (le remplaçant,
    // `standardShareMenuItem`, partage tout de suite sans laisser choisir).
    #[allow(deprecated)]
    let services = unsafe { NSSharingService::sharingServicesForItems(&items) };
    services.iter().collect()
}
