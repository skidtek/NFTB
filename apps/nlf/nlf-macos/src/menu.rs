//! Le menu natif : clic droit sur la capsule, et bouton « … » du panneau.
//! Seules les actions possibles y figurent.

use nlf_core::task::MAX_STEPS;
use nlf_core::{FULL_NAME, Phase, Task, Timer};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSMenu;
use objc2_foundation::NSString;
use toolbox_kit::menu_bar::{menu_item, section_header, separator};

/// Libellé de l'action principale (Espace) dans l'état courant.
pub fn main_action(timer: &Timer) -> &'static str {
    match (timer.phase(), timer.is_running()) {
        (Phase::Ready, _) => "Démarrer",
        (Phase::Finished, _) => "Commencer la pause",
        (Phase::Focus, true) => "Pause",
        (Phase::Break(_), true) => "Suspendre",
        (Phase::Focus | Phase::Break(_), false) => "Reprendre",
    }
}

/// « +5 min », ou la durée réglée. Après la fin d'un focus, on précise que c'est
/// le focus qui reprend.
pub fn extend_action(timer: &Timer, minutes: i64) -> String {
    if timer.phase() == Phase::Focus {
        format!("+{minutes}\u{a0}min")
    } else {
        format!("+{minutes}\u{a0}min de focus")
    }
}

/// Le menu de la tâche : la modifier, la ranger, ou en reprendre une autre.
pub fn task(
    mtm: MainThreadMarker,
    task: Option<&Task>,
    recent: &[(i64, String)],
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    let add = |menu: &NSMenu, title: &str, action: Sel, tag: isize| {
        let item = menu_item(mtm, title, Some(action), "");
        item.setTag(tag);
        menu.addItem(&item);
    };
    if let Some(task) = task {
        menu.addItem(&menu_item(
            mtm,
            "Modifier l'intitulé",
            Some(sel!(nlfRenameTask:)),
            "t",
        ));
        if task.steps.len() < MAX_STEPS {
            add(&menu, "Ajouter une étape", sel!(nlfAddStep:), 0);
        }
        if !task.steps.is_empty() {
            let item = menu_item(mtm, "Supprimer une étape", None, "");
            let sub = NSMenu::new(mtm);
            for (index, step) in task.steps.iter().enumerate() {
                add(&sub, &step.title, sel!(nlfRemoveStep:), index as isize);
            }
            item.setSubmenu(Some(&sub));
            menu.addItem(&item);
        }
        menu.addItem(&separator(mtm));
        add(&menu, "Terminer la tâche", sel!(nlfFinishTask:), 0);
        add(&menu, "Mettre de côté", sel!(nlfLeaveTask:), 0);
        menu.addItem(&separator(mtm));
    }
    add(&menu, "Nouvelle tâche…", sel!(nlfNewTask:), 0);
    if !recent.is_empty() {
        menu.addItem(&section_header(mtm, "Reprendre"));
        for (id, title) in recent {
            add(&menu, title, sel!(nlfResumeTask:), *id as isize);
        }
    }
    menu
}

/// `confirm` : annuler et recommencer passent par un sous-menu « Confirmer ».
/// `from_panel` : pas d'élément pour ouvrir le panneau, il l'est déjà.
pub fn build(
    mtm: MainThreadMarker,
    timer: &Timer,
    extend: i64,
    confirm: bool,
    from_panel: bool,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    let add = |title: &str, action: Sel, key: &str| {
        menu.addItem(&menu_item(mtm, title, Some(action), key));
    };
    menu.addItem(&section_header(mtm, FULL_NAME));
    if !from_panel {
        add("Ouvrir le panneau", sel!(nlfOpenPanel:), "");
    }
    add(main_action(timer), sel!(nlfToggle:), "");
    if timer.can_extend() {
        add(&extend_action(timer, extend), sel!(nlfExtend:), "");
    }
    if timer.can_skip() {
        add("Passer la pause", sel!(nlfSkip:), "");
    }
    let risky = |title: &str, action: Sel| {
        if confirm {
            let item = menu_item(mtm, title, None, "");
            let sub = NSMenu::new(mtm);
            sub.addItem(&menu_item(mtm, "Confirmer", Some(action), ""));
            item.setSubmenu(Some(&sub));
            menu.addItem(&item);
        } else {
            menu.addItem(&menu_item(mtm, title, Some(action), ""));
        }
    };
    if timer.can_cancel() {
        menu.addItem(&separator(mtm));
        if timer.can_restart() {
            risky("Recommencer la session", sel!(nlfRestart:));
        }
        risky("Annuler la session", sel!(nlfCancel:));
    }
    menu.addItem(&separator(mtm));
    add("Nouveautés de NLF…", sel!(openWhatsNew:), "");
    add("Réglages…", sel!(openSettings:), ",");
    add("Quitter NLF", sel!(terminate:), "q");
    menu.setTitle(&NSString::from_str(FULL_NAME));
    menu
}
