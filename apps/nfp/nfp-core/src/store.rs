//! Base locale de l'historique : SQLite (`nfp.sqlite`) + index FTS5 + dossier `blobs/`.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::capture::{Capture, Format, Kind, Timestamp};

/// Au-delà de cette taille, un format est rangé dans `blobs/` plutôt qu'en base.
pub const BLOB_THRESHOLD: usize = 256 * 1024;

const SCHEMA_VERSION: i64 = 4;

const SCHEMA: &str = r#"
CREATE TABLE items (
    id               INTEGER PRIMARY KEY,
    kind             TEXT    NOT NULL,
    fingerprint      TEXT    NOT NULL UNIQUE,
    preview          TEXT    NOT NULL,
    search_text      TEXT    NOT NULL,
    source_bundle_id TEXT,
    source_name      TEXT,
    byte_size        INTEGER NOT NULL,
    created_at       INTEGER NOT NULL,
    last_copied_at   INTEGER NOT NULL,
    copy_count       INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX items_recent ON items(last_copied_at DESC, id DESC);

CREATE TABLE item_formats (
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    item_index INTEGER NOT NULL,
    uti        TEXT    NOT NULL,
    data       BLOB,
    blob       TEXT,
    byte_size  INTEGER NOT NULL,
    PRIMARY KEY (item_id, item_index, uti)
);

CREATE TABLE pinboards (
    id       INTEGER PRIMARY KEY,
    name     TEXT    NOT NULL,
    color    TEXT,
    position INTEGER NOT NULL
);

CREATE TABLE pinboard_items (
    pinboard_id INTEGER NOT NULL REFERENCES pinboards(id) ON DELETE CASCADE,
    item_id     INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    PRIMARY KEY (pinboard_id, item_id)
);

CREATE VIRTUAL TABLE items_fts USING fts5(
    search_text, source_name,
    content = 'items', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER items_ai AFTER INSERT ON items BEGIN
    INSERT INTO items_fts(rowid, search_text, source_name)
    VALUES (new.id, new.search_text, coalesce(new.source_name, ''));
END;
CREATE TRIGGER items_ad AFTER DELETE ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, search_text, source_name)
    VALUES ('delete', old.id, old.search_text, coalesce(old.source_name, ''));
END;
CREATE TRIGGER items_au AFTER UPDATE OF search_text, source_name ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, search_text, source_name)
    VALUES ('delete', old.id, old.search_text, coalesce(old.source_name, ''));
    INSERT INTO items_fts(rowid, search_text, source_name)
    VALUES (new.id, new.search_text, coalesce(new.source_name, ''));
END;
"#;

/// v3 : nom donné à une carte (`title`), cherché comme le reste. La table de
/// recherche est recréée avec cette colonne, puis reconstruite.
const MIGRATION_V3: &str = r#"
BEGIN;
ALTER TABLE items ADD COLUMN title TEXT;
DROP TRIGGER IF EXISTS items_ai;
DROP TRIGGER IF EXISTS items_ad;
DROP TRIGGER IF EXISTS items_au;
DROP TABLE IF EXISTS items_fts;
CREATE VIRTUAL TABLE items_fts USING fts5(
    search_text, source_name, title,
    content = 'items', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER items_ai AFTER INSERT ON items BEGIN
    INSERT INTO items_fts(rowid, search_text, source_name, title)
    VALUES (new.id, new.search_text, coalesce(new.source_name, ''), coalesce(new.title, ''));
END;
CREATE TRIGGER items_ad AFTER DELETE ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, search_text, source_name, title)
    VALUES ('delete', old.id, old.search_text, coalesce(old.source_name, ''), coalesce(old.title, ''));
END;
CREATE TRIGGER items_au AFTER UPDATE OF search_text, source_name, title ON items BEGIN
    INSERT INTO items_fts(items_fts, rowid, search_text, source_name, title)
    VALUES ('delete', old.id, old.search_text, coalesce(old.source_name, ''), coalesce(old.title, ''));
    INSERT INTO items_fts(rowid, search_text, source_name, title)
    VALUES (new.id, new.search_text, coalesce(new.source_name, ''), coalesce(new.title, ''));
END;
INSERT INTO items_fts(items_fts) VALUES ('rebuild');
COMMIT;
"#;

/// v4 : aperçu des pages web (option « Aperçu des liens »), effacé avec l'élément.
const MIGRATION_V4: &str = r#"
CREATE TABLE IF NOT EXISTS link_previews (
    item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
    title   TEXT,
    image   BLOB,
    is_icon INTEGER NOT NULL DEFAULT 0
);
"#;

#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
}

/// Ce texte va dans le journal : le code de l'erreur, jamais le message complet, qui
/// peut contenir le chemin de la base, donc le nom du compte.
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sql(e) => match e.sqlite_error() {
                Some(code) => write!(f, "base SQLite : {code}"),
                None => write!(f, "base SQLite : donnée inattendue"),
            },
            Self::Io(e) => write!(f, "fichier : {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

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

/// Résultat d'un enregistrement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    /// Nouvel élément.
    New(i64),
    /// Doublon : l'élément existant remonte en tête.
    Bumped(i64),
}

impl Inserted {
    pub fn id(self) -> i64 {
        match self {
            Self::New(id) | Self::Bumped(id) => id,
        }
    }
}

/// Critères de recherche du panneau.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Saisie libre ; vide = pas de filtre de texte.
    pub text: String,
    /// Filtre de type ; `Text` inclut le texte riche.
    pub kind: Option<Kind>,
    pub source_bundle_id: Option<String>,
    /// Seulement les éléments de ce tableau, dans l'ordre de leurs épingles.
    pub pinboard: Option<i64>,
}

/// Un tableau : une collection nommée et colorée, jamais purgée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinboard {
    pub id: i64,
    pub name: String,
    /// `#RRGGBB`.
    pub color: String,
}

/// Couleurs proposées pour les tableaux (couleurs système d'Apple).
pub const PINBOARD_COLORS: [(&str, &str); 10] = [
    ("Rouge", "#FF3B30"),
    ("Orange", "#FF9500"),
    ("Jaune", "#FFCC00"),
    ("Vert", "#34C759"),
    ("Menthe", "#00C7BE"),
    ("Bleu", "#007AFF"),
    ("Indigo", "#5856D6"),
    ("Violet", "#AF52DE"),
    ("Rose", "#FF2D55"),
    ("Graphite", "#8E8E93"),
];

fn clean_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        "Sans titre".to_owned()
    } else {
        name.to_owned()
    }
}

/// Ce qu'il faut pour afficher un élément dans une liste ou une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSummary {
    pub id: i64,
    pub kind: Kind,
    pub preview: String,
    pub source_bundle_id: Option<String>,
    pub source_name: Option<String>,
    pub byte_size: i64,
    pub last_copied_at: Timestamp,
    pub copy_count: i64,
    /// Nom donné par l'utilisateur (« Renommer… »), affiché à la place de l'app.
    pub title: Option<String>,
}

/// Aperçu d'une page web, gardé avec le lien copié.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkPreview {
    pub title: Option<String>,
    /// PNG réduit : l'image de la page, ou à défaut l'icône du site.
    pub image: Option<Vec<u8>>,
    pub is_icon: bool,
}

pub struct Store {
    conn: Connection,
    blobs: PathBuf,
}

impl Store {
    /// Ouvre (ou crée) la base dans `dir` : `dir/nfp.sqlite` et `dir/blobs/`.
    pub fn open(dir: &Path) -> Result<Self> {
        let blobs = dir.join("blobs");
        fs::create_dir_all(&blobs)?;
        keep_private(dir)?;
        let conn = Connection::open(dir.join("nfp.sqlite"))?;
        Self::init(conn, blobs)
    }

    fn init(conn: Connection, blobs: PathBuf) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(SCHEMA)?;
        }
        if version < 2 {
            // v2 : miniature précalculée pour les cartes du panneau.
            conn.execute_batch("ALTER TABLE items ADD COLUMN thumbnail BLOB;")?;
        }
        if version < 3 {
            conn.execute_batch(MIGRATION_V3)?;
        }
        if version < 4 {
            conn.execute_batch(MIGRATION_V4)?;
        }
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self { conn, blobs })
    }

    /// Un élément recopié depuis NFP remonte en tête, comme une nouvelle copie.
    pub fn touch(&self, item_id: i64, now: Timestamp) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET last_copied_at = ?2, copy_count = copy_count + 1 WHERE id = ?1",
            params![item_id, now],
        )?;
        Ok(())
    }

    /// Enregistre la miniature d'un élément (PNG).
    pub fn set_thumbnail(&self, item_id: i64, png: &[u8]) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET thumbnail = ?2 WHERE id = ?1",
            params![item_id, png],
        )?;
        Ok(())
    }

    /// La miniature d'un élément, si elle a été calculée.
    pub fn thumbnail(&self, item_id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT thumbnail FROM items WHERE id = ?1",
                [item_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Garde l'aperçu du lien `url`. Rend faux si l'élément n'existe plus : son
    /// identifiant a pu être repris par une autre copie pendant le chargement.
    pub fn set_link_preview(&self, item_id: i64, url: &str, p: &LinkPreview) -> Result<bool> {
        let rows = self.conn.execute(
            "INSERT OR REPLACE INTO link_previews (item_id, title, image, is_icon)
             SELECT id, ?3, ?4, ?5 FROM items WHERE id = ?1 AND preview = ?2",
            params![item_id, url, p.title, p.image, p.is_icon],
        )?;
        Ok(rows > 0)
    }

    /// L'aperçu d'un lien, s'il a déjà été chargé.
    pub fn link_preview(&self, item_id: i64) -> Result<Option<LinkPreview>> {
        Ok(self
            .conn
            .query_row(
                "SELECT title, image, is_icon FROM link_previews WHERE item_id = ?1",
                [item_id],
                |r| {
                    Ok(LinkPreview {
                        title: r.get(0)?,
                        image: r.get(1)?,
                        is_icon: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Option décochée : oublie tous les aperçus.
    pub fn clear_link_previews(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM link_previews", [])?)
    }

    /// Recherche avec filtres (texte, type, app d'origine), les plus récents d'abord.
    pub fn find(&self, query: &Query, limit: usize) -> Result<Vec<ItemSummary>> {
        self.find_page(query, 0, limit)
    }

    /// Comme [`Store::find`], à partir du rang `offset` (chargement progressif).
    pub fn find_page(
        &self,
        query: &Query,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<ItemSummary>> {
        let kind = query.kind.map(Kind::code);
        let app = query.source_bundle_id.as_deref();
        let fts = fts_query(&query.text);
        // Dans un tableau, l'ordre est celui des épingles (la plus récente d'abord).
        self.summaries(
            "SELECT i.id, i.kind, i.preview, i.source_bundle_id, i.source_name, i.byte_size,
                    i.last_copied_at, i.copy_count, i.title
             FROM items i
             LEFT JOIN pinboard_items p ON p.item_id = i.id AND p.pinboard_id = ?4
             WHERE (?4 IS NULL OR p.pinboard_id IS NOT NULL)
               AND (?1 IS NULL OR i.id IN (SELECT rowid FROM items_fts WHERE items_fts MATCH ?1))
               AND (?2 IS NULL OR i.kind = ?2 OR (?2 = 'text' AND i.kind = 'rich'))
               AND (?3 IS NULL OR i.source_bundle_id = ?3)
             ORDER BY CASE WHEN ?4 IS NULL THEN 0 ELSE p.position END DESC,
                      i.last_copied_at DESC, i.id DESC
             LIMIT ?5 OFFSET ?6",
            params![fts, kind, app, query.pinboard, limit as i64, offset as i64],
        )
    }

    // --- Tableaux (pinboards) -----------------------------------------------------

    /// Les tableaux, dans l'ordre de création.
    pub fn pinboards(&self) -> Result<Vec<Pinboard>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT id, name, color FROM pinboards ORDER BY position, id")?;
        let rows = statement.query_map([], |r| {
            Ok(Pinboard {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Crée un tableau ; un nom vide devient « Sans titre ».
    pub fn create_pinboard(&self, name: &str, color: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO pinboards (name, color, position)
             VALUES (?1, ?2, (SELECT coalesce(max(position), -1) + 1 FROM pinboards))",
            params![clean_name(name), color],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_pinboard(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE pinboards SET name = ?2 WHERE id = ?1",
            params![id, clean_name(name)],
        )?;
        Ok(())
    }

    pub fn recolor_pinboard(&self, id: i64, color: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE pinboards SET color = ?2 WHERE id = ?1",
            params![id, color],
        )?;
        Ok(())
    }

    /// Supprime un tableau ; ses éléments restent dans l'historique.
    pub fn delete_pinboard(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM pinboards WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Épingle un élément dans un tableau, en tête. Rend faux s'il y était déjà.
    pub fn pin(&self, item_id: i64, pinboard_id: i64) -> Result<bool> {
        let added = self.conn.execute(
            "INSERT OR IGNORE INTO pinboard_items (pinboard_id, item_id, position)
             VALUES (?1, ?2, (SELECT coalesce(max(position), -1) + 1 FROM pinboard_items WHERE pinboard_id = ?1))",
            params![pinboard_id, item_id],
        )?;
        Ok(added == 1)
    }

    pub fn unpin(&self, item_id: i64, pinboard_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM pinboard_items WHERE pinboard_id = ?1 AND item_id = ?2",
            params![pinboard_id, item_id],
        )?;
        Ok(())
    }

    /// Les tableaux où figure un élément.
    pub fn pinboards_of(&self, item_id: i64) -> Result<Vec<i64>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT pinboard_id FROM pinboard_items WHERE item_id = ?1")?;
        let rows = statement.query_map([item_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Supprime un élément de l'historique (et de ses tableaux), fichiers compris.
    pub fn delete_item(&self, item_id: i64) -> Result<()> {
        self.delete_where("id = ?1", item_id).map(|_| ())
    }

    /// Oublie une copie que son coffre vient d'effacer, sauf si l'utilisateur l'a
    /// nommée ou épinglée. Rend vrai si elle a été supprimée.
    pub fn forget_unkept(&self, item_id: i64) -> Result<bool> {
        self.delete_where(
            "id = ?1 AND title IS NULL AND id NOT IN (SELECT item_id FROM pinboard_items)",
            item_id,
        )
        .map(|deleted| deleted > 0)
    }

    /// Purge de la rétention : supprime les éléments copiés pour la dernière fois
    /// avant `cutoff`, sauf ceux épinglés dans un tableau. Rend le nombre supprimé.
    pub fn purge_before(&self, cutoff: Timestamp) -> Result<usize> {
        self.delete_where(
            "last_copied_at < ?1 AND id NOT IN (SELECT item_id FROM pinboard_items)",
            cutoff,
        )
    }

    /// « Vider l'historique » : tout sauf les éléments épinglés, fichiers compris.
    pub fn clear_unpinned(&self) -> Result<usize> {
        // `?1` toujours vrai : `delete_where` attend un paramètre.
        self.delete_where(
            "?1 = ?1 AND id NOT IN (SELECT item_id FROM pinboard_items)",
            0,
        )
    }

    /// Éléments que `purge_before(cutoff)` supprimerait (pour demander confirmation).
    pub fn count_purgeable(&self, cutoff: Timestamp) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM items WHERE last_copied_at < ?1
             AND id NOT IN (SELECT item_id FROM pinboard_items)",
            [cutoff],
            |r| r.get(0),
        )?)
    }

    /// Nombre d'éléments de chaque tableau : (identifiant du tableau, nombre).
    pub fn pinboard_sizes(&self) -> Result<Vec<(i64, i64)>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT pinboard_id, count(*) FROM pinboard_items GROUP BY pinboard_id",
        )?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Nombre d'éléments épinglés dans au moins un tableau.
    pub fn pinned_count(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT count(DISTINCT item_id) FROM pinboard_items",
            [],
            |r| r.get(0),
        )?)
    }

    /// Supprime les éléments qui vérifient `condition` (un paramètre `?1`),
    /// avec leurs fichiers de `blobs/`.
    fn delete_where(&self, condition: &str, param: i64) -> Result<usize> {
        let blobs: Vec<String> = {
            let mut statement = self.conn.prepare(&format!(
                "SELECT blob FROM item_formats WHERE blob IS NOT NULL
                 AND item_id IN (SELECT id FROM items WHERE {condition})"
            ))?;
            let rows = statement.query_map([param], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let deleted = self
            .conn
            .execute(&format!("DELETE FROM items WHERE {condition}"), [param])?;
        for blob in blobs {
            let _ = fs::remove_file(self.blobs.join(blob));
        }
        Ok(deleted)
    }

    /// Les apps d'où viennent les éléments, la plus récemment utilisée d'abord.
    pub fn source_apps(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT source_bundle_id, max(source_name) FROM items
             WHERE source_bundle_id IS NOT NULL
             GROUP BY source_bundle_id ORDER BY max(last_copied_at) DESC",
        )?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Enregistre une copie, ou remonte l'élément identique déjà connu.
    pub fn insert(&mut self, capture: &Capture, now: Timestamp) -> Result<Inserted> {
        let fingerprint = capture.fingerprint();
        let tx = self.conn.transaction()?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM items WHERE fingerprint = ?1",
                [&fingerprint],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            tx.execute(
                "UPDATE items SET last_copied_at = ?2, copy_count = copy_count + 1 WHERE id = ?1",
                params![id, now],
            )?;
            tx.commit()?;
            return Ok(Inserted::Bumped(id));
        }

        let source = capture.source.as_ref();
        tx.execute(
            "INSERT INTO items (kind, fingerprint, preview, search_text, source_bundle_id,
                                source_name, byte_size, created_at, last_copied_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                capture.kind().code(),
                fingerprint,
                capture.preview(),
                capture.search_text(),
                source.map(|s| &s.bundle_id),
                source.map(|s| &s.name),
                capture.byte_size() as i64,
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        for format in &capture.formats {
            let (data, blob) = if format.data.len() > BLOB_THRESHOLD {
                let name = blob_name(&fingerprint, format);
                fs::write(self.blobs.join(&name), &format.data)?;
                (None, Some(name))
            } else {
                (Some(&format.data), None)
            };
            tx.execute(
                "INSERT OR REPLACE INTO item_formats (item_id, item_index, uti, data, blob, byte_size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, format.item_index, format.uti, data, blob, format.data.len() as i64],
            )?;
        }
        tx.commit()?;
        Ok(Inserted::New(id))
    }

    /// Type d'un élément ; `None` s'il n'existe plus.
    pub fn item_kind(&self, item_id: i64) -> Result<Option<Kind>> {
        let code: Option<String> = self
            .conn
            .query_row("SELECT kind FROM items WHERE id = ?1", [item_id], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(code.and_then(|c| Kind::from_code(&c)))
    }

    /// Nombre d'éléments dans l'historique.
    pub fn count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM items", [], |r| r.get(0))?)
    }

    /// Les éléments les plus récents d'abord.
    pub fn recent(&self, limit: usize) -> Result<Vec<ItemSummary>> {
        self.summaries(
            "SELECT id, kind, preview, source_bundle_id, source_name, byte_size, last_copied_at, copy_count, title
             FROM items ORDER BY last_copied_at DESC, id DESC LIMIT ?1",
            params![limit as i64],
        )
    }

    /// Recherche plein texte (préfixes, sans accents ni casse), les plus récents d'abord.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<ItemSummary>> {
        let Some(fts) = fts_query(query) else {
            return self.recent(limit);
        };
        self.summaries(
            "SELECT i.id, i.kind, i.preview, i.source_bundle_id, i.source_name, i.byte_size,
                    i.last_copied_at, i.copy_count, i.title
             FROM items_fts f JOIN items i ON i.id = f.rowid
             WHERE items_fts MATCH ?1
             ORDER BY i.last_copied_at DESC, i.id DESC LIMIT ?2",
            params![fts, limit as i64],
        )
    }

    fn summaries(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<ItemSummary>> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let rows = statement.query_map(params, |r| {
            let kind: String = r.get(1)?;
            Ok(ItemSummary {
                id: r.get(0)?,
                kind: Kind::from_code(&kind).unwrap_or(Kind::Text),
                preview: r.get(2)?,
                source_bundle_id: r.get(3)?,
                source_name: r.get(4)?,
                byte_size: r.get(5)?,
                last_copied_at: r.get(6)?,
                copy_count: r.get(7)?,
                title: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Donne un nom à un élément (`None`, ou un nom vide : il retrouve celui de son app).
    pub fn set_title(&self, item_id: i64, title: Option<&str>) -> Result<()> {
        let title = title.map(str::trim).filter(|t| !t.is_empty());
        self.conn.execute(
            "UPDATE items SET title = ?2 WHERE id = ?1",
            params![item_id, title],
        )?;
        Ok(())
    }

    /// Le nom donné à un élément, s'il en a un.
    pub fn title(&self, item_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT title FROM items WHERE id = ?1", [item_id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten())
    }

    /// Tous les formats d'un élément, pour le recoller à l'identique.
    pub fn formats(&self, item_id: i64) -> Result<Vec<Format>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT item_index, uti, data, blob FROM item_formats WHERE item_id = ?1
             ORDER BY item_index, rowid",
        )?;
        let rows = statement.query_map([item_id], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut formats = Vec::new();
        for row in rows {
            let (item_index, uti, data, blob) = row?;
            let data = match (data, blob) {
                (Some(data), _) => data,
                (None, Some(blob)) => fs::read(self.blobs.join(blob))?,
                (None, None) => Vec::new(),
            };
            formats.push(Format {
                item_index,
                uti,
                data,
            });
        }
        Ok(formats)
    }
}

/// Nom de fichier d'un blob : empreinte, rang, type (caractères sûrs uniquement).
fn blob_name(fingerprint: &str, format: &Format) -> String {
    let uti: String = format
        .uti
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{fingerprint}-{}-{uti}.bin", format.item_index)
}

/// Transforme une saisie libre en requête FTS5 sûre : chaque mot devient un préfixe.
/// « rap fin » → `"rap"* "fin"*`. `None` si la saisie est vide.
pub fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::{format, text};
    use crate::capture::{SourceApp, uti};

    /// Base temporaire dans le dossier système, supprimée à la fin du test.
    struct TempStore {
        store: Store,
        dir: PathBuf,
    }

    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_history_is_private_and_errors_hide_its_path() {
        use std::os::unix::fs::PermissionsExt;
        let t = temp_store("private");
        let mode = fs::metadata(&t.dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // Un dossier à la place de la base : SQLite refuse, sans dire où.
        let dir = t.dir.join("compte-secret");
        fs::create_dir_all(dir.join("nfp.sqlite")).unwrap();
        let error = Store::open(&dir).err().unwrap().to_string();
        assert!(error.starts_with("base SQLite"), "{error}");
        assert!(!error.contains("compte-secret"), "{error}");
    }

    #[test]
    fn a_cleared_copy_is_forgotten_unless_named_or_pinned() {
        let mut t = temp_store("forget");
        let mut ids = Vec::new();
        for content in ["secret", "nommé", "épinglé"] {
            match t.store.insert(&text(content), 1).unwrap() {
                Inserted::New(id) | Inserted::Bumped(id) => ids.push(id),
            }
        }
        t.store.set_title(ids[1], Some("À garder")).unwrap();
        let board = t.store.create_pinboard("Tableau", "#F97316").unwrap();
        t.store.pin(ids[2], board).unwrap();
        assert!(t.store.forget_unkept(ids[0]).unwrap());
        assert!(!t.store.forget_unkept(ids[1]).unwrap());
        assert!(!t.store.forget_unkept(ids[2]).unwrap());
        assert_eq!(t.store.count().unwrap(), 2);
        assert!(t.store.search("secret", 10).unwrap().is_empty());
    }

    fn temp_store(name: &str) -> TempStore {
        let dir = std::env::temp_dir().join(format!("nfp-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        TempStore {
            store: Store::open(&dir).unwrap(),
            dir,
        }
    }

    #[test]
    fn purge_spares_recent_and_pinned_items_and_removes_blobs() {
        let mut t = temp_store("purge");
        let old = t.store.insert(&text("ancien"), 100).unwrap().id();
        let pinned = t.store.insert(&text("épinglé"), 100).unwrap().id();
        let big = Capture {
            formats: vec![format(uti::PNG, &vec![1u8; BLOB_THRESHOLD + 1])],
            source: None,
        };
        t.store.insert(&big, 100).unwrap();
        let recent = t.store.insert(&text("récent"), 900).unwrap().id();
        let board = t.store.create_pinboard("Gardés", "#FF9500").unwrap();
        t.store.pin(pinned, board).unwrap();
        assert_eq!(t.store.count_purgeable(500).unwrap(), 2);
        assert_eq!(t.store.pinboard_sizes().unwrap(), [(board, 1)]);
        assert_eq!(t.store.purge_before(500).unwrap(), 2);
        let left: Vec<i64> = t.store.recent(10).unwrap().iter().map(|i| i.id).collect();
        assert_eq!(left, [recent, pinned]);
        assert!(!left.contains(&old));
        assert_eq!(fs::read_dir(t.dir.join("blobs")).unwrap().count(), 0);
        assert_eq!(t.store.search("ancien", 10).unwrap().len(), 0);
    }

    #[test]
    fn clearing_keeps_pinned_items_only() {
        let mut t = temp_store("clear");
        t.store.insert(&text("a"), 1).unwrap();
        let kept = t.store.insert(&text("b"), 2).unwrap().id();
        let board = t.store.create_pinboard("B", "#FF9500").unwrap();
        t.store.pin(kept, board).unwrap();
        assert_eq!(t.store.pinned_count().unwrap(), 1);
        assert_eq!(t.store.clear_unpinned().unwrap(), 1);
        assert_eq!(t.store.count().unwrap(), 1);
        assert_eq!(t.store.recent(1).unwrap()[0].id, kept);
        assert_eq!(t.store.item_kind(kept).unwrap(), Some(Kind::Text));
        assert_eq!(t.store.item_kind(-1).unwrap(), None);
    }

    #[test]
    fn insert_then_duplicate_bumps_to_top() {
        let mut t = temp_store("dup");
        let a = t.store.insert(&text("alpha"), 100).unwrap();
        t.store.insert(&text("beta"), 200).unwrap();
        assert!(matches!(a, Inserted::New(_)));
        let again = t.store.insert(&text("alpha"), 300).unwrap();
        assert_eq!(again, Inserted::Bumped(a.id()));
        assert_eq!(t.store.count().unwrap(), 2);
        let recent = t.store.recent(10).unwrap();
        assert_eq!(recent[0].preview, "alpha");
        assert_eq!(recent[0].copy_count, 2);
        assert_eq!(recent[1].preview, "beta");
    }

    #[test]
    fn large_formats_go_to_blobs_and_come_back() {
        let mut t = temp_store("blob");
        let big = vec![7u8; BLOB_THRESHOLD + 1];
        let image = Capture {
            formats: vec![format(uti::PNG, &big)],
            source: None,
        };
        let id = t.store.insert(&image, 1).unwrap().id();
        let blobs: Vec<_> = fs::read_dir(t.dir.join("blobs")).unwrap().collect();
        assert_eq!(blobs.len(), 1);
        let formats = t.store.formats(id).unwrap();
        assert_eq!(formats[0].data, big);
        assert_eq!(t.store.recent(1).unwrap()[0].kind, Kind::Image);
    }

    #[test]
    fn all_formats_are_kept_for_identical_paste() {
        let mut t = temp_store("formats");
        let rich = Capture {
            formats: vec![
                format(uti::PLAIN_TEXT, b"Gras"),
                format(uti::RTF, b"{\\rtf1 \\b Gras}"),
            ],
            source: None,
        };
        let id = t.store.insert(&rich, 1).unwrap().id();
        let utis: Vec<_> = t
            .store
            .formats(id)
            .unwrap()
            .into_iter()
            .map(|f| f.uti)
            .collect();
        assert_eq!(utis, [uti::PLAIN_TEXT, uti::RTF]);
    }

    #[test]
    fn full_text_search_ignores_accents_case_and_matches_prefixes() {
        let mut t = temp_store("fts");
        t.store
            .insert(&text("Le rapport d'été est prêt"), 1)
            .unwrap();
        t.store.insert(&text("Liste de courses"), 2).unwrap();
        let mut from_safari = text("https://skstudio.fr");
        from_safari.source = Some(SourceApp {
            bundle_id: "com.apple.Safari".into(),
            name: "Safari".into(),
        });
        t.store.insert(&from_safari, 3).unwrap();

        let hits = |q: &str| {
            t.store
                .search(q, 10)
                .unwrap()
                .into_iter()
                .map(|i| i.preview)
                .collect::<Vec<_>>()
        };
        assert_eq!(hits("ETE rapp"), ["Le rapport d'été est prêt"]);
        assert_eq!(hits("safari"), ["https://skstudio.fr"]);
        assert!(hits("introuvable").is_empty());
        assert_eq!(hits("  ").len(), 3);
        // Les guillemets de l'utilisateur ne cassent pas la requête.
        assert!(hits("\"rap").len() <= 1);
    }

    #[test]
    fn find_filters_by_kind_and_source_app() {
        let mut t = temp_store("find");
        let safari = SourceApp {
            bundle_id: "com.apple.Safari".into(),
            name: "Safari".into(),
        };
        let notes = SourceApp {
            bundle_id: "com.apple.Notes".into(),
            name: "Notes".into(),
        };
        let mut link = text("https://skstudio.fr/rapport");
        link.source = Some(safari.clone());
        let mut note = text("rapport trimestriel");
        note.source = Some(notes.clone());
        t.store.insert(&link, 1).unwrap();
        t.store.insert(&note, 2).unwrap();
        let find = |q: Query| {
            t.store
                .find(&q, 10)
                .unwrap()
                .into_iter()
                .map(|i| i.preview)
                .collect::<Vec<_>>()
        };

        assert_eq!(find(Query::default()).len(), 2);
        assert_eq!(
            find(Query {
                kind: Some(Kind::Link),
                ..Query::default()
            }),
            ["https://skstudio.fr/rapport"]
        );
        assert_eq!(
            find(Query {
                text: "rapport".into(),
                source_bundle_id: Some("com.apple.Notes".into()),
                ..Query::default()
            }),
            ["rapport trimestriel"]
        );
        assert!(
            find(Query {
                text: "rapport".into(),
                kind: Some(Kind::Image),
                ..Query::default()
            })
            .is_empty()
        );
        let apps = t.store.source_apps().unwrap();
        assert_eq!(apps[0], ("com.apple.Notes".to_owned(), "Notes".to_owned()));
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn pages_follow_each_other_without_overlap() {
        let mut t = temp_store("pages");
        for i in 0..10 {
            t.store.insert(&text(&format!("élément {i}")), i).unwrap();
        }
        let page = |offset| {
            t.store
                .find_page(&Query::default(), offset, 4)
                .unwrap()
                .into_iter()
                .map(|i| i.preview)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            page(0),
            ["élément 9", "élément 8", "élément 7", "élément 6"]
        );
        assert_eq!(
            page(4),
            ["élément 5", "élément 4", "élément 3", "élément 2"]
        );
        assert_eq!(page(8), ["élément 1", "élément 0"]);
        assert!(page(12).is_empty());
    }

    #[test]
    fn pinboards_collect_items_in_pin_order() {
        let mut t = temp_store("pins");
        let a = t.store.insert(&text("alpha"), 1).unwrap().id();
        let b = t.store.insert(&text("beta"), 2).unwrap().id();
        let c = t.store.insert(&text("gamma"), 3).unwrap().id();
        let work = t.store.create_pinboard("  Travail ", "#007AFF").unwrap();
        let empty_name = t.store.create_pinboard("", "#FF3B30").unwrap();
        let boards = t.store.pinboards().unwrap();
        assert_eq!(
            boards[0],
            Pinboard {
                id: work,
                name: "Travail".into(),
                color: "#007AFF".into()
            }
        );
        assert_eq!(boards[1].name, "Sans titre");
        assert_eq!(boards[1].id, empty_name);

        assert!(t.store.pin(a, work).unwrap());
        assert!(t.store.pin(c, work).unwrap());
        assert!(
            !t.store.pin(a, work).unwrap(),
            "épingler deux fois ne duplique pas"
        );
        let in_work = |q: Query| {
            t.store
                .find(
                    &Query {
                        pinboard: Some(work),
                        ..q
                    },
                    10,
                )
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(in_work(Query::default()), [c, a]);
        assert_eq!(
            in_work(Query {
                text: "alp".into(),
                ..Query::default()
            }),
            [a]
        );
        assert_eq!(t.store.find(&Query::default(), 10).unwrap().len(), 3);
        assert_eq!(t.store.pinboards_of(a).unwrap(), [work]);

        t.store.unpin(c, work).unwrap();
        assert_eq!(in_work(Query::default()), [a]);
        let _ = b;
    }

    #[test]
    fn deleting_a_pinboard_keeps_its_items() {
        let mut t = temp_store("delboard");
        let a = t.store.insert(&text("alpha"), 1).unwrap().id();
        let board = t.store.create_pinboard("Temp", "#FF9500").unwrap();
        t.store.pin(a, board).unwrap();
        t.store.rename_pinboard(board, "Projets").unwrap();
        t.store.recolor_pinboard(board, "#34C759").unwrap();
        assert_eq!(t.store.pinboards().unwrap()[0].name, "Projets");
        assert_eq!(t.store.pinboards().unwrap()[0].color, "#34C759");
        t.store.delete_pinboard(board).unwrap();
        assert!(t.store.pinboards().unwrap().is_empty());
        assert_eq!(t.store.count().unwrap(), 1);
        assert!(t.store.pinboards_of(a).unwrap().is_empty());
    }

    #[test]
    fn deleting_an_item_removes_formats_pins_and_blobs() {
        let mut t = temp_store("delitem");
        let big = vec![1u8; BLOB_THRESHOLD + 1];
        let image = Capture {
            formats: vec![format(uti::PNG, &big)],
            source: None,
        };
        let id = t.store.insert(&image, 1).unwrap().id();
        let board = t.store.create_pinboard("Images", "#AF52DE").unwrap();
        t.store.pin(id, board).unwrap();
        t.store.delete_item(id).unwrap();
        assert_eq!(t.store.count().unwrap(), 0);
        assert!(t.store.formats(id).unwrap().is_empty());
        assert!(
            t.store
                .find(
                    &Query {
                        pinboard: Some(board),
                        ..Query::default()
                    },
                    10
                )
                .unwrap()
                .is_empty()
        );
        assert_eq!(fs::read_dir(t.dir.join("blobs")).unwrap().count(), 0);
    }

    #[test]
    fn thumbnails_are_stored_and_read_back() {
        let mut t = temp_store("thumb");
        let id = t.store.insert(&text("x"), 1).unwrap().id();
        assert_eq!(t.store.thumbnail(id).unwrap(), None);
        t.store.set_thumbnail(id, &[1, 2, 3]).unwrap();
        assert_eq!(t.store.thumbnail(id).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(t.store.thumbnail(999).unwrap(), None);
    }

    #[test]
    fn version_1_database_is_migrated() {
        let dir = std::env::temp_dir().join(format!("nfp-test-migrate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("blobs")).unwrap();
        {
            let conn = Connection::open(dir.join("nfp.sqlite")).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }
        let store = Store::open(&dir).unwrap();
        let id = {
            let mut store = store;
            let id = store.insert(&text("ancien"), 1).unwrap().id();
            store.set_thumbnail(id, &[9]).unwrap();
            id
        };
        assert_eq!(
            Store::open(&dir).unwrap().thumbnail(id).unwrap(),
            Some(vec![9])
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_can_be_renamed_and_found_by_its_name() {
        let mut t = temp_store("rename");
        let id = t
            .store
            .insert(&text("ssh deploy@10.0.0.4"), 1)
            .unwrap()
            .id();
        assert_eq!(t.store.title(id).unwrap(), None);
        t.store.set_title(id, Some("  Serveur de prod ")).unwrap();
        assert_eq!(
            t.store.title(id).unwrap().as_deref(),
            Some("Serveur de prod")
        );
        let item = &t.store.recent(1).unwrap()[0];
        assert_eq!(item.title.as_deref(), Some("Serveur de prod"));
        let found = t.store.search("serv prod", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, id);
        assert_eq!(
            t.store
                .find(
                    &Query {
                        text: "serveur".into(),
                        ..Query::default()
                    },
                    10
                )
                .unwrap()
                .len(),
            1
        );
        // Toujours trouvé par son contenu ; un nom vide retire le nom.
        assert_eq!(t.store.search("deploy", 10).unwrap().len(), 1);
        t.store.set_title(id, Some("   ")).unwrap();
        assert_eq!(t.store.recent(1).unwrap()[0].title, None);
        assert!(t.store.search("serveur", 10).unwrap().is_empty());
    }

    #[test]
    fn link_previews_live_and_die_with_their_item() {
        let mut t = temp_store("link-previews");
        let url = "https://exemple.fr/";
        let id = t.store.insert(&text(url), 1).unwrap().id();
        let preview = LinkPreview {
            title: Some("Exemple".into()),
            image: Some(vec![1, 2]),
            is_icon: true,
        };
        assert_eq!(t.store.link_preview(id).unwrap(), None);
        assert!(t.store.set_link_preview(id, url, &preview).unwrap());
        assert_eq!(t.store.link_preview(id).unwrap(), Some(preview.clone()));
        // L'identifiant désigne désormais autre chose, ou plus rien : rien n'est écrit.
        assert!(!t.store.set_link_preview(id, "autre", &preview).unwrap());
        t.store.delete_item(id).unwrap();
        assert_eq!(t.store.link_preview(id).unwrap(), None);
        assert!(!t.store.set_link_preview(id, url, &preview).unwrap());

        let id = t.store.insert(&text(url), 2).unwrap().id();
        t.store.set_link_preview(id, url, &preview).unwrap();
        assert_eq!(t.store.clear_link_previews().unwrap(), 1);
        assert_eq!(t.store.link_preview(id).unwrap(), None);
    }

    #[test]
    fn existing_items_stay_searchable_after_the_v3_upgrade() {
        let dir = std::env::temp_dir().join(format!("nfp-test-v3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        {
            let conn = Connection::open(dir.join("nfp.sqlite")).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute_batch("ALTER TABLE items ADD COLUMN thumbnail BLOB;")
                .unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
            conn.execute(
                "INSERT INTO items (kind, fingerprint, preview, search_text, byte_size, created_at, last_copied_at)
                 VALUES ('text', 'f1', 'Recette de crêpes', 'Recette de crêpes', 17, 1, 1)",
                [],
            )
            .unwrap();
        }
        let store = Store::open(&dir).unwrap();
        assert_eq!(store.search("crepes", 10).unwrap().len(), 1);
        let id = store.recent(1).unwrap()[0].id;
        store.set_title(id, Some("Dessert")).unwrap();
        assert_eq!(store.search("dessert", 10).unwrap().len(), 1);
        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_keeps_history() {
        let dir = std::env::temp_dir().join(format!("nfp-test-reopen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::open(&dir)
            .unwrap()
            .insert(&text("persistant"), 1)
            .unwrap();
        assert_eq!(Store::open(&dir).unwrap().count().unwrap(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Critère du J3 : recherche en moins de 50 ms sur 10 000 éléments.
    /// `cargo test -p nfp-core --release -- --ignored`
    #[test]
    #[ignore = "mesure de performance, à lancer en release"]
    fn search_10k_items_under_50ms() {
        let mut t = temp_store("perf");
        let words = [
            "rapport", "facture", "réunion", "projet", "client", "budget", "été", "code",
        ];
        for i in 0..10_000i64 {
            let body = format!(
                "{} {} numéro {i} — {}",
                words[i as usize % 8],
                words[(i as usize / 8) % 8],
                "lorem ipsum dolor sit amet ".repeat(4)
            );
            t.store.insert(&text(&body), i).unwrap();
        }
        for query in ["rapp", "facture client", "ete", "numéro 9999", "zzz"] {
            let start = std::time::Instant::now();
            let hits = t.store.search(query, 100).unwrap();
            let elapsed = start.elapsed();
            println!("« {query} » : {} résultats en {elapsed:?}", hits.len());
            assert!(
                elapsed.as_millis() < 50,
                "« {query} » trop lent : {elapsed:?}"
            );
        }
    }

    #[test]
    fn fts_query_quotes_terms() {
        assert_eq!(fts_query("rap fin").as_deref(), Some("\"rap\"* \"fin\"*"));
        assert_eq!(fts_query("a\"b").as_deref(), Some("\"a\"\"b\"*"));
        assert_eq!(fts_query("   "), None);
    }
}
