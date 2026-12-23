//! Historique des captures : une base SQLite (date, mode, dimensions, fichier) et
//! la copie de chaque image dans un dossier à NFF. Les fichiers que l'utilisateur
//! a enregistrés ailleurs ne sont jamais touchés.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

const SCHEMA: &str = "
CREATE TABLE captures (
    id         INTEGER PRIMARY KEY,
    created_at INTEGER NOT NULL,
    mode       TEXT    NOT NULL,
    width      INTEGER NOT NULL,
    height     INTEGER NOT NULL,
    points_w   REAL    NOT NULL,
    points_h   REAL    NOT NULL,
    file       TEXT    NOT NULL UNIQUE,
    saved      TEXT,
    pinned     INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX captures_recent ON captures(created_at DESC, id DESC);
";

/// Version 1 → 2 : captures épinglées.
const ADD_PINNED: &str = "ALTER TABLE captures ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;";

/// Durée de garde (réglage `historyRetention`) : un cran de la réglette, ou un nombre
/// de jours choisi librement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    /// Pas d'historique.
    Off,
    Days(u32),
    Unlimited,
}

impl Default for Retention {
    fn default() -> Self {
        Self::Days(30)
    }
}

impl Retention {
    /// Les crans de la réglette, du plus court au plus long.
    pub const NOTCHES: [Self; 9] = [
        Self::Off,
        Self::Days(1),
        Self::Days(3),
        Self::Days(5),
        Self::Days(7),
        Self::Days(15),
        Self::Days(30),
        Self::Days(365),
        Self::Unlimited,
    ];

    /// Plus longue durée acceptée (dix ans) ; au-delà, « Sans limite ».
    pub const MAX_DAYS: u32 = 3_650;

    /// Code stocké dans les réglages : `off`, `unlimited` ou le nombre de jours.
    pub fn code(self) -> String {
        match self {
            Self::Off => "off".to_owned(),
            Self::Days(days) => days.to_string(),
            Self::Unlimited => "unlimited".to_owned(),
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "off" => Self::Off,
            "unlimited" => Self::Unlimited,
            days => Self::parse_days(days).unwrap_or_default(),
        }
    }

    /// Un nombre de jours tapé (« 12 », « 12 jours »), de 1 à `MAX_DAYS`.
    pub fn parse_days(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        let number = text
            .strip_suffix("jours")
            .or_else(|| text.strip_suffix("jour"))
            .or_else(|| text.strip_suffix('j'))
            .unwrap_or(&text);
        let days = number.trim().parse().ok()?;
        (1..=Self::MAX_DAYS)
            .contains(&days)
            .then_some(Self::Days(days))
    }

    pub fn label(self) -> String {
        match self {
            Self::Off => "Aucun".to_owned(),
            Self::Days(1) => "1 jour".to_owned(),
            Self::Days(365) => "1 an".to_owned(),
            Self::Days(days) => format!("{days} jours"),
            Self::Unlimited => "Sans limite".to_owned(),
        }
    }

    /// Repère court, sous le cran de la réglette.
    pub fn short_label(self) -> String {
        match self {
            Self::Off => "0 j".to_owned(),
            Self::Days(days) if days != 365 => format!("{days} j"),
            Self::Unlimited => "∞".to_owned(),
            other => other.label(),
        }
    }

    /// Le cran choisi à cette position de la réglette.
    pub fn at(position: f64) -> Self {
        let last = Self::NOTCHES.len() - 1;
        Self::NOTCHES[(position.round().max(0.0) as usize).min(last)]
    }

    /// Position sur la réglette ; une durée libre tombe entre les deux crans voisins.
    pub fn position(self) -> f64 {
        if let Some(index) = Self::NOTCHES.iter().position(|r| *r == self) {
            return index as f64;
        }
        let Self::Days(days) = self else { return 0.0 };
        let shorter = Self::NOTCHES
            .iter()
            .filter(|r| matches!(r, Self::Days(d) if *d < days))
            .count();
        shorter as f64 + 0.5
    }

    /// Les captures plus anciennes que cet instant sont effacées (`None` : aucune).
    /// « Aucun » arrête l'ajout, sans effacer ce qui est déjà là.
    pub fn cutoff(self, now: i64) -> Option<i64> {
        match self {
            Self::Off | Self::Unlimited => None,
            Self::Days(days) => Some(now - i64::from(days) * 86_400),
        }
    }
}

/// Une capture gardée.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    /// Secondes Unix.
    pub created_at: i64,
    /// Identifiant du mode (`nff.capture-area`…).
    pub mode: String,
    /// Taille en pixels.
    pub width: u32,
    pub height: u32,
    /// Taille en points.
    pub points: (f64, f64),
    /// Nom du fichier dans le dossier de l'historique.
    pub file: String,
    /// Où l'utilisateur l'a enregistrée, le cas échéant.
    pub saved: Option<String>,
    /// Épinglée : jamais effacée par la durée de garde ni par « Vider ».
    pub pinned: bool,
}

impl Entry {
    /// Nom affiché (sans extension), aussi celui du projet d'annotation.
    pub fn name(&self) -> &str {
        self.file.strip_suffix(".png").unwrap_or(&self.file)
    }

    /// « 1280 × 720 px ».
    pub fn size_label(&self) -> String {
        format!("{} × {} px", self.width, self.height)
    }
}

/// Une capture à ajouter.
#[derive(Debug, Clone, Copy)]
pub struct NewEntry<'a> {
    pub created_at: i64,
    pub mode: &'a str,
    pub width: u32,
    pub height: u32,
    pub points: (f64, f64),
    pub file: &'a str,
}

pub struct Store {
    db: Connection,
    folder: PathBuf,
}

type Result<T> = std::result::Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Erreur à l'ouverture de la base : son code seul. Le message complet contient le
/// chemin du fichier, donc le nom du compte, et finirait dans le journal.
fn open_error(error: rusqlite::Error) -> String {
    error
        .sqlite_error()
        .map_or_else(|| "base illisible".to_owned(), text)
}

/// Réserve le dossier à son propriétaire : aucun autre compte du Mac n'y lit rien.
fn keep_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

impl Store {
    /// Ouvre (ou crée) l'historique dans `dir` : `history.sqlite` et `history/`.
    pub fn open(dir: &Path) -> Result<Self> {
        let folder = dir.join("history");
        std::fs::create_dir_all(&folder).map_err(text)?;
        keep_private(dir).map_err(text)?;
        let db = Connection::open(dir.join("history.sqlite")).map_err(open_error)?;
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(text)?;
        let change = match version {
            0 => SCHEMA,
            1 => ADD_PINNED,
            _ => "",
        };
        if !change.is_empty() {
            db.execute_batch(&format!("BEGIN; {change} PRAGMA user_version = 2; COMMIT;"))
                .map_err(text)?;
        }
        Ok(Self { db, folder })
    }

    /// Chemin de l'image d'une capture.
    pub fn path(&self, file: &str) -> PathBuf {
        self.folder.join(file)
    }

    /// Un nom libre dans le dossier : `nom.png`, sinon `nom (2).png`…
    pub fn free_name(&self, name: &str) -> String {
        if !self.path(name).exists() {
            return name.to_owned();
        }
        let stem = name.strip_suffix(".png").unwrap_or(name);
        (2..)
            .map(|n| format!("{stem} ({n}).png"))
            .find(|candidate| !self.path(candidate).exists())
            .unwrap_or_else(|| name.to_owned())
    }

    pub fn add(&self, entry: NewEntry<'_>) -> Result<i64> {
        self.db
            .execute(
                "INSERT INTO captures (created_at, mode, width, height, points_w, points_h, file)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    entry.created_at,
                    entry.mode,
                    entry.width,
                    entry.height,
                    entry.points.0,
                    entry.points.1,
                    entry.file
                ],
            )
            .map_err(text)?;
        Ok(self.db.last_insert_rowid())
    }

    /// La capture a été enregistrée par l'utilisateur à cet endroit.
    pub fn set_saved(&self, id: i64, path: &str) -> Result<()> {
        self.db
            .execute(
                "UPDATE captures SET saved = ?2 WHERE id = ?1",
                params![id, path],
            )
            .map_err(text)?;
        Ok(())
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.db
            .execute(
                "UPDATE captures SET pinned = ?2 WHERE id = ?1",
                params![id, pinned],
            )
            .map_err(text)?;
        Ok(())
    }

    /// Les captures : épinglées d'abord, puis de la plus récente à la plus ancienne.
    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut query = self
            .db
            .prepare(
                "SELECT id, created_at, mode, width, height, points_w, points_h, file, saved, pinned
                 FROM captures ORDER BY pinned DESC, created_at DESC, id DESC",
            )
            .map_err(text)?;
        let rows = query.query_map([], read).map_err(text)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(text)
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        self.db
            .query_row(
                "SELECT id, created_at, mode, width, height, points_w, points_h, file, saved, pinned
                 FROM captures WHERE id = ?1",
                [id],
                read,
            )
            .optional()
            .map_err(text)
    }

    /// Retire une capture de la base ; l'appelant s'occupe de son fichier.
    pub fn remove(&self, id: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM captures WHERE id = ?1", [id])
            .map_err(text)?;
        Ok(())
    }

    /// Efface les captures plus anciennes que `cutoff` (sauf épinglées), et leur copie à NFF (jamais
    /// le fichier enregistré par l'utilisateur). Rend le nombre effacé.
    pub fn purge_before(&self, cutoff: i64) -> Result<usize> {
        let old = self.purgeable(cutoff)?;
        for entry in &old {
            let _ = std::fs::remove_file(self.path(&entry.file));
            self.remove(entry.id)?;
        }
        Ok(old.len())
    }

    /// Les captures que `purge_before(cutoff)` effacerait.
    pub fn purgeable(&self, cutoff: i64) -> Result<Vec<Entry>> {
        Ok(self
            .list()?
            .into_iter()
            .filter(|e| !e.pinned && e.created_at < cutoff)
            .collect())
    }

    pub fn count(&self) -> Result<usize> {
        self.db
            .query_row("SELECT count(*) FROM captures", [], |row| {
                row.get::<_, i64>(0)
            })
            .map(|n| n as usize)
            .map_err(text)
    }
}

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        created_at: row.get(1)?,
        mode: row.get(2)?,
        width: row.get(3)?,
        height: row.get(4)?,
        points: (row.get(5)?, row.get(6)?),
        file: row.get(7)?,
        saved: row.get(8)?,
        pinned: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("nff-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (Store::open(&dir).unwrap(), dir)
    }

    fn add(store: &Store, at: i64, file: &str) -> i64 {
        std::fs::write(store.path(file), b"png").unwrap();
        store
            .add(NewEntry {
                created_at: at,
                mode: "nff.capture-area",
                width: 1280,
                height: 720,
                points: (640.0, 360.0),
                file,
            })
            .unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn the_history_is_private_and_errors_hide_its_path() {
        use std::os::unix::fs::PermissionsExt;
        let (_store, dir) = store("private");
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let broken = dir.join("compte-secret");
        std::fs::create_dir_all(broken.join("history.sqlite")).unwrap();
        let error = Store::open(&broken).err().unwrap();
        assert!(!error.contains("compte-secret"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn captures_are_listed_newest_first_and_survive_reopening() {
        let (store, dir) = store("list");
        add(&store, 10, "a.png");
        let b = add(&store, 20, "b.png");
        store.set_saved(b, "/dossier/b.png").unwrap();
        drop(store);
        let store = Store::open(&dir).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list[0].name(), "b");
        assert_eq!(list[0].saved.as_deref(), Some("/dossier/b.png"));
        assert_eq!(list[1].size_label(), "1280 × 720 px");
        assert_eq!(store.get(b).unwrap().unwrap().points, (640.0, 360.0));
        store.remove(b).unwrap();
        assert_eq!(store.count().unwrap(), 1);
        assert!(store.get(b).unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn purge_removes_old_copies_only() {
        let (store, dir) = store("purge");
        let saved = dir.join("enregistree.png");
        std::fs::write(&saved, b"png").unwrap();
        let old = add(&store, 10, "vieille.png");
        store.set_saved(old, &saved.to_string_lossy()).unwrap();
        add(&store, 100, "recente.png");
        assert_eq!(store.purge_before(50).unwrap(), 1);
        assert!(!store.path("vieille.png").exists());
        assert!(store.path("recente.png").exists());
        assert!(saved.exists(), "le fichier de l'utilisateur reste");
        assert_eq!(store.purge_before(50).unwrap(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pinned_captures_stay_first_and_are_never_purged() {
        let (store, dir) = store("pinned");
        let old = add(&store, 10, "vieille.png");
        add(&store, 20, "autre.png");
        add(&store, 100, "recente.png");
        store.set_pinned(old, true).unwrap();
        assert_eq!(store.list().unwrap()[0].name(), "vieille");
        assert_eq!(store.purgeable(50).unwrap().len(), 1);
        assert_eq!(store.purge_before(50).unwrap(), 1, "« autre » seulement");
        assert!(store.path("vieille.png").exists());
        store.set_pinned(old, false).unwrap();
        assert_eq!(store.list().unwrap()[0].name(), "recente");
        assert_eq!(store.purge_before(50).unwrap(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_version_1_base_is_upgraded_without_loss() {
        let (store, dir) = store("upgrade");
        add(&store, 10, "a.png");
        drop(store);
        let db = Connection::open(dir.join("history.sqlite")).unwrap();
        db.execute_batch("ALTER TABLE captures DROP COLUMN pinned; PRAGMA user_version = 1;")
            .unwrap();
        drop(db);
        let store = Store::open(&dir).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert!(!list[0].pinned);
        store.set_pinned(list[0].id, true).unwrap();
        drop(store);
        assert!(Store::open(&dir).unwrap().list().unwrap()[0].pinned);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_never_collide() {
        let (store, dir) = store("names");
        assert_eq!(store.free_name("x.png"), "x.png");
        add(&store, 1, "x.png");
        add(&store, 2, "x (2).png");
        assert_eq!(store.free_name("x.png"), "x (3).png");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retention_cutoffs() {
        let now = 100 * 86_400;
        assert_eq!(Retention::Days(1).cutoff(now), Some(99 * 86_400));
        assert_eq!(Retention::Days(30).cutoff(now), Some(70 * 86_400));
        assert_eq!(Retention::Unlimited.cutoff(now), None);
        assert_eq!(Retention::Off.cutoff(now), None);
    }

    #[test]
    fn retention_codes_and_notches() {
        for r in Retention::NOTCHES {
            assert_eq!(Retention::from_code(&r.code()), r);
            assert_eq!(Retention::at(r.position()), r);
        }
        // Les réglages d'avant la réglette restent lus.
        assert_eq!(Retention::from_code("7"), Retention::Days(7));
        assert_eq!(Retention::from_code("30"), Retention::Days(30));
        // Valeur illisible : la durée par défaut, jamais plus courte.
        for bad in ["?", "", "0", "-3", "99999"] {
            assert_eq!(Retention::from_code(bad), Retention::Days(30));
        }
        assert_eq!(Retention::at(-1.0), Retention::Off);
        assert_eq!(Retention::at(99.0), Retention::Unlimited);
    }

    #[test]
    fn a_free_duration_sits_between_two_notches() {
        assert_eq!(
            Retention::parse_days(" 12 jours "),
            Some(Retention::Days(12))
        );
        assert_eq!(Retention::parse_days("1 jour"), Some(Retention::Days(1)));
        assert_eq!(Retention::parse_days("2j"), Some(Retention::Days(2)));
        for bad in ["", "jours", "0", "1,5", "3651", "deux"] {
            assert_eq!(Retention::parse_days(bad), None, "{bad}");
        }
        // Entre 7 jours (cran 4) et 15 jours (cran 5).
        assert_eq!(Retention::Days(12).position(), 4.5);
        // Entre 1 an (cran 7) et Sans limite (cran 8).
        assert_eq!(Retention::Days(700).position(), 7.5);
    }
}
