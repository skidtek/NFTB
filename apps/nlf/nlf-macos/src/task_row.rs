//! La tâche dans le panneau : intitulé, oranges, étapes à cocher, et le champ de
//! saisie. Toutes les vues existent d'avance ; seules celles qui servent se voient.

use std::cell::Cell;

use nlf_core::Task;
use nlf_core::task::MAX_STEPS;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSCellImagePosition, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSImage, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSLineBreakMode, NSMenu, NSStackView, NSStackViewGravity, NSTextField, NSTextInputClient,
    NSTextView, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
};
use objc2_foundation::{NSArray, NSPoint, NSString};

use crate::panel::PanelTarget;

/// Ce que l'on est en train d'écrire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Une nouvelle tâche, ou une ancienne reprise par son intitulé.
    New,
    /// L'intitulé de la tâche affichée.
    Title,
    Step,
}

pub struct TaskRow {
    pub view: Retained<NSStackView>,
    title_row: Retained<NSStackView>,
    title: Retained<NSButton>,
    oranges: Retained<NSTextField>,
    more: Retained<NSButton>,
    steps: Vec<Retained<NSButton>>,
    field: Retained<NSTextField>,
    editing: Cell<Option<Edit>>,
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn button(mtm: MainThreadMarker, target: &PanelTarget, action: Sel) -> Retained<NSButton> {
    // SAFETY: la cible est gardée par le panneau, avec ses boutons ; l'action existe.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(""), Some(target), Some(action), mtm) }
}

/// Le texte se tronque plutôt que d'élargir le panneau.
fn shrink(view: &NSView) {
    view.setContentCompressionResistancePriority_forOrientation(
        200.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

impl TaskRow {
    pub fn new(mtm: MainThreadMarker, target: &PanelTarget, width: f64) -> Self {
        let small = NSFont::systemFontOfSize(12.0);
        let title = button(mtm, target, sel!(taskAction:));
        title.setBordered(false);
        title.setFont(Some(&small));
        title.setImagePosition(NSCellImagePosition::ImageLeading);
        title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        shrink(&title);

        let oranges = NSTextField::labelWithString(&ns(""), mtm);
        oranges.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        oranges.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let more = button(mtm, target, sel!(taskMenu:));
        let chevron = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &ns("chevron.down"),
            Some(&ns("Choisir ou modifier la tâche")),
        );
        more.setImage(chevron.as_deref());
        more.setToolTip(Some(&ns("Choisir ou modifier la tâche")));
        more.setBordered(false);

        let title_row = NSStackView::new(mtm);
        title_row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        title_row.setAlignment(NSLayoutAttribute::CenterY);
        title_row.setSpacing(6.0);
        title_row.addView_inGravity(&title, NSStackViewGravity::Leading);
        title_row.addView_inGravity(&oranges, NSStackViewGravity::Trailing);
        title_row.addView_inGravity(&more, NSStackViewGravity::Trailing);

        let steps: Vec<Retained<NSButton>> = (0..MAX_STEPS)
            .map(|index| {
                // SAFETY: la cible est gardée par le panneau ; l'action existe.
                let step = unsafe {
                    NSButton::checkboxWithTitle_target_action(
                        &ns(""),
                        Some(target),
                        Some(sel!(stepAction:)),
                        mtm,
                    )
                };
                step.setTag(index as isize);
                step.setFont(Some(&small));
                step.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                shrink(&step);
                step
            })
            .collect();

        let field = NSTextField::textFieldWithString(&ns(""), mtm);
        field.setFont(Some(&small));
        field.setHidden(true);

        let mut views: Vec<&NSView> = vec![&title_row];
        views.extend(steps.iter().map(|s| -> &NSView { s }));
        views.push(&field);
        let view = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
        view.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        view.setAlignment(NSLayoutAttribute::Leading);
        view.setSpacing(5.0);
        for wide in [&*view, &*title_row] {
            wide.widthAnchor()
                .constraintEqualToConstant(width)
                .setActive(true);
        }
        field
            .widthAnchor()
            .constraintEqualToConstant(width)
            .setActive(true);
        for step in &steps {
            step.widthAnchor()
                .constraintLessThanOrEqualToConstant(width)
                .setActive(true);
        }
        Self {
            view,
            title_row,
            title,
            oranges,
            more,
            steps,
            field,
            editing: Cell::new(None),
        }
    }

    pub fn show(&self, task: Option<&Task>) {
        let (symbol, text, spoken) = match task {
            Some(task) => (
                "target",
                task.title.clone(),
                format!("Tâche : {}. Modifier l'intitulé", task.title),
            ),
            None => (
                "plus",
                "Ajouter une tâche".to_owned(),
                "Ajouter une tâche".to_owned(),
            ),
        };
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), None);
        self.title.setImage(image.as_deref());
        self.title.setTitle(&ns(&text));
        let tint = if task.is_some() {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.title.setContentTintColor(Some(&tint));
        self.title.setToolTip(Some(&ns(&text)));
        self.title.setAccessibilityLabel(Some(&ns(&spoken)));
        let oranges = match task.map_or(0, |t| t.oranges) {
            0 => String::new(),
            1 => "1 orange".to_owned(),
            n => format!("{n} oranges"),
        };
        self.oranges.setStringValue(&ns(&oranges));
        let steps = task.map_or(&[][..], |t| &t.steps);
        for (index, view) in self.steps.iter().enumerate() {
            view.setHidden(index >= steps.len());
            if let Some(step) = steps.get(index) {
                view.setTitle(&ns(&step.title));
                view.setToolTip(Some(&ns(&step.title)));
                view.setState(if step.done {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
            }
        }
    }

    // --- Saisie -----------------------------------------------------------------------

    pub fn editing(&self) -> Option<Edit> {
        self.editing.get()
    }

    pub fn begin(&self, window: &NSWindow, edit: Edit, text: &str) {
        let hint = match edit {
            Edit::New => "Sur quoi travaillez-vous ?",
            Edit::Title => "Intitulé de la tâche",
            Edit::Step => "Nouvelle étape",
        };
        self.field.setPlaceholderString(Some(&ns(hint)));
        self.field.setAccessibilityLabel(Some(&ns(hint)));
        self.field.setStringValue(&ns(text));
        self.title_row.setHidden(edit != Edit::Step);
        self.field.setHidden(false);
        self.editing.set(Some(edit));
        window.makeFirstResponder(Some(&self.field));
    }

    /// Termine la saisie ; rend ce qui était écrit.
    pub fn end(&self, window: &NSWindow) -> Option<(Edit, String)> {
        let edit = self.editing.take()?;
        // Le champ rend d'abord le clavier : son texte est alors complet.
        window.makeFirstResponder(None);
        let text = self.field.stringValue().to_string();
        self.field.setHidden(true);
        self.title_row.setHidden(false);
        Some((edit, text))
    }

    /// Le champ a le clavier.
    pub fn has_keyboard(&self) -> bool {
        self.field.currentEditor().is_some()
    }

    /// Une lettre accentuée, par exemple, est en cours de composition.
    pub fn is_composing(&self) -> bool {
        self.field
            .currentEditor()
            .and_then(|editor| editor.downcast::<NSTextView>().ok())
            .is_some_and(|editor| editor.hasMarkedText())
    }

    pub fn pop_up(&self, menu: &NSMenu) {
        menu.popUpMenuPositioningItem_atLocation_inView(
            None,
            NSPoint::new(0.0, self.more.bounds().size.height + 4.0),
            Some(&self.more),
        );
    }
}
