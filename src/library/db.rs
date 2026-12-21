//! The SQLite cache: one row per audio file.
//!
//! SQLite is a full SQL database that lives in a single file
//! (`~/.local/share/tuinamp/library.db`). There's no server to run;
//! `rusqlite` compiles SQLite into our binary (the `bundled` feature).

use std::{collections::HashMap, path::Path, path::PathBuf};

use color_eyre::{Result, eyre::WrapErr};
use rusqlite::{Connection, Row, params};

use super::model::Track;

/// Bump this and add a migration step in `migrate` whenever the schema changes.
const SCHEMA_VERSION: i32 = 4;

/// Open (or create) the database file and make sure the schema is current.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).wrap_err_with(|| format!("creating {}", dir.display()))?;
    }
    let conn = Connection::open(path).wrap_err_with(|| format!("opening {}", path.display()))?;
    // WAL mode lets the UI read while the scanner writes, and makes
    // writes faster. busy_timeout waits instead of failing if the other
    // connection holds a lock for a moment.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(&conn)?;
    Ok(conn)
}

/// SQLite has a free integer slot, `user_version`, that we use to remember
/// which schema version the file has.
fn migrate(conn: &Connection) -> Result<()> {
    let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "CREATE TABLE tracks (
                id           INTEGER PRIMARY KEY,
                path         BLOB    NOT NULL UNIQUE,
                mtime        INTEGER NOT NULL,
                size         INTEGER NOT NULL,
                title        TEXT,
                artist       TEXT,
                album_artist TEXT,
                album        TEXT,
                genre        TEXT,
                year         INTEGER,
                disc         INTEGER,
                track_no     INTEGER,
                compilation  INTEGER NOT NULL DEFAULT 0,
                duration_ms  INTEGER NOT NULL DEFAULT 0,
                bitrate      INTEGER,
                sample_rate  INTEGER,
                date_added   INTEGER NOT NULL
            );",
        )?;
    }
    if version < 2 {
        // Existing rows get the DEFAULT, so everyone starts at 0 plays.
        conn.execute_batch(
            "ALTER TABLE tracks ADD COLUMN play_count  INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE tracks ADD COLUMN last_played INTEGER;",
        )?;
    }
    if version < 3 {
        // Seek-bar waveforms (see `waveform`), redone when the file changes.
        conn.execute_batch(
            "CREATE TABLE waveforms (
                path  BLOB    PRIMARY KEY,
                mtime INTEGER NOT NULL,
                size  INTEGER NOT NULL,
                data  BLOB    NOT NULL
            );",
        )?;
    }
    if version < 4 {
        // Tempos (see `tempo`), apart from the waveforms so those already
        // there stay good. `bpm` is NULL for a track with no clear beat.
        // IF NOT EXISTS: an older Tuinamp opening this file sets the
        // version back to its own.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tempos (
                path  BLOB    PRIMARY KEY,
                mtime INTEGER NOT NULL,
                size  INTEGER NOT NULL,
                bpm   REAL
            );",
        )?;
    }
    // Next change: `if version < 5 { ... }` and bump SCHEMA_VERSION.
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// path → (mtime, size) for every known file. The scanner compares these
/// with the disk to decide which files need re-reading.
pub fn load_fingerprints(conn: &Connection) -> Result<HashMap<PathBuf, (i64, i64)>> {
    let mut stmt = conn.prepare("SELECT path, mtime, size FROM tracks")?;
    let rows = stmt.query_map([], |r| {
        Ok((bytes_to_path(r.get(0)?), (r.get(1)?, r.get(2)?)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every track in the database.
pub fn load_all(conn: &Connection) -> Result<Vec<Track>> {
    let mut stmt = conn.prepare(
        "SELECT path, mtime, size, title, artist, album_artist, album, genre, year,
                disc, track_no, compilation, duration_ms, bitrate, sample_rate, date_added,
                play_count, last_played
         FROM tracks",
    )?;
    let rows = stmt.query_map([], row_to_track)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn row_to_track(r: &Row) -> rusqlite::Result<Track> {
    Ok(Track {
        path: bytes_to_path(r.get(0)?),
        mtime: r.get(1)?,
        size: r.get(2)?,
        title: r.get(3)?,
        artist: r.get(4)?,
        album_artist: r.get(5)?,
        album: r.get(6)?,
        genre: r.get(7)?,
        year: r.get(8)?,
        disc: r.get(9)?,
        track_no: r.get(10)?,
        compilation: r.get(11)?,
        duration_ms: r.get(12)?,
        bitrate: r.get(13)?,
        sample_rate: r.get(14)?,
        date_added: r.get(15)?,
        play_count: r.get(16)?,
        last_played: r.get(17)?,
    })
}

/// Count one play of `path`, at `when` (seconds since 1970).
/// `play_count = play_count + 1` happens inside SQLite, so it can't lose a
/// count even if the scanner is writing at the same moment.
pub fn record_play(conn: &Connection, path: &Path, when: i64) -> Result<()> {
    conn.execute(
        "UPDATE tracks SET play_count = play_count + 1, last_played = ?2 WHERE path = ?1",
        params![path_to_bytes(path), when],
    )?;
    Ok(())
}

/// Insert/update changed tracks and delete removed ones, all in one
/// transaction. A transaction is all-or-nothing, and also much faster:
/// SQLite writes to disk once at the end instead of once per row.
pub fn apply_changes(conn: &mut Connection, upserts: &[Track], removed: &[PathBuf]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        // "Upsert": insert, or if the path already exists, update it.
        // date_added is deliberately not updated, so it keeps the first value.
        let mut up = tx.prepare(
            "INSERT INTO tracks (path, mtime, size, title, artist, album_artist, album, genre,
                                 year, disc, track_no, compilation, duration_ms, bitrate,
                                 sample_rate, date_added)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(path) DO UPDATE SET
                mtime = excluded.mtime, size = excluded.size, title = excluded.title,
                artist = excluded.artist, album_artist = excluded.album_artist,
                album = excluded.album, genre = excluded.genre, year = excluded.year,
                disc = excluded.disc, track_no = excluded.track_no,
                compilation = excluded.compilation, duration_ms = excluded.duration_ms,
                bitrate = excluded.bitrate, sample_rate = excluded.sample_rate",
        )?;
        for t in upserts {
            up.execute(params![
                path_to_bytes(&t.path),
                t.mtime,
                t.size,
                t.title,
                t.artist,
                t.album_artist,
                t.album,
                t.genre,
                t.year,
                t.disc,
                t.track_no,
                t.compilation,
                t.duration_ms,
                t.bitrate,
                t.sample_rate,
                t.date_added,
            ])?;
        }
        let mut del = tx.prepare("DELETE FROM tracks WHERE path = ?1")?;
        let mut del_wave = tx.prepare("DELETE FROM waveforms WHERE path = ?1")?;
        let mut del_tempo = tx.prepare("DELETE FROM tempos WHERE path = ?1")?;
        for p in removed {
            del.execute([path_to_bytes(p)])?;
            del_tempo.execute([path_to_bytes(p)])?;
            del_wave.execute([path_to_bytes(p)])?;
        }
    }
    tx.commit()?;
    Ok(())
}

// Linux file names are raw bytes and don't have to be valid UTF-8, so the
/// Files renamed (old path, new path): their rows, play counts and cached
/// waveforms and tempos go with them.
pub fn rename_paths(conn: &mut Connection, moves: &[(PathBuf, PathBuf)]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut tracks = tx.prepare("UPDATE tracks SET path = ?2 WHERE path = ?1")?;
        let mut waves = tx.prepare("UPDATE waveforms SET path = ?2 WHERE path = ?1")?;
        let mut tempos = tx.prepare("UPDATE tempos SET path = ?2 WHERE path = ?1")?;
        for (from, to) in moves {
            tempos.execute([path_to_bytes(from), path_to_bytes(to)])?;
            tracks.execute([path_to_bytes(from), path_to_bytes(to)])?;
            waves.execute([path_to_bytes(from), path_to_bytes(to)])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The cached waveform of `path`, if it was made from the file as it is
/// now (same `mtime` and `size`).
pub fn load_waveform(conn: &Connection, path: &Path, mtime: i64, size: i64) -> Option<Vec<u8>> {
    conn.query_row(
        "SELECT data FROM waveforms WHERE path = ?1 AND mtime = ?2 AND size = ?3",
        params![path_to_bytes(path), mtime, size],
        |r| r.get(0),
    )
    .ok()
}

pub fn save_waveform(conn: &Connection, path: &Path, mtime: i64, size: i64, data: &[u8]) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO waveforms (path, mtime, size, data) VALUES (?1, ?2, ?3, ?4)",
        params![path_to_bytes(path), mtime, size, data],
    )?;
    Ok(())
}

/// The cached tempo of `path`, if it was made from the file as it is now:
/// Some(None) if it has no clear beat.
pub fn load_tempo(conn: &Connection, path: &Path, mtime: i64, size: i64) -> Option<Option<f32>> {
    conn.query_row(
        "SELECT bpm FROM tempos WHERE path = ?1 AND mtime = ?2 AND size = ?3",
        params![path_to_bytes(path), mtime, size],
        |r| r.get(0),
    )
    .ok()
}

pub fn save_tempo(conn: &Connection, path: &Path, mtime: i64, size: i64, bpm: Option<f32>) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO tempos (path, mtime, size, bpm) VALUES (?1, ?2, ?3, ?4)",
        params![path_to_bytes(path), mtime, size, bpm],
    )?;
    Ok(())
}

// path is stored as a BLOB of the exact bytes. Converting to text could
// mangle a weird name and then we couldn't open the file anymore.
#[cfg(unix)]
fn path_to_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}
#[cfg(unix)]
fn bytes_to_path(b: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(b))
}
#[cfg(not(unix))]
fn path_to_bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().into_owned().into_bytes()
}
#[cfg(not(unix))]
fn bytes_to_path(b: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&b).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str, title: &str) -> Track {
        Track {
            path: path.into(),
            mtime: 1,
            size: 1,
            title: Some(title.into()),
            artist: None,
            album_artist: None,
            album: None,
            genre: None,
            year: None,
            disc: None,
            track_no: None,
            compilation: false,
            duration_ms: 0,
            bitrate: None,
            sample_rate: None,
            date_added: 0,
            play_count: 0,
            last_played: None,
        }
    }

    /// Plays are counted, and a rescan of a re-tagged file doesn't reset them.
    #[test]
    fn play_count_survives_rescan() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let path = Path::new("/music/a.flac");

        apply_changes(&mut conn, &[track("/music/a.flac", "Old")], &[]).unwrap();
        record_play(&conn, path, 100).unwrap();
        record_play(&conn, path, 200).unwrap();
        // The scanner re-reads the file after its tags changed:
        apply_changes(&mut conn, &[track("/music/a.flac", "New")], &[]).unwrap();

        let all = load_all(&conn).unwrap();
        assert_eq!(all[0].title.as_deref(), Some("New"));
        assert_eq!(all[0].play_count, 2);
        assert_eq!(all[0].last_played, Some(200));
    }

    /// Tempos: kept while the file stays as it was, "no beat" included,
    /// and following it when it's renamed or gone.
    #[test]
    fn tempos_follow_their_files() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let (a, b) = (Path::new("/music/a.mp3"), Path::new("/music/b.mp3"));
        assert_eq!(load_tempo(&conn, a, 1, 1), None);
        save_tempo(&conn, a, 1, 1, Some(124.5)).unwrap();
        assert_eq!(load_tempo(&conn, a, 1, 1), Some(Some(124.5)));
        assert_eq!(load_tempo(&conn, a, 2, 1), None);
        // An older Tuinamp set the version back: migrating again is fine.
        conn.pragma_update(None, "user_version", 3).unwrap();
        migrate(&conn).unwrap();
        assert_eq!(load_tempo(&conn, a, 1, 1), Some(Some(124.5)));
        rename_paths(&mut conn, &[(a.into(), b.into())]).unwrap();
        assert_eq!(load_tempo(&conn, b, 1, 1), Some(Some(124.5)));
        save_tempo(&conn, b, 1, 1, None).unwrap();
        assert_eq!(load_tempo(&conn, b, 1, 1), Some(None));
        apply_changes(&mut conn, &[], &[b.into()]).unwrap();
        assert_eq!(load_tempo(&conn, b, 1, 1), None);
    }
}
