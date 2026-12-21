//! Fetching an album from another device: its files, as they are in its folder there, into a
//! library folder here, in `<artist>/<album's folder>/`, where the library finds them.
//!
//! A file is a `.part` until whole, and the album's folder has a marker until all are: a
//! fetch that stopped picks up where it was. A folder by the same name holding something
//! else is left alone, for another, numbered.

use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use super::{
    channel::{Channel, Error, Result},
    protocol::{Message, REPLY_TIMEOUT},
};
use crate::local::{self, SharedAlbum};

/// How much of a file is sent at once.
const CHUNK: usize = 512 << 10;

/// In an album's folder while it's being fetched, with the album's id: the library leaves
/// the folder alone until it's gone.
const MARKER: &str = local::INCOMPLETE;

/// The longest name given to a file or folder, in characters.
const MAX_NAME: usize = 120;

/// Where an album's files come first, before they move to its folder: see [`fetch`].
#[derive(Debug, Clone, Copy)]
pub struct Staging<'a> {
    pub dir: &'a Path,
    /// Where a cover the system won't take beside the tracks goes instead, by the album's id:
    /// where the local library looks for it, [`crate::local::RECEIVED`] in its folder.
    pub covers: &'a Path,
}

/// A file of the album, as offered: its path in the album's folder, `/` between folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub path: String,
    pub size: u64,
}

fn unexpected(what: &str, got: &Message) -> Error {
    Error::Protocol(format!("expected {what}, got {got:?}"))
}

/// Send the album the device that called asks for, from the local library keeping what it
/// read in `local_dir`.
pub async fn answer(channel: &mut Channel<Message>, local_dir: &Path) -> Result<()> {
    let album = match channel.recv(REPLY_TIMEOUT).await? {
        Message::Fetch { album } => album,
        other => return Err(unexpected("an album to fetch", &other)),
    };
    let Some(shared) = local::shared(local_dir)
        .into_iter()
        .find(|shared| shared.album.id == album)
    else {
        return channel
            .send(&Message::Refused {
                reason: "The album isn't there any more".to_owned(),
            })
            .await;
    };
    let files = offers(&shared);
    let folder = shared
        .folder
        .file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| shared.album.title.clone(), str::to_owned);
    channel
        .send(&Message::Files {
            artist: shared.album.artist.name.clone(),
            folder,
            files: files.iter().map(|(offer, _)| offer.clone()).collect(),
        })
        .await?;
    loop {
        match channel.recv(REPLY_TIMEOUT).await? {
            Message::Send { path, offset } => {
                let Some((_, file)) = files.iter().find(|(offer, _)| offer.path == path) else {
                    return Err(Error::Protocol(format!("no file {path} to send")));
                };
                send_file(channel, file, offset).await?;
            }
            Message::Done => return Ok(()),
            other => return Err(unexpected("a file to send", &other)),
        }
    }
}

/// The album's files, with their paths in its folder: by their names alone for those
/// elsewhere, numbered when two have the same.
fn offers(shared: &SharedAlbum) -> Vec<(Offer, PathBuf)> {
    let mut taken = HashSet::new();
    let mut offers = Vec::new();
    for file in &shared.files {
        let Ok(metadata) = fs::metadata(file) else {
            continue;
        };
        let inside = file.strip_prefix(&shared.folder).ok().and_then(|inside| {
            inside
                .components()
                .map(|component| match component {
                    Component::Normal(name) => name.to_str(),
                    _ => None,
                })
                .collect::<Option<Vec<&str>>>()
                .map(|names| names.join("/"))
        });
        let Some(path) = inside
            .filter(|path| !path.is_empty())
            .or_else(|| file.file_name()?.to_str().map(str::to_owned))
        else {
            continue;
        };
        let mut unique = path.clone();
        let mut number = 2;
        while !taken.insert(unique.clone()) {
            unique = numbered(&path, number);
            number += 1;
        }
        offers.push((
            Offer {
                path: unique,
                size: metadata.len(),
            },
            file.clone(),
        ));
    }
    offers
}

/// `path` with ` (number)` before its extension.
fn numbered(path: &str, number: u32) -> String {
    match path.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.contains('/') => {
            format!("{stem} ({number}).{extension}")
        }
        _ => format!("{path} ({number})"),
    }
}

async fn send_file(channel: &mut Channel<Message>, path: &Path, offset: u64) -> Result<()> {
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(io::SeekFrom::Start(offset)).await?;
    let mut buffer = vec![0; CHUNK];
    loop {
        // A whole chunk, unless the file ends first.
        let mut filled = 0;
        while filled < CHUNK {
            let read = file.read(&mut buffer[filled..]).await?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        let last = filled < CHUNK;
        channel
            .send(&Message::Chunk {
                data: STANDARD.encode(&buffer[..filled]),
                last,
            })
            .await?;
        if last {
            return Ok(());
        }
    }
}

/// Fetch album `album` from the device that answered, into the library folder `library`,
/// calling `progress` with how much is here, from 0 to 1. Files already whole are kept, and
/// one cut short goes on. Where the album is.
///
/// The files come in the album's folder, with a marker until all are there, unless
/// `staging` says where they come first: as on Android, where an app can only put audio
/// files in the music folders. They move to the album's folder once all came.
///
/// The engine keeps that it came, as a copy, which [`update`] brings what's added there to:
/// see [`super::received`].
pub async fn fetch(
    channel: &mut Channel<Message>,
    album: &str,
    library: &Path,
    staging: Option<Staging<'_>>,
    progress: impl Fn(f32),
) -> Result<PathBuf> {
    let (artist, folder, files) = ask_files(channel, album).await?;
    let dir = destination(library, &artist, &folder, album, &files, staging.is_none())?;
    receive_all(channel, album, &dir, &files, staging, progress).await?;
    if staging.is_none() {
        let _ = fs::remove_file(dir.join(MARKER));
    }
    Ok(dir)
}

/// Bring what album `album`, fetched before into `dir`, has now on the device that answered,
/// as tracks added there, as [`fetch`] does: without a marker, so the album shows meanwhile.
/// Files already whole are kept.
pub async fn update(
    channel: &mut Channel<Message>,
    album: &str,
    dir: &Path,
    staging: Option<Staging<'_>>,
    progress: impl Fn(f32),
) -> Result<()> {
    let (_, _, files) = ask_files(channel, album).await?;
    receive_all(channel, album, dir, &files, staging, progress).await
}

/// Ask for album `album`'s files: its artist, its folder's name there, and its files, each
/// with its path here, in the album's folder.
async fn ask_files(
    channel: &mut Channel<Message>,
    album: &str,
) -> Result<(String, String, Vec<(Offer, PathBuf)>)> {
    channel
        .send(&Message::Fetch {
            album: album.to_owned(),
        })
        .await?;
    let (artist, folder, offers) = match channel.recv(REPLY_TIMEOUT).await? {
        Message::Files {
            artist,
            folder,
            files,
        } => (artist, folder, files),
        Message::Refused { reason } => return Err(Error::Refused(reason)),
        other => return Err(unexpected("the album's files", &other)),
    };
    let files = offers
        .into_iter()
        .map(|offer| {
            let inside: PathBuf = offer.path.split('/').map(safe_name).collect();
            (offer, inside)
        })
        .collect();
    Ok((artist, folder, files))
}

/// Receive those of the album's `files` that aren't whole in its folder, `dir`, through
/// `staging` if there's one: see [`fetch`].
#[expect(clippy::cast_precision_loss, reason = "a progress needs no precision")]
async fn receive_all(
    channel: &mut Channel<Message>,
    album: &str,
    dir: &Path,
    files: &[(Offer, PathBuf)],
    staging: Option<Staging<'_>>,
    progress: impl Fn(f32),
) -> Result<()> {
    let coming = staging.map_or_else(
        || dir.to_owned(),
        |staging| staging.dir.join(safe_name(album)),
    );
    let total = files
        .iter()
        .map(|(offer, _)| offer.size)
        .sum::<u64>()
        .max(1);
    let mut done = 0;
    for (offer, inside) in files {
        let here = [dir.join(inside), coming.join(inside)];
        if here.iter().any(|path| size(path) == Some(offer.size)) {
            done += offer.size;
            progress(done as f32 / total as f32);
            continue;
        }
        receive(channel, offer, &coming.join(inside), |received| {
            progress((done + received) as f32 / total as f32);
        })
        .await?;
        done += offer.size;
    }
    channel.send(&Message::Done).await?;
    if let Some(staging) = staging {
        settle(&coming, dir, files, &staging.covers.join(safe_name(album)))?;
    }
    progress(1.0);
    Ok(())
}

/// Receive the file `offer` into `target`, as a `.part` beside it until whole, from where
/// that stopped, calling `progress` with how much of it is there.
async fn receive(
    channel: &mut Channel<Message>,
    offer: &Offer,
    target: &Path,
    progress: impl Fn(u64),
) -> Result<()> {
    let part = part_of(target);
    let offset = size(&part).filter(|&size| size <= offer.size).unwrap_or(0);
    if let Some(parent) = part.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&part)
        .await?;
    file.set_len(offset).await?;
    file.seek(io::SeekFrom::Start(offset)).await?;
    channel
        .send(&Message::Send {
            path: offer.path.clone(),
            offset,
        })
        .await?;
    let mut written = offset;
    loop {
        let (data, last) = match channel.recv(REPLY_TIMEOUT).await? {
            Message::Chunk { data, last } => (data, last),
            other => return Err(unexpected("some of a file", &other)),
        };
        let bytes = STANDARD
            .decode(data)
            .map_err(|err| Error::Protocol(format!("unreadable file: {err}")))?;
        written += bytes.len() as u64;
        if written > offer.size {
            break;
        }
        file.write_all(&bytes).await?;
        progress(written);
        if last {
            break;
        }
    }
    file.flush().await?;
    drop(file);
    if written != offer.size {
        let _ = fs::remove_file(&part);
        return Err(Error::Protocol(format!(
            "{} changed on the other device",
            offer.path
        )));
    }
    fs::rename(&part, target)?;
    Ok(())
}

/// Move the album's files, all come in `coming`, to its folder, `dir`. Its tracks must go;
/// a cover the system won't take there goes to `cover`.
fn settle(coming: &Path, dir: &Path, files: &[(Offer, PathBuf)], cover: &Path) -> io::Result<()> {
    for (offer, inside) in files {
        let (from, to) = (coming.join(inside), dir.join(inside));
        if size(&to) == Some(offer.size) {
            continue;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        if let Err(err) = move_file(&from, &to) {
            if crate::local::is_audio(&to) {
                return Err(err);
            }
            tracing::info!(
                "cannot put {} with the album, kept apart: {err}",
                to.display()
            );
            if let Some(parent) = cover.parent() {
                fs::create_dir_all(parent)?;
            }
            move_file(&from, cover)?;
        }
    }
    let _ = fs::remove_dir_all(coming);
    Ok(())
}

/// Move `from` to `to`: copied, then removed, from one file system to another.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(err) = fs::copy(from, to) {
        let _ = fs::remove_file(to);
        return Err(err);
    }
    fs::remove_file(from)
}

/// The album's folder, in `<artist>/<folder>` in `library`: the one it's being fetched in,
/// or already whole in, else the first free, numbered after the first. `mark`ed while the
/// files come in it: made at once, with the marker.
fn destination(
    library: &Path,
    artist: &str,
    folder: &str,
    album: &str,
    files: &[(Offer, PathBuf)],
    mark: bool,
) -> io::Result<PathBuf> {
    let parent = library.join(safe_name(artist));
    let name = safe_name(folder);
    for number in 1.. {
        let dir = if number == 1 {
            parent.join(&name)
        } else {
            parent.join(format!("{name} ({number})"))
        };
        let marker = dir.join(MARKER);
        let ours = fs::read_to_string(&marker).is_ok_and(|id| id.trim() == album);
        let empty = fs::read_dir(&dir).map_or(true, |mut entries| entries.next().is_none());
        let whole = !empty
            && !marker.exists()
            && files
                .iter()
                .all(|(offer, inside)| size(&dir.join(inside)) == Some(offer.size));
        if whole {
            return Ok(dir);
        }
        if ours || empty {
            if mark {
                fs::create_dir_all(&dir)?;
                fs::write(&marker, album)?;
            }
            return Ok(dir);
        }
    }
    unreachable!("there's always a free folder")
}

/// Remove what came of album `album` before it all did, while staged in `staging`: see
/// [`fetch`].
pub fn remove_staged(staging: &Path, album: &str) {
    let _ = fs::remove_dir_all(staging.join(safe_name(album)));
}

/// The cover kept apart for album `album`, in `covers`, if there's one: see [`Staging`].
#[must_use]
pub fn kept_cover(covers: &Path, album: &str) -> Option<PathBuf> {
    let path = covers.join(safe_name(album));
    path.is_file().then_some(path)
}

/// Remove what came of album `album`, fetched into one of `libraries` and stopped before
/// the end: its folder, and its artist's if that leaves it empty.
pub fn remove_incomplete(libraries: &[PathBuf], album: &str) {
    for library in libraries {
        for artist in fs::read_dir(library).into_iter().flatten().flatten() {
            let artist = artist.path();
            for dir in fs::read_dir(&artist).into_iter().flatten().flatten() {
                let dir = dir.path();
                if fs::read_to_string(dir.join(MARKER)).is_ok_and(|id| id.trim() == album) {
                    if let Err(err) = fs::remove_dir_all(&dir) {
                        tracing::warn!("cannot remove {}: {err}", dir.display());
                    }
                    // Only if it's empty.
                    let _ = fs::remove_dir(&artist);
                }
            }
        }
    }
}

fn size(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|metadata| metadata.len())
}

fn part_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

/// `name`, from another device, as a file's or folder's name on any system, as on memory
/// cards: without what some don't take, nor a dot first, which hides it, nor a path.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .take(MAX_NAME)
        .collect();
    let trimmed = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "_".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use tokio::net::{TcpListener, TcpStream};

    use super::*;
    use crate::{
        local::{
            LocalLibrary,
            tests::{WAIT, scratch, song},
        },
        sync::{catalog, device::Identity},
    };

    fn identity() -> Identity {
        let keypair = snow::Builder::new(crate::sync::channel::NOISE_PATTERN.parse().unwrap())
            .generate_keypair()
            .unwrap();
        Identity {
            private: keypair.private,
            public: keypair.public,
        }
    }

    /// Two devices, connected: the one that called, and the one that answered.
    async fn connected() -> (Channel<Message>, Channel<Message>) {
        let (caller, answerer) = (identity(), identity());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let answering = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            Channel::<Message>::open(stream, &answerer, false)
                .await
                .unwrap()
        });
        let stream = TcpStream::connect(address).await.unwrap();
        let calling = Channel::<Message>::open(stream, &caller, true)
            .await
            .unwrap();
        (calling, answering.await.unwrap())
    }

    /// A device with an album of two songs and a cover beside them, scanned: its library's
    /// folder, and its music's.
    fn device_with_an_album() -> (PathBuf, PathBuf, LocalLibrary) {
        let music = scratch("music");
        let album = music.join("Queen").join("Jazz");
        song(&album.join("01.wav"), "Mustapha", "Jazz", "Queen", 1, None);
        song(
            &album.join("02.wav"),
            "Fat Bottomed Girls",
            "Jazz",
            "Queen",
            2,
            None,
        );
        fs::write(album.join("cover.png"), b"a cover").unwrap();
        let dir = scratch("library");
        let (tell, changes) = mpsc::channel();
        let library = LocalLibrary::new(dir.clone(), move || {
            let _ = tell.send(());
        });
        library.set_folders(vec![music.clone()]);
        while library.is_empty() {
            changes.recv_timeout(WAIT).expect("the album shows");
        }
        (dir, music, library)
    }

    async fn ask(answerer_dir: &Path, peers: &Path) -> bool {
        let (mut calling, mut answering) = connected().await;
        let dir = answerer_dir.to_owned();
        let answer = tokio::spawn(async move { catalog::answer(&mut answering, &dir).await });
        // The same device each time, whatever its key.
        let changed = catalog::ask(&mut calling, peers, &"d".repeat(64), "Desktop")
            .await
            .unwrap();
        answer.await.unwrap().unwrap();
        changed
    }

    async fn fetch(answerer_dir: &Path, album: &str, into: &Path) -> Result<PathBuf> {
        fetch_through(answerer_dir, album, into, None).await
    }

    async fn fetch_through(
        answerer_dir: &Path,
        album: &str,
        into: &Path,
        staging: Option<Staging<'_>>,
    ) -> Result<PathBuf> {
        let (mut calling, mut answering) = connected().await;
        let dir = answerer_dir.to_owned();
        let answer = tokio::spawn(async move { answer(&mut answering, &dir).await });
        let fetched = super::fetch(&mut calling, album, into, staging, |_| {}).await;
        drop(calling);
        let _ = answer.await.unwrap();
        fetched
    }

    #[tokio::test]
    async fn hears_of_the_albums_of_another_device_and_fetches_one() {
        let (dir, music, _library) = device_with_an_album();
        let peers = scratch("peers");
        assert!(ask(&dir, &peers).await);
        assert!(!ask(&dir, &peers).await, "nothing new");

        let albums = catalog::remote_albums(&peers, |_| false);
        assert_eq!(albums.len(), 1);
        let jazz = &albums[0];
        assert_eq!(jazz.album.title, "Jazz");
        assert_eq!(jazz.device, "Desktop");
        assert_eq!(jazz.album.tracks.as_ref().unwrap().items.len(), 2);
        let cover = jazz.album.image.large.as_deref().unwrap();
        assert_eq!(
            fs::read(cover.trim_start_matches("file://")).unwrap(),
            b"a cover"
        );
        assert!(catalog::remote_albums(&peers, |id| id == jazz.album.id).is_empty());

        let here = scratch("here");
        let fetched = fetch(&dir, &jazz.album.id, &here).await.unwrap();
        assert_eq!(fetched, here.join("Queen").join("Jazz"));
        for name in ["01.wav", "02.wav", "cover.png"] {
            assert_eq!(
                fs::read(fetched.join(name)).unwrap(),
                fs::read(music.join("Queen/Jazz").join(name)).unwrap()
            );
        }
        assert!(!fetched.join(MARKER).exists());

        // Cut short: it goes on from where it was.
        let whole = fs::read(fetched.join("02.wav")).unwrap();
        fs::remove_file(fetched.join("02.wav")).unwrap();
        fs::write(fetched.join("02.wav.part"), &whole[..100]).unwrap();
        fs::write(fetched.join(MARKER), &jazz.album.id).unwrap();
        assert_eq!(fetch(&dir, &jazz.album.id, &here).await.unwrap(), fetched);
        assert_eq!(fs::read(fetched.join("02.wav")).unwrap(), whole);
        assert!(!fetched.join("02.wav.part").exists());

        // Whole: nothing to do.
        assert_eq!(fetch(&dir, &jazz.album.id, &here).await.unwrap(), fetched);

        // A folder by that name with something else in it stays as it is.
        let other = scratch("other");
        fs::create_dir_all(other.join("Queen/Jazz")).unwrap();
        fs::write(other.join("Queen/Jazz/notes.txt"), b"mine").unwrap();
        assert_eq!(
            fetch(&dir, &jazz.album.id, &other).await.unwrap(),
            other.join("Queen").join("Jazz (2)")
        );

        // Stopped before the end, then abandoned: none of it stays.
        fs::write(fetched.join(MARKER), &jazz.album.id).unwrap();
        remove_incomplete(&[other.clone(), here.clone()], &jazz.album.id);
        assert!(!here.join("Queen").exists());
        assert!(other.join("Queen/Jazz/notes.txt").exists());

        // Through a folder of its own first, as on Android, there's no marker.
        let phone = scratch("phone");
        let staging = scratch("staging");
        let kept = scratch("kept");
        let through = Staging {
            dir: &staging,
            covers: &kept,
        };
        let staged = fetch_through(&dir, &jazz.album.id, &phone, Some(through))
            .await
            .unwrap();
        assert_eq!(staged, phone.join("Queen").join("Jazz"));
        let mut names: Vec<_> = fs::read_dir(&staged)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["01.wav", "02.wav", "cover.png"]);
        assert_eq!(
            fs::read_dir(&staging).unwrap().count(),
            0,
            "nothing left there"
        );

        let gone = fetch(&dir, "local-0000000000000000", &here).await;
        assert!(matches!(gone, Err(Error::Refused(_))));
    }

    #[tokio::test]
    async fn brings_the_tracks_added_to_an_album_fetched() {
        let (dir, music, _library) = device_with_an_album();
        let album = local::shared(&dir)[0].album.id.clone();
        let here = scratch("here");
        let fetched = fetch(&dir, &album, &here).await.unwrap();
        let first = fs::metadata(fetched.join("01.wav"))
            .unwrap()
            .modified()
            .unwrap();

        song(
            &music.join("Queen/Jazz/03.wav"),
            "Jealousy",
            "Jazz",
            "Queen",
            3,
            None,
        );
        let started = std::time::Instant::now();
        while local::shared(&dir)[0].files.len() < 4 {
            assert!(started.elapsed() < WAIT, "the track added shows");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }

        let (mut calling, mut answering) = connected().await;
        let answerer_dir = dir.clone();
        let answering = tokio::spawn(async move { answer(&mut answering, &answerer_dir).await });
        update(&mut calling, &album, &fetched, None, |_| {})
            .await
            .unwrap();
        drop(calling);
        answering.await.unwrap().unwrap();
        assert_eq!(
            fs::read(fetched.join("03.wav")).unwrap(),
            fs::read(music.join("Queen/Jazz/03.wav")).unwrap()
        );
        let unchanged = fs::metadata(fetched.join("01.wav"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(first, unchanged, "what was there stays");
        assert!(!fetched.join(MARKER).exists());

        // Removed from here: all of it, but the user's own file beside it.
        fs::write(here.join("Queen/notes.txt"), b"mine").unwrap();
        let here_dir = scratch("here-library");
        let (tell, changes) = mpsc::channel();
        let library = LocalLibrary::new(here_dir.clone(), move || {
            let _ = tell.send(());
        });
        library.set_folders(vec![here.clone()]);
        while library.is_empty() {
            changes.recv_timeout(WAIT).expect("the copy shows");
        }
        super::super::received::remove_from(
            &album,
            &fetched,
            &here_dir,
            std::slice::from_ref(&here),
        )
        .unwrap();
        assert!(!fetched.exists());
        assert!(here.join("Queen/notes.txt").exists());
        fs::remove_file(here.join("Queen/notes.txt")).unwrap();
        super::super::received::remove_from(
            &album,
            &fetched,
            &here_dir,
            std::slice::from_ref(&here),
        )
        .unwrap();
        assert!(!here.join("Queen").exists());
    }

    #[test]
    fn makes_names_safe_anywhere() {
        assert_eq!(safe_name("AC/DC"), "AC_DC");
        assert_eq!(safe_name("What? Why: \"Now\""), "What_ Why_ _Now_");
        assert_eq!(safe_name(".."), "_");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name("Vol. 2."), "Vol. 2");
        assert_eq!(safe_name(""), "_");
        assert_eq!(numbered("CD1/01.flac", 2), "CD1/01 (2).flac");
        assert_eq!(numbered("README", 3), "README (3)");
    }
}
