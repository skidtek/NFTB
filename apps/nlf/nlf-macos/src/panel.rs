//! Le panneau sous la capsule : état, temps, actions. Il prend le clavier sans
//! prendre la place de l'app de travail.

use nlf_core::{Scene, Task};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBezierPath, NSButton, NSColor, NSEvent, NSFont,
    NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSImageView, NSLayoutAttribute,
    NSLayoutConstraint, NSMenu, NSStackView, NSStackViewGravity, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{
    NSArray, NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use toolbox_kit::accent;
use toolbox_kit::floating_panel::{FloatingPanel, KeyHandler, screen_under_mouse};
use toolbox_kit::menu_bar::drawn_image;

use crate::app::{self, App};
use crate::branch::{self, BranchView};
use crate::prefs::{self, Decor};
use crate::ruler::{self, RulerView};
use crate::task_row::{Edit, TaskRow};

const WIDTH: f64 = 300.0;
const MARGIN: f64 = 16.0;
const BAR_HEIGHT: f64 = 4.0;

/// Une action secondaire du panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secondary {
    Extend,
    Skip,
    Cancel,
}

/// Ce que montre le panneau.
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    pub scene: Scene,
    pub decor: Decor,
    pub task: Option<Task>,
    pub state: &'static str,
    pub cycle: String,
    pub time: String,
    /// Le temps, prononçable par VoiceOver.
    pub spoken: String,
    /// Part du décompte déjà faite.
    pub progress: f64,
    /// À l'état Prêt, la réglette remplace la barre : durée choisie et durée par
    /// défaut, en minutes.
    pub ruler: Option<(i64, i64)>,
    pub detail: String,
    pub main: &'static str,
    pub secondary: [Option<(Secondary, String)>; 2],
    pub notice: Option<String>,
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NLFPanelTarget"]
    pub struct PanelTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for PanelTarget {}

    impl PanelTarget {
        #[unsafe(method(mainAction:))]
        fn main_action(&self, _sender: Option<&AnyObject>) {
            app::with(App::main_action);
        }

        #[unsafe(method(firstAction:))]
        fn first_action(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.secondary_action(0));
        }

        #[unsafe(method(secondAction:))]
        fn second_action(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.secondary_action(1));
        }

        #[unsafe(method(taskAction:))]
        fn task_action(&self, _sender: Option<&AnyObject>) {
            app::with(App::edit_task);
        }

        #[unsafe(method(taskMenu:))]
        fn task_menu(&self, _sender: Option<&AnyObject>) {
            app::with(App::show_task_menu);
        }

        #[unsafe(method(stepAction:))]
        fn step_action(&self, sender: &NSButton) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.toggle_step(index));
        }

        #[unsafe(method(moreAction:))]
        fn more_action(&self, _sender: Option<&AnyObject>) {
            app::with(App::show_more);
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

pub struct Panel {
    mtm: MainThreadMarker,
    window: Retained<FloatingPanel>,
    root: Retained<NSGlassEffectView>,
    branch: Retained<BranchView>,
    branch_height: Retained<NSLayoutConstraint>,
    task: TaskRow,
    state: Retained<NSTextField>,
    cycle: Retained<NSTextField>,
    time: Retained<NSTextField>,
    bar: Retained<NSImageView>,
    ruler: Retained<RulerView>,
    detail: Retained<NSTextField>,
    notice: Retained<NSTextField>,
    main: Retained<NSButton>,
    secondary: [Retained<NSButton>; 2],
    more: Retained<NSButton>,
    shown: std::cell::RefCell<Option<Content>>,
    _target: Retained<PanelTarget>,
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn label(mtm: MainThreadMarker, size: f64, weight: f64, color: &NSColor) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&ns(""), mtm);
    field.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        size, weight,
    )));
    field.setTextColor(Some(color));
    field
}

fn button(mtm: MainThreadMarker, target: &PanelTarget, action: Sel) -> Retained<NSButton> {
    // SAFETY: la cible est gardée par le panneau, avec ses boutons ; l'action existe.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(""), Some(target), Some(action), mtm)
    };
    button.setBezelStyle(NSBezelStyle::Push);
    button
}

/// Barre d'avancement fine, dans la couleur d'accentuation.
fn progress_image(progress: f64) -> Retained<NSImage> {
    let color = accent::color();
    drawn_image(WIDTH - 2.0 * MARGIN, BAR_HEIGHT, move |rect| {
        let radius = BAR_HEIGHT / 2.0;
        NSColor::quaternaryLabelColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        let width = rect.size.width * progress;
        if width > 0.0 {
            color.setFill();
            let done = NSRect::new(rect.origin, NSSize::new(width.max(BAR_HEIGHT), BAR_HEIGHT));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(done, radius, radius).fill();
        }
    })
}

fn row(mtm: MainThreadMarker, leading: &[&NSView], trailing: &NSView) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::CenterY);
    row.setSpacing(8.0);
    for view in leading {
        row.addView_inGravity(view, NSStackViewGravity::Leading);
    }
    row.addView_inGravity(trailing, NSStackViewGravity::Trailing);
    row
}

impl Panel {
    pub fn new(mtm: MainThreadMarker, key_handler: KeyHandler, on_close: fn()) -> Self {
        let window = FloatingPanel::new(mtm);
        window.set_key_handler(key_handler);
        window.set_on_close(on_close);
        window.setTitle(&ns(nlf_core::FULL_NAME));
        let target = PanelTarget::new(mtm);
        // SAFETY: constantes AppKit fournies par le système.
        let (regular, semibold, light) = unsafe {
            (
                objc2_app_kit::NSFontWeightRegular,
                objc2_app_kit::NSFontWeightSemibold,
                objc2_app_kit::NSFontWeightLight,
            )
        };
        let primary = NSColor::labelColor();
        let quiet = NSColor::secondaryLabelColor();
        let state = label(mtm, 13.0, semibold, &primary);
        let cycle = label(mtm, 11.0, regular, &quiet);
        let time = label(mtm, 52.0, light, &primary);
        let detail = label(mtm, 11.0, regular, &quiet);
        let notice = NSTextField::wrappingLabelWithString(&ns(""), mtm);
        notice.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        notice.setTextColor(Some(&quiet));
        notice.setPreferredMaxLayoutWidth(WIDTH - 2.0 * MARGIN);
        let bar = NSImageView::new(mtm);
        bar.setAccessibilityElement(false);
        let ruler = RulerView::new(mtm);

        let main = button(mtm, &target, sel!(mainAction:));
        let secondary = [
            button(mtm, &target, sel!(firstAction:)),
            button(mtm, &target, sel!(secondAction:)),
        ];
        let more = button(mtm, &target, sel!(moreAction:));
        let dots = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &ns("ellipsis"),
            Some(&ns("Autres actions")),
        );
        more.setImage(dots.as_deref());
        more.setToolTip(Some(&ns("Autres actions")));
        more.setBordered(false);

        let branch = BranchView::new(mtm);
        let branch_height = branch
            .heightAnchor()
            .constraintEqualToConstant(branch::height(prefs::decor()));
        branch_height.setActive(true);
        let task = TaskRow::new(mtm, &target, WIDTH - 2.0 * MARGIN);

        let header = row(mtm, &[&state], &cycle);
        let actions = row(mtm, &[&main, &secondary[0], &secondary[1]], &more);
        let views: [&NSView; 9] = [
            &branch, &header, &time, &ruler, &bar, &detail, &task.view, &notice, &actions,
        ];
        let column = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::Leading);
        column.setSpacing(8.0);
        column.setCustomSpacing_afterView(2.0, &header);
        column.setCustomSpacing_afterView(6.0, &time);
        column.setCustomSpacing_afterView(12.0, &branch);
        column.setCustomSpacing_afterView(10.0, &detail);
        column.setCustomSpacing_afterView(14.0, &task.view);
        column.setEdgeInsets(NSEdgeInsets {
            top: MARGIN,
            left: MARGIN,
            bottom: 14.0,
            right: MARGIN,
        });
        let wide = |view: &NSView| -> Retained<NSLayoutConstraint> {
            view.widthAnchor()
                .constraintEqualToConstant(WIDTH - 2.0 * MARGIN)
        };
        wide(&branch).setActive(true);
        wide(&header).setActive(true);
        wide(&actions).setActive(true);
        wide(&ruler).setActive(true);
        ruler
            .heightAnchor()
            .constraintEqualToConstant(ruler::HEIGHT)
            .setActive(true);
        column
            .widthAnchor()
            .constraintEqualToConstant(WIDTH)
            .setActive(true);

        // Verre de macOS 26 (Liquid Glass), comme les autres panneaux de la suite.
        let root = NSGlassEffectView::new(mtm);
        root.setStyle(NSGlassEffectViewStyle::Regular);
        root.setCornerRadius(18.0);
        root.setContentView(Some(&column));
        window.setContentView(Some(&root));
        Self {
            mtm,
            window,
            root,
            branch,
            branch_height,
            task,
            state,
            cycle,
            time,
            bar,
            ruler,
            detail,
            notice,
            main,
            secondary,
            more,
            shown: Default::default(),
            _target: target,
        }
    }

    pub fn is_open(&self) -> bool {
        self.window.isVisible()
    }

    pub fn close(&self) {
        self.window.dismiss();
    }

    /// Il a le clavier : l'utilisateur s'en sert.
    pub fn has_keyboard(&self) -> bool {
        self.window.isKeyWindow()
    }

    /// Donne le clavier au panneau déjà ouvert.
    pub fn take_keyboard(&self) {
        self.window.present(self.window.frame());
        self.window.makeFirstResponder(None);
    }

    pub fn is_under_mouse(&self) -> bool {
        let (mouse, frame) = (NSEvent::mouseLocation(), self.window.frame());
        (frame.origin.x..=frame.origin.x + frame.size.width).contains(&mouse.x)
            && (frame.origin.y..=frame.origin.y + frame.size.height).contains(&mouse.y)
    }

    /// Ouvre le panneau sous l'icône, ou en haut à droite de l'écran actif quand
    /// elle est masquée. `quiet` : sans prendre le clavier.
    pub fn open(&self, icon: Option<NSRect>, quiet: bool) {
        let size = self.size();
        let top_right = || {
            let frame =
                screen_under_mouse(self.mtm).map_or(NSRect::ZERO, |screen| screen.visibleFrame());
            NSPoint::new(
                frame.origin.x + frame.size.width - size.width - 12.0,
                frame.origin.y + frame.size.height - size.height - 8.0,
            )
        };
        let origin = icon.map_or_else(top_right, |icon| {
            let middle = icon.origin.x + icon.size.width / 2.0;
            let x = middle - size.width / 2.0;
            let x = objc2_app_kit::NSScreen::screens(self.mtm)
                .iter()
                .map(|screen| screen.frame())
                .find(|f| middle >= f.origin.x && middle <= f.origin.x + f.size.width)
                .map_or(x, |f| {
                    x.min(f.origin.x + f.size.width - size.width - 8.0)
                        .max(f.origin.x + 8.0)
                });
            NSPoint::new(x, icon.origin.y - size.height - 6.0)
        });
        let frame = NSRect::new(origin, size);
        if quiet {
            self.window.present_quietly(frame);
        } else {
            self.window.present(frame);
        }
        // Aucun bouton n'a le clavier d'office : Espace reste l'action principale.
        self.window.makeFirstResponder(None);
    }

    fn size(&self) -> NSSize {
        self.root.layoutSubtreeIfNeeded();
        NSSize::new(WIDTH, self.root.fittingSize().height)
    }

    /// Un bouton choisi avec ⇥ a le clavier : Espace lui revient.
    pub fn button_has_focus(&self) -> bool {
        self.window
            .firstResponder()
            .is_some_and(|r| r.downcast::<NSButton>().is_ok())
    }

    pub fn show(&self, content: Content) {
        let before = self.shown.borrow().clone();
        if before.as_ref() == Some(&content) {
            return;
        }
        let fruit = if prefs::accent_fruit() {
            accent::color()
        } else {
            branch::orange()
        };
        self.branch.show(&content.scene, content.decor, fruit);
        self.branch_height
            .setConstant(branch::height(content.decor));
        // Un décor sobre sans orange ni session n'a rien à montrer.
        self.branch
            .setHidden(content.decor == Decor::Plain && content.scene == Scene::default());
        if before.as_ref().is_none_or(|b| b.task != content.task) {
            self.task.show(content.task.as_ref());
        }
        self.state.setStringValue(&ns(content.state));
        self.cycle.setStringValue(&ns(&content.cycle));
        self.time.setStringValue(&ns(&content.time));
        self.time.setAccessibilityLabel(Some(&ns(&content.spoken)));
        self.detail.setStringValue(&ns(&content.detail));
        self.ruler.setHidden(content.ruler.is_none());
        self.bar.setHidden(content.ruler.is_some());
        match content.ruler {
            Some((minutes, default)) => self.ruler.show(minutes, default),
            None => self.bar.setImage(Some(&progress_image(content.progress))),
        }
        self.main.setTitle(&ns(content.main));
        self.main.setBezelColor(Some(&accent::color()));
        for (button, action) in self.secondary.iter().zip(&content.secondary) {
            button.setHidden(action.is_none());
            if let Some((_, title)) = action {
                button.setTitle(&ns(title));
            }
        }
        self.notice
            .setStringValue(&ns(content.notice.as_deref().unwrap_or("")));
        self.notice.setHidden(content.notice.is_none());
        *self.shown.borrow_mut() = Some(content);
        self.fit();
    }

    /// Ajuste la hauteur au contenu ; le haut du panneau reste en place, sous l'icône.
    fn fit(&self) {
        let (frame, size) = (self.window.frame(), self.size());
        if self.is_open() && (frame.size.height - size.height).abs() > 0.5 {
            let y = frame.origin.y + frame.size.height - size.height;
            self.window
                .setFrame_display(NSRect::new(NSPoint::new(frame.origin.x, y), size), true);
        }
    }

    /// La dernière orange finit de mûrir.
    pub fn ripen(&self) {
        if self.is_open() {
            self.branch.ripen();
        }
    }

    /// Image suivante de l'animation.
    pub fn animate(&self) {
        self.branch.step();
    }

    // --- Tâche ------------------------------------------------------------------------

    /// Un texte est en cours de saisie : les touches lui reviennent.
    pub fn is_writing(&self) -> bool {
        self.task.editing().is_some() && self.task.has_keyboard()
    }

    pub fn is_composing(&self) -> bool {
        self.task.is_composing()
    }

    pub fn begin_edit(&self, edit: Edit, text: &str) {
        self.task.begin(&self.window, edit, text);
        self.fit();
    }

    pub fn end_edit(&self) -> Option<(Edit, String)> {
        let written = self.task.end(&self.window)?;
        self.fit();
        Some(written)
    }

    pub fn pop_up_task(&self, menu: &NSMenu) {
        self.task.pop_up(menu);
    }

    /// Force le prochain affichage (accentuation changée).
    pub fn forget(&self) {
        *self.shown.borrow_mut() = None;
    }

    /// L'action secondaire affichée à cette place.
    pub fn secondary_at(&self, index: usize) -> Option<Secondary> {
        let shown = self.shown.borrow();
        let (action, _) = shown.as_ref()?.secondary.get(index)?.as_ref()?;
        Some(*action)
    }

    /// Ouvre `menu` sous le bouton « … ».
    pub fn pop_up(&self, menu: &NSMenu) {
        menu.popUpMenuPositioningItem_atLocation_inView(
            None,
            NSPoint::new(0.0, self.more.bounds().size.height + 4.0),
            Some(&self.more),
        );
    }
}
