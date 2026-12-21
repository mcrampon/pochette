//! What albums of their own the devices have, for the others to show and fetch: each device
//! tells the paired ones its local albums, with their tracks, and gives them the covers they
//! lack. Each keeps the others' in the cache, in `peers/<device id>.json`, and their covers
//! in `peers/covers/`.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use qobuz::models::{Album, AlbumImage};
use serde::{Deserialize, Serialize};

use super::{
    channel::{Channel, Error, Result},
    device,
    protocol::{Message, REPLY_TIMEOUT},
};
use crate::local;

/// The most albums sent at once.
const PAGE: usize = 100;

/// The biggest cover sent: a scan of a booklet isn't worth it.
const MAX_COVER: u64 = 8 << 20;

/// One of a device's albums.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// With its tracks, without its cover.
    pub album: Album,
    /// Its cover's name, to ask for it: a new cover has a new name.
    #[serde(default)]
    pub cover: Option<String>,
}

/// A device's albums, as another keeps them.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// The device's name.
    name: String,
    digest: String,
    albums: Vec<Entry>,
}

/// An album on another device.
#[derive(Debug, Clone)]
pub struct RemoteAlbum {
    /// With its tracks, and its cover from the cache, if it came.
    pub album: Album,
    /// The device's id, to fetch it from.
    pub device_id: String,
    /// The device's name.
    pub device: String,
}

/// This device's albums, from the local library keeping what it read in `local_dir`, and
/// their covers' files, by name.
fn own(local_dir: &Path) -> (Vec<Entry>, HashMap<String, PathBuf>) {
    let mut covers = HashMap::new();
    let entries = local::shared(local_dir)
        .into_iter()
        .map(|shared| {
            let cover = shared.cover.and_then(|path| {
                let name = path.file_name()?.to_str()?.to_owned();
                covers.insert(name.clone(), path);
                Some(name)
            });
            Entry {
                album: shared.album,
                cover,
            }
        })
        .collect();
    (entries, covers)
}

fn digest(entries: &[Entry]) -> String {
    device::digest(&serde_json::to_string(entries).unwrap_or_default())
}

fn unexpected(what: &str, got: &Message) -> Error {
    Error::Protocol(format!("expected {what}, got {got:?}"))
}

/// Tell the device that called what albums this one has, from the local library keeping
/// what it read in `local_dir`, and give it the covers it asks for.
pub async fn answer(channel: &mut Channel<Message>, local_dir: &Path) -> Result<()> {
    let known = match channel.recv(REPLY_TIMEOUT).await? {
        Message::Catalog { known } => known,
        other => return Err(unexpected("a catalog request", &other)),
    };
    let (entries, covers) = own(local_dir);
    let digest = digest(&entries);
    if known.as_deref() == Some(digest.as_str()) {
        channel.send(&Message::CatalogUnchanged).await?;
    } else if entries.is_empty() {
        channel
            .send(&Message::Albums {
                digest,
                albums: Vec::new(),
                last: true,
            })
            .await?;
    } else {
        let mut pages = entries.chunks(PAGE).peekable();
        while let Some(page) = pages.next() {
            channel
                .send(&Message::Albums {
                    digest: digest.clone(),
                    albums: page.to_vec(),
                    last: pages.peek().is_none(),
                })
                .await?;
        }
    }
    loop {
        match channel.recv(REPLY_TIMEOUT).await? {
            Message::Cover { name } => {
                let data = covers
                    .get(&name)
                    .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_COVER))
                    .and_then(|path| fs::read(path).ok())
                    .map(|bytes| STANDARD.encode(bytes));
                channel.send(&Message::Picture { data }).await?;
            }
            Message::Done => return Ok(()),
            other => return Err(unexpected("a cover request", &other)),
        }
    }
}

/// Ask the device that answered, `id`, called `name`, what albums it has, and keep them in
/// `peers_dir`, with the covers this one lacks. Whether they changed.
pub async fn ask(
    channel: &mut Channel<Message>,
    peers_dir: &Path,
    id: &str,
    name: &str,
) -> Result<bool> {
    let path = kept_path(peers_dir, id);
    let mut kept = read(&path).unwrap_or_default();
    channel
        .send(&Message::Catalog {
            known: (!kept.digest.is_empty()).then(|| kept.digest.clone()),
        })
        .await?;
    let mut changed = false;
    match channel.recv(REPLY_TIMEOUT).await? {
        Message::CatalogUnchanged => {}
        Message::Albums {
            digest,
            mut albums,
            mut last,
        } => {
            while !last {
                match channel.recv(REPLY_TIMEOUT).await? {
                    Message::Albums {
                        albums: more,
                        last: end,
                        ..
                    } => {
                        albums.extend(more);
                        last = end;
                    }
                    other => return Err(unexpected("albums", &other)),
                }
            }
            kept.digest = digest;
            kept.albums = albums;
            changed = true;
        }
        other => return Err(unexpected("albums", &other)),
    }
    if kept.name != name {
        name.clone_into(&mut kept.name);
        changed = true;
    }
    let covers = peers_dir.join("covers");
    for cover in kept
        .albums
        .iter()
        .filter_map(|entry| entry.cover.as_deref())
    {
        if !is_cover_name(cover) || covers.join(cover).exists() {
            continue;
        }
        channel
            .send(&Message::Cover {
                name: cover.to_owned(),
            })
            .await?;
        let data = match channel.recv(REPLY_TIMEOUT).await? {
            Message::Picture { data } => data,
            other => return Err(unexpected("a cover", &other)),
        };
        // Empty when there's none: not to ask again.
        let bytes = data
            .and_then(|data| STANDARD.decode(data).ok())
            .unwrap_or_default();
        write_whole(&covers.join(cover), &bytes)?;
        changed = true;
    }
    channel.send(&Message::Done).await?;
    // Last, as what the apps watch: see [`watch`].
    if changed {
        write_whole(&path, &serde_json::to_vec(&kept).map_err(io::Error::other)?)?;
        prune_covers(peers_dir);
    }
    Ok(changed)
}

/// The albums of device `id`, kept in `peers_dir`, as last heard, without their covers.
pub(crate) fn albums_of(peers_dir: &Path, id: &str) -> Vec<Album> {
    read(&kept_path(peers_dir, id))
        .map(|kept| kept.albums.into_iter().map(|entry| entry.album).collect())
        .unwrap_or_default()
}

/// Forget the albums of device `id`.
pub fn forget(peers_dir: &Path, id: &str) {
    let _ = fs::remove_file(kept_path(peers_dir, id));
    prune_covers(peers_dir);
}

/// The albums the other devices have, as last heard, kept in `peers_dir`, once each, but
/// those `is_here`: by device, as each listed them.
#[must_use]
pub fn remote_albums(peers_dir: &Path, is_here: impl Fn(&str) -> bool) -> Vec<RemoteAlbum> {
    let covers = peers_dir.join("covers");
    let mut seen = HashSet::new();
    let mut albums = Vec::new();
    for (id, kept) in all_kept(peers_dir) {
        for entry in kept.albums {
            if is_here(&entry.album.id) || !seen.insert(entry.album.id.clone()) {
                continue;
            }
            let mut album = entry.album;
            let cover = entry
                .cover
                .filter(|name| is_cover_name(name))
                .map(|name| covers.join(name))
                .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.len() > 0));
            album.image = cover.map_or_else(AlbumImage::default, |path| {
                let uri = format!("file://{}", path.display());
                AlbumImage {
                    thumbnail: Some(uri.clone()),
                    small: Some(uri.clone()),
                    large: Some(uri),
                }
            });
            albums.push(RemoteAlbum {
                album,
                device_id: id.clone(),
                device: kept.name.clone(),
            });
        }
    }
    albums
}

/// Call `on_change` when the albums of the other devices in `peers_dir` change, or their
/// covers, for as long as what this returns is kept.
pub fn watch(
    peers_dir: &Path,
    on_change: impl Fn() + Send + 'static,
) -> Option<notify::RecommendedWatcher> {
    use notify::{EventKind, RecursiveMode, Watcher};

    if let Err(err) = fs::create_dir_all(peers_dir) {
        tracing::warn!("cannot watch the other devices' albums: {err}");
        return None;
    }
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let changed = event.is_ok_and(|event| {
            matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
            ) && event.paths.iter().any(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
        });
        if changed {
            on_change();
        }
    });
    match watcher.and_then(|mut watcher| {
        watcher.watch(peers_dir, RecursiveMode::NonRecursive)?;
        Ok(watcher)
    }) {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            tracing::warn!("cannot watch the other devices' albums: {err}");
            None
        }
    }
}

/// The catalogs kept, by device id, in the order of their ids.
fn all_kept(peers_dir: &Path) -> Vec<(String, Kept)> {
    let mut all: Vec<(String, Kept)> = fs::read_dir(peers_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let id = name.strip_suffix(".json")?;
            let is_id = id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
            Some((id.to_owned(), read(&entry.path()).filter(|_| is_id)?))
        })
        .collect();
    all.sort_by(|(a, _), (b, _)| a.cmp(b));
    all
}

fn kept_path(peers_dir: &Path, id: &str) -> PathBuf {
    peers_dir.join(format!("{id}.json"))
}

fn read(path: &Path) -> Option<Kept> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Remove the covers no device's albums have any more.
fn prune_covers(peers_dir: &Path) {
    let kept: HashSet<String> = all_kept(peers_dir)
        .into_iter()
        .flat_map(|(_, kept)| kept.albums)
        .filter_map(|entry| entry.cover)
        .collect();
    let Ok(entries) = fs::read_dir(peers_dir.join("covers")) else {
        return;
    };
    for entry in entries.flatten() {
        if !kept.contains(&*entry.file_name().to_string_lossy()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Whether a cover's name, from another device, is one to put in a file's name as it is.
fn is_cover_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Write `bytes` to `path`, whole or not at all.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    fs::write(&part, bytes)?;
    fs::rename(&part, path)
}
