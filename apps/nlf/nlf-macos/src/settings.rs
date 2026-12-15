//! Fenêtre Réglages : Général (apparence, accentuation, barre des menus,
//! démarrage), Rythme (durées, enchaînement, prolongation, veille) et Récolte
//! (décor, couleur des fruits).

use nlf_core::rhythm::{BREAK_RANGE, FOCUS_RANGE};
use nlf_core::{FULL_NAME, Rhythm};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSColorPanel, NSColorWell, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSGridCellPlacement, NSGridView, NSLayoutAttribute,
    NSPopUpButton, NSSegmentedControl, NSStackView, NSTextAlignment, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRect, NSString};
use toolbox_kit::accent;
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::settings_window::{AppIdentity, SettingsWindow, Tab};
use toolbox_kit::whats_new;

use crate::app::{self, App};
use crate::prefs::{self, CONFIRM_CHOICES, CYCLE_CHOICES, Decor, EXTEND_CHOICES};

const IDENTITY: AppIdentity = AppIdentity {
    name: FULL_NAME,
    initials: "nlf",
};
const GENERAL: usize = 0;
const RHYTHM: usize = 1;
const HARVEST: usize = 2;
/// Étiquettes des champs de durée.
const TAG_FOCUS: isize = 1;
const TAG_SHORT: isize = 2;
const TAG_LONG: isize = 3;

/// Ce que les Réglages affichent.
pub struct SettingsState {
    pub login: LoginItem,
    pub icon_visible: bool,
}

fn is_on(button: &NSButton) -> bool {
    button.state() == NSControlStateValueOn
}

/// Le choix affiché par un menu local.
fn chosen<T: Copy>(popup: &NSPopUpButton, choices: &[T]) -> Option<T> {
    choices
        .get(popup.indexOfSelectedItem().max(0) as usize)
        .copied()
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NLFSettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        #[unsafe(method(appearanceChanged:))]
        fn appearance_changed(&self, sender: &NSSegmentedControl) {
            let choice = Appearance::at(sender.selectedSegment());
            app::with(|a| a.set_appearance(choice));
        }

        #[unsafe(method(accentChanged:))]
        fn accent_changed(&self, sender: &NSPopUpButton) {
            match accent::from_popup(sender) {
                Some(choice) => app::with(|a| a.set_accent(choice)),
                // « Personnalisée » : la couleur vient du sélecteur, juste à côté.
                None => NSColorPanel::sharedColorPanel(self.mtm()).orderFront(None),
            }
        }

        #[unsafe(method(accentWellChanged:))]
        fn accent_well_changed(&self, sender: &NSColorWell) {
            if let Some(choice) = accent::from_well(sender) {
                app::with(|a| a.set_accent(choice));
            }
        }

        #[unsafe(method(iconVisibleChanged:))]
        fn icon_visible_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_icon_visible(on));
        }

        #[unsafe(method(secondsChanged:))]
        fn seconds_changed(&self, sender: &NSButton) {
            prefs::set_seconds(is_on(sender));
            app::with(App::refresh);
        }

        #[unsafe(method(launchAtLoginChanged:))]
        fn launch_at_login_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_launch_at_login(on));
        }

        #[unsafe(method(rhythmChanged:))]
        fn rhythm_changed(&self, sender: &NSPopUpButton) {
            if let Some(rhythm) = chosen(sender, &Rhythm::ALL) {
                prefs::set_rhythm(rhythm);
                app::with(App::refresh);
                // Les champs montrent les durées du rythme choisi.
                app::with(App::refresh_settings);
            }
        }

        #[unsafe(method(durationChanged:))]
        fn duration_changed(&self, sender: &NSTextField) {
            if let Ok(minutes) = sender.stringValue().to_string().trim().parse::<i64>() {
                let mut d = prefs::custom();
                match sender.tag() {
                    TAG_FOCUS => d.focus = minutes,
                    TAG_SHORT => d.short_break = minutes,
                    TAG_LONG => d.long_break = minutes,
                    _ => {}
                }
                prefs::set_custom(d);
                app::with(App::refresh);
            }
            // Saisie illisible ou hors bornes : le champ montre la valeur retenue.
            let kept = prefs::custom();
            let value = match sender.tag() {
                TAG_FOCUS => kept.focus,
                TAG_SHORT => kept.short_break,
                _ => kept.long_break,
            };
            sender.setStringValue(&ns(&value.to_string()));
        }

        #[unsafe(method(cycleChanged:))]
        fn cycle_changed(&self, sender: &NSPopUpButton) {
            if let Some(value) = chosen(sender, &CYCLE_CHOICES) {
                prefs::set_cycle(value);
                app::with(App::refresh);
            }
        }

        #[unsafe(method(autoBreakChanged:))]
        fn auto_break_changed(&self, sender: &NSButton) {
            prefs::set_auto_break(is_on(sender));
        }

        #[unsafe(method(autoFocusChanged:))]
        fn auto_focus_changed(&self, sender: &NSButton) {
            prefs::set_auto_focus(is_on(sender));
        }

        #[unsafe(method(extendChanged:))]
        fn extend_changed(&self, sender: &NSPopUpButton) {
            if let Some(value) = chosen(sender, &EXTEND_CHOICES) {
                prefs::set_extend(value);
                app::with(App::refresh);
            }
        }

        #[unsafe(method(scaleBreakChanged:))]
        fn scale_break_changed(&self, sender: &NSButton) {
            prefs::set_scale_break(is_on(sender));
        }

        #[unsafe(method(sleepChanged:))]
        fn sleep_changed(&self, sender: &NSPopUpButton) {
            prefs::set_pause_on_sleep(sender.indexOfSelectedItem() == 1);
        }

        #[unsafe(method(panelAtEndChanged:))]
        fn panel_at_end_changed(&self, sender: &NSButton) {
            prefs::set_panel_at_end(is_on(sender));
        }

        #[unsafe(method(decorChanged:))]
        fn decor_changed(&self, sender: &NSPopUpButton) {
            if let Some(decor) = chosen(sender, &Decor::ALL) {
                prefs::set_decor(decor);
                app::with(App::redraw);
            }
        }

        #[unsafe(method(fruitChanged:))]
        fn fruit_changed(&self, sender: &NSPopUpButton) {
            prefs::set_accent_fruit(sender.indexOfSelectedItem() == 1);
            app::with(App::redraw);
        }

        #[unsafe(method(confirmChanged:))]
        fn confirm_changed(&self, sender: &NSPopUpButton) {
            if let Some(value) = chosen(sender, &CONFIRM_CHOICES) {
                prefs::set_confirm_after(value);
            }
        }
    }
);

impl SettingsTarget {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

/// La fenêtre Réglages et de quoi la mettre à jour.
pub struct SettingsUi {
    window: SettingsWindow,
}

impl SettingsUi {
    pub fn show(&self, mtm: MainThreadMarker) {
        self.window.show(mtm);
    }

    /// Refait les onglets sur place (rythme changé, démarrage accordé…).
    pub fn update(&self, mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) {
        self.window
            .replace_tab_view(GENERAL, &general(mtm, target, state));
        self.window.replace_tab_view(RHYTHM, &rhythm(mtm, target));
        self.window.replace_tab_view(HARVEST, &harvest(mtm, target));
    }
}

pub fn build(mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) -> SettingsUi {
    let tabs = vec![
        Tab {
            label: "Général",
            symbol: "gearshape",
            view: general(mtm, target, state),
        },
        Tab {
            label: "Rythme",
            symbol: "timer",
            view: rhythm(mtm, target),
        },
        Tab {
            label: "Récolte",
            symbol: "tree",
            view: harvest(mtm, target),
        },
    ];
    SettingsUi {
        window: SettingsWindow::for_app(mtm, IDENTITY, tabs),
    }
}

// --- Petits outils -----------------------------------------------------------------

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn view(control: &NSView) -> Retained<NSView> {
    use objc2::Message;
    control.retain()
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&ns(text), mtm)
}

fn small(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setPreferredMaxLayoutWidth(340.0);
    field
}

fn wire(control: &NSControl, target: &SettingsTarget, action: Sel) {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

fn checkbox(
    mtm: MainThreadMarker,
    title: &str,
    on: bool,
    target: &SettingsTarget,
    action: Sel,
) -> Retained<NSButton> {
    // SAFETY: pas de cible ni d'action à la création ; `wire` les pose.
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, mtm) };
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    wire(&button, target, action);
    button
}

fn popup(
    mtm: MainThreadMarker,
    titles: &[String],
    selected: usize,
    target: &SettingsTarget,
    action: Sel,
) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for title in titles {
        popup.addItemWithTitle(&ns(title));
    }
    popup.selectItemAtIndex(selected as isize);
    wire(&popup, target, action);
    popup
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    vertical: bool,
    spacing: f64,
) -> Retained<NSView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    stack.setAlignment(if vertical {
        NSLayoutAttribute::Leading
    } else {
        NSLayoutAttribute::FirstBaseline
    });
    stack.setSpacing(spacing);
    Retained::into_super(stack)
}

/// Grille à deux colonnes avec marge.
fn form(mtm: MainThreadMarker, rows: Vec<[Retained<NSView>; 2]>) -> Retained<NSView> {
    let rows: Vec<Vec<Retained<NSView>>> = rows.into_iter().map(Vec::from).collect();
    padded(mtm, &grid(mtm, &rows, 12.0))
}

/// Grille, la première colonne alignée à droite.
fn grid(
    mtm: MainThreadMarker,
    rows: &[Vec<Retained<NSView>>],
    row_spacing: f64,
) -> Retained<NSGridView> {
    let arrays: Vec<Retained<NSArray<NSView>>> = rows
        .iter()
        .map(|row| {
            let refs: Vec<&NSView> = row.iter().map(|v| &**v).collect();
            NSArray::from_slice(&refs)
        })
        .collect();
    let refs: Vec<&NSArray<NSView>> = arrays.iter().map(|r| &**r).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_slice(&refs), mtm);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid.setRowSpacing(row_spacing);
    grid.setColumnSpacing(10.0);
    grid
}

/// La vue avec une marge autour, à sa taille idéale.
fn padded(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let container = NSView::new(mtm);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(content);
    let margin = 28.0;
    for constraint in [
        content
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), margin),
        content
            .topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), margin),
        container
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&content.trailingAnchor(), margin),
        container
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&content.bottomAnchor(), margin),
    ] {
        constraint.setActive(true);
    }
    container.setFrameSize(container.fittingSize());
    container
}

// --- Onglets ------------------------------------------------------------------------

fn general(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let appearance_control =
        appearance::control(mtm, appearance::load(), target, sel!(appearanceChanged:));
    let accent_control =
        accent::control(mtm, target, sel!(accentChanged:), sel!(accentWellChanged:));
    let icon = checkbox(
        mtm,
        "Afficher NLF dans la barre des menus",
        state.icon_visible,
        target,
        sel!(iconVisibleChanged:),
    );
    let icon_note = small(
        mtm,
        "Décoché, le minuteur continue ; il reste joignable par OFA, ou en rouvrant NLF depuis le Finder.",
    );
    let seconds = checkbox(
        mtm,
        "Afficher les secondes",
        prefs::seconds(),
        target,
        sel!(secondsChanged:),
    );
    let seconds_note = small(
        mtm,
        "Décoché, seule la dernière minute s'affiche en secondes. Coché, NLF consomme un peu plus d'énergie.",
    );
    let login = checkbox(
        mtm,
        "Ouvrir NLF à l'ouverture de session",
        state.login != LoginItem::Disabled,
        target,
        sel!(launchAtLoginChanged:),
    );
    form(
        mtm,
        vec![
            [view(&label(mtm, "Apparence :")), view(&appearance_control)],
            [view(&label(mtm, "Accentuation :")), accent_control],
            [
                view(&label(mtm, "Barre des menus :")),
                stack(
                    mtm,
                    &[&icon, &icon_note, &seconds, &seconds_note],
                    true,
                    4.0,
                ),
            ],
            [view(&label(mtm, "Démarrage :")), view(&login)],
            [
                view(&label(mtm, "Nouveautés :")),
                whats_new::control(mtm, crate::news::NOTES),
            ],
        ],
    )
}

fn harvest(mtm: MainThreadMarker, target: &SettingsTarget) -> Retained<NSView> {
    let titles = Decor::ALL.map(|d| d.label().to_owned());
    let decor = popup(
        mtm,
        &titles,
        Decor::ALL
            .iter()
            .position(|d| *d == prefs::decor())
            .unwrap_or(0),
        target,
        sel!(decorChanged:),
    );
    let decor_note = small(
        mtm,
        "L'oranger montre la branche du jour, où chaque focus mûrit. Le décor sobre la remplace par des points. Votre récolte reste la même.",
    );
    let fruit = popup(
        mtm,
        &["Orange".to_owned(), "Accentuation".to_owned()],
        usize::from(prefs::accent_fruit()),
        target,
        sel!(fruitChanged:),
    );
    form(
        mtm,
        vec![
            [
                view(&label(mtm, "Décor :")),
                stack(mtm, &[&decor, &decor_note], true, 4.0),
            ],
            [view(&label(mtm, "Couleur des fruits :")), view(&fruit)],
        ],
    )
}

/// Petit champ de durée, en minutes, validé à ↩ ou en quittant le champ.
fn duration_field(
    mtm: MainThreadMarker,
    value: i64,
    range: (i64, i64),
    tag: isize,
    target: &SettingsTarget,
) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(&value.to_string()), mtm);
    field.setAlignment(NSTextAlignment::Right);
    field.setTag(tag);
    field.setToolTip(Some(&ns(&format!("De {} à {} minutes", range.0, range.1))));
    // Seul le rythme personnalisé se modifie.
    field.setEnabled(prefs::rhythm() == Rhythm::Custom);
    field
        .widthAnchor()
        .constraintEqualToConstant(44.0)
        .setActive(true);
    wire(&field, target, sel!(durationChanged:));
    field
}

fn index_of(choices: &[i64], value: i64) -> usize {
    choices.iter().position(|c| *c == value).unwrap_or(0)
}

fn rhythm(mtm: MainThreadMarker, target: &SettingsTarget) -> Retained<NSView> {
    let titles: Vec<String> = Rhythm::ALL.iter().map(|r| r.label().to_owned()).collect();
    let current = prefs::rhythm();
    let choice = popup(
        mtm,
        &titles,
        Rhythm::ALL.iter().position(|r| *r == current).unwrap_or(0),
        target,
        sel!(rhythmChanged:),
    );
    let d = prefs::durations();
    let durations = stack(
        mtm,
        &[
            &label(mtm, "Focus"),
            &duration_field(mtm, d.focus, FOCUS_RANGE, TAG_FOCUS, target),
            &label(mtm, "Pause"),
            &duration_field(mtm, d.short_break, BREAK_RANGE, TAG_SHORT, target),
            &label(mtm, "Longue pause"),
            &duration_field(mtm, d.long_break, BREAK_RANGE, TAG_LONG, target),
            &label(mtm, "min"),
        ],
        false,
        6.0,
    );
    let rhythm_note = small(
        mtm,
        "Un changement vaut à partir de la prochaine session. Pour une seule session, réglez sa durée dans le panneau.",
    );

    let cycle_titles: Vec<String> = CYCLE_CHOICES
        .iter()
        .map(|n| match n {
            0 => "Jamais".to_owned(),
            n => format!("Après {n} sessions"),
        })
        .collect();
    let cycle = popup(
        mtm,
        &cycle_titles,
        index_of(&CYCLE_CHOICES, prefs::cycle()),
        target,
        sel!(cycleChanged:),
    );

    let auto_break = checkbox(
        mtm,
        "Commencer la pause à la fin du focus",
        prefs::auto_break(),
        target,
        sel!(autoBreakChanged:),
    );
    let auto_focus = checkbox(
        mtm,
        "Commencer le focus à la fin de la pause",
        prefs::auto_focus(),
        target,
        sel!(autoFocusChanged:),
    );

    let extend_titles: Vec<String> = EXTEND_CHOICES
        .iter()
        .map(|n| format!("+{n}\u{a0}min"))
        .collect();
    let extend = popup(
        mtm,
        &extend_titles,
        index_of(&EXTEND_CHOICES, prefs::extend()),
        target,
        sel!(extendChanged:),
    );
    let scale = checkbox(
        mtm,
        "Allonger la pause en proportion",
        prefs::scale_break(),
        target,
        sel!(scaleBreakChanged:),
    );

    let panel_at_end = checkbox(
        mtm,
        "Ouvrir le panneau pendant 10 secondes",
        prefs::panel_at_end(),
        target,
        sel!(panelAtEndChanged:),
    );
    let panel_note = small(
        mtm,
        "Il ne prend pas le clavier, et reste ouvert tant que la souris est dessus.",
    );

    let sleep = popup(
        mtm,
        &[
            "Le temps continue".to_owned(),
            "Mettre le focus en pause".to_owned(),
        ],
        usize::from(prefs::pause_on_sleep()),
        target,
        sel!(sleepChanged:),
    );
    let confirm_titles: Vec<String> = CONFIRM_CHOICES
        .iter()
        .map(|n| match n {
            0 => "Toujours".to_owned(),
            -1 => "Jamais".to_owned(),
            n => format!("Après {n}\u{a0}min de focus"),
        })
        .collect();
    let confirm = popup(
        mtm,
        &confirm_titles,
        index_of(&CONFIRM_CHOICES, prefs::confirm_after()),
        target,
        sel!(confirmChanged:),
    );

    form(
        mtm,
        vec![
            [
                view(&label(mtm, "Rythme :")),
                stack(mtm, &[&choice, &durations, &rhythm_note], true, 6.0),
            ],
            [view(&label(mtm, "Longue pause :")), view(&cycle)],
            [
                view(&label(mtm, "Enchaînement :")),
                stack(mtm, &[&auto_break, &auto_focus], true, 4.0),
            ],
            [
                view(&label(mtm, "Prolongation :")),
                stack(mtm, &[&extend, &scale], true, 6.0),
            ],
            [
                view(&label(mtm, "Fin du décompte :")),
                stack(mtm, &[&panel_at_end, &panel_note], true, 4.0),
            ],
            [view(&label(mtm, "Pendant la veille :")), view(&sleep)],
            [
                view(&label(mtm, "Confirmer l'annulation :")),
                view(&confirm),
            ],
        ],
    )
}
