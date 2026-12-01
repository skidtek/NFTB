//! Fenêtre Réglages standard à onglets en barre d'outils, comme les apps Apple.
//!
//! Comme le demandent les règles d'Apple, le titre de la fenêtre est celui de
//! l'onglet affiché, et la fenêtre rouvre le dernier onglet consulté. Signature
//! commune à toutes les apps de la boîte à outils : en bas de chaque onglet, les
//! initiales, la version et « Aucune donnée n'est collectée. ».

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBox, NSBoxType, NSColor, NSFont, NSImage, NSScrollView, NSStackView,
    NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSTextAlignment, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSBundle, NSPoint, NSRect, NSSize, NSString, NSUserDefaults};

/// Clé (dans les préférences de chaque app) du dernier onglet consulté.
const LAST_PANE: &str = "settingsLastPane";

/// Phrase de confidentialité, identique dans toutes les apps.
pub const PRIVACY: &str = "Aucune donnée n'est collectée.";

/// Identité affichée dans les Réglages.
#[derive(Debug, Clone, Copy)]
pub struct AppIdentity {
    /// Nom complet, en titre de fenêtre (« Never Forget Meeting »).
    pub name: &'static str,
    /// Initiales, en pied de page (« NFM »).
    pub initials: &'static str,
}

impl AppIdentity {
    /// « NFM · Version 0.1.0 · Aucune donnée n'est collectée. »
    pub fn footer(&self, version: &str) -> String {
        format!(
            "{} · Version {version} · {PRIVACY}",
            self.initials.to_uppercase()
        )
    }
}

/// Version de l'app (`CFBundleShortVersionString`), ou « ? » hors bundle.
pub fn bundle_version() -> String {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString"))
        .and_then(|v| v.downcast::<NSString>().ok())
        .map_or_else(|| "?".to_owned(), |v| v.to_string())
}

/// Un onglet : libellé, SF Symbol, contenu.
pub struct Tab {
    pub label: &'static str,
    pub symbol: &'static str,
    pub view: Retained<NSView>,
}

/// La fenêtre Réglages. Créée une fois, puis montrée à la demande.
pub struct SettingsWindow {
    window: Retained<NSWindow>,
    tabs: Retained<SettingsTabs>,
    footer: String,
    /// Taille commune des pages.
    page_size: NSSize,
    /// Un support fixe par onglet : son contenu est remplacé sur place. (Changer
    /// la vue du contrôleur d'un onglet déjà affiché ne rafraîchit pas l'écran.)
    holders: Vec<Retained<NSView>>,
    mtm: MainThreadMarker,
}

/// Met `content` dans `holder` à la place de l'ancien contenu, collé aux bords.
fn fill_holder(holder: &NSView, content: &NSView) {
    for old in holder.subviews().iter() {
        old.removeFromSuperview();
    }
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.addSubview(content);
    for constraint in [
        content
            .leadingAnchor()
            .constraintEqualToAnchor(&holder.leadingAnchor()),
        content
            .trailingAnchor()
            .constraintEqualToAnchor(&holder.trailingAnchor()),
        content
            .topAnchor()
            .constraintEqualToAnchor(&holder.topAnchor()),
        content
            .bottomAnchor()
            .constraintEqualToAnchor(&holder.bottomAnchor()),
    ] {
        constraint.setActive(true);
    }
}

impl SettingsWindow {
    /// Fenêtre Réglages d'une app : nom complet en titre, signature en bas.
    pub fn for_app(mtm: MainThreadMarker, identity: AppIdentity, tabs: Vec<Tab>) -> Self {
        Self::build(mtm, identity.name, identity.footer(&bundle_version()), tabs)
    }

    fn build(mtm: MainThreadMarker, title: &str, footer: String, tabs: Vec<Tab>) -> Self {
        let controller = SettingsTabs::alloc(mtm).set_ivars(());
        // SAFETY: initialiseur désigné de NSViewController (nib absent).
        let controller: Retained<SettingsTabs> = unsafe {
            msg_send![super(controller), initWithNibName: None::<&NSString>, bundle: None::<&NSBundle>]
        };
        controller.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        // Toutes les pages prennent la taille de la plus grande : la fenêtre ne
        // saute pas d'un onglet à l'autre et la signature reste tout en bas.
        let pages: Vec<(Tab, Retained<NSView>)> = tabs
            .into_iter()
            .map(|tab| {
                let view = with_footer(mtm, &tab.view, &footer);
                (tab, view)
            })
            .collect();
        let size = pages.iter().fold(NSSize::new(0.0, 0.0), |max, (_, view)| {
            let s = view.frame().size;
            NSSize::new(max.width.max(s.width), max.height.max(s.height))
        });
        let mut holders = Vec::new();
        for (tab, view) in pages {
            let page = NSViewController::new(mtm);
            let holder =
                NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
            fill_holder(&holder, &view);
            page.setView(&holder);
            holders.push(holder);
            page.setPreferredContentSize(size);
            page.setTitle(Some(&NSString::from_str(tab.label)));
            let item = NSTabViewItem::tabViewItemWithViewController(&page);
            item.setLabel(&NSString::from_str(tab.label));
            item.setImage(
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str(tab.symbol),
                    Some(&NSString::from_str(tab.label)),
                )
                .as_deref(),
            );
            controller.addTabViewItem(&item);
        }
        // Dernier onglet consulté, puis titre = son nom.
        let count = controller.tabViewItems().count() as isize;
        let last =
            NSUserDefaults::standardUserDefaults().integerForKey(&NSString::from_str(LAST_PANE));
        if (0..count).contains(&last) {
            controller.setSelectedTabViewItemIndex(last);
        }
        let window = NSWindow::windowWithContentViewController(&controller);
        let selected = controller.selectedTabViewItemIndex().max(0) as usize;
        let pane = controller
            .tabViewItems()
            .iter()
            .nth(selected)
            .map(|item| item.label().to_string())
            .unwrap_or_else(|| title.to_owned());
        window.setTitle(&NSString::from_str(&pane));
        window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        // SAFETY: on garde la fenêtre (Retained) ; AppKit ne doit pas la libérer à la fermeture.
        unsafe { window.setReleasedWhenClosed(false) };
        window.center();
        Self {
            window,
            tabs: controller,
            footer,
            page_size: size,
            holders,
            mtm,
        }
    }

    /// Remplace le contenu d'un onglet (ex. liste d'agendas mise à jour), sur
    /// place : l'onglet affiché se met à jour aussitôt.
    pub fn replace_tab_view(&self, index: usize, view: &NSView) {
        let Some(holder) = self.holders.get(index) else {
            return;
        };
        let page = with_footer(self.mtm, view, &self.footer);
        // Un contenu plus grand qu'avant (message ajouté…) agrandit la page.
        let wanted = page.fittingSize();
        let size = NSSize::new(
            wanted.width.max(self.page_size.width),
            wanted.height.max(self.page_size.height),
        );
        fill_holder(holder, &page);
        if size.width > holder.frame().size.width || size.height > holder.frame().size.height {
            holder.setFrameSize(size);
            if let Some(controller) = self
                .tabs
                .tabViewItems()
                .iter()
                .nth(index)
                .and_then(|item| item.viewController(self.mtm))
            {
                controller.setPreferredContentSize(size);
            }
        }
    }

    /// Montre la fenêtre au premier plan.
    pub fn show(&self, mtm: MainThreadMarker) {
        NSApplication::sharedApplication(mtm).activate();
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn is_visible(&self) -> bool {
        self.window.isVisible()
    }
}

/// Le contenu d'un onglet, avec le pied de page centré en dessous.
fn with_footer(mtm: MainThreadMarker, content: &NSView, footer: &str) -> Retained<NSView> {
    // Le contenu garde la taille qu'il s'est donnée (liste défilante comprise).
    let size = content.frame().size;
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    if size.width > 0.0 && size.height > 0.0 {
        content
            .widthAnchor()
            .constraintEqualToConstant(size.width)
            .setActive(true);
        content
            .heightAnchor()
            .constraintEqualToConstant(size.height)
            .setActive(true);
    }
    let label = NSTextField::labelWithString(&NSString::from_str(footer), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    label.setTextColor(Some(&NSColor::tertiaryLabelColor()));
    label.setAlignment(NSTextAlignment::Center);
    label.setSelectable(true);

    // Le contenu reste en haut, la signature est ancrée tout en bas de la page :
    // si la fenêtre est plus haute que le contenu (onglet plus court qu'un
    // autre), l'espace libre se place entre les deux.
    let page = NSView::new(mtm);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    page.addSubview(content);
    page.addSubview(&label);
    let activate =
        |constraint: Retained<objc2_app_kit::NSLayoutConstraint>| constraint.setActive(true);
    activate(
        content
            .topAnchor()
            .constraintEqualToAnchor(&page.topAnchor()),
    );
    activate(
        content
            .centerXAnchor()
            .constraintEqualToAnchor(&page.centerXAnchor()),
    );
    activate(
        content
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor(&page.leadingAnchor()),
    );
    activate(
        page.trailingAnchor()
            .constraintGreaterThanOrEqualToAnchor(&content.trailingAnchor()),
    );
    activate(
        label
            .centerXAnchor()
            .constraintEqualToAnchor(&page.centerXAnchor()),
    );
    activate(
        label
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&page.leadingAnchor(), 12.0),
    );
    activate(
        page.bottomAnchor()
            .constraintEqualToAnchor_constant(&label.bottomAnchor(), 14.0),
    );
    activate(
        label
            .topAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&content.bottomAnchor(), 12.0),
    );
    page.setFrameSize(page.fittingSize());
    page
}

// Vue « retournée » : le contenu d'une liste défilante commence en haut.
define_class!(
    // SAFETY: sous-classe de NSTabViewController sans état ni `Drop`, thread principal.
    #[unsafe(super(NSTabViewController, NSViewController, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKSettingsTabs"]
    struct SettingsTabs;

    impl SettingsTabs {
        // Onglet choisi : titre de la fenêtre et mémoire du dernier onglet.
        #[unsafe(method(tabView:didSelectTabViewItem:))]
        fn did_select(&self, tab_view: &objc2_app_kit::NSTabView, item: Option<&NSTabViewItem>) {
            // SAFETY: implémentation de NSTabViewController, même signature.
            let () = unsafe { msg_send![super(self), tabView: tab_view, didSelectTabViewItem: item] };
            let Some(item) = item else { return };
            let index = tab_view.indexOfTabViewItem(item);
            NSUserDefaults::standardUserDefaults()
                .setInteger_forKey(index, &NSString::from_str(LAST_PANE));
            if let Some(window) = self.view().window() {
                window.setTitle(&item.label());
            }
        }
    }
);

define_class!(
    // SAFETY: sous-classe de NSView sans état ni `Drop`.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKFlippedView"]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// Liste défilante de taille fixe pour une page de Réglages (apps exclues,
/// tableaux…) : la page garde sa taille quel que soit le nombre de lignes.
/// `empty` s'affiche quand il n'y a aucune ligne.
pub fn scrolling_list(
    mtm: MainThreadMarker,
    rows: &[Retained<NSView>],
    empty: &str,
    size: NSSize,
) -> Retained<NSView> {
    let views: Vec<&NSView> = rows.iter().map(|r| &**r).collect();
    let list = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
    list.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    list.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
    list.setSpacing(6.0);
    list.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 8.0,
        left: 10.0,
        bottom: 8.0,
        right: 10.0,
    });
    if rows.is_empty() {
        let label = NSTextField::labelWithString(&NSString::from_str(empty), mtm);
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        list.addArrangedSubview(&label);
    }

    let document = FlippedView::alloc(mtm).set_ivars(());
    // SAFETY: `init` de NSView, appelé une seule fois.
    let document: Retained<FlippedView> = unsafe { msg_send![super(document), init] };
    list.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(&list);
    let activate =
        |constraint: Retained<objc2_app_kit::NSLayoutConstraint>| constraint.setActive(true);
    activate(
        list.leadingAnchor()
            .constraintEqualToAnchor(&document.leadingAnchor()),
    );
    activate(
        list.trailingAnchor()
            .constraintEqualToAnchor(&document.trailingAnchor()),
    );
    activate(
        list.topAnchor()
            .constraintEqualToAnchor(&document.topAnchor()),
    );
    activate(
        document
            .bottomAnchor()
            .constraintEqualToAnchor(&list.bottomAnchor()),
    );

    let scroll =
        NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDocumentView(Some(&document));
    let clip = scroll.contentView();
    activate(
        document
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor()),
    );
    activate(
        document
            .trailingAnchor()
            .constraintEqualToAnchor(&clip.trailingAnchor()),
    );
    activate(
        document
            .topAnchor()
            .constraintEqualToAnchor(&clip.topAnchor()),
    );

    // Cadre arrondi discret, comme les listes des Réglages Système.
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setCornerRadius(8.0);
    frame.setBorderColor(&NSColor::separatorColor());
    frame.setFillColor(&NSColor::controlBackgroundColor());
    frame.setContentViewMargins(NSSize::new(0.0, 0.0));
    frame.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    let content = NSView::new(mtm);
    frame.setContentView(Some(&content));
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(&scroll);
    activate(
        scroll
            .leadingAnchor()
            .constraintEqualToAnchor(&content.leadingAnchor()),
    );
    activate(
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor(&content.trailingAnchor()),
    );
    activate(
        scroll
            .topAnchor()
            .constraintEqualToAnchor(&content.topAnchor()),
    );
    activate(
        scroll
            .bottomAnchor()
            .constraintEqualToAnchor(&content.bottomAnchor()),
    );
    frame.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(frame.widthAnchor().constraintEqualToConstant(size.width));
    activate(frame.heightAnchor().constraintEqualToConstant(size.height));
    Retained::into_super(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_shows_initials_version_and_privacy() {
        let identity = AppIdentity {
            name: "Never Forget Meeting",
            initials: "nfm",
        };
        assert_eq!(
            identity.footer("0.1.0"),
            "NFM · Version 0.1.0 · Aucune donnée n'est collectée."
        );
    }
}
