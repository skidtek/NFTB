//! Panneau de la pipette : la couleur prélevée dans les six formats (un clic copie)
//! et les couleurs récentes. Il s'ouvre près du pointeur après un prélèvement.

use std::cell::Cell;

use nff_core::color::{Format, Space};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSEvent, NSFont, NSFontWeightBold, NSGlassEffectView,
    NSGlassEffectViewStyle, NSLayoutAttribute, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use toolbox_kit::color::tinted_symbol;
use toolbox_kit::floating_panel::{FloatingPanel, screen_under_mouse};

use crate::app;
use crate::picker::{self, Picked};

/// Couleurs récentes montrées dans le panneau.
const RECENT_SHOWN: usize = 12;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn as_view(view: &NSView) -> Retained<NSView> {
    use objc2::Message;
    view.retain()
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFColorPanelTarget"]
    pub struct PanelTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for PanelTarget {}

    impl PanelTarget {
        #[unsafe(method(copyFormat:))]
        fn copy_format(&self, sender: &NSButton) {
            if let Some(format) = Format::ALL.get(sender.tag().max(0) as usize).copied() {
                app::with(|a| a.copy_color_format(format));
            }
        }

        #[unsafe(method(pickRecent:))]
        fn pick_recent(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.show_recent_color(index));
        }

        #[unsafe(method(pickAgain:))]
        fn pick_again(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.run_mode(nff_core::Mode::Color));
        }

        #[unsafe(method(openColors:))]
        fn open_colors(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::open_colors);
        }

        #[unsafe(method(closePanel:))]
        fn close_panel(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::close_color_panel);
        }
    }
);

impl PanelTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

/// ⌘C copie le format par défaut ; ⎋ ferme (géré par le panneau).
fn key_handler(event: &NSEvent) -> bool {
    let is_copy = event
        .charactersIgnoringModifiers()
        .is_some_and(|c| c.to_string() == "c")
        && event
            .modifierFlags()
            .contains(objc2_app_kit::NSEventModifierFlags::Command);
    if is_copy {
        app::with(|a| a.copy_color_format(crate::prefs::color_format()));
    }
    is_copy
}

pub struct ColorPanel {
    mtm: MainThreadMarker,
    panel: Retained<FloatingPanel>,
    target: Retained<PanelTarget>,
    current: Cell<Option<Picked>>,
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &PanelTarget,
    action: Sel,
    tag: usize,
) -> Retained<NSButton> {
    // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm)
    };
    button.setTag(tag as isize);
    button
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

impl ColorPanel {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let panel = FloatingPanel::new(mtm);
        panel.set_key_handler(key_handler);
        Self {
            mtm,
            panel,
            target: PanelTarget::new(mtm),
            current: Cell::new(None),
        }
    }

    pub fn current(&self) -> Option<Picked> {
        self.current.get()
    }

    pub fn dismiss(&self) {
        self.panel.dismiss();
    }

    /// Montre `picked` (formats dans l'espace `space`) et les couleurs récentes.
    pub fn show(&self, picked: Picked, space: Space, default: Format, recent: &[String]) {
        self.current.set(Some(picked));
        let mtm = self.mtm;
        let rgb = match space {
            Space::Srgb => picked.srgb,
            Space::DisplayP3 => picked.p3,
        };

        // En-tête : pastille, code HEX, espace.
        let swatch = NSBox::new(mtm);
        swatch.setBoxType(NSBoxType::Custom);
        swatch.setCornerRadius(10.0);
        swatch.setBorderColor(&NSColor::separatorColor());
        swatch.setFillColor(&picker::ns_color(picked.srgb));
        swatch.setTranslatesAutoresizingMaskIntoConstraints(false);
        swatch
            .widthAnchor()
            .constraintEqualToConstant(44.0)
            .setActive(true);
        swatch
            .heightAnchor()
            .constraintEqualToConstant(44.0)
            .setActive(true);
        let hex = NSTextField::labelWithString(&ns(&rgb.hex()), mtm);
        // SAFETY: constante de graisse fournie par AppKit.
        hex.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            20.0,
            unsafe { NSFontWeightBold },
        )));
        hex.setSelectable(true);
        let space_label = NSTextField::labelWithString(
            &ns(match space {
                Space::Srgb => "sRGB",
                Space::DisplayP3 => "Display P3",
            }),
            mtm,
        );
        space_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        space_label.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        let titles = stack(mtm, &[&hex, &space_label], true, 2.0);
        let again = button(mtm, "Prélever", &self.target, sel!(pickAgain:), 0);
        again.setToolTip(Some(&ns("Prélever une autre couleur")));
        let more = button(
            mtm,
            "Palettes et contraste…",
            &self.target,
            sel!(openColors:),
            0,
        );
        let header = stack(mtm, &[&swatch, &titles, &again, &more], false, 12.0);

        // Les six formats : libellé, valeur, Copier.
        let mut rows: Vec<Retained<NSView>> = vec![as_view(&header)];
        for (index, format) in Format::ALL.iter().enumerate() {
            let name = NSTextField::labelWithString(&ns(format.label()), mtm);
            name.setTextColor(Some(&NSColor::secondaryLabelColor()));
            name.widthAnchor()
                .constraintEqualToConstant(64.0)
                .setActive(true);
            if *format == default {
                name.setTextColor(Some(&NSColor::labelColor()));
                name.setFont(Some(
                    &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
                ));
            }
            let value = NSTextField::labelWithString(&ns(&rgb.format(*format, space)), mtm);
            value.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.5, 0.0)));
            value.setSelectable(true);
            value
                .widthAnchor()
                .constraintEqualToConstant(440.0)
                .setActive(true);
            let copy = button(mtm, "Copier", &self.target, sel!(copyFormat:), index);
            rows.push(as_view(&stack(mtm, &[&name, &value, &copy], false, 8.0)));
        }

        // Couleurs récentes.
        if !recent.is_empty() {
            let title = NSTextField::labelWithString(&ns("Récentes"), mtm);
            title.setTextColor(Some(&NSColor::secondaryLabelColor()));
            title.setFont(Some(&NSFont::systemFontOfSize(
                NSFont::smallSystemFontSize(),
            )));
            let swatches: Vec<Retained<NSButton>> = recent
                .iter()
                .take(RECENT_SHOWN)
                .enumerate()
                .filter_map(|(index, hex)| {
                    let rgb = nff_core::color::Rgb::from_hex(hex)?;
                    let image = tinted_symbol("circle.fill", hex, &picker::ns_color(rgb))?;
                    // SAFETY: la cible vit aussi longtemps que le panneau ; l'action existe.
                    let dot = unsafe {
                        NSButton::buttonWithImage_target_action(
                            &image,
                            Some(&self.target),
                            Some(sel!(pickRecent:)),
                            mtm,
                        )
                    };
                    dot.setBordered(false);
                    dot.setTag(index as isize);
                    dot.setToolTip(Some(&ns(hex)));
                    Some(dot)
                })
                .collect();
            let refs: Vec<&NSView> = swatches.iter().map(|b| &**b as &NSView).collect();
            rows.push(as_view(&title));
            rows.push(as_view(&stack(mtm, &refs, false, 4.0)));
        }
        let refs: Vec<&NSView> = rows.iter().map(|v| &**v).collect();
        let column = stack(mtm, &refs, true, 8.0);

        let padded = NSView::new(mtm);
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        padded.addSubview(&column);
        for constraint in [
            column
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&padded.leadingAnchor(), 16.0),
            padded
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&column.trailingAnchor(), 16.0),
            column
                .topAnchor()
                .constraintEqualToAnchor_constant(&padded.topAnchor(), 14.0),
            padded
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&column.bottomAnchor(), 14.0),
        ] {
            constraint.setActive(true);
        }
        let glass = NSGlassEffectView::new(mtm);
        glass.setStyle(NSGlassEffectViewStyle::Regular);
        glass.setCornerRadius(18.0);
        glass.setContentView(Some(&padded));
        self.panel.setContentView(Some(&glass));

        // Près du pointeur, sans sortir de l'écran.
        let size: NSSize = glass.fittingSize();
        let Some(screen) = screen_under_mouse(mtm) else {
            return;
        };
        let visible = screen.visibleFrame();
        let mouse = NSEvent::mouseLocation();
        let x = (mouse.x + 16.0).min(visible.origin.x + visible.size.width - size.width - 8.0);
        let y = (mouse.y - size.height - 16.0).max(visible.origin.y + 8.0);
        self.panel.present(NSRect::new(NSPoint::new(x, y), size));
    }
}
