//! Fenêtre Couleurs : contraste WCAG entre deux couleurs, couleurs récentes et
//! palettes nommées (export JSON, ou `.clr` pour le sélecteur de couleurs de macOS).

use std::cell::RefCell;

use nff_core::color::{Rgb, Verdict, contrast, contrast_label};
use nff_core::palette::Palettes;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBox, NSBoxType, NSButton, NSColor,
    NSColorList, NSFont, NSLayoutAttribute, NSPopUpButton, NSSegmentSwitchTracking,
    NSSegmentedControl, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL};
use toolbox_kit::color::tinted_symbol;
use toolbox_kit::dialogs;

use crate::{app, picker, prefs};

const WIDTH: f64 = 440.0;
const PER_ROW: usize = 15;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// Quelle couleur du contraste reçoit le prochain clic.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Text,
    Background,
}

struct Ui {
    window: Retained<NSWindow>,
    target: Retained<ColorsTarget>,
    text: String,
    background: String,
    slot: Slot,
    palette: usize,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn update(f: impl FnOnce(&mut Ui)) {
    UI.with(|ui| {
        if let Some(ui) = ui.borrow_mut().as_mut() {
            f(ui);
        }
    });
    refresh();
}

/// Modifie les palettes (enregistrées aussitôt).
fn edit(f: impl FnOnce(&mut Palettes, &mut Ui)) {
    let mut palettes = prefs::palettes();
    update(|ui| f(&mut palettes, ui));
    prefs::set_palettes(&palettes);
    refresh();
}

fn active_color() -> Option<String> {
    UI.with(|ui| {
        ui.borrow().as_ref().map(|ui| match ui.slot {
            Slot::Text => ui.text.clone(),
            Slot::Background => ui.background.clone(),
        })
    })
}

fn current_palette() -> Option<nff_core::palette::Palette> {
    let index = UI.with(|ui| ui.borrow().as_ref().map(|ui| ui.palette))?;
    prefs::palettes().list.get(index).cloned()
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFColorsTarget"]
    struct ColorsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for ColorsTarget {}

    impl ColorsTarget {
        #[unsafe(method(slotChanged:))]
        fn slot_changed(&self, sender: &NSSegmentedControl) {
            let slot = if sender.selectedSegment() == 1 { Slot::Background } else { Slot::Text };
            later(move || update(|ui| ui.slot = slot));
        }

        #[unsafe(method(swap:))]
        fn swap(&self, _sender: Option<&AnyObject>) {
            later(|| update(|ui| std::mem::swap(&mut ui.text, &mut ui.background)));
        }

        // Pastille : l'infobulle porte le code de la couleur.
        #[unsafe(method(chooseColor:))]
        fn choose_color(&self, sender: &NSButton) {
            let Some(hex) = sender.toolTip().map(|t| t.to_string()) else { return };
            later(move || update(|ui| match ui.slot {
                Slot::Text => ui.text = hex,
                Slot::Background => ui.background = hex,
            }));
        }

        #[unsafe(method(pickColor:))]
        fn pick_color(&self, _sender: Option<&AnyObject>) {
            picker::pick(|picked| {
                let Some(picked) = picked else { return };
                let hex = picked.srgb.hex();
                let mut history = prefs::color_history();
                nff_core::color::push_history(&mut history, &hex);
                prefs::set_color_history(&history);
                later(move || update(|ui| match ui.slot {
                    Slot::Text => ui.text = hex,
                    Slot::Background => ui.background = hex,
                }));
            });
        }

        #[unsafe(method(paletteChanged:))]
        fn palette_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            later(move || update(|ui| ui.palette = index));
        }

        #[unsafe(method(newPalette:))]
        fn new_palette(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(name) = dialogs::prompt(mtm, "Nouvelle palette", "Son nom :", "Palette", "Créer") {
                later(move || edit(|palettes, ui| ui.palette = palettes.create(&name)));
            }
        }

        #[unsafe(method(renamePalette:))]
        fn rename_palette(&self, _sender: Option<&AnyObject>) {
            let Some(palette) = current_palette() else { return };
            let mtm = MainThreadMarker::from(self);
            if let Some(name) = dialogs::prompt(mtm, "Renommer la palette", "Son nom :", &palette.name, "Renommer") {
                later(move || edit(|palettes, ui| palettes.rename(ui.palette, &name)));
            }
        }

        #[unsafe(method(removePalette:))]
        fn remove_palette(&self, _sender: Option<&AnyObject>) {
            let Some(palette) = current_palette() else { return };
            let mtm = MainThreadMarker::from(self);
            let message = format!("« {} » et ses {} couleurs seront supprimées.", palette.name, palette.colors.len());
            if dialogs::confirm(mtm, "Supprimer cette palette ?", &message, "Supprimer", true) {
                later(|| edit(|palettes, ui| {
                    palettes.remove(ui.palette);
                    ui.palette = 0;
                }));
            }
        }

        #[unsafe(method(addColor:))]
        fn add_color(&self, _sender: Option<&AnyObject>) {
            let Some(hex) = active_color() else { return };
            later(move || edit(|palettes, ui| {
                if palettes.list.is_empty() {
                    ui.palette = palettes.create("Palette");
                }
                palettes.add_color(ui.palette, &hex);
            }));
        }

        #[unsafe(method(removeColor:))]
        fn remove_color(&self, _sender: Option<&AnyObject>) {
            let Some(hex) = active_color() else { return };
            later(move || edit(|palettes, ui| {
                let found = palettes
                    .list
                    .get(ui.palette)
                    .and_then(|p| p.colors.iter().position(|c| *c == hex));
                if let Some(color) = found {
                    palettes.remove_color(ui.palette, color);
                }
            }));
        }

        #[unsafe(method(exportJson:))]
        fn export_json(&self, _sender: Option<&AnyObject>) {
            let Some(palette) = current_palette() else { return };
            let mtm = MainThreadMarker::from(self);
            let Some(path) = dialogs::choose_save(mtm, &format!("{}.json", palette.name)) else { return };
            let ok = std::fs::write(&path, palette.to_json()).is_ok();
            exported(ok);
        }

        #[unsafe(method(exportClr:))]
        fn export_clr(&self, _sender: Option<&AnyObject>) {
            let Some(palette) = current_palette() else { return };
            let mtm = MainThreadMarker::from(self);
            let Some(path) = dialogs::choose_save(mtm, &format!("{}.clr", palette.name)) else { return };
            let list = NSColorList::initWithName(NSColorList::alloc(), &ns(&palette.name));
            for hex in &palette.colors {
                if let Some(rgb) = Rgb::from_hex(hex) {
                    list.setColor_forKey(&picker::ns_color(rgb), &ns(hex));
                }
            }
            let url = NSURL::fileURLWithPath(&ns(&path));
            exported(list.writeToURL_error(Some(&url)).is_ok());
        }
    }
);

impl ColorsTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

fn exported(ok: bool) {
    app::with(|a| {
        a.notify(if ok {
            "Palette exportée"
        } else {
            "Export impossible"
        });
    });
}

thread_local! {
    static LATER: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// Au tour de boucle suivant : la fenêtre est refaite, or le contrôle qui a
/// déclenché l'action en fait partie.
fn later(job: impl FnOnce() + 'static) {
    LATER.with(|l| l.borrow_mut().push(Box::new(job)));
    toolbox_kit::system::on_main_thread(|| {
        for job in LATER.with(|l| std::mem::take(&mut *l.borrow_mut())) {
            job();
        }
    });
}

pub fn open(mtm: MainThreadMarker) {
    if UI.with(|ui| ui.borrow().is_none()) {
        build(mtm);
    }
    refresh();
    let window = UI.with(|ui| ui.borrow().as_ref().map(|ui| ui.window.clone()));
    if let Some(window) = window {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    }
    tracing::info!("couleurs ouvertes");
}

fn build(mtm: MainThreadMarker) {
    // SAFETY: initialiseur désigné de NSWindow.
    let window: Retained<NSWindow> = unsafe {
        msg_send![
            NSWindow::alloc(mtm),
            initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH + 48.0, 480.0)),
            styleMask: NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: on garde la référence ; AppKit ne doit pas la libérer à la fermeture.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns("Couleurs"));
    window.setCollectionBehavior(objc2_app_kit::NSWindowCollectionBehavior::MoveToActiveSpace);
    window.center();
    window.setFrameAutosaveName(&ns("nff.colors"));
    let recent = prefs::color_history();
    UI.with(|ui| {
        *ui.borrow_mut() = Some(Ui {
            window,
            target: ColorsTarget::new(mtm),
            text: recent.first().cloned().unwrap_or_else(|| "#000000".into()),
            background: recent.get(1).cloned().unwrap_or_else(|| "#FFFFFF".into()),
            slot: Slot::Text,
            palette: 0,
        });
    });
}

/// Refait le contenu (la fenêtre garde son coin haut gauche et prend sa taille).
pub fn refresh() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    UI.with(|ui| {
        let ui = ui.borrow();
        let Some(ui) = ui.as_ref() else { return };
        let content = content(mtm, ui);
        let size = content.fittingSize();
        let frame = ui.window.frame();
        let mut new = ui
            .window
            .frameRectForContentRect(NSRect::new(NSPoint::ZERO, size));
        new.origin = NSPoint::new(
            frame.origin.x,
            frame.origin.y + frame.size.height - new.size.height,
        );
        ui.window.setContentView(Some(&content));
        ui.window.setFrame_display(new, true);
    });
}

fn label(mtm: MainThreadMarker, text: &str, secondary: bool) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(text), mtm);
    if secondary {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
        field.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
    }
    field
}

fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(text), mtm);
    field.setFont(Some(
        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
    ));
    field
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    vertical: bool,
    spacing: f64,
) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    stack.setAlignment(if vertical {
        NSLayoutAttribute::Leading
    } else {
        NSLayoutAttribute::CenterY
    });
    stack.setSpacing(spacing);
    stack
}

fn button(
    mtm: MainThreadMarker,
    target: &ColorsTarget,
    title: &str,
    action: Sel,
    enabled: bool,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que la fenêtre ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm)
    };
    button.setEnabled(enabled);
    button
}

/// Rangées de pastilles ; un clic donne la couleur au contraste.
fn swatches(mtm: MainThreadMarker, target: &ColorsTarget, colors: &[String]) -> Retained<NSView> {
    let rows: Vec<Retained<NSStackView>> = colors
        .chunks(PER_ROW)
        .map(|line| {
            let dots: Vec<Retained<NSButton>> = line
                .iter()
                .filter_map(|hex| {
                    let rgb = Rgb::from_hex(hex)?;
                    let image = tinted_symbol("circle.fill", hex, &picker::ns_color(rgb))?;
                    image.setSize(NSSize::new(20.0, 20.0));
                    // SAFETY: la cible vit aussi longtemps que la fenêtre.
                    let dot = unsafe {
                        NSButton::buttonWithImage_target_action(
                            &image,
                            Some(target),
                            Some(sel!(chooseColor:)),
                            mtm,
                        )
                    };
                    dot.setBordered(false);
                    dot.setToolTip(Some(&ns(hex)));
                    dot.setAccessibilityLabel(Some(&ns(&format!("Couleur {hex}"))));
                    Some(dot)
                })
                .collect();
            let refs: Vec<&NSView> = dots.iter().map(|d| &**d as &NSView).collect();
            stack(mtm, &refs, false, 8.0)
        })
        .collect();
    let refs: Vec<&NSView> = rows.iter().map(|r| &**r as &NSView).collect();
    Retained::into_super(stack(mtm, &refs, true, 6.0))
}

/// Aperçu du texte sur son fond, rapport et verdicts.
fn contrast_view(mtm: MainThreadMarker, ui: &Ui) -> Retained<NSView> {
    let text = Rgb::from_hex(&ui.text).unwrap_or(Rgb::from_bytes(0, 0, 0));
    let background = Rgb::from_hex(&ui.background).unwrap_or(Rgb::from_bytes(255, 255, 255));
    let ratio = contrast(text, background);

    let sample = NSTextField::labelWithString(&ns("Texte d'exemple — Aa 123"), mtm);
    sample.setFont(Some(&NSFont::systemFontOfSize(18.0)));
    sample.setTextColor(Some(&picker::ns_color(text)));
    sample.setTranslatesAutoresizingMaskIntoConstraints(false);
    let holder = NSView::new(mtm);
    holder.addSubview(&sample);
    let card = NSBox::new(mtm);
    card.setBoxType(NSBoxType::Custom);
    card.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    card.setCornerRadius(8.0);
    card.setBorderColor(&NSColor::separatorColor());
    card.setFillColor(&picker::ns_color(background));
    card.setContentView(Some(&holder));
    for constraint in [
        card.widthAnchor().constraintEqualToConstant(WIDTH),
        card.heightAnchor().constraintEqualToConstant(64.0),
        sample
            .centerXAnchor()
            .constraintEqualToAnchor(&holder.centerXAnchor()),
        sample
            .centerYAnchor()
            .constraintEqualToAnchor(&holder.centerYAnchor()),
    ] {
        constraint.setActive(true);
    }

    let value = NSTextField::labelWithString(&ns(&contrast_label(ratio)), mtm);
    value.setFont(Some(&NSFont::boldSystemFontOfSize(22.0)));
    let verdict = |name: &str, large: bool| {
        let v = Verdict::of(ratio, large);
        // Jamais la couleur seule : le verdict est écrit.
        let mark = if v == Verdict::Fail { "✕" } else { "✓" };
        let field =
            NSTextField::labelWithString(&ns(&format!("{mark} {name} : {}", v.label())), mtm);
        if v == Verdict::Fail {
            field.setTextColor(Some(&NSColor::systemRedColor()));
        }
        field
    };
    let verdicts = stack(
        mtm,
        &[
            &verdict("Texte courant", false),
            &verdict("Grand texte", true),
        ],
        true,
        2.0,
    );
    let result = stack(mtm, &[&value, &verdicts], false, 18.0);
    Retained::into_super(stack(mtm, &[&card, &result], true, 8.0))
}

fn content(mtm: MainThreadMarker, ui: &Ui) -> Retained<NSView> {
    let target = &ui.target;
    let mut rows: Vec<Retained<NSView>> = Vec::new();
    let mut push = |view: &NSView| {
        use objc2::Message;
        rows.push(view.retain());
    };

    // Contraste.
    push(&heading(mtm, "Contraste WCAG"));
    push(&contrast_view(mtm, ui));
    let labels = [
        ns(&format!("Texte {}", ui.text)),
        ns(&format!("Fond {}", ui.background)),
    ];
    // SAFETY: la cible vit aussi longtemps que la fenêtre ; l'action existe.
    let slots = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(sel!(slotChanged:)),
            mtm,
        )
    };
    slots.setSelectedSegment(isize::from(ui.slot == Slot::Background));
    let pick = button(mtm, target, "Prélever", sel!(pickColor:), true);
    let swap = button(mtm, target, "Échanger", sel!(swap:), true);
    push(&stack(mtm, &[&slots, &pick, &swap], false, 8.0));
    push(&label(
        mtm,
        "Cliquez une couleur ci-dessous : elle remplace celle qui est choisie ici.",
        true,
    ));

    // Récentes.
    push(&heading(mtm, "Récentes"));
    let recent = prefs::color_history();
    if recent.is_empty() {
        push(&label(
            mtm,
            "Aucune pour l'instant : prélevez une couleur avec la pipette.",
            true,
        ));
    } else {
        push(&swatches(mtm, target, &recent));
    }

    // Palettes.
    push(&heading(mtm, "Palettes"));
    let palettes = prefs::palettes();
    let current = palettes.list.get(ui.palette);
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for palette in &palettes.list {
        popup.addItemWithTitle(&ns(&palette.name));
    }
    if palettes.list.is_empty() {
        popup.addItemWithTitle(&ns("Aucune palette"));
        popup.setEnabled(false);
    }
    popup.selectItemAtIndex(ui.palette as isize);
    popup.setAccessibilityLabel(Some(&ns("Palette")));
    // SAFETY: la cible vit aussi longtemps que la fenêtre ; l'action existe.
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(sel!(paletteChanged:)));
    }
    let has = current.is_some();
    push(&stack(
        mtm,
        &[
            &popup,
            &button(mtm, target, "Nouvelle…", sel!(newPalette:), true),
            &button(mtm, target, "Renommer…", sel!(renamePalette:), has),
            &button(mtm, target, "Supprimer", sel!(removePalette:), has),
        ],
        false,
        8.0,
    ));
    let active = match ui.slot {
        Slot::Text => &ui.text,
        Slot::Background => &ui.background,
    };
    if let Some(palette) = current.filter(|p| !p.colors.is_empty()) {
        push(&swatches(mtm, target, &palette.colors));
    }
    let contains = current.is_some_and(|p| p.colors.contains(active));
    let filled = current.is_some_and(|p| !p.colors.is_empty());
    push(&stack(
        mtm,
        &[
            &button(
                mtm,
                target,
                &format!("Ajouter {active}"),
                sel!(addColor:),
                !contains,
            ),
            &button(mtm, target, "Retirer", sel!(removeColor:), contains),
            &button(mtm, target, "Exporter JSON…", sel!(exportJson:), filled),
            &button(mtm, target, "Exporter .clr…", sel!(exportClr:), filled),
        ],
        false,
        8.0,
    ));

    let refs: Vec<&NSView> = rows.iter().map(|v| &**v).collect();
    let column = stack(mtm, &refs, true, 12.0);
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    let padded = NSView::new(mtm);
    padded.addSubview(&column);
    let margin = 24.0;
    for constraint in [
        column
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&padded.leadingAnchor(), margin),
        column
            .topAnchor()
            .constraintEqualToAnchor_constant(&padded.topAnchor(), margin),
        padded
            .trailingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&column.trailingAnchor(), margin),
        padded
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&column.bottomAnchor(), margin),
    ] {
        constraint.setActive(true);
    }
    padded
}
