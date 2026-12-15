//! Base locale : SQLite (`harvest.sqlite`). Les sessions terminées et l'état en
//! cours sont écrits dans une même transaction : une orange n'est ni perdue ni
//! doublée, même si l'app s'arrête brutalement.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::scene::Size;
use crate::task::{self, MAX_STEPS, RECENT, Step, Task};
use crate::timer::{BreakKind, Done, Saved, SavedFocus, Session};

const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = r#"
CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY,
    started_at INTEGER NOT NULL,
    ended_at   INTEGER NOT NULL,
    utc_offset INTEGER NOT NULL,
    day        INTEGER NOT NULL,
    planned_ms INTEGER NOT NULL,
    focused_ms INTEGER NOT NULL
);
CREATE INDEX sessions_day ON sessions(day);

CREATE TABLE state (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    cycle        INTEGER NOT NULL,
    cycle_day    INTEGER NOT NULL,
    next_id      INTEGER NOT NULL,
    planned_ms   INTEGER,
    target_ms    INTEGER,
    remaining_ms INTEGER,
    started_at   INTEGER,
    done_id      INTEGER,
    done_ms      INTEGER,
    done_long    INTEGER
);
"#;

/// Version 2 : la tâche en cours, et le stade du fruit.
const SCHEMA_2: &str = r#"
CREATE TABLE tasks (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    used_at    INTEGER NOT NULL,
    done_at    INTEGER
);
CREATE TABLE steps (
    task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    title    TEXT NOT NULL,
    done     INTEGER NOT NULL,
    PRIMARY KEY (task_id, position)
);
-- La tâche affichée : une ligne au plus.
CREATE TABLE current_task (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE
);
ALTER TABLE sessions ADD COLUMN task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL;
CREATE INDEX sessions_task ON sessions(task_id);
ALTER TABLE state ADD COLUMN ripe INTEGER NOT NULL DEFAULT 0;
"#;

/// Une session à enregistrer, et la tâche affichée quand elle s'est terminée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Harvest {
    pub session: Session,
    pub task: Option<i64>,
}

#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    /// Base écrite par une version plus récente de NLF.
    TooRecent(i64),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sql(e) => write!(f, "base SQLite : {e}"),
            Self::Io(e) => write!(f, "fichier : {e}"),
            Self::TooRecent(v) => write!(f, "base d'une version plus récente ({v})"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    db: Connection,
}

impl Store {
    /// Ouvre la base (créée au besoin). Un fichier illisible est mis de côté sous
    /// un autre nom, jamais effacé : son nouveau chemin est rendu avec la base neuve.
    /// `stamp` sert à nommer ce fichier (heure Unix).
    pub fn open(path: &Path, stamp: i64) -> Result<(Self, Option<PathBuf>)> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        match Self::connect(path) {
            Ok(store) => Ok((store, None)),
            Err(StoreError::Sql(e)) if is_unreadable(&e) => {
                let aside = free_name(path, stamp);
                fs::rename(path, &aside)?;
                Ok((Self::connect(path)?, Some(aside)))
            }
            Err(e) => Err(e),
        }
    }

    /// Base en mémoire : le minuteur reste utilisable quand le disque refuse.
    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn connect(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if (1..SCHEMA_VERSION).contains(&version) {
            // Une copie d'avant la mise à jour, pour pouvoir revenir en arrière.
            let copy = path.with_file_name(format!("harvest-v{version}.sqlite"));
            if !copy.exists() {
                db.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
            }
        }
        Self::prepare(db)
    }

    fn prepare(mut db: Connection) -> Result<Self> {
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::TooRecent(version));
        }
        if version < SCHEMA_VERSION {
            let tx = db.transaction()?;
            if version == 0 {
                tx.execute_batch(SCHEMA)?;
            }
            tx.execute_batch(SCHEMA_2)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { db })
    }

    /// Enregistre l'état, avec les sessions qui viennent de finir (ou d'être
    /// prolongées : même identifiant), en une seule transaction.
    pub fn commit(&mut self, sessions: &[Harvest], saved: &Saved) -> Result<()> {
        let tx = self.db.transaction()?;
        for Harvest { session: s, task } in sessions {
            tx.execute(
                "INSERT INTO sessions (id, started_at, ended_at, utc_offset, day, planned_ms, focused_ms, task_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    ended_at = excluded.ended_at, utc_offset = excluded.utc_offset,
                    day = excluded.day, focused_ms = excluded.focused_ms,
                    task_id = excluded.task_id",
                params![s.id, s.started, s.ended, s.offset, s.day, s.planned, s.focused, task],
            )?;
        }
        let focus = saved.focus;
        let done = focus.and_then(|f| f.reopened);
        tx.execute(
            "INSERT OR REPLACE INTO state (id, cycle, cycle_day, next_id, planned_ms, target_ms,
                remaining_ms, started_at, done_id, done_ms, done_long, ripe)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                saved.cycle,
                saved.cycle_day,
                saved.next_id,
                focus.map(|f| f.planned),
                focus.map(|f| f.target),
                focus.map(|f| f.remaining),
                focus.map(|f| f.started),
                done.map(|d| d.id),
                done.map(|d| d.focused),
                done.map(|d| d.kind == BreakKind::Long),
                focus.map_or(0, |f| f.ripe),
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// L'état laissé par la dernière exécution.
    pub fn saved(&self) -> Result<Option<Saved>> {
        let saved = self
            .db
            .query_row(
                "SELECT cycle, cycle_day, next_id, planned_ms, target_ms, remaining_ms,
                        started_at, done_id, done_ms, done_long, ripe
                 FROM state WHERE id = 1",
                [],
                |r| {
                    let planned: Option<i64> = r.get(3)?;
                    let focus = match planned {
                        None => None,
                        Some(planned) => {
                            let started = r.get(6)?;
                            let done_id: Option<i64> = r.get(7)?;
                            let reopened = match done_id {
                                None => None,
                                Some(id) => Some(Done {
                                    id,
                                    started,
                                    planned,
                                    focused: r.get(8)?,
                                    kind: if r.get(9)? {
                                        BreakKind::Long
                                    } else {
                                        BreakKind::Short
                                    },
                                }),
                            };
                            Some(SavedFocus {
                                planned,
                                target: r.get(4)?,
                                remaining: r.get(5)?,
                                started,
                                ripe: r.get(10)?,
                                reopened,
                            })
                        }
                    };
                    Ok(Saved {
                        cycle: r.get(0)?,
                        cycle_day: r.get(1)?,
                        next_id: r.get(2)?,
                        focus,
                    })
                },
            )
            .optional()?;
        Ok(saved)
    }

    /// Identifiant de la dernière session enregistrée (0 s'il n'y en a pas).
    pub fn last_id(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT coalesce(max(id), 0) FROM sessions", [], |r| {
                r.get(0)
            })?)
    }

    /// Les oranges d'un jour, dans l'ordre.
    pub fn oranges_on(&self, day: i64) -> Result<Vec<Size>> {
        let mut query = self
            .db
            .prepare_cached("SELECT focused_ms FROM sessions WHERE day = ?1 ORDER BY id")?;
        let sizes = query.query_map([day], |r| r.get(0).map(Size::of))?;
        Ok(sizes.collect::<rusqlite::Result<_>>()?)
    }

    // --- Tâche ------------------------------------------------------------------------

    /// La tâche affichée.
    pub fn task(&self) -> Result<Option<Task>> {
        let found = self
            .db
            .query_row(
                "SELECT t.id, t.title, (SELECT count(*) FROM sessions s WHERE s.task_id = t.id)
                 FROM current_task c JOIN tasks t ON t.id = c.task_id",
                [],
                |r| {
                    Ok(Task {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        oranges: r.get(2)?,
                        steps: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut task) = found else {
            return Ok(None);
        };
        let mut query = self
            .db
            .prepare_cached("SELECT title, done FROM steps WHERE task_id = ?1 ORDER BY position")?;
        let steps = query.query_map([task.id], |r| {
            Ok(Step {
                title: r.get(0)?,
                done: r.get(1)?,
            })
        })?;
        task.steps = steps.collect::<rusqlite::Result<_>>()?;
        Ok(Some(task))
    }

    /// Affiche la tâche de cet intitulé : une tâche déjà connue est reprise, avec
    /// ses oranges ; sinon elle est créée. Un intitulé vide libère la place.
    pub fn start_task(&mut self, title: &str, now: i64) -> Result<()> {
        let Some(title) = task::clean(title) else {
            return self.leave_task();
        };
        let known: Option<i64> = self
            .db
            .query_row(
                "SELECT id FROM tasks WHERE title = ?1 ORDER BY used_at DESC LIMIT 1",
                [&title],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = known {
            return self.resume_task(id, now);
        }
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO tasks (title, created_at, used_at) VALUES (?1, ?2, ?2)",
            params![title, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT OR REPLACE INTO current_task (id, task_id) VALUES (1, ?1)",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Reprend une tâche, même terminée.
    pub fn resume_task(&mut self, id: i64, now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        let known = tx.execute(
            "UPDATE tasks SET done_at = NULL, used_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        if known == 1 {
            tx.execute(
                "INSERT OR REPLACE INTO current_task (id, task_id) VALUES (1, ?1)",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Change l'intitulé de la tâche affichée ; ses oranges et étapes restent.
    /// Vide : l'intitulé est gardé.
    pub fn rename_task(&mut self, title: &str) -> Result<()> {
        if let Some(title) = task::clean(title) {
            self.db.execute(
                "UPDATE tasks SET title = ?1 WHERE id = (SELECT task_id FROM current_task)",
                [title],
            )?;
        }
        Ok(())
    }

    /// Termine la tâche affichée et libère la place.
    pub fn finish_task(&mut self, now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE tasks SET done_at = ?1, used_at = ?1
             WHERE id = (SELECT task_id FROM current_task)",
            [now],
        )?;
        tx.execute("DELETE FROM current_task", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Libère la place sans terminer la tâche.
    pub fn leave_task(&mut self) -> Result<()> {
        self.db.execute("DELETE FROM current_task", [])?;
        Ok(())
    }

    /// Remplace les étapes de la tâche affichée ; au-delà de la limite, ignorées.
    pub fn set_steps(&mut self, steps: &[Step]) -> Result<()> {
        let Some(task) = self.task()? else {
            return Ok(());
        };
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM steps WHERE task_id = ?1", [task.id])?;
        let kept = steps
            .iter()
            .filter_map(|s| Some((task::clean(&s.title)?, s.done)))
            .take(MAX_STEPS);
        for (position, (title, done)) in kept.enumerate() {
            tx.execute(
                "INSERT INTO steps (task_id, position, title, done) VALUES (?1, ?2, ?3, ?4)",
                params![task.id, position as i64, title, done],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Les dernières tâches utilisées, sans celle qui est affichée.
    pub fn recent_tasks(&self) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare_cached(
            "SELECT id, title FROM tasks WHERE id NOT IN (SELECT task_id FROM current_task)
             ORDER BY used_at DESC, id DESC LIMIT ?1",
        )?;
        let tasks = query.query_map([RECENT as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(tasks.collect::<rusqlite::Result<_>>()?)
    }
}

/// Le fichier n'est pas une base SQLite, ou elle est abîmée.
fn is_unreadable(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

/// `harvest-illisible-<stamp>.sqlite`, sans écraser un fichier existant.
fn free_name(path: &Path, stamp: i64) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (0..)
        .map(|n| path.with_file_name(format!("{stem}-illisible-{}.sqlite", stamp + n)))
        .find(|candidate| !candidate.exists())
        .expect("un nom libre finit par se présenter")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer::Timer;

    fn session(id: i64, day: i64, minutes: i64) -> Session {
        Session {
            id,
            started: 1000,
            ended: 1000 + minutes * 60,
            offset: 3600,
            day,
            planned: 25 * 60_000,
            focused: minutes * 60_000,
        }
    }

    fn harvest(id: i64, day: i64, minutes: i64) -> Harvest {
        Harvest {
            session: session(id, day, minutes),
            task: None,
        }
    }

    fn count(store: &Store, day: i64) -> usize {
        store.oranges_on(day).unwrap().len()
    }

    fn idle() -> Saved {
        Timer::default().saved(0)
    }

    /// Un dossier temporaire, effacé à la fin du test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nlf-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        fn base(&self) -> PathBuf {
            self.0.join("harvest.sqlite")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_extended_session_stays_one_orange() {
        let mut store = Store::in_memory().unwrap();
        store.commit(&[harvest(1, 7, 25)], &idle()).unwrap();
        store.commit(&[harvest(1, 7, 30)], &idle()).unwrap();
        store.commit(&[harvest(2, 8, 25)], &idle()).unwrap();
        assert_eq!(count(&store, 7), 1);
        assert_eq!(count(&store, 8), 1);
        assert_eq!(store.last_id().unwrap(), 2);
    }

    #[test]
    fn state_round_trips() {
        let mut store = Store::in_memory().unwrap();
        assert_eq!(store.saved().unwrap(), None);
        let mut saved = Saved {
            cycle: 3,
            cycle_day: 20_800,
            next_id: 9,
            focus: Some(SavedFocus {
                planned: 1_500_000,
                target: 1_800_000,
                remaining: 60_000,
                started: 1000,
                ripe: 812,
                reopened: Some(Done {
                    id: 8,
                    started: 1000,
                    planned: 1_500_000,
                    focused: 1_500_000,
                    kind: BreakKind::Long,
                }),
            }),
        };
        store.commit(&[], &saved).unwrap();
        assert_eq!(store.saved().unwrap(), Some(saved));
        saved.focus = None;
        store.commit(&[], &saved).unwrap();
        assert_eq!(store.saved().unwrap(), Some(saved));
    }

    #[test]
    fn data_survives_reopening() {
        let folder = Folder::new("reopen");
        let (mut store, aside) = Store::open(&folder.base(), 0).unwrap();
        assert_eq!(aside, None);
        store.commit(&[harvest(1, 7, 25)], &idle()).unwrap();
        drop(store);
        let (store, _) = Store::open(&folder.base(), 0).unwrap();
        assert_eq!(count(&store, 7), 1);
    }

    #[test]
    fn an_orange_belongs_to_the_task_shown_at_the_end() {
        let mut store = Store::in_memory().unwrap();
        store.start_task("  Rédiger  la proposition ", 10).unwrap();
        let task = store.task().unwrap().unwrap();
        assert_eq!((&*task.title, task.oranges), ("Rédiger la proposition", 0));
        let mut one = harvest(1, 7, 25);
        one.task = Some(task.id);
        store.commit(&[one], &idle()).unwrap();
        assert_eq!(store.task().unwrap().unwrap().oranges, 1);
        // Prolongée après un changement de tâche : toujours une orange, à la dernière.
        store.start_task("Relire", 20).unwrap();
        one.task = Some(store.task().unwrap().unwrap().id);
        store.commit(&[one], &idle()).unwrap();
        assert_eq!(store.task().unwrap().unwrap().oranges, 1);
        store.start_task("Rédiger la proposition", 30).unwrap();
        let again = store.task().unwrap().unwrap();
        assert_eq!((again.id, again.oranges), (task.id, 0));
        assert_eq!(count(&store, 7), 1);
    }

    #[test]
    fn a_finished_task_can_be_resumed_with_its_steps() {
        let mut store = Store::in_memory().unwrap();
        let step = |title: &str, done| Step {
            title: title.to_owned(),
            done,
        };
        store.set_steps(&[step("sans tâche", false)]).unwrap();
        store.start_task("Déménager", 1).unwrap();
        let mut steps: Vec<Step> = (0..9)
            .map(|n| step(&format!("étape {n}"), n == 0))
            .collect();
        steps.insert(1, step("  ", false));
        store.set_steps(&steps).unwrap();
        store.rename_task("Déménager le bureau").unwrap();
        store.rename_task("   ").unwrap();
        store.finish_task(2).unwrap();
        assert_eq!(store.task().unwrap(), None);
        let recent = store.recent_tasks().unwrap();
        assert_eq!(recent.len(), 1);
        store.resume_task(recent[0].0, 3).unwrap();
        let task = store.task().unwrap().unwrap();
        assert_eq!(task.title, "Déménager le bureau");
        assert_eq!(task.steps.len(), MAX_STEPS);
        assert!(task.steps[0].done && !task.steps[1].done);
        assert!(store.recent_tasks().unwrap().is_empty());
        store.resume_task(999, 4).unwrap();
        assert_eq!(store.task().unwrap().unwrap().id, task.id);
        store.start_task("", 5).unwrap();
        assert_eq!(store.task().unwrap(), None);
    }

    #[test]
    fn recent_tasks_are_the_last_ten_used() {
        let mut store = Store::in_memory().unwrap();
        for n in 0..14 {
            store.start_task(&format!("tâche {n}"), n).unwrap();
        }
        let recent = store.recent_tasks().unwrap();
        assert_eq!(recent.len(), RECENT);
        assert_eq!(recent[0].1, "tâche 12");
        assert_eq!(recent[9].1, "tâche 3");
    }

    #[test]
    fn a_first_version_base_is_upgraded_with_a_copy_aside() {
        let folder = Folder::new("upgrade");
        fs::create_dir_all(&folder.0).unwrap();
        let old = Connection::open(folder.base()).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        old.execute_batch(
            "PRAGMA user_version = 1;
             INSERT INTO sessions VALUES (4, 1, 2, 0, 7, 1500000, 1500000);
             INSERT INTO state VALUES (1, 2, 7, 5, 1500000, 1500000, 60000, 9, NULL, NULL, NULL);",
        )
        .unwrap();
        drop(old);
        let (store, aside) = Store::open(&folder.base(), 0).unwrap();
        assert_eq!(aside, None);
        assert_eq!(store.oranges_on(7).unwrap(), [Size::Medium]);
        assert_eq!(store.task().unwrap(), None);
        let focus = store.saved().unwrap().unwrap().focus.unwrap();
        assert_eq!((focus.remaining, focus.ripe), (60_000, 0));
        let copy = Connection::open(folder.0.join("harvest-v1.sqlite")).unwrap();
        let sessions: i64 = copy
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1);
    }

    #[test]
    fn an_unreadable_file_is_set_aside_not_erased() {
        let folder = Folder::new("aside");
        fs::create_dir_all(&folder.0).unwrap();
        let garbage = vec![b'x'; 4096];
        fs::write(folder.base(), &garbage).unwrap();
        let (store, aside) = Store::open(&folder.base(), 123).unwrap();
        assert_eq!(store.last_id().unwrap(), 0);
        assert_eq!(fs::read(aside.unwrap()).unwrap(), garbage);
    }

    #[test]
    fn a_more_recent_base_is_left_alone() {
        let folder = Folder::new("recent");
        let (store, _) = Store::open(&folder.base(), 0).unwrap();
        store
            .db
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(store);
        let before = fs::read(folder.base()).unwrap();
        assert!(matches!(
            Store::open(&folder.base(), 0),
            Err(StoreError::TooRecent(_))
        ));
        assert_eq!(fs::read(folder.base()).unwrap(), before);
    }
}
