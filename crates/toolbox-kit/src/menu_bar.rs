//! Icône de barre des menus et construction de menus `NSMenu` standard.

use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSString;

/// Une icône dans la barre des menus, dessinée avec un SF Symbol « template »
/// (elle suit donc automatiquement le mode clair/sombre).
///
/// L'icône disparaît quand cette valeur est détruite : gardez-la vivante.
pub struct MenuBarIcon {
    item: Retained<NSStatusItem>,
    mtm: MainThreadMarker,
    /// Image (symbole ou dessin) et description courants, pour redessiner avec
    /// ou sans pastille.
    symbol: std::cell::RefCell<(Source, String)>,
    badge: std::cell::Cell<bool>,
    /// Image rendue en « template » (monochrome, suit la barre) ; faux pour une
    /// image en couleur, ex. un voyant vert, orange ou rouge.
    template: std::cell::Cell<bool>,
    /// Police à chiffres fixes déjà posée sur le bouton.
    value_font: std::cell::Cell<bool>,
}

impl MenuBarIcon {
    /// Crée l'icône. `symbol` est le nom d'un SF Symbol (ex. `calendar.badge.clock`),
    /// `label` sert de description VoiceOver et d'info-bulle.
    pub fn new(mtm: MainThreadMarker, symbol: &str, label: &str) -> Self {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let icon = Self {
            item,
            mtm,
            symbol: std::cell::RefCell::new((Source::Symbol(String::new()), String::new())),
            badge: Default::default(),
            template: std::cell::Cell::new(true),
            value_font: std::cell::Cell::new(false),
        };
        icon.set_symbol(symbol, label);
        icon
    }

    /// Crée l'icône avec une image dessinée par l'app (ex. son pictogramme, voir
    /// [`drawn_image`]) plutôt qu'un SF Symbol. Elle est rendue en « template ».
    pub fn with_image(mtm: MainThreadMarker, image: &NSImage, label: &str) -> Self {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let icon = Self {
            item,
            mtm,
            symbol: std::cell::RefCell::new((Source::Image(image.retain()), label.to_owned())),
            badge: Default::default(),
            template: std::cell::Cell::new(true),
            value_font: std::cell::Cell::new(false),
        };
        icon.render();
        icon
    }

    /// Remplace l'image affichée par une image dessinée.
    pub fn set_image(&self, image: &NSImage, label: &str) {
        *self.symbol.borrow_mut() = (Source::Image(image.retain()), label.to_owned());
        self.render();
    }

    /// Image en couleur plutôt que « template » : à réserver à un état qui
    /// porte du sens (voyant), l'icône ordinaire restant monochrome (HIG).
    pub fn set_template(&self, template: bool) {
        if self.template.replace(template) != template {
            self.render();
        }
    }

    /// Change le symbole affiché (ex. état d'avertissement) et sa description.
    pub fn set_symbol(&self, symbol: &str, label: &str) {
        *self.symbol.borrow_mut() = (Source::Symbol(symbol.to_owned()), label.to_owned());
        self.render();
    }

    /// Pastille (petit point en haut à droite de l'icône), ex. « mise à jour
    /// disponible ». Elle reste « template » : elle suit les couleurs de la barre.
    pub fn set_badge(&self, on: bool) {
        if self.badge.replace(on) != on {
            self.render();
        }
    }

    fn render(&self) {
        let (source, label) = self.symbol.borrow().clone();
        let Some(button) = self.item.button(self.mtm) else {
            return;
        };
        let label = NSString::from_str(&label);
        let image = match source {
            Source::Image(image) => Some(image),
            Source::Symbol(symbol) => {
                let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str(&symbol),
                    Some(&label),
                );
                // Rendu par défaut : un symbole de 13 pt aux traits fins, à cheval sur
                // deux pixels sur un écran 1× (gris et flou). En 15 pt « medium »,
                // taille arrondie au point, il est net et blanc comme les autres icônes.
                // SAFETY: constante AppKit fournie par le système.
                let config =
                    objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                        15.0,
                        unsafe { objc2_app_kit::NSFontWeightMedium },
                    );
                image.map(|i| {
                    let i = i.imageWithSymbolConfiguration(&config).unwrap_or(i);
                    let size = i.size();
                    i.setSize(objc2_foundation::NSSize::new(
                        size.width.round(),
                        size.height.round(),
                    ));
                    i
                })
            }
        };
        match image {
            Some(image) => {
                let image = if self.badge.get() {
                    with_badge(&image)
                } else {
                    image
                };
                image.setTemplate(self.template.get());
                image.setAccessibilityDescription(Some(&label));
                button.setImage(Some(&image));
            }
            // Symbole inconnu sur ce système : un texte plutôt qu'une icône vide.
            None => button.setTitle(&label),
        }
        button.setToolTip(Some(&label));
    }

    /// Attache le menu affiché au clic sur l'icône.
    pub fn set_menu(&self, menu: &NSMenu) {
        self.item.setMenu(Some(menu));
    }

    /// Texte court à droite de l'icône (ex. « dans 12 min ») ; `None` pour l'icône seule.
    pub fn set_title(&self, title: Option<&str>) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setTitle(&NSString::from_str(title.unwrap_or("")));
        }
    }

    /// Comme [`Self::set_title`], en chiffres à chasse fixe : une valeur qui change
    /// (débit, pourcentage) ne fait pas bouger les icônes voisines.
    pub fn set_value_title(&self, title: Option<&str>) {
        if let Some(button) = self.item.button(self.mtm) {
            // La police ne change pas : la poser une fois évite un calcul de mise en
            // page à chaque valeur.
            if !self.value_font.replace(true) {
                // SAFETY: constante AppKit fournie par le système.
                let weight = unsafe { objc2_app_kit::NSFontWeightRegular };
                let size = objc2_app_kit::NSFont::systemFontSize();
                let font =
                    objc2_app_kit::NSFont::monospacedDigitSystemFontOfSize_weight(size, weight);
                button.setFont(Some(&font));
            }
            button.setTitle(&NSString::from_str(title.unwrap_or("")));
        }
    }

    /// Ouvre le menu de l'icône, comme un clic (ex. commande reçue par URL).
    pub fn open_menu(&self) {
        if let Some(button) = self.item.button(self.mtm) {
            // SAFETY: `performClick:` accepte un expéditeur nul ; appelé sur le
            // thread principal, comme toute la classe.
            unsafe { button.performClick(None) };
        }
    }

    /// Estompe l'icône (ex. capture en pause) ou lui rend son aspect normal.
    pub fn set_dimmed(&self, dimmed: bool) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setAppearsDisabled(dimmed);
        }
    }

    /// Nom stable de l'icône : macOS retient sa place dans la barre (glissée avec
    /// ⌘) d'un lancement à l'autre, et les gestionnaires de barre (NCB) peuvent
    /// la reconnaître. Indispensable quand une app a plusieurs icônes.
    pub fn set_autosave_name(&self, name: &str) {
        self.item.setAutosaveName(Some(&NSString::from_str(name)));
    }

    /// Affiche ou masque l'icône sans la détruire.
    pub fn set_visible(&self, visible: bool) {
        self.item.setVisible(visible);
    }
}

/// D'où vient l'image de l'icône.
#[derive(Clone)]
enum Source {
    Symbol(String),
    Image(Retained<NSImage>),
}

/// Une image dessinée à la demande (à chaque résolution d'écran, donc nette en
/// 1× comme en 2×). `draw` reçoit le rectangle, origine en bas à gauche, en points.
pub fn drawn_image(
    width: f64,
    height: f64,
    draw: impl Fn(objc2_foundation::NSRect) + 'static,
) -> Retained<NSImage> {
    let block = block2::RcBlock::new(move |rect: objc2_foundation::NSRect| {
        draw(rect);
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(
        objc2_foundation::NSSize::new(width, height),
        false,
        &block,
    )
}

/// L'image avec un point en haut à droite, détouré pour rester lisible.
fn with_badge(base: &NSImage) -> Retained<NSImage> {
    use objc2_app_kit::{NSBezierPath, NSColor, NSCompositingOperation, NSGraphicsContext};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let size = base.size();
    let base = base.retain();
    let block = block2::RcBlock::new(move |rect: NSRect| -> objc2::runtime::Bool {
        base.drawInRect(rect);
        let dot = 6.0;
        let ring = 1.5;
        let center = NSPoint::new(rect.size.width - dot / 2.0, rect.size.height - dot / 2.0);
        let oval = |radius: f64| {
            NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(center.x - radius, center.y - radius),
                NSSize::new(radius * 2.0, radius * 2.0),
            ))
        };
        if let Some(context) = NSGraphicsContext::currentContext() {
            context.setCompositingOperation(NSCompositingOperation::Clear);
            oval(dot / 2.0 + ring).fill();
            context.setCompositingOperation(NSCompositingOperation::SourceOver);
        }
        NSColor::blackColor().set();
        oval(dot / 2.0).fill();
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &block)
}

/// Un élément de menu. `action` est envoyé au premier répondeur (cible nulle),
/// `key` est le raccourci (ex. `"q"` pour ⌘Q, `""` pour aucun).
pub fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: `action` est un sélecteur valide ; la cible nulle délègue l'envoi à la
    // chaîne des répondeurs d'AppKit, qui ignore les sélecteurs que personne ne gère.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}

/// Un élément de menu grisé, purement informatif.
pub fn info_item(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    let item = menu_item(mtm, title, None, "");
    item.setEnabled(false);
    item
}

/// Un titre de section de menu (style macOS 14+).
pub fn section_header(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(title), mtm)
}

/// Un séparateur de menu standard.
pub fn separator(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    NSMenuItem::separatorItem(mtm)
}
