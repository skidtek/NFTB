//! Aperçu Quick Look de fichiers, montré sans prendre le clavier.
//!
//! Le panneau système `QLPreviewPanel` cherche un « contrôleur » dans la chaîne
//! des répondeurs de la fenêtre clé : [`FloatingPanel`](crate::floating_panel::FloatingPanel)
//! joue ce rôle quand on lui confie une [`PreviewSource`]. Le panneau d'aperçu est
//! seulement mis au premier plan (jamais clé) : le panneau flottant garde le
//! clavier, et ses flèches font défiler l'aperçu.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSWindowSharingType;
use objc2_foundation::{NSInteger, NSObjectProtocol, NSString, NSURL};
use objc2_quick_look_ui::{QLPreviewPanel, QLPreviewPanelDataSource};

#[derive(Default)]
pub struct SourceIvars {
    urls: RefCell<Vec<Retained<NSURL>>>,
}

define_class!(
    // SAFETY: NSObject sans `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKPreviewSource"]
    #[ivars = SourceIvars]
    pub struct PreviewSource;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for PreviewSource {}

    // SAFETY: signatures conformes à QLPreviewPanelDataSource.
    unsafe impl QLPreviewPanelDataSource for PreviewSource {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn number_of_items(&self, _panel: Option<&QLPreviewPanel>) -> NSInteger {
            self.ivars().urls.borrow().len() as NSInteger
        }

        #[unsafe(method(previewPanel:previewItemAtIndex:))]
        fn item_at(&self, _panel: Option<&QLPreviewPanel>, index: NSInteger) -> *mut NSURL {
            // `Retained` d'un protocole n'est pas encodable ici : on rend un NSURL
            // autoreleased (NSURL est un QLPreviewItem), ou nil.
            let urls = self.ivars().urls.borrow();
            match usize::try_from(index).ok().and_then(|i| urls.get(i)) {
                Some(url) => Retained::autorelease_return(url.clone()),
                None => std::ptr::null_mut(),
            }
        }
    }
);

impl PreviewSource {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SourceIvars::default());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }

    /// Les fichiers à montrer (un seul en général : l'élément sélectionné).
    pub fn set_paths(&self, paths: &[PathBuf]) {
        *self.ivars().urls.borrow_mut() = paths
            .iter()
            .filter_map(|p| p.to_str())
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(p)))
            .collect();
    }
}

fn shared(mtm: MainThreadMarker) -> Option<Retained<QLPreviewPanel>> {
    // SAFETY: méthode de classe sans précondition, sur le thread principal.
    unsafe { QLPreviewPanel::sharedPreviewPanel(mtm) }
}

/// Vrai si l'aperçu est à l'écran.
pub fn is_visible(mtm: MainThreadMarker) -> bool {
    // SAFETY: simple accesseur ; ne crée pas le panneau.
    let exists = unsafe { QLPreviewPanel::sharedPreviewPanelExists(mtm) };
    exists && shared(mtm).is_some_and(|panel| panel.isVisible())
}

/// Montre l'aperçu au-dessus du niveau `level`, sans lui donner le clavier.
/// `hidden_from_sharing` : invisible dans les partages d'écran.
pub fn show(mtm: MainThreadMarker, level: isize, hidden_from_sharing: bool) {
    let Some(panel) = shared(mtm) else { return };
    // SAFETY: le contrôleur (panneau flottant clé) fournit la source ; ces appels
    // n'ont pas d'autre précondition.
    unsafe {
        panel.updateController();
        panel.reloadData();
        panel.setCurrentPreviewItemIndex(0);
    }
    panel.setLevel(level + 1);
    panel.setSharingType(if hidden_from_sharing {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
    panel.orderFront(None);
}

/// Recharge l'aperçu affiché (la sélection a changé).
pub fn reload(mtm: MainThreadMarker) {
    if is_visible(mtm)
        && let Some(panel) = shared(mtm)
    {
        // SAFETY: rechargement depuis la source du contrôleur.
        unsafe {
            panel.reloadData();
            panel.setCurrentPreviewItemIndex(0);
        }
    }
}

/// Ferme l'aperçu s'il est ouvert.
pub fn close(mtm: MainThreadMarker) {
    if is_visible(mtm)
        && let Some(panel) = shared(mtm)
    {
        panel.orderOut(None);
    }
}

/// Branche `source` sur le panneau d'aperçu (appelé par le contrôleur).
pub(crate) fn attach(panel: &QLPreviewPanel, source: Option<&PreviewSource>) {
    // SAFETY: la source est gardée vivante par le contrôleur tant qu'il l'a.
    unsafe { panel.setDataSource(source.map(ProtocolObject::from_ref)) };
}
