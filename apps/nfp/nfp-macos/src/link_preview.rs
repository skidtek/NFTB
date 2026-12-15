//! Aperçu des liens : titre et image d'une page, lus par LinkPresentation (comme
//! dans Messages). Seul accès réseau de NFP, que l'on peut décocher dans les Réglages.
//!
//! Les réponses arrivent sur un thread quelconque : elles attendent dans `DONE`
//! que le thread principal les reprenne.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::Message;
use objc2::rc::Retained;
use objc2_foundation::{NSData, NSError, NSItemProvider, NSString, NSURL};
use objc2_link_presentation::{LPLinkMetadata, LPMetadataProvider};
use toolbox_kit::system;

use crate::app::{self, App};

/// Pages chargées en même temps, au plus.
const MAX_ACTIVE: usize = 3;
/// Abandon d'une page trop lente.
const TIMEOUT: f64 = 12.0;
/// Après un échec (hors ligne, site fermé), délai avant un nouvel essai.
const RETRY: Duration = Duration::from_secs(30 * 60);
/// Au-delà, l'image d'une page est ignorée.
const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;

/// Une page lue : image brute, à réduire sur le thread principal.
pub struct Loaded {
    pub id: i64,
    pub url: String,
    /// `None` : échec.
    pub page: Option<Page>,
}

#[derive(Default)]
pub struct Page {
    pub title: Option<String>,
    pub image: Option<Vec<u8>>,
    pub is_icon: bool,
}

static DONE: Mutex<Vec<Loaded>> = Mutex::new(Vec::new());

fn finish(loaded: Loaded) {
    DONE.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(loaded);
    system::on_main_thread(|| app::with(App::link_pages_loaded));
}

#[derive(Default)]
pub struct Loader {
    /// Chargements en cours, par adresse (les garder en vie jusqu'à la réponse).
    active: RefCell<HashMap<String, Retained<LPMetadataProvider>>>,
    failed: RefCell<HashMap<String, Instant>>,
}

impl Loader {
    pub fn has_room(&self) -> bool {
        self.active.borrow().len() < MAX_ACTIVE
    }

    /// Faux si la page se charge déjà, ou vient d'échouer.
    pub fn should_load(&self, url: &str) -> bool {
        !self.active.borrow().contains_key(url)
            && self
                .failed
                .borrow()
                .get(url)
                .is_none_or(|at| at.elapsed() > RETRY)
    }

    /// Lance le chargement de la page `url` pour l'élément `id`.
    pub fn load(&self, id: i64, url: &str) {
        let Some(address) = NSURL::URLWithString(&NSString::from_str(url)) else {
            self.failed
                .borrow_mut()
                .insert(url.to_owned(), Instant::now());
            return;
        };
        let key = url.to_owned();
        let done = RcBlock::new(move |metadata: *mut LPLinkMetadata, _error: *mut NSError| {
            // SAFETY: nul, ou métadonnées valides pendant l'appel du bloc.
            match unsafe { metadata.as_ref() } {
                Some(metadata) => read(id, key.clone(), metadata),
                None => finish(Loaded {
                    id,
                    url: key.clone(),
                    page: None,
                }),
            }
        });
        // SAFETY: appelé sur le thread principal, un fournisseur par chargement. Le
        // bloc ne capture que des valeurs `Send` : il peut s'exécuter sur un autre thread.
        let provider = unsafe {
            let provider = LPMetadataProvider::new();
            provider.setTimeout(TIMEOUT);
            provider.startFetchingMetadataForURL_completionHandler(&address, &done);
            provider
        };
        self.active.borrow_mut().insert(url.to_owned(), provider);
    }

    /// Les pages arrivées depuis le dernier appel.
    pub fn take_loaded(&self) -> Vec<Loaded> {
        let loaded = std::mem::take(&mut *DONE.lock().unwrap_or_else(PoisonError::into_inner));
        // Un chargement annulé entre-temps n'est plus attendu : on l'ignore.
        loaded
            .into_iter()
            .filter(|l| self.active.borrow_mut().remove(&l.url).is_some())
            .inspect(|l| {
                if l.page.is_none() {
                    self.failed
                        .borrow_mut()
                        .insert(l.url.clone(), Instant::now());
                }
            })
            .collect()
    }

    /// Option décochée : abandonne tout.
    pub fn cancel_all(&self) {
        for provider in self.active.take().into_values() {
            // SAFETY: fournisseur valide, gardé en vie par cette boucle.
            unsafe { provider.cancel() };
        }
        self.failed.borrow_mut().clear();
    }
}

/// Titre, puis image de la page (à défaut, l'icône du site).
fn read(id: i64, url: String, metadata: &LPLinkMetadata) {
    // SAFETY: simples lectures de propriétés sur un objet valide.
    let (title, image, icon) = unsafe {
        (
            metadata.title(),
            metadata.imageProvider(),
            metadata.iconProvider(),
        )
    };
    let title = title
        .map(|t| t.to_string().trim().to_owned())
        .filter(|t| !t.is_empty());
    let is_icon = image.is_none();
    let Some(provider) = image.or(icon) else {
        // Ni titre ni image : site injoignable, on réessaiera plus tard.
        let page = title.map(|title| Page {
            title: Some(title),
            ..Page::default()
        });
        finish(Loaded { id, url, page });
        return;
    };
    read_image(id, url, title, is_icon, &provider, metadata.retain());
}

fn read_image(
    id: i64,
    url: String,
    title: Option<String>,
    is_icon: bool,
    provider: &NSItemProvider,
    metadata: Retained<LPLinkMetadata>,
) {
    let done = RcBlock::new(move |data: *mut NSData, _error: *mut NSError| {
        // Les métadonnées possèdent l'image : les garder jusqu'ici.
        let _ = &metadata;
        // SAFETY: nul, ou données valides pendant l'appel du bloc.
        let image = unsafe { data.as_ref() }
            .filter(|d| d.length() <= MAX_IMAGE_BYTES)
            .map(NSData::to_vec);
        finish(Loaded {
            id,
            url: url.clone(),
            page: Some(Page {
                title: title.clone(),
                is_icon: is_icon && image.is_some(),
                image,
            }),
        });
    });
    // SAFETY: `public.image` est un identifiant de type valide ; le bloc est copié
    // par l'appel et ne touche à aucun objet lié au thread principal.
    unsafe {
        provider.loadDataRepresentationForTypeIdentifier_completionHandler(
            &NSString::from_str("public.image"),
            &done,
        )
    };
}
