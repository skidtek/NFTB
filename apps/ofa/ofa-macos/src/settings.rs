//! Fenêtre Réglages d'OFA : onglets Général, Outils, Raccourcis, Catalogue et
//! Mises à jour.

use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSGridCellPlacement, NSGridView, NSImageView, NSLayoutAttribute, NSPopUpButton, NSStackView,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRect, NSSize, NSString};
use ofa_core::github::{Interval, Origin};
use ofa_core::state::{Entry, ToolState};
use ofa_core::{APP_NAME, FULL_NAME};
use toolbox_kit::accent::{self, Accent, PRESETS};
use toolbox_kit::appearance::Appearance;
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item::LoginItem;
use toolbox_kit::settings_window::{AppIdentity, SettingsWindow, Tab, scrolling_list};
use toolbox_kit::shortcut_recorder::ShortcutRecorder;
use toolbox_kit::shortcut_registry::{self, Registration};
use toolbox_kit::whats_new;

use crate::{app, tools};

const TOOLS_TAB: usize = 1;
const SHORTCUTS_TAB: usize = 2;
const CATALOG_TAB: usize = 3;
const UPDATES_TAB: usize = 4;
const LIST_SIZE: NSSize = NSSize {
    width: 560.0,
    height: 300.0,
};

/// Ce que les Réglages affichent, relu par l'app à chaque changement.
#[derive(Clone, PartialEq)]
pub struct SettingsState {
    pub login: LoginItem,
    /// Outils lancés au démarrage d'OFA (identifiants de bundle).
    pub launch_with: Vec<String>,
    pub shared_appearance: Option<Appearance>,
    pub shared_accent: Option<Accent>,
    pub show_status: bool,
    pub show_undiscovered: bool,
    /// Le catalogue et l'état de chaque outil, avec son choix d'icône.
    pub entries: Vec<(Entry, bool)>,
    /// Outils absents du dépôt source : pas de ligne au catalogue.
    pub absent: Vec<&'static str>,
    pub registrations: Vec<Registration>,
    /// Refus récents à afficher sous un raccourci, par identifiant.
    pub messages: HashMap<String, String>,
    pub source_folder: String,
    /// Où vont les nouveaux outils, et si l'utilisateur l'a choisi.
    pub install_dir: String,
    pub install_dir_chosen: bool,
    pub source_valid: bool,
    /// Le dossier source est un clone de NFTB (`git pull` possible).
    pub source_can_pull: bool,
    /// D'où viennent les outils : GitHub, ou le dossier source.
    pub origin: Origin,
    pub check_github: bool,
    pub check_interval: Interval,
    pub last_check: Option<i64>,
    pub update_badge: bool,
    pub notify_build_done: bool,
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn identifier(sender: &NSControl) -> String {
    sender
        .identifier()
        .map(|i| i.to_string())
        .unwrap_or_default()
}

fn index(sender: &NSControl) -> usize {
    identifier(sender).parse().unwrap_or(usize::MAX)
}

fn is_on(sender: &NSButton) -> bool {
    sender.state() == NSControlStateValueOn
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OFASettingsTarget"]
    pub struct SettingsTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for SettingsTarget {}

    impl SettingsTarget {
        #[unsafe(method(clearShortcut:))]
        fn clear_shortcut(&self, sender: &NSButton) {
            let id = identifier(sender);
            app::with(|a| a.set_tool_shortcut(&id, None));
        }

        #[unsafe(method(launchAtLoginChanged:))]
        fn launch_at_login_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_launch_at_login(on));
        }

        #[unsafe(method(launchWithChanged:))]
        fn launch_with_changed(&self, sender: &NSButton) {
            let (bundle_id, on) = (identifier(sender), is_on(sender));
            app::with(|a| a.set_launch_with(&bundle_id, on));
        }

        #[unsafe(method(sharedAppearanceChanged:))]
        fn shared_appearance_changed(&self, sender: &NSPopUpButton) {
            // 0 : chaque app choisit ; ensuite Système, Clair, Sombre.
            let choice = usize::try_from(sender.indexOfSelectedItem() - 1)
                .ok()
                .and_then(|i| Appearance::ALL.get(i).copied());
            app::with(|a| a.set_shared_appearance(choice));
        }

        #[unsafe(method(sharedAccentChanged:))]
        fn shared_accent_changed(&self, sender: &NSPopUpButton) {
            // 0 : chaque app choisit ; puis Système, les couleurs de macOS,
            // Personnalisée (réglée par le sélecteur, juste à côté).
            let index = sender.indexOfSelectedItem();
            match index {
                0 => app::with(|a| a.set_shared_accent(None)),
                1 => app::with(|a| a.set_shared_accent(Some(Accent::System))),
                i if (i as usize) < PRESETS.len() + 2 => {
                    app::with(|a| a.set_shared_accent(Some(Accent::Preset(i as usize - 2))))
                }
                _ => objc2_app_kit::NSColorPanel::sharedColorPanel(self.mtm()).orderFront(None),
            }
        }

        #[unsafe(method(sharedAccentWellChanged:))]
        fn shared_accent_well_changed(&self, sender: &objc2_app_kit::NSColorWell) {
            if let Some(choice) = accent::from_well(sender) {
                app::with(|a| a.set_shared_accent(Some(choice)));
            }
        }

        #[unsafe(method(showStatusChanged:))]
        fn show_status_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_show_status(on));
        }

        #[unsafe(method(showUndiscoveredChanged:))]
        fn show_undiscovered_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_show_undiscovered(on));
        }

        #[unsafe(method(toolIconChanged:))]
        fn tool_icon_changed(&self, sender: &NSButton) {
            let index = index(sender);
            app::with(|a| a.toggle_tool_icon(index));
        }

        #[unsafe(method(toolSettings:))]
        fn tool_settings(&self, sender: &NSButton) {
            let index = index(sender);
            app::with(|a| a.open_tool_settings(index));
        }

        #[unsafe(method(chooseSourceFolder:))]
        fn choose_source_folder(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::choose_source_folder);
        }

        #[unsafe(method(resetSourceFolder:))]
        fn reset_source_folder(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::reset_source_folder);
        }

        #[unsafe(method(chooseInstallDir:))]
        fn choose_install_dir(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::choose_install_dir);
        }

        #[unsafe(method(resetInstallDir:))]
        fn reset_install_dir(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::reset_install_dir);
        }

        #[unsafe(method(originChanged:))]
        fn origin_changed(&self, sender: &NSPopUpButton) {
            if let Some(origin) = Origin::ALL.get(sender.indexOfSelectedItem() as usize) {
                app::with(|a| a.set_origin(*origin));
            }
        }

        #[unsafe(method(checkGitHubChanged:))]
        fn check_github_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_check_github(on));
        }

        #[unsafe(method(checkIntervalChanged:))]
        fn check_interval_changed(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem().max(0) as usize;
            if let Some(interval) = Interval::ALL.get(index).copied() {
                app::with(|a| a.set_check_interval(interval));
            }
        }

        #[unsafe(method(checkNow:))]
        fn check_now(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::check_now);
        }

        #[unsafe(method(updateBadgeChanged:))]
        fn update_badge_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_update_badge(on));
        }

        #[unsafe(method(notifyBuildDoneChanged:))]
        fn notify_build_done_changed(&self, sender: &NSButton) {
            let on = is_on(sender);
            app::with(|a| a.set_notify_build_done(on));
        }

        #[unsafe(method(openSource:))]
        fn open_source(&self, _sender: Option<&AnyObject>) {
            app::with(crate::app::App::open_source);
        }

        #[unsafe(method(copyCommand:))]
        fn copy_command(&self, sender: &NSButton) {
            let index = index(sender);
            app::with(|a| a.copy_install_command(index));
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

pub struct SettingsUi {
    window: SettingsWindow,
}

impl SettingsUi {
    pub fn show(&self, mtm: MainThreadMarker) {
        self.window.show(mtm);
    }

    /// Reconstruit les onglets qui dépendent de l'état (sauf Général quand seul le
    /// registre a changé, pour ne pas couper une saisie en cours).
    pub fn refresh(&self, mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) {
        self.window
            .replace_tab_view(0, &general(mtm, target, state));
        self.window
            .replace_tab_view(TOOLS_TAB, &tools_tab(mtm, target, state));
        self.window.replace_tab_view(
            SHORTCUTS_TAB,
            &shortcuts(mtm, target, &state.registrations, &state.messages),
        );
        self.window
            .replace_tab_view(CATALOG_TAB, &catalog(mtm, target, state));
        self.window
            .replace_tab_view(UPDATES_TAB, &updates(mtm, target, state));
    }
}

pub fn window(mtm: MainThreadMarker, target: &SettingsTarget, state: &SettingsState) -> SettingsUi {
    let window = SettingsWindow::for_app(
        mtm,
        AppIdentity {
            name: FULL_NAME,
            initials: APP_NAME,
        },
        vec![
            Tab {
                label: "Général",
                symbol: "gearshape",
                view: general(mtm, target, state),
            },
            Tab {
                label: "Outils",
                symbol: "wrench.and.screwdriver",
                view: tools_tab(mtm, target, state),
            },
            Tab {
                label: "Raccourcis",
                symbol: "keyboard",
                view: shortcuts(mtm, target, &state.registrations, &state.messages),
            },
            Tab {
                label: "Catalogue",
                symbol: "square.grid.2x2",
                view: catalog(mtm, target, state),
            },
            Tab {
                label: "Mises à jour",
                symbol: "arrow.down.circle",
                view: updates(mtm, target, state),
            },
        ],
    );
    SettingsUi { window }
}

// --- Briques ------------------------------------------------------------------------

fn small(mtm: MainThreadMarker, text: &str, color: &NSColor) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    field.setTextColor(Some(color));
    field
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(NSTextField::labelWithString(
        &ns(text),
        mtm,
    )))
}

fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    orientation: NSUserInterfaceLayoutOrientation,
    spacing: f64,
) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(orientation);
    stack.setAlignment(
        if orientation == NSUserInterfaceLayoutOrientation::Vertical {
            NSLayoutAttribute::Leading
        } else {
            NSLayoutAttribute::CenterY
        },
    );
    stack.setSpacing(spacing);
    stack
}

fn column(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    Retained::into_super(stack(
        mtm,
        views,
        NSUserInterfaceLayoutOrientation::Vertical,
        6.0,
    ))
}

fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    Retained::into_super(stack(
        mtm,
        views,
        NSUserInterfaceLayoutOrientation::Horizontal,
        10.0,
    ))
}

fn wire(control: &NSControl, target: &SettingsTarget, action: Sel, id: &str) {
    // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
    control.setIdentifier(Some(&ns(id)));
}

fn checkbox(
    mtm: MainThreadMarker,
    title: &str,
    on: bool,
    target: &SettingsTarget,
    action: Sel,
    id: &str,
) -> Retained<NSButton> {
    // SAFETY: pas de cible ni d'action à la création ; `wire` les pose.
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, mtm) };
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    wire(&button, target, action, id);
    button
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &SettingsTarget,
    action: Sel,
    id: &str,
) -> Retained<NSButton> {
    // SAFETY: pas de cible ni d'action à la création ; `wire` les pose.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    wire(&button, target, action, id);
    button
}

/// Contenu avec une marge, à la taille qu'il demande.
fn padded(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let container = NSView::new(mtm);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    container.addSubview(content);
    let margin = 24.0;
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

/// Grille à deux colonnes (libellé à droite, contrôles à gauche).
fn form(mtm: MainThreadMarker, rows: Vec<[Retained<NSView>; 2]>) -> Retained<NSView> {
    let arrays: Vec<Retained<NSArray<NSView>>> = rows
        .iter()
        .map(|[a, b]| NSArray::from_slice(&[&**a, &**b]))
        .collect();
    let refs: Vec<&NSArray<NSView>> = arrays.iter().map(|r| &**r).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_slice(&refs), mtm);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid.setRowSpacing(14.0);
    grid.setColumnSpacing(10.0);
    padded(mtm, &grid)
}

/// Pastille d'état + libellé (« ● En marche »).
fn state_label(mtm: MainThreadMarker, state: ToolState) -> Retained<NSTextField> {
    let color = match state {
        ToolState::Running => NSColor::systemGreenColor(),
        _ => NSColor::secondaryLabelColor(),
    };
    small(mtm, &format!("● {}", state.label()), &color)
}

// --- Onglets ------------------------------------------------------------------------

fn general(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let login = checkbox(
        mtm,
        "Ouvrir OFA à l'ouverture de session",
        state.login != LoginItem::Disabled,
        target,
        sel!(launchAtLoginChanged:),
        "login",
    );
    let mut login_views: Vec<Retained<NSView>> =
        vec![Retained::into_super(Retained::into_super(login))];
    if state.login == LoginItem::RequiresApproval {
        let note = small(
            mtm,
            "À autoriser dans Réglages Système → Général → Ouverture.",
            &NSColor::systemOrangeColor(),
        );
        login_views.push(Retained::into_super(Retained::into_super(note)));
    }
    let login_refs: Vec<&NSView> = login_views.iter().map(|v| &**v).collect();

    let installed: Vec<&(Entry, bool)> = state
        .entries
        .iter()
        .filter(|(e, _)| e.state.is_installed())
        .collect();
    let mut launch_views: Vec<Retained<NSView>> = installed
        .iter()
        .map(|(entry, _)| {
            let on = state
                .launch_with
                .iter()
                .any(|id| id == entry.tool.bundle_id);
            let title = format!("{} ({})", entry.tool.full_name, entry.tool.initials);
            Retained::into_super(Retained::into_super(checkbox(
                mtm,
                &title,
                on,
                target,
                sel!(launchWithChanged:),
                entry.tool.bundle_id,
            )))
        })
        .collect();
    let launch_note = small(
        mtm,
        "macOS ne laisse une app inscrire que son propre démarrage : chaque outil garde aussi son réglage.",
        &NSColor::secondaryLabelColor(),
    );
    launch_note.setPreferredMaxLayoutWidth(340.0);
    launch_views.push(Retained::into_super(Retained::into_super(launch_note)));
    let launch_refs: Vec<&NSView> = launch_views.iter().map(|v| &**v).collect();

    let appearance =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    appearance.addItemWithTitle(&ns("Chaque app choisit"));
    for choice in Appearance::ALL {
        appearance.addItemWithTitle(&ns(choice.label()));
    }
    let selected = state
        .shared_appearance
        .and_then(|a| Appearance::ALL.iter().position(|x| *x == a))
        .map_or(0, |i| i + 1);
    appearance.selectItemAtIndex(selected as isize);
    wire(
        &appearance,
        target,
        sel!(sharedAppearanceChanged:),
        "appearance",
    );
    let appearance_note = small(
        mtm,
        "Un autre choix que « Chaque app choisit » s'applique en direct à NFM, NFP et aux outils à venir.",
        &NSColor::secondaryLabelColor(),
    );
    appearance_note.setPreferredMaxLayoutWidth(340.0);

    let status = checkbox(
        mtm,
        "Afficher l'état d'un outil regroupé à côté de l'icône",
        state.show_status,
        target,
        sel!(showStatusChanged:),
        "status",
    );
    let undiscovered = checkbox(
        mtm,
        "Montrer les outils à découvrir dans le menu",
        state.show_undiscovered,
        target,
        sel!(showUndiscoveredChanged:),
        "undiscovered",
    );

    // Accentuation de toutes les apps : chaque app choisit, ou une couleur imposée.
    let accent_popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    let mut accent_titles = vec!["Chaque app choisit".to_owned(), "Système".to_owned()];
    accent_titles.extend(PRESETS.iter().map(|(_, l)| (*l).to_owned()));
    accent_titles.push("Personnalisée".to_owned());
    for (i, title) in accent_titles.iter().enumerate() {
        accent_popup.addItemWithTitle(&ns(title));
        if let Some(choice) = match i {
            1 => Some(Accent::System),
            i if i >= 2 && i < PRESETS.len() + 2 => Some(Accent::Preset(i - 2)),
            _ => None,
        } && let Some(item) = accent_popup.itemAtIndex(i as isize)
        {
            item.setImage(
                toolbox_kit::color::tinted_symbol("circle.fill", title, &accent::color_of(&choice))
                    .as_deref(),
            );
        }
    }
    accent_popup.selectItemAtIndex(match &state.shared_accent {
        None => 0,
        Some(Accent::System) => 1,
        Some(Accent::Preset(i)) => *i as isize + 2,
        Some(Accent::Custom(..)) => accent_titles.len() as isize - 1,
    });
    wire(&accent_popup, target, sel!(sharedAccentChanged:), "accent");
    let accent_well = objc2_app_kit::NSColorWell::new(mtm);
    if let Some(shared) = &state.shared_accent {
        accent_well.setColor(&accent::color_of(shared));
    }
    wire(
        &accent_well,
        target,
        sel!(sharedAccentWellChanged:),
        "accent-well",
    );
    let accent_row = row(mtm, &[&accent_popup, &accent_well]);

    form(
        mtm,
        vec![
            [label(mtm, "Démarrage :"), column(mtm, &login_refs)],
            [label(mtm, "Lancer avec OFA :"), column(mtm, &launch_refs)],
            [
                label(mtm, "Apparence de toutes les apps :"),
                column(mtm, &[&appearance, &appearance_note]),
            ],
            [label(mtm, "Accentuation de toutes les apps :"), accent_row],
            [
                label(mtm, "Barre des menus :"),
                column(mtm, &[&status, &undiscovered]),
            ],
            [
                label(mtm, "Nouveautés :"),
                whats_new::control(mtm, crate::news::NOTES),
            ],
            [
                label(mtm, "Diagnostic :"),
                toolbox_kit::diagnostic::control(mtm),
            ],
        ],
    )
}

fn tools_tab(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let rows: Vec<Retained<NSView>> = state
        .entries
        .iter()
        .enumerate()
        .filter(|(_, (entry, _))| entry.state.is_installed())
        .map(|(index, (entry, icon_visible))| {
            let id = index.to_string();
            let icon = NSImageView::new(mtm);
            if let Some(image) = tools::icon(entry.tool.bundle_id) {
                image.setSize(NSSize::new(32.0, 32.0));
                icon.setImage(Some(&image));
            }
            icon.widthAnchor()
                .constraintEqualToConstant(32.0)
                .setActive(true);
            icon.heightAnchor()
                .constraintEqualToConstant(32.0)
                .setActive(true);
            let name = NSTextField::labelWithString(&ns(entry.tool.full_name), mtm);
            let texts = column(mtm, &[&name, &state_label(mtm, entry.state)]);
            texts
                .widthAnchor()
                .constraintEqualToConstant(200.0)
                .setActive(true);
            let separate = checkbox(
                mtm,
                "Icône séparée",
                *icon_visible,
                target,
                sel!(toolIconChanged:),
                &id,
            );
            let settings = button(mtm, "Réglages…", target, sel!(toolSettings:), &id);
            row(mtm, &[&icon, &texts, &separate, &settings])
        })
        .collect();
    let list = scrolling_list(
        mtm,
        &rows,
        "Aucun outil installé : voyez l'onglet Catalogue.",
        LIST_SIZE,
    );
    let explain = small(
        mtm,
        "« Icône séparée » décochée : l'outil retire son icône de la barre des menus et vit dans le menu d'OFA.",
        &NSColor::secondaryLabelColor(),
    );
    explain.setPreferredMaxLayoutWidth(LIST_SIZE.width);
    padded(mtm, &column(mtm, &[&list, &explain]))
}

fn catalog(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    let rows: Vec<Retained<NSView>> = state
        .entries
        .iter()
        .enumerate()
        .filter(|(_, (entry, _))| !state.absent.contains(&entry.tool.bundle_id))
        .map(|(index, (entry, _))| {
            let id = index.to_string();
            let name = NSTextField::labelWithString(
                &ns(&format!(
                    "{} — {}",
                    entry.tool.initials, entry.tool.full_name
                )),
                mtm,
            );
            name.setFont(Some(
                &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
            ));
            let summary = small(mtm, entry.tool.summary, &NSColor::secondaryLabelColor());
            summary.setPreferredMaxLayoutWidth(LIST_SIZE.width - 40.0);
            let command = NSTextField::labelWithString(&ns(&entry.tool.install_command()), mtm);
            command.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                NSFont::smallSystemFontSize(),
                0.0,
            )));
            command.setSelectable(true);
            let copy = button(mtm, "Copier", target, sel!(copyCommand:), &id);
            let source = button(mtm, "Code source", target, sel!(openSource:), &id);
            let line = row(
                mtm,
                &[&state_label(mtm, entry.state), &command, &copy, &source],
            );
            column(mtm, &[&name, &summary, &line])
        })
        .collect();
    let list = scrolling_list(mtm, &rows, "Catalogue vide.", LIST_SIZE);
    let explain = small(
        mtm,
        "Chaque outil s'installe d'un clic depuis la fenêtre One For All. Pour le compiler vous-même : clonez le dépôt, puis lancez la commande dans son dossier.",
        &NSColor::secondaryLabelColor(),
    );
    explain.setPreferredMaxLayoutWidth(LIST_SIZE.width);
    padded(mtm, &column(mtm, &[&list, &explain]))
}

/// Origine des outils (et dossier source s'il sert), dossier d'installation,
/// vérification GitHub (coupée par défaut), pastille et fin d'installation.
fn updates(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    state: &SettingsState,
) -> Retained<NSView> {
    const WIDTH: f64 = 400.0;
    let note = |text: &str, color: &NSColor| {
        let field = small(mtm, text, color);
        field.setPreferredMaxLayoutWidth(WIDTH);
        field
    };
    let secondary = NSColor::secondaryLabelColor();

    let path_field = |full: &str| {
        let field = NSTextField::labelWithString(&ns(&tools::short_path(full)), mtm);
        field.setSelectable(true);
        field.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
        field.setToolTip(Some(&ns(full)));
        field
            .widthAnchor()
            .constraintLessThanOrEqualToConstant(WIDTH)
            .setActive(true);
        field
    };
    let path = path_field(&state.source_folder);
    let choose = button(mtm, "Choisir…", target, sel!(chooseSourceFolder:), "source");
    let reset = button(
        mtm,
        "Par défaut",
        target,
        sel!(resetSourceFolder:),
        "source-default",
    );
    let folder_note = match (state.source_valid, state.source_can_pull) {
        (false, _) => note(
            "La boîte à outils n'est pas dans ce dossier : OFA ne peut ni détecter ni compiler.",
            &NSColor::systemOrangeColor(),
        ),
        (true, true) => note(
            "Clone de NFTB : OFA peut récupérer les versions publiées, puis les compiler.",
            &secondary,
        ),
        (true, false) => note(
            "Dépôt de travail : OFA compile ce qu'il contient, sans jamais y lancer git pull.",
            &secondary,
        ),
    };
    let folder_buttons = row(mtm, &[&choose, &reset]);
    let folder = column(mtm, &[&path, &folder_buttons, &folder_note]);

    let origin =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for choice in Origin::ALL {
        origin.addItemWithTitle(&ns(choice.label()));
    }
    origin.selectItemAtIndex(
        Origin::ALL
            .iter()
            .position(|o| *o == state.origin)
            .unwrap_or(0) as isize,
    );
    wire(&origin, target, sel!(originChanged:), "origin");
    let origin_note = note(
        match state.origin {
            Origin::Download => {
                "Chaque outil est téléchargé seul, à sa propre version. OFA vérifie qu'il est signé par SKStudio avant de l'installer."
            }
            Origin::Source => {
                "Pour les développeurs : OFA compile les outils à partir du dossier source. Demande Xcode et Rust."
            }
        },
        &secondary,
    );
    let origin_rows = column(mtm, &[&origin, &origin_note]);

    let install_path = path_field(&state.install_dir);
    let install_choose = button(
        mtm,
        "Choisir…",
        target,
        sel!(chooseInstallDir:),
        "install-dir",
    );
    let install_reset = button(
        mtm,
        "Par défaut",
        target,
        sel!(resetInstallDir:),
        "install-dir-default",
    );
    install_reset.setEnabled(state.install_dir_chosen);
    install_reset.setToolTip(Some(&ns("Le dossier d'OFA")));
    let install_note = if tools::is_writable(&state.install_dir) {
        note(
            "Les nouveaux outils vont dans ce dossier, depuis OFA comme avec make install. Un outil déjà installé est mis à jour là où il se trouve.",
            &secondary,
        )
    } else {
        note(
            "Impossible d'écrire dans ce dossier : choisissez-en un autre, par exemple Applications dans votre dossier personnel.",
            &NSColor::systemOrangeColor(),
        )
    };
    let install_buttons = row(mtm, &[&install_choose, &install_reset]);
    let install = column(mtm, &[&install_path, &install_buttons, &install_note]);

    let github = checkbox(
        mtm,
        "Vérifier automatiquement",
        state.check_github,
        target,
        sel!(checkGitHubChanged:),
        "github",
    );
    let github_note = note(
        "OFA lit la liste des versions de github.com/skidtek/NFTB, sans rien envoyer sur vous. Décoché, aucune requête sans un clic.",
        &secondary,
    );
    let interval =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    for choice in Interval::ALL {
        interval.addItemWithTitle(&ns(choice.label()));
    }
    interval.selectItemAtIndex(
        Interval::ALL
            .iter()
            .position(|i| *i == state.check_interval)
            .unwrap_or(0) as isize,
    );
    interval.setEnabled(state.check_github);
    wire(&interval, target, sel!(checkIntervalChanged:), "interval");
    interval.setToolTip(Some(&ns("Fréquence des vérifications sur GitHub")));
    let now = button(mtm, "Vérifier maintenant", target, sel!(checkNow:), "now");
    let last = state.last_check.map_or_else(
        || "Jamais vérifié.".to_owned(),
        |t| {
            format!(
                "Dernière vérification : {}",
                crate::window::date_text(t, true)
            )
        },
    );
    let last = note(&last, &secondary);
    let schedule = row(mtm, &[&interval, &now]);
    let github_rows = column(mtm, &[&github, &github_note, &schedule, &last]);

    let badge = checkbox(
        mtm,
        "Pastille sur l'icône d'OFA quand une mise à jour existe",
        state.update_badge,
        target,
        sel!(updateBadgeChanged:),
        "badge",
    );
    let notify = checkbox(
        mtm,
        "Faire rebondir l'icône du Dock à la fin d'une installation",
        state.notify_build_done,
        target,
        sel!(notifyBuildDoneChanged:),
        "notify",
    );
    let mut rows = vec![[label(mtm, "Outils :"), origin_rows]];
    if state.origin == Origin::Source {
        rows.push([label(mtm, "Dossier source :"), folder]);
    }
    rows.extend([
        [label(mtm, "Dossier d'installation :"), install],
        [label(mtm, "Nouvelles versions :"), github_rows],
        [label(mtm, "Prévenir :"), column(mtm, &[&badge, &notify])],
    ]);
    form(mtm, rows)
}

/// Ce qu'on dit sous un raccourci : refus récent, conflit, ou inactif.
fn status(
    registration: &Registration,
    registrations: &[Registration],
    messages: &HashMap<String, String>,
) -> Option<(String, Retained<NSColor>)> {
    if let Some(message) = messages.get(&registration.id) {
        return Some((message.clone(), NSColor::systemRedColor()));
    }
    let storage = registration.shortcut.as_deref()?;
    if let Some(other) = shortcut_registry::owner(registrations, storage, &registration.id) {
        return Some((
            format!("En conflit avec {} — {}.", other.app_name, other.title),
            NSColor::systemRedColor(),
        ));
    }
    (!registration.active).then(|| {
        (
            "Inactif : l'outil est arrêté, ou une autre app utilise déjà cette combinaison."
                .to_owned(),
            NSColor::systemOrangeColor(),
        )
    })
}

fn shortcuts(
    mtm: MainThreadMarker,
    target: &SettingsTarget,
    registrations: &[Registration],
    messages: &HashMap<String, String>,
) -> Retained<NSView> {
    let rows: Vec<Retained<NSView>> = registrations
        .iter()
        .map(|registration| {
            let name = NSTextField::labelWithString(&ns(&registration.title), mtm);
            let app = small(mtm, &registration.app_name, &NSColor::secondaryLabelColor());
            let texts = stack(
                mtm,
                &[&name, &app],
                NSUserInterfaceLayoutOrientation::Vertical,
                2.0,
            );
            texts
                .widthAnchor()
                .constraintEqualToConstant(220.0)
                .setActive(true);
            let current = registration
                .shortcut
                .as_deref()
                .and_then(Shortcut::from_storage);
            let recorder = ShortcutRecorder::with_optional(mtm, current.as_ref());
            recorder.setIdentifier(Some(&ns(&registration.id)));
            recorder.set_identified_callbacks(
                |_| {},
                |id, new| app::with(|a| a.set_tool_shortcut(id, Some(new))),
                |_| {},
            );
            // SAFETY: la cible vit aussi longtemps que l'app ; l'action existe.
            let clear = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns("Effacer"),
                    Some(target),
                    Some(sel!(clearShortcut:)),
                    mtm,
                )
            };
            clear.setIdentifier(Some(&ns(&registration.id)));
            clear.setEnabled(current.is_some());
            let line = stack(
                mtm,
                &[&texts, &recorder, &clear],
                NSUserInterfaceLayoutOrientation::Horizontal,
                10.0,
            );
            let mut views: Vec<Retained<NSView>> = vec![Retained::into_super(line)];
            if let Some((text, color)) = status(registration, registrations, messages) {
                let note = small(mtm, &text, &color);
                note.setPreferredMaxLayoutWidth(LIST_SIZE.width - 40.0);
                views.push(Retained::into_super(Retained::into_super(note)));
            }
            let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
            Retained::into_super(stack(
                mtm,
                &refs,
                NSUserInterfaceLayoutOrientation::Vertical,
                4.0,
            ))
        })
        .collect();
    let list = scrolling_list(
        mtm,
        &rows,
        "Aucun raccourci : lancez NFP ou NFM une fois pour qu'ils inscrivent les leurs.",
        LIST_SIZE,
    );
    let explain = small(
        mtm,
        "Chaque outil inscrit ici ses raccourcis globaux, même arrêté. Une combinaison déjà prise par un autre outil est refusée. Un outil arrêté adopte le raccourci choisi ici à son prochain lancement.",
        &NSColor::secondaryLabelColor(),
    );
    explain.setPreferredMaxLayoutWidth(LIST_SIZE.width);
    let column = stack(
        mtm,
        &[&list, &explain],
        NSUserInterfaceLayoutOrientation::Vertical,
        12.0,
    );
    padded(mtm, &column)
}
