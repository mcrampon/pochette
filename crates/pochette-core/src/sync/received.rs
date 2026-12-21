//! The albums fetched from the user's other devices, here as copies: where each came, in
//! `received-albums.json`. Only these get the tracks added to them there later, and can be
//! removed from here: never the user's own files, which may be the same album in another
//! format, or named otherwise.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use qobuz::models::Album;

use crate::local;

const FILE: &str = "received-albums.json";

/// Held while the file is read and written again.
static LOCK: Mutex<()> = Mutex::new(());

fn path() -> PathBuf {
    super::device::data_dir().join(FILE)
}

/// The albums received, by id, with the folder each came in.
#[must_use]
pub fn all() -> BTreeMap<String, PathBuf> {
    read(&path())
}

/// The folder album `album` came in, if it was received.
#[must_use]
pub fn folder(album: &str) -> Option<PathBuf> {
    all().remove(album)
}

/// Keep that album `album` came in `folder`.
pub fn add(album: &str, folder: &Path) {
    change(&path(), |albums| {
        albums.insert(album.to_owned(), folder.to_owned());
    });
}

/// Forget album `album` was received.
pub fn forget(album: &str) {
    change(&path(), |albums| {
        albums.remove(album);
    });
}

fn read(path: &Path) -> BTreeMap<String, PathBuf> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn change(path: &Path, edit: impl FnOnce(&mut BTreeMap<String, PathBuf>)) {
    let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut albums = read(path);
    edit(&mut albums);
    let part = path.with_extension("json.part");
    let written = serde_json::to_vec_pretty(&albums)
        .map_err(io::Error::other)
        .and_then(|bytes| {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&part, bytes)?;
            fs::rename(&part, path)
        });
    if let Err(err) = written {
        tracing::warn!("cannot keep which albums came from other devices: {err}");
    }
}

/// Whether `there`, an album on another device, has tracks `here`, its copy, lacks: added
/// there since. By disc, number and title, as the tracks' ids differ from device to device.
#[must_use]
pub fn lacks(here: &Album, there: &Album) -> bool {
    let key = |track: &qobuz::models::Track| {
        (
            track.media_number,
            track.track_number,
            track.title.trim().to_lowercase(),
        )
    };
    let tracks = |album: &Album| {
        album
            .tracks
            .iter()
            .flat_map(|page| &page.items)
            .map(key)
            .collect::<HashSet<_>>()
    };
    !tracks(there).is_subset(&tracks(here))
}

/// Remove album `album`, received into `folder`, from here: its files the local library
/// keeping what it read in `local_dir` knows of, and those cut short, in `folder`, then the
/// folders that leaves empty, up to the library folder it's in, one of `libraries`. Then
/// forget it was received.
///
/// # Errors
///
/// When a file can't be removed: the others may have been.
pub fn remove(album: &str, local_dir: &Path, libraries: &[PathBuf]) -> io::Result<()> {
    let Some(folder) = folder(album) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the album didn't come from another device",
        ));
    };
    remove_from(album, &folder, local_dir, libraries)?;
    forget(album);
    Ok(())
}

pub(super) fn remove_from(
    album: &str,
    folder: &Path,
    local_dir: &Path,
    libraries: &[PathBuf],
) -> io::Result<()> {
    let mut files: Vec<PathBuf> = local::shared(local_dir)
        .into_iter()
        .filter(|shared| shared.album.id == album)
        .flat_map(|shared| shared.files)
        .filter(|file| file.starts_with(folder))
        .collect();
    files.extend(parts(folder));
    for file in &files {
        match fs::remove_file(file) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
    }
    remove_empty(folder);
    // Up to the library folder, as the artist's.
    let mut dir = folder.parent();
    while let Some(current) = dir {
        if libraries.iter().any(|library| library == current)
            || !libraries.iter().any(|library| current.starts_with(library))
            || fs::remove_dir(current).is_err()
        {
            break;
        }
        dir = current.parent();
    }
    Ok(())
}

/// The files cut short in `dir`, and in its folders.
fn parts(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            found.extend(parts(&path));
        } else if path
            .extension()
            .is_some_and(|extension| extension == "part")
        {
            found.push(path);
        }
    }
    found
}

/// Remove `dir` if nothing's left in it but empty folders.
fn remove_empty(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty(&entry.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::tests::scratch;

    fn album(tracks: &[(u32, &str)]) -> Album {
        let items: Vec<serde_json::Value> = tracks
            .iter()
            .map(|&(number, title)| {
                serde_json::json!({ "id": 0, "title": title, "track_number": number })
            })
            .collect();
        let total = items.len();
        Album {
            tracks: Some(
                serde_json::from_value(serde_json::json!({
                    "offset": 0, "limit": total, "total": total, "items": items,
                }))
                .unwrap(),
            ),
            ..Album::default()
        }
    }

    #[test]
    fn tells_tracks_added_there() {
        let here = album(&[(1, "Mustapha"), (2, "Fat Bottomed Girls")]);
        let more = album(&[(1, "Mustapha"), (2, "Fat bottomed girls "), (3, "Jealousy")]);
        assert!(lacks(&here, &more));
        assert!(!lacks(&more, &here));
        assert!(!lacks(&here, &here));
    }

    #[test]
    fn keeps_and_forgets_where_albums_came() {
        let file = scratch("received").join(FILE);
        change(&file, |albums| {
            albums.insert("local-1".to_owned(), PathBuf::from("/music/Queen/Jazz"));
        });
        change(&file, |albums| {
            albums.insert("local-2".to_owned(), PathBuf::from("/music/Queen/News"));
        });
        change(&file, |albums| {
            albums.remove("local-1");
        });
        let albums = read(&file);
        assert_eq!(albums.len(), 1);
        assert_eq!(albums["local-2"], Path::new("/music/Queen/News"));
    }

    #[test]
    fn removes_the_files_received_and_no_other() {
        let library = scratch("music");
        let folder = library.join("Queen").join("Jazz");
        fs::create_dir_all(folder.join("CD2")).unwrap();
        fs::write(folder.join("CD2/03.wav.part"), b"cut").unwrap();
        fs::write(folder.join("notes.txt"), b"mine").unwrap();
        let other = library.join("Queen").join("News");
        fs::create_dir_all(&other).unwrap();
        // No library read: only what was cut short goes, and the user's own file stays.
        remove_from(
            "local-1",
            &folder,
            &scratch("local"),
            std::slice::from_ref(&library),
        )
        .unwrap();
        assert!(!folder.join("CD2").exists());
        assert!(folder.join("notes.txt").exists());
        fs::remove_file(folder.join("notes.txt")).unwrap();
        fs::remove_dir(&other).unwrap();
        remove_from(
            "local-1",
            &folder,
            &scratch("local"),
            std::slice::from_ref(&library),
        )
        .unwrap();
        assert!(!library.join("Queen").exists());
        assert!(library.exists());
    }
}
