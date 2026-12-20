//! Surveillance du presse-papiers général.
//!
//! macOS ne prévient pas des changements : on compare `changeCount` à intervalle
//! régulier et on ne lit le contenu que quand il bouge. Les marqueurs de mot de
//! passe et l'app d'origine sont vérifiés avant toute lecture du contenu.

use std::cell::Cell;

use nfp_core::{Capture, Format, Policy, Skip, SourceApp};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardWriting, NSWorkspace};
use objc2_foundation::{NSArray, NSData, NSString};

/// Ce qu'a donné un passage de surveillance.
pub enum Poll {
    /// Rien de nouveau.
    Unchanged,
    /// Une copie à enregistrer.
    Captured(Capture),
    /// Une copie volontairement ignorée.
    Skipped(Skip),
    /// Le presse-papiers a été vidé, comme le font les coffres après un délai.
    Cleared,
}

/// Nombre de passages pendant lesquels on attend qu'une copie annoncée fournisse
/// ses données (10 × 150 ms = 1,5 s) avant de la tenir pour vide.
const MAX_RETRIES: u8 = 10;

pub struct Watcher {
    last_change: Cell<isize>,
    /// `changeCount` produit par NFP lui-même en collant : à ne pas recapturer.
    own_change: Cell<Option<isize>>,
    /// Copie en cours d'écriture : son `changeCount` et le nombre d'essais.
    pending: Cell<(isize, u8)>,
}

impl Watcher {
    /// Démarre sans capturer ce qui est déjà dans le presse-papiers.
    pub fn new() -> Self {
        let current = NSPasteboard::generalPasteboard().changeCount();
        Self {
            last_change: Cell::new(current),
            own_change: Cell::new(None),
            pending: Cell::new((current, 0)),
        }
    }

    /// Une copie s'écrit en plusieurs temps : `clearContents` incrémente
    /// changeCount, puis l'app annonce ses types, puis fournit les données (parfois
    /// seulement à la demande). Lue trop tôt, elle paraît vide : on ne retient pas
    /// ce changeCount et on relit aux passages suivants, dans une limite de temps ;
    /// passé celle-ci, on rend `outcome`.
    fn retry_later(&self, change: isize, outcome: Poll) -> Poll {
        let (pending, tries) = self.pending.get();
        let tries = if pending == change { tries + 1 } else { 1 };
        self.pending.set((change, tries));
        if tries >= MAX_RETRIES {
            self.last_change.set(change);
            return outcome;
        }
        Poll::Unchanged
    }

    /// Signale une écriture de NFP (collage) pour qu'elle soit ignorée.
    pub fn note_own_change(&self, change_count: isize) {
        self.own_change.set(Some(change_count));
    }

    pub fn poll(&self, policy: &Policy) -> Poll {
        let pasteboard = NSPasteboard::generalPasteboard();
        let change = pasteboard.changeCount();
        if change == self.last_change.get() {
            return Poll::Unchanged;
        }
        if self.own_change.get() == Some(change) {
            self.last_change.set(change);
            return Poll::Unchanged;
        }

        let types: Vec<String> = pasteboard
            .types()
            .map(|types| types.iter().map(|t| t.to_string()).collect())
            .unwrap_or_default();
        if types.is_empty() {
            return self.retry_later(change, Poll::Cleared);
        }
        let source = frontmost_app();
        if let Some(skip) = policy.check_before_reading(
            types.iter().map(String::as_str),
            source.as_ref().map(|s| s.bundle_id.as_str()),
        ) {
            self.last_change.set(change);
            return Poll::Skipped(skip);
        }

        let mut formats = Vec::new();
        let mut total = 0usize;
        for (index, item) in pasteboard
            .pasteboardItems()
            .into_iter()
            .flatten()
            .enumerate()
        {
            for uti in item.types().iter() {
                let Some(data) = item.dataForType(&uti) else {
                    continue;
                };
                total += data.len();
                if total > policy.max_item_bytes {
                    self.last_change.set(change);
                    return Poll::Skipped(Skip::TooLarge);
                }
                formats.push(Format {
                    item_index: index as u32,
                    uti: uti.to_string(),
                    data: data.to_vec(),
                });
            }
        }
        // Types annoncés mais aucune donnée encore fournie : copie en cours d'écriture.
        let capture = Capture { formats, source };
        if total == 0 {
            let outcome = if capture.is_cleared() {
                Poll::Cleared
            } else {
                Poll::Skipped(Skip::Empty)
            };
            return self.retry_later(change, outcome);
        }
        self.last_change.set(change);
        if capture.is_cleared() {
            return Poll::Cleared;
        }
        if let Some(skip) = policy.check_content(&capture) {
            return Poll::Skipped(skip);
        }
        Poll::Captured(capture)
    }
}

/// L'app au premier plan : une approximation suffisante de l'app d'origine.
fn frontmost_app() -> Option<SourceApp> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let bundle_id = app.bundleIdentifier()?.to_string();
    let name = app
        .localizedName()
        .map_or_else(|| bundle_id.clone(), |n| n.to_string());
    Some(SourceApp { bundle_id, name })
}

/// Remet un élément dans le presse-papiers avec tous ses formats (un
/// NSPasteboardItem par élément d'origine). Rend le nouveau `changeCount`.
pub fn write(formats: &[Format]) -> isize {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let count = formats
        .iter()
        .map(|f| f.item_index)
        .max()
        .map_or(0, |m| m + 1);
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = (0..count)
        .map(|index| {
            let item = NSPasteboardItem::new();
            for format in formats.iter().filter(|f| f.item_index == index) {
                item.setData_forType(
                    &NSData::with_bytes(&format.data),
                    &NSString::from_str(&format.uti),
                );
            }
            ProtocolObject::from_retained(item)
        })
        .collect();
    pasteboard.writeObjects(&NSArray::from_retained_slice(&items));
    pasteboard.changeCount()
}
