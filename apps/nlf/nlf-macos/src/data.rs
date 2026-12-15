//! La base sur le disque, et ce qui attend d'y être écrit.

use std::path::PathBuf;

use nlf_core::store::{Harvest, Result};
use nlf_core::timer::Saved;
use nlf_core::{BUNDLE_ID, Session, Size, Store, Task};

/// `~/Library/Application Support/com.skstudio.nlf/`, ou `NLF_DEV_DATA` en
/// développement (pour ne pas mêler des essais à la vraie récolte).
fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("NLF_DEV_DATA") {
        return Some(PathBuf::from(folder));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Application Support").join(BUNDLE_ID))
}

pub struct Data {
    store: Option<Store>,
    /// Sessions que le disque a refusées : réécrites au prochain enregistrement.
    waiting: Vec<Harvest>,
    /// La tâche affichée, relue après chaque changement.
    task: Option<Task>,
    /// À dire à l'utilisateur dans le panneau.
    notice: Option<String>,
}

impl Data {
    pub fn open(stamp: i64) -> Self {
        let opened = folder()
            .ok_or_else(|| "dossier personnel introuvable".to_owned())
            .and_then(|f| Store::open(&f.join("harvest.sqlite"), stamp).map_err(|e| e.to_string()));
        let (store, notice) = match opened {
            Ok((store, None)) => (Some(store), None),
            Ok((store, Some(aside))) => {
                tracing::warn!("base illisible, mise de côté");
                let name = aside
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (
                    Some(store),
                    Some(format!(
                        "L'historique était illisible. Il est gardé sous le nom « {name} », et un nouveau commence."
                    )),
                )
            }
            Err(error) => {
                tracing::error!(error, "base inutilisable");
                (
                    Store::in_memory().ok(),
                    Some(
                        "L'historique ne peut pas être ouvert : les sessions ne seront pas gardées après la fermeture."
                            .to_owned(),
                    ),
                )
            }
        };
        let mut data = Self {
            store,
            waiting: Vec::new(),
            task: None,
            notice,
        };
        data.reload_task();
        data
    }

    pub fn saved(&self) -> Option<Saved> {
        self.store.as_ref()?.saved().ok().flatten()
    }

    pub fn last_id(&self) -> i64 {
        self.store
            .as_ref()
            .and_then(|s| s.last_id().ok())
            .unwrap_or(0)
    }

    /// Les oranges d'un jour, y compris celles qui attendent d'être écrites.
    pub fn oranges_on(&self, day: i64) -> Vec<Size> {
        let mut oranges = self
            .store
            .as_ref()
            .and_then(|s| s.oranges_on(day).ok())
            .unwrap_or_default();
        let waiting = self.waiting.iter().filter(|h| h.session.day == day);
        oranges.extend(waiting.map(|h| Size::of(h.session.focused)));
        oranges
    }

    // --- Tâche ------------------------------------------------------------------------

    pub fn task(&self) -> Option<&Task> {
        self.task.as_ref()
    }

    pub fn recent_tasks(&self) -> Vec<(i64, String)> {
        self.store
            .as_ref()
            .and_then(|s| s.recent_tasks().ok())
            .unwrap_or_default()
    }

    /// Modifie la tâche, puis la relit.
    pub fn edit_task(&mut self, edit: impl FnOnce(&mut Store) -> Result<()>) {
        if let Some(store) = self.store.as_mut()
            && let Err(error) = edit(store)
        {
            tracing::error!(%error, "tâche non enregistrée");
            self.notice = Some("La tâche n'a pas pu être enregistrée.".to_owned());
        }
        self.reload_task();
    }

    fn reload_task(&mut self) {
        self.task = self.store.as_ref().and_then(|s| s.task().ok().flatten());
    }

    pub fn commit(&mut self, sessions: &[Session], saved: &Saved) {
        // L'orange revient à la tâche affichée à la fin de la session.
        let task = self.task.as_ref().map(|t| t.id);
        self.waiting
            .extend(sessions.iter().map(|&session| Harvest { session, task }));
        let Some(store) = self.store.as_mut() else {
            return;
        };
        match store.commit(&self.waiting, saved) {
            Ok(()) => {
                if !self.waiting.is_empty() {
                    self.waiting.clear();
                    self.reload_task();
                }
            }
            Err(error) => {
                tracing::error!(%error, "enregistrement refusé");
                self.notice = Some(
                    "La dernière session n'a pas pu être enregistrée. NLF va réessayer.".to_owned(),
                );
            }
        }
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Le message a été vu.
    pub fn clear_notice(&mut self) {
        if self.waiting.is_empty() {
            self.notice = None;
        }
    }
}
