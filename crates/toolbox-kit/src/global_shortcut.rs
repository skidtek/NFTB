//! Un raccourci global d'une app de la boîte à outils, sans conflit avec les autres.
//!
//! Le créneau enregistre le raccourci auprès de macOS, l'inscrit dans le registre
//! partagé, refuse une combinaison déjà prise par un autre outil (même arrêté) et
//! reprend une modification faite depuis OFA.

use std::cell::RefCell;

use crate::hotkey::{self, HotKey, Shortcut};
use crate::shortcut_registry::{self, Registration};
use crate::toolbox;

/// Pourquoi un raccourci n'a pas été retenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Pris par un autre outil de la boîte à outils.
    Toolbox { app_name: String, title: String },
    /// Pris par une app hors boîte à outils (macOS a refusé).
    System,
}

impl Refusal {
    /// « ⇧⌘V est déjà utilisé par NFP — Ouvrir l'historique. »
    pub fn message(&self, shortcut: &Shortcut) -> String {
        match self {
            Self::Toolbox { app_name, title } => {
                format!("{shortcut} est déjà utilisé par {app_name} — {title}.")
            }
            Self::System => format!("{shortcut} est déjà utilisé par une autre app."),
        }
    }
}

pub struct GlobalShortcut {
    app: &'static str,
    app_name: &'static str,
    id: &'static str,
    title: &'static str,
    action: fn(),
    current: RefCell<Option<Shortcut>>,
    hotkey: RefCell<Option<HotKey>>,
}

impl GlobalShortcut {
    /// `initial` : le raccourci mémorisé par l'app (`None` : aucun).
    pub fn new(
        app: &'static str,
        app_name: &'static str,
        id: &'static str,
        title: &'static str,
        initial: Option<Shortcut>,
        action: fn(),
    ) -> Self {
        Self {
            app,
            app_name,
            id,
            title,
            action,
            current: RefCell::new(initial),
            hotkey: RefCell::default(),
        }
    }

    pub fn current(&self) -> Option<Shortcut> {
        self.current.borrow().clone()
    }

    pub fn is_active(&self) -> bool {
        self.hotkey.borrow().is_some()
    }

    /// Au lancement : reprend le raccourci choisi dans OFA pendant que l'app était
    /// arrêtée, puis l'active s'il n'est pas pris. Rend le raccourci en vigueur
    /// (à mémoriser par l'app s'il a changé).
    pub fn start(&self) -> Option<Shortcut> {
        if let Some(registered) = toolbox::registration(self.id) {
            let from_ofa = registered
                .shortcut
                .as_deref()
                .and_then(Shortcut::from_storage);
            if from_ofa != self.current() {
                *self.current.borrow_mut() = from_ofa;
            }
        }
        self.activate();
        self.current()
    }

    /// Essaie d'enregistrer le raccourci en vigueur, puis l'inscrit au registre.
    fn activate(&self) {
        self.hotkey.borrow_mut().take();
        let current = self.current();
        let refusal = current.as_ref().and_then(|s| self.check(s).err());
        if refusal.is_none()
            && let Some(shortcut) = &current
        {
            match hotkey::register(shortcut, self.action) {
                Ok(hotkey) => *self.hotkey.borrow_mut() = Some(hotkey),
                Err(status) => {
                    tracing::warn!(status, raccourci = %shortcut, "raccourci pris par une autre app")
                }
            }
        } else if let (Some(refusal), Some(shortcut)) = (&refusal, &current) {
            tracing::warn!(raccourci = %shortcut, ?refusal, "raccourci en conflit : non activé");
        }
        self.publish();
    }

    fn publish(&self) {
        toolbox::register_shortcut(Registration {
            app: self.app.to_owned(),
            app_name: self.app_name.to_owned(),
            id: self.id.to_owned(),
            title: self.title.to_owned(),
            shortcut: self.current().map(|s| s.to_storage()),
            active: self.is_active(),
        });
    }

    /// Vérifie qu'aucun autre outil n'a déjà cette combinaison.
    pub fn check(&self, shortcut: &Shortcut) -> Result<(), Refusal> {
        match shortcut_registry::owner(&toolbox::registrations(), &shortcut.to_storage(), self.id) {
            Some(other) => Err(Refusal::Toolbox {
                app_name: other.app_name.clone(),
                title: other.title.clone(),
            }),
            None => Ok(()),
        }
    }

    /// Nouveau raccourci choisi dans les Réglages (`None` : aucun). Refusé, l'ancien
    /// reste en vigueur et la raison est rendue.
    pub fn change(&self, new: Option<Shortcut>) -> Result<(), Refusal> {
        if let Some(shortcut) = &new {
            self.check(shortcut)?;
            self.hotkey.borrow_mut().take();
            match hotkey::register(shortcut, self.action) {
                Ok(hotkey) => *self.hotkey.borrow_mut() = Some(hotkey),
                Err(_) => {
                    self.activate();
                    return Err(Refusal::System);
                }
            }
        } else {
            self.hotkey.borrow_mut().take();
        }
        *self.current.borrow_mut() = new;
        self.publish();
        Ok(())
    }

    /// Pendant l'enregistrement d'une nouvelle combinaison dans les Réglages.
    pub fn suspend(&self) {
        self.hotkey.borrow_mut().take();
    }

    /// Enregistrement abandonné : le raccourci reprend.
    pub fn resume(&self) {
        if self.hotkey.borrow().is_none() {
            self.activate();
        }
    }

    /// Le domaine partagé a changé : si OFA a modifié ce raccourci, on l'adopte.
    /// Rend le nouveau raccourci s'il a changé (à mémoriser par l'app).
    pub fn sync_from_registry(&self) -> Option<Option<Shortcut>> {
        let registered = toolbox::registration(self.id)?;
        let wanted = registered
            .shortcut
            .as_deref()
            .and_then(Shortcut::from_storage);
        if wanted == self.current() {
            return None;
        }
        *self.current.borrow_mut() = wanted.clone();
        self.activate();
        tracing::info!(id = self.id, "raccourci modifié depuis OFA");
        Some(wanted)
    }
}
