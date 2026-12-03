//! Capture de texte : la reconnaissance se fait sur le Mac avec Vision, sur un fil
//! d'arrière-plan ; le texte revient au fil principal. Rien ne quitte le Mac.

use std::sync::Mutex;

use objc2::AnyThread;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use toolbox_kit::system;

/// Texte reconnu, ou la raison de l'échec.
type Recognized = Result<String, String>;
type DoneHandler = fn(Recognized);

static RESULT: Mutex<Option<Recognized>> = Mutex::new(None);
static DONE: Mutex<Option<DoneHandler>> = Mutex::new(None);

/// Reconnaît le texte de `image` (français et anglais), lignes de haut en bas.
fn recognize_now(image: &CGImage) -> Result<String, String> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    request.setAutomaticallyDetectsLanguage(true);
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&[
        NSString::from_str("fr-FR"),
        NSString::from_str("en-US"),
    ]));
    // SAFETY: image valide, options vides.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let requests: [&VNRequest; 1] = [&request];
    handler
        .performRequests_error(&NSArray::from_slice(&requests))
        .map_err(|e| e.localizedDescription().to_string())?;
    let mut lines: Vec<(f64, f64, String)> = request
        .results()
        .map(|observations| {
            observations
                .iter()
                .filter_map(|o| {
                    let text = o.topCandidates(1).iter().next()?.string().to_string();
                    // SAFETY: simple accesseur ; repère Vision (origine en bas à gauche).
                    let frame = unsafe { o.boundingBox() };
                    Some((frame.origin.y + frame.size.height, frame.origin.x, text))
                })
                .collect()
        })
        .unwrap_or_default();
    // De haut en bas, puis de gauche à droite.
    lines.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
    Ok(lines
        .into_iter()
        .map(|(_, _, t)| t)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Où envoyer le texte reconnu (une fois, au lancement).
pub fn set_done(done: DoneHandler) {
    if let Ok(mut slot) = DONE.lock() {
        *slot = Some(done);
    }
}

/// Lance la reconnaissance en arrière-plan.
pub fn recognize(image: &CGImage) {
    // L'image est retenue pour le fil d'arrière-plan (CGImage est Send).
    let image: CFRetained<CGImage> = CFRetained::from(image);
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let result = recognize_now(&image);
        // Temps seulement : jamais le texte.
        tracing::info!(
            ms = start.elapsed().as_secs_f64() * 1000.0,
            "reconnaissance du texte"
        );
        if let Ok(mut slot) = RESULT.lock() {
            *slot = Some(result);
        }
        system::on_main_thread(|| {
            let result = RESULT.lock().ok().and_then(|mut s| s.take());
            let done = DONE.lock().ok().and_then(|d| *d);
            if let (Some(result), Some(done)) = (result, done) {
                done(result);
            }
        });
    });
}
