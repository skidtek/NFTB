//! Fenêtre Réglages de NFM : onglets Général et Agendas.
//!
//! Les vues sont reconstruites à partir des réglages ; chaque contrôle envoie son
//! action à [`SettingsTarget`], qui la traduit en [`SettingsAction`] pour l'app.

use std::collections::HashSet;

use nfm_core::scheduler::LEAD_CHOICES;
use nfm_core::{Rgb, Settings};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSColorWell, NSColorWellStyle, NSControl,
    NSControlStateValueOff, NSControlStateValueOn, NSFont, NSGridCell, NSGridCellPlacement,
    NSGridView, NSLayoutAttribute, NSPopUpButton, NSScrollView, NSSegmentedControl, NSStackView,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSObjectProtocol, NSRect, NSSize, NSString};
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::color;
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::shortcut_recorder::ShortcutRecorder;
use toolbox_kit::whats_new;

use crate::app;
use crate::calendar::CalendarInfo;

/// Identifiants des cases de l'onglet Général.
pub const SHOW_ICON: &str = "showMenuBarIcon";
pub const SHOW_LINK: &str = "showLinkInAlert";
pub const SHOW_COUNTDOWN: &str = "showCountdownInMenuBar";
pub const SKIP_ALL_DAY: &str = "skipAllDay";
pub const SKIP_DECLINED: &str = "skipDeclined";
pub const LAUNCH_AT_LOGIN: &str = "launchAtLogin";

const INHERIT: &str = "Comme dans Général";
const NO_SOUND: &str = "Aucun";
const CALENDARS_SIZE: NSSize = NSSize {
    width: 560.0,
    height: 440.0,
};

/// Ce qu'un contrôle des Réglages demande à l'app.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    Lead(i64),
    /// Vide = aucun son.
    Sound(String),
    /// Écouter le son de l'agenda (`Some(id)`) ou le son général (`None`).
    Play(Option<String>),
    Toggle(&'static str, bool),
    CalendarEnabled(String, bool),
    ToggleCustomize(String),
    ResetCalendar(String),
    CalendarName(String, String),
    CalendarColor(String, Rgb),
    /// `None` = hériter ; `Some("")` = aucun son.
    CalendarSound(String, Option<String>),
    /// `None` = hériter.
    CalendarLead(String, Option<i64>),
    /// Système, Clair ou Sombre.
    Appearance(Appearance),
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFMSettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        #[unsafe(method(appearanceChanged:))]
        fn appearance_changed(&self, sender: &NSSegmentedControl) {
            send(SettingsAction::Appearance(Appearance::at(sender.selectedSegment())));
        }

        #[unsafe(method(accentChanged:))]
        fn accent_changed(&self, sender: &NSPopUpButton) {
            match toolbox_kit::accent::from_popup(sender) {
                Some(choice) => app::with(|a| a.set_accent(choice)),
                // « Personnalisée » : la couleur vient du sélecteur, juste à côté.
                None => objc2_app_kit::NSColorPanel::sharedColorPanel(self.mtm()).orderFront(None),
            }
        }

        #[unsafe(method(accentWellChanged:))]
        fn accent_well_changed(&self, sender: &NSColorWell) {
            if let Some(choice) = toolbox_kit::accent::from_well(sender) {
                app::with(|a| a.set_accent(choice));
            }
        }

        #[unsafe(method(clearJoinShortcut:))]
        fn clear_join_shortcut(&self, _sender: &NSButton) {
            app::with(|a| a.change_join_shortcut(None));
        }

        #[unsafe(method(leadChanged:))]
        fn lead_changed(&self, sender: &NSPopUpButton) {
            if let Some(&lead) = LEAD_CHOICES.get(sender.indexOfSelectedItem() as usize) {
                send(SettingsAction::Lead(lead));
            }
        }

        #[unsafe(method(soundChanged:))]
        fn sound_changed(&self, sender: &NSPopUpButton) {
            send(SettingsAction::Sound(selected_sound(sender).unwrap_or_default()));
        }

        #[unsafe(method(playSound:))]
        fn play_sound(&self, sender: &NSButton) {
            let id = identifier(sender);
            send(SettingsAction::Play((!id.is_empty()).then_some(id)));
        }

        #[unsafe(method(toggleSetting:))]
        fn toggle_setting(&self, sender: &NSButton) {
            let id = identifier(sender);
            let on = sender.state() == NSControlStateValueOn;
            for key in [SHOW_ICON, SHOW_LINK, SHOW_COUNTDOWN, SKIP_ALL_DAY, SKIP_DECLINED, LAUNCH_AT_LOGIN] {
                if id == key {
                    send(SettingsAction::Toggle(key, on));
                }
            }
        }

        #[unsafe(method(calendarToggled:))]
        fn calendar_toggled(&self, sender: &NSButton) {
            send(SettingsAction::CalendarEnabled(identifier(sender), sender.state() == NSControlStateValueOn));
        }

        #[unsafe(method(toggleCustomize:))]
        fn toggle_customize(&self, sender: &NSButton) {
            send(SettingsAction::ToggleCustomize(identifier(sender)));
        }

        #[unsafe(method(resetCalendar:))]
        fn reset_calendar(&self, sender: &NSButton) {
            send(SettingsAction::ResetCalendar(identifier(sender)));
        }

        #[unsafe(method(calendarNameChanged:))]
        fn calendar_name_changed(&self, sender: &NSTextField) {
            send(SettingsAction::CalendarName(identifier(sender), sender.stringValue().to_string()));
        }

        #[unsafe(method(calendarColorChanged:))]
        fn calendar_color_changed(&self, sender: &NSColorWell) {
            if let Some((r, g, b)) = color::srgb_components(&sender.color()) {
                send(SettingsAction::CalendarColor(identifier(sender), Rgb { r, g, b }));
            }
        }

        #[unsafe(method(calendarSoundChanged:))]
        fn calendar_sound_changed(&self, sender: &NSPopUpButton) {
            let sound = match sender.indexOfSelectedItem() {
                0 => None,
                _ => Some(selected_sound(sender).unwrap_or_default()),
            };
            send(SettingsAction::CalendarSound(identifier(sender), sound));
        }

        #[unsafe(method(calendarLeadChanged:))]
        fn calendar_lead_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem();
            let lead = (index > 0).then(|| LEAD_CHOICES.get(index as usize - 1).copied()).flatten();
            send(SettingsAction::CalendarLead(identifier(sender), lead));
        }
    }
);

impl SettingsTarget {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois sur un objet fraîchement alloué.
        unsafe { msg_send![super(this), init] }
    }
}

fn send(action: SettingsAction) {
    app::with(|app| app.settings_action(action));
}

/// Nom du son choisi dans un menu de sons ; `None` pour « Aucun ».
fn selected_sound(popup: &NSPopUpButton) -> Option<String> {
    popup
        .titleOfSelectedItem()
        .map(|t| t.to_string())
        .filter(|t| t != NO_SOUND)
}

fn identifier(view: &NSView) -> String {
    view.identifier()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

fn set_identifier(view: &NSView, id: &str) {
    view.setIdentifier(Some(&NSString::from_str(id)));
}

/// Branche un contrôle sur la cible des Réglages.
fn wire(control: &NSControl, target: &SettingsTarget, action: Sel, id: &str) {
    // SAFETY: la cible est gardée vivante par l'app tant que la fenêtre existe ;
    // le sélecteur est implémenté par `SettingsTarget`.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
    set_identifier(control, id);
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn lead_label(minutes: i64) -> String {
    match minutes {
        0 => "Au début de la réunion".to_owned(),
        m => format!("{m} min avant"),
    }
}

fn popup(mtm: MainThreadMarker, titles: &[String]) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for title in titles {
        popup.addItemWithTitle(&ns(title));
    }
    popup
}

fn checkbox(mtm: MainThreadMarker, title: &str, on: bool) -> Retained<NSButton> {
    // SAFETY: cible et action posées ensuite par `wire`.
    let button = unsafe {
        NSButton::checkboxWithTitle_target_action(&ns(title), None::<&AnyObject>, None, mtm)
    };
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    button
}

fn push_button(mtm: MainThreadMarker, title: &str) -> Retained<NSButton> {
    // SAFETY: cible et action posées ensuite par `wire`.
    unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None::<&AnyObject>, None, mtm) }
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(NSTextField::labelWithString(
        &ns(text),
        mtm,
    )))
}

fn hstack(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(spacing);
    stack
}

/// Grille de formulaire « Libellé : contrôle », libellés alignés à droite.
fn form(
    mtm: MainThreadMarker,
    rows: Vec<(Option<&str>, Retained<NSView>)>,
) -> Retained<NSGridView> {
    let cells: Vec<Retained<NSArray<NSView>>> = rows
        .iter()
        .map(|(title, control)| {
            let title = match title {
                Some(t) => label(mtm, t),
                None => NSGridCell::emptyContentView(mtm),
            };
            NSArray::from_slice(&[&*title, &**control])
        })
        .collect();
    let refs: Vec<&NSArray<NSView>> = cells.iter().map(|r| &**r).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_slice(&refs), mtm);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid.setRowSpacing(10.0);
    grid.setColumnSpacing(8.0);
    grid
}

/// Place `content` avec des marges dans une vue à sa taille idéale.
fn padded(mtm: MainThreadMarker, content: &NSView, margin: f64) -> Retained<NSView> {
    let container = NSView::new(mtm);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(content);
    let pin = |c: Retained<objc2_app_kit::NSLayoutConstraint>| c.setActive(true);
    pin(content
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&container.leadingAnchor(), margin));
    pin(content
        .topAnchor()
        .constraintEqualToAnchor_constant(&container.topAnchor(), margin));
    pin(container
        .trailingAnchor()
        .constraintEqualToAnchor_constant(&content.trailingAnchor(), margin));
    pin(container
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&content.bottomAnchor(), margin));
    container.setFrameSize(container.fittingSize());
    container
}

/// Liste des choix de son : `prefix` puis « Aucun » puis les sons disponibles.
fn sound_titles(prefix: Option<&str>, sounds: &[String]) -> Vec<String> {
    prefix
        .into_iter()
        .map(str::to_owned)
        .chain([NO_SOUND.to_owned()])
        .chain(sounds.iter().cloned())
        .collect()
}

fn select_title(popup: &NSPopUpButton, title: &str) {
    popup.selectItemWithTitle(&ns(title));
}

fn play_button(mtm: MainThreadMarker, target: &SettingsTarget, id: &str) -> Retained<NSButton> {
    let play = push_button(mtm, "▶");
    play.setToolTip(Some(&ns("Écouter")));
    wire(&play, target, sel!(playSound:), id);
    play
}

/// Onglet Général.
pub fn general_view(
    mtm: MainThreadMarker,
    settings: &Settings,
    sounds: &[String],
    login: LoginItem,
    target: &SettingsTarget,
    join_shortcut: Option<&Shortcut>,
    join_message: Option<&str>,
) -> Retained<NSView> {
    let lead = popup(mtm, &LEAD_CHOICES.map(lead_label));
    if let Some(i) = LEAD_CHOICES
        .iter()
        .position(|&m| m == settings.alert_lead_minutes)
    {
        lead.selectItemAtIndex(i as isize);
    }
    wire(&lead, target, sel!(leadChanged:), "lead");

    let sound = popup(mtm, &sound_titles(None, sounds));
    select_title(
        &sound,
        if settings.sound_name.is_empty() {
            NO_SOUND
        } else {
            &settings.sound_name
        },
    );
    wire(&sound, target, sel!(soundChanged:), "sound");
    let sound_row = hstack(mtm, &[&sound, &play_button(mtm, target, "")], 8.0);

    let check = |title: &str, key: &str, on: bool| {
        let b = checkbox(mtm, title, on);
        wire(&b, target, sel!(toggleSetting:), key);
        Retained::into_super(Retained::into_super(b))
    };
    let appearance_control =
        appearance::control(mtm, appearance::load(), target, sel!(appearanceChanged:));
    let mut rows: Vec<(Option<&str>, Retained<NSView>)> = vec![
        (
            Some("Apparence :"),
            Retained::into_super(Retained::into_super(appearance_control)),
        ),
        (
            Some("Accentuation :"),
            toolbox_kit::accent::control(
                mtm,
                target,
                sel!(accentChanged:),
                sel!(accentWellChanged:),
            ),
        ),
        (
            Some("Alerte :"),
            Retained::into_super(Retained::into_super(lead.into_super())),
        ),
        (
            None,
            check(
                "Afficher le lien de la réunion, à copier d'un clic",
                SHOW_LINK,
                settings.show_link_in_alert,
            ),
        ),
        (Some("Son :"), Retained::into_super(sound_row)),
        (
            Some("Barre des menus :"),
            check(
                "Afficher l'icône dans la barre des menus",
                SHOW_ICON,
                settings.show_menu_bar_icon,
            ),
        ),
        (
            None,
            check(
                "Afficher le compte à rebours (« dans 12 min »)",
                SHOW_COUNTDOWN,
                settings.show_countdown_in_menu_bar,
            ),
        ),
        (
            Some("Événements :"),
            check(
                "Ignorer les événements « toute la journée »",
                SKIP_ALL_DAY,
                settings.skip_all_day,
            ),
        ),
        (
            None,
            check(
                "Ignorer les invitations refusées",
                SKIP_DECLINED,
                settings.skip_declined,
            ),
        ),
        (
            Some("Démarrage :"),
            check(
                "Ouvrir NFM à l'ouverture de session",
                LAUNCH_AT_LOGIN,
                login != LoginItem::Disabled,
            ),
        ),
    ];
    if login == LoginItem::RequiresApproval {
        let note = NSTextField::wrappingLabelWithString(
            &ns("À autoriser dans Réglages Système → Général → Ouverture."),
            mtm,
        );
        note.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        rows.push((None, Retained::into_super(Retained::into_super(note))));
    }
    if !settings.show_menu_bar_icon {
        let note = NSTextField::wrappingLabelWithString(
            &ns("Icône masquée : rouvrez NFM depuis le Finder pour revenir ici."),
            mtm,
        );
        note.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        // Juste sous « Barre des menus » (6e ligne).
        rows.insert(6, (None, Retained::into_super(Retained::into_super(note))));
    }

    // Raccourci global « Rejoindre la prochaine réunion », facultatif.
    let recorder = ShortcutRecorder::with_optional(mtm, join_shortcut);
    recorder.set_callbacks(
        || app::with(app::App::suspend_join_shortcut),
        |new| app::with(|a| a.change_join_shortcut(Some(new))),
        || app::with(app::App::resume_join_shortcut),
    );
    let clear = push_button(mtm, "Effacer");
    wire(
        &clear,
        target,
        sel!(clearJoinShortcut:),
        "clearJoinShortcut",
    );
    clear.setEnabled(join_shortcut.is_some());
    rows.push((
        Some("Rejoindre la réunion :"),
        Retained::into_super(hstack(mtm, &[&recorder, &clear], 8.0)),
    ));
    let help = NSTextField::wrappingLabelWithString(
        &ns(join_message.unwrap_or(
            "Un raccourci global pour rejoindre la prochaine réunion, depuis n'importe quelle app.",
        )),
        mtm,
    );
    help.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    let help_color = if join_message.is_some() {
        NSColor::systemRedColor()
    } else {
        NSColor::secondaryLabelColor()
    };
    help.setTextColor(Some(&help_color));
    help.setPreferredMaxLayoutWidth(320.0);
    rows.push((None, Retained::into_super(Retained::into_super(help))));
    rows.push((
        Some("Nouveautés :"),
        whats_new::control(mtm, crate::news::NOTES),
    ));
    rows.push((Some("Mises à jour :"), toolbox_kit::updates::control(mtm)));
    rows.push((Some("Diagnostic :"), toolbox_kit::diagnostic::control(mtm)));
    padded(mtm, &form(mtm, rows), 24.0)
}

// Vue « retournée » : le contenu d'une liste défilante commence en haut.
define_class!(
    // SAFETY: sous-classe de NSView sans état ni `Drop`.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFMFlippedView"]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// Pastille ronde de couleur.
fn dot(mtm: MainThreadMarker, rgb: Option<Rgb>) -> Retained<NSView> {
    let dot = NSBox::new(mtm);
    dot.setBoxType(NSBoxType::Custom);
    dot.setBorderWidth(0.0);
    dot.setCornerRadius(6.0);
    let fill = rgb.map_or_else(toolbox_kit::accent::color, |c| {
        color::from_srgb(c.r, c.g, c.b)
    });
    dot.setFillColor(&fill);
    dot.setTranslatesAutoresizingMaskIntoConstraints(false);
    dot.widthAnchor()
        .constraintEqualToConstant(12.0)
        .setActive(true);
    dot.heightAnchor()
        .constraintEqualToConstant(12.0)
        .setActive(true);
    Retained::into_super(dot)
}

/// Onglet Agendas : un groupe par compte, une ligne par agenda, dépliable.
pub fn calendars_view(
    mtm: MainThreadMarker,
    settings: &Settings,
    calendars: &[CalendarInfo],
    expanded: &HashSet<String>,
    sounds: &[String],
    target: &SettingsTarget,
) -> Retained<NSView> {
    let list = NSStackView::new(mtm);
    list.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    list.setAlignment(NSLayoutAttribute::Leading);
    list.setSpacing(8.0);
    list.setEdgeInsets(NSEdgeInsets {
        top: 16.0,
        left: 20.0,
        bottom: 16.0,
        right: 20.0,
    });

    let mut rows: Vec<Retained<NSView>> = Vec::new();
    let mut account: Option<&str> = None;
    if calendars.is_empty() {
        list.addArrangedSubview(&label(
            mtm,
            "Aucun agenda : NFM n'a pas encore accès à Calendrier.",
        ));
    }
    for calendar in calendars {
        if account != Some(calendar.account.as_str()) {
            account = Some(&calendar.account);
            let title = NSTextField::labelWithString(
                &ns(if calendar.account.is_empty() {
                    "Autres"
                } else {
                    &calendar.account
                }),
                mtm,
            );
            title.setFont(Some(
                &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
            ));
            list.addArrangedSubview(&title);
            if !rows.is_empty() {
                list.setCustomSpacing_afterView(16.0, &rows[rows.len() - 1]);
            }
        }
        let o = settings.calendar_override(&calendar.id);
        let name = o
            .and_then(|o| o.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(calendar.title.clone());
        let effective_color = o.and_then(|o| o.color).or(calendar.color);

        let enabled = checkbox(mtm, &name, settings.is_calendar_enabled(&calendar.id));
        wire(&enabled, target, sel!(calendarToggled:), &calendar.id);
        let is_open = expanded.contains(&calendar.id);
        let customize = push_button(
            mtm,
            if is_open {
                "Masquer"
            } else {
                "Personnaliser…"
            },
        );
        wire(&customize, target, sel!(toggleCustomize:), &calendar.id);
        let spacer = NSView::new(mtm);
        let row = hstack(
            mtm,
            &[&dot(mtm, effective_color), &enabled, &spacer, &customize],
            8.0,
        );
        list.addArrangedSubview(&row);
        row.widthAnchor()
            .constraintEqualToAnchor_constant(&list.widthAnchor(), -40.0)
            .setActive(true);
        rows.push(Retained::into_super(row));

        if is_open {
            let detail = calendar_detail(mtm, calendar, settings, sounds, target, effective_color);
            list.addArrangedSubview(&detail);
            list.setCustomSpacing_afterView(14.0, &detail);
            rows.push(detail);
        }
    }

    let document = FlippedView::alloc(mtm).set_ivars(());
    // SAFETY: `init` de NSView, appelé une seule fois.
    let document: Retained<FlippedView> = unsafe { msg_send![super(document), init] };
    list.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(&list);
    list.leadingAnchor()
        .constraintEqualToAnchor(&document.leadingAnchor())
        .setActive(true);
    list.trailingAnchor()
        .constraintEqualToAnchor(&document.trailingAnchor())
        .setActive(true);
    list.topAnchor()
        .constraintEqualToAnchor(&document.topAnchor())
        .setActive(true);
    document
        .bottomAnchor()
        .constraintEqualToAnchor(&list.bottomAnchor())
        .setActive(true);

    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(objc2_foundation::NSPoint::ZERO, CALENDARS_SIZE),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDocumentView(Some(&document));
    let clip = scroll.contentView();
    document
        .leadingAnchor()
        .constraintEqualToAnchor(&clip.leadingAnchor())
        .setActive(true);
    document
        .trailingAnchor()
        .constraintEqualToAnchor(&clip.trailingAnchor())
        .setActive(true);
    document
        .topAnchor()
        .constraintEqualToAnchor(&clip.topAnchor())
        .setActive(true);
    Retained::into_super(scroll)
}

/// Le volet « Personnaliser » d'un agenda.
fn calendar_detail(
    mtm: MainThreadMarker,
    calendar: &CalendarInfo,
    settings: &Settings,
    sounds: &[String],
    target: &SettingsTarget,
    effective_color: Option<Rgb>,
) -> Retained<NSView> {
    let o = settings.calendar_override(&calendar.id);
    let id = calendar.id.as_str();

    let name =
        NSTextField::textFieldWithString(&ns(o.and_then(|o| o.name.as_deref()).unwrap_or("")), mtm);
    name.setPlaceholderString(Some(&ns(&calendar.title)));
    name.widthAnchor()
        .constraintEqualToConstant(240.0)
        .setActive(true);
    if let Some(cell) = name.cell() {
        cell.setSendsActionOnEndEditing(true);
    }
    wire(&name, target, sel!(calendarNameChanged:), id);

    let well = NSColorWell::colorWellWithStyle(NSColorWellStyle::Minimal, mtm);
    let shown = effective_color.map_or_else(toolbox_kit::accent::color, |c| {
        color::from_srgb(c.r, c.g, c.b)
    });
    well.setColor(&shown);
    wire(&well, target, sel!(calendarColorChanged:), id);

    let sound = popup(mtm, &sound_titles(Some(INHERIT), sounds));
    match o.and_then(|o| o.sound_name.as_deref()) {
        None => sound.selectItemAtIndex(0),
        Some("") => select_title(&sound, NO_SOUND),
        Some(name) => select_title(&sound, name),
    }
    wire(&sound, target, sel!(calendarSoundChanged:), id);
    let sound_row = hstack(mtm, &[&sound, &play_button(mtm, target, id)], 8.0);

    let titles: Vec<String> = [INHERIT.to_owned()]
        .into_iter()
        .chain(LEAD_CHOICES.map(lead_label))
        .collect();
    let lead = popup(mtm, &titles);
    let index = o
        .and_then(|o| o.alert_lead_minutes)
        .and_then(|m| LEAD_CHOICES.iter().position(|&c| c == m))
        .map_or(0, |i| i + 1);
    lead.selectItemAtIndex(index as isize);
    wire(&lead, target, sel!(calendarLeadChanged:), id);

    let reset = push_button(mtm, "Rétablir");
    reset.setEnabled(o.is_some());
    wire(&reset, target, sel!(resetCalendar:), id);

    let view = |v: Retained<NSView>| v;
    let grid = form(
        mtm,
        vec![
            (
                Some("Nom :"),
                view(Retained::into_super(Retained::into_super(name))),
            ),
            (
                Some("Couleur :"),
                view(Retained::into_super(Retained::into_super(well))),
            ),
            (Some("Son :"), view(Retained::into_super(sound_row))),
            (
                Some("Alerte :"),
                view(Retained::into_super(Retained::into_super(
                    lead.into_super(),
                ))),
            ),
            (
                None,
                view(Retained::into_super(Retained::into_super(reset))),
            ),
        ],
    );
    let indent = NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*grid as &NSView]), mtm);
    indent.setEdgeInsets(NSEdgeInsets {
        top: 4.0,
        left: 28.0,
        bottom: 4.0,
        right: 0.0,
    });
    Retained::into_super(indent)
}
