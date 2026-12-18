//! Albums from the user's own files, in the library folders they picked: read from their tags,
//! as Jellyfin does, and kept up to date as the folders change.
//!
//! They're albums as Qobuz's are, [`Album`]s with ids of their own ([`is_local`]), so the apps
//! sort, filter, show and play them as they do the others; each track plays from its file
//! ([`LocalLibrary::file`]). Qobuz never hears of them.

mod group;
mod scan;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

use lofty::{config::ParseOptions, file::TaggedFileExt, picture::PictureType, probe::Probe};
use notify::{EventKind, RecursiveMode, Watcher, event::ModifyKind};
use qobuz::{
    FileUrl,
    models::{Album, AlbumImage},
};

use group::{CoverSource, LocalAlbum};
use scan::Index;
pub use scan::{INCOMPLETE, is_audio};

/// In the library's folder, the covers of albums from other devices that the system wouldn't
/// take beside their tracks, by album id: see [`crate::sync::transfer::Staging`].
pub const RECEIVED: &str = "received";

/// What local albums' ids start with: Qobuz's never do.
pub const ALBUM_PREFIX: &str = "local-";

/// Set in local tracks' ids, and never in Qobuz's, which fit in 32 bits.
const TRACK_BIT: u64 = 1 << 63;

/// How long the folders must stay still before they're scanned again: copying an album
/// changes them many times.
const SETTLE: Duration = Duration::from_millis(1500);

/// How long a scan can be put off while the folders keep changing.
const MAX_WAIT: Duration = Duration::from_secs(10);

/// Whether the album with this id is a local one.
#[must_use]
pub fn is_local(album_id: &str) -> bool {
    album_id.starts_with(ALBUM_PREFIX)
}

/// Whether the track with this id is a local one.
#[must_use]
pub const fn is_local_track(track_id: u64) -> bool {
    track_id & TRACK_BIT != 0
}

/// The albums in the library folders. Scans and watches in a thread of its own.
pub struct LocalLibrary {
    shared: Arc<Shared>,
    requests: mpsc::Sender<Request>,
}

struct Shared {
    /// Where what was read is kept, and the covers.
    dir: PathBuf,
    state: RwLock<State>,
    /// Called on the library's thread when the albums changed.
    on_change: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    /// Without their tracks, as the apps list them, most recently added first.
    list: Vec<Album>,
    /// With their tracks, by id.
    albums: HashMap<String, Album>,
    /// Each track's file, by the track's id.
    files: HashMap<u64, PathBuf>,
}

enum Request {
    Folders(Vec<PathBuf>),
    Rescan,
}

impl LocalLibrary {
    /// The library, keeping what it read and the covers in `dir`, calling `on_change` from
    /// its own thread when the albums changed. It has none until [`LocalLibrary::set_folders`].
    pub fn new(dir: PathBuf, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            dir,
            state: RwLock::default(),
            on_change: Box::new(on_change),
        });
        let (requests, receiver) = mpsc::channel();
        let worker = Worker {
            shared: Arc::clone(&shared),
            requests: requests.clone(),
            folders: Vec::new(),
            watcher: None,
            index: Index::new(),
            covers: Vec::new(),
        };
        let spawned = std::thread::Builder::new()
            .name("pochette-local".into())
            .spawn(move || worker.run(&receiver));
        if let Err(err) = spawned {
            tracing::warn!("cannot look at the library folders: {err}");
        }
        Self { shared, requests }
    }

    /// Look in `folders`, and in nothing else, from now on.
    pub fn set_folders(&self, folders: Vec<PathBuf>) {
        let _ = self.requests.send(Request::Folders(folders));
    }

    /// Look at the folders again, as when the app comes back: changes may have been missed.
    pub fn rescan(&self) {
        let _ = self.requests.send(Request::Rescan);
    }

    /// The albums, without their tracks, most recently added first.
    #[must_use]
    pub fn albums(&self) -> Vec<Album> {
        self.read(|state| state.list.clone())
    }

    /// Whether there are local albums.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.read(|state| state.list.is_empty())
    }

    /// An album, with its tracks.
    #[must_use]
    pub fn album(&self, id: &str) -> Option<Album> {
        self.read(|state| state.albums.get(id).cloned())
    }

    /// The file a local track plays from.
    #[must_use]
    pub fn file(&self, track_id: u64) -> Option<PathBuf> {
        self.read(|state| state.files.get(&track_id).cloned())
    }

    /// Where a local track plays from, as Qobuz says it of its streams: its file's address,
    /// in the quality the file has.
    #[must_use]
    pub fn stream(&self, track_id: u64) -> Option<FileUrl> {
        let path = self.file(track_id)?;
        let track = self.read(|state| {
            state
                .albums
                .values()
                .flat_map(|album| album.tracks.iter().flat_map(|page| &page.items))
                .find(|track| track.id == track_id)
                .cloned()
        })?;
        Some(FileUrl {
            url: url::Url::from_file_path(&path).ok()?.to_string(),
            format_id: 0,
            mime_type: None,
            sampling_rate: track.maximum_sampling_rate,
            bit_depth: track.maximum_bit_depth,
            blob: None,
            sample: false,
        })
    }

    fn read<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        f(&self
            .shared
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

/// Scans, on the library's thread.
struct Worker {
    shared: Arc<Shared>,
    /// For the watcher, which asks for scans.
    requests: mpsc::Sender<Request>,
    folders: Vec<PathBuf>,
    watcher: Option<notify::RecommendedWatcher>,
    index: Index,
    /// Where each album's cover came from, as last published: covers change on their own.
    covers: Vec<(String, Option<PathBuf>)>,
}

impl Worker {
    fn run(mut self, requests: &mpsc::Receiver<Request>) {
        self.index = self.load_index();
        while let Ok(request) = requests.recv() {
            self.handle(request);
            // Until the folders settle, or for as long as can be.
            let started = Instant::now();
            loop {
                match requests.recv_timeout(SETTLE) {
                    Ok(request) => self.handle(request),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if started.elapsed() > MAX_WAIT {
                    break;
                }
            }
            self.scan();
        }
    }

    fn handle(&mut self, request: Request) {
        if let Request::Folders(folders) = request {
            if folders == self.folders {
                return;
            }
            self.folders = folders;
            self.watch();
            // What was read before shows at once, until the scan's done.
            let index: Index = self
                .index
                .iter()
                .filter(|(path, _)| self.folders.iter().any(|folder| path.starts_with(folder)))
                .map(|(path, info)| (path.clone(), info.clone()))
                .collect();
            if self.publish(&index) {
                (self.shared.on_change)();
            }
        }
    }

    /// Watch the folders, and only them.
    fn watch(&mut self) {
        self.watcher = None;
        if self.folders.is_empty() {
            return;
        }
        let requests = self.requests.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // Reading the files is no change; their times changing isn't either.
            let changed = event.is_ok_and(|event| {
                !matches!(
                    event.kind,
                    EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_))
                )
            });
            if changed {
                let _ = requests.send(Request::Rescan);
            }
        });
        let mut watcher = match watcher {
            Ok(watcher) => watcher,
            Err(err) => {
                tracing::warn!("cannot watch the library folders: {err}");
                return;
            }
        };
        for folder in &self.folders {
            if let Err(err) = watcher.watch(folder, RecursiveMode::Recursive) {
                tracing::warn!("cannot watch {}: {err}", folder.display());
            }
        }
        self.watcher = Some(watcher);
    }

    fn scan(&mut self) {
        let index = scan::scan(&self.folders, &self.index);
        let changed = index != self.index;
        if changed {
            self.index = index;
            self.save_index();
        }
        let index = std::mem::take(&mut self.index);
        let published = self.publish(&index);
        self.index = index;
        if changed || published {
            (self.shared.on_change)();
        }
    }

    /// Show `index`'s albums. Whether they changed since last time: their files, or their
    /// covers.
    fn publish(&mut self, index: &Index) -> bool {
        let albums = group::albums(index);
        let covers: Vec<(String, Option<PathBuf>)> = albums
            .iter()
            .map(|album| (album.album.id.clone(), self.cover(album)))
            .collect();
        let mut state = State::default();
        for (
            LocalAlbum {
                mut album, files, ..
            },
            (_, cover),
        ) in albums.into_iter().zip(&covers)
        {
            if let Some(cover) = cover {
                let uri = format!("file://{}", cover.display());
                album.image = AlbumImage {
                    thumbnail: Some(uri.clone()),
                    small: Some(uri.clone()),
                    large: Some(uri),
                };
            }
            state.list.push(Album {
                tracks: None,
                ..album.clone()
            });
            state.files.extend(files);
            state.albums.insert(album.id.clone(), album);
        }
        self.prune_covers(&covers);
        let changed = covers != self.covers;
        self.covers = covers;
        *self
            .shared
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = state;
        changed
    }

    fn covers_dir(&self) -> PathBuf {
        self.shared.dir.join("covers")
    }

    /// The album's cover, put in the covers' folder from where it comes, unless it's there
    /// already: named after the album and the time its source changed, so that a new cover
    /// has a new address. `None` when there's none.
    fn cover(&self, album: &LocalAlbum) -> Option<PathBuf> {
        // Kept apart, from another device: as it shows there, before a track's own picture.
        if !matches!(album.cover_source, Some(CoverSource::Image(_)))
            && let Some(kept) =
                crate::sync::transfer::kept_cover(&self.shared.dir.join(RECEIVED), &album.album.id)
        {
            return Some(kept);
        }
        let source = album.cover_source.as_ref()?;
        let (CoverSource::Image(path) | CoverSource::Embedded(path)) = source;
        let cover = cover_file(&self.covers_dir(), album)?;
        // Empty: there's no picture in that track, as last read.
        if let Ok(metadata) = fs::metadata(&cover) {
            return (metadata.len() > 0).then_some(cover);
        }
        let bytes = match source {
            CoverSource::Image(path) => fs::read(path).ok()?,
            CoverSource::Embedded(path) => embedded_picture(path).unwrap_or_default(),
        };
        if let Err(err) =
            fs::create_dir_all(self.covers_dir()).and_then(|()| fs::write(&cover, &bytes))
        {
            tracing::warn!("cannot keep the cover of {}: {err}", path.display());
            return None;
        }
        (!bytes.is_empty()).then_some(cover)
    }

    /// Remove the covers no album has any more.
    fn prune_covers(&self, covers: &[(String, Option<PathBuf>)]) {
        let kept: HashSet<&Path> = covers
            .iter()
            .filter_map(|(_, cover)| cover.as_deref())
            .collect();
        let ids: HashSet<&str> = covers
            .iter()
            .map(|(id, _)| id.trim_start_matches(ALBUM_PREFIX))
            .collect();
        let Ok(entries) = fs::read_dir(self.covers_dir()) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.split('-').next().unwrap_or_default();
            // An empty marker stays while its album does.
            let marker = entry.metadata().is_ok_and(|metadata| metadata.len() == 0);
            if !(kept.contains(path.as_path()) || marker && ids.contains(id)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn index_path(&self) -> PathBuf {
        self.shared.dir.join("index.json")
    }

    fn load_index(&self) -> Index {
        fs::read(self.index_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save_index(&self) {
        let path = self.index_path();
        let part = path.with_extension("json.part");
        let written = serde_json::to_vec(&self.index)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                fs::create_dir_all(&self.shared.dir)?;
                fs::write(&part, bytes)?;
                fs::rename(&part, &path)
            });
        if let Err(err) = written {
            tracing::warn!("cannot keep what the library folders hold: {err}");
        }
    }
}

/// Where the library puts `album`'s cover, in `covers_dir`: named after the album and the
/// time its source changed, so that a new cover has a new name.
fn cover_file(covers_dir: &Path, album: &LocalAlbum) -> Option<PathBuf> {
    let (CoverSource::Image(path) | CoverSource::Embedded(path)) = album.cover_source.as_ref()?;
    let modified = fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let id = album.album.id.trim_start_matches(ALBUM_PREFIX);
    Some(covers_dir.join(format!("{id}-{modified}")))
}

/// A local album, as another device gets it: see [`shared`].
#[derive(Debug, Clone)]
pub struct SharedAlbum {
    /// With its tracks, without its cover.
    pub album: Album,
    /// The folder it's in, whose layout its files keep.
    pub folder: PathBuf,
    /// Its tracks' files, in order, and its cover's when it's an image beside them.
    pub files: Vec<PathBuf>,
    /// Its cover, as the library took it out, if it did.
    pub cover: Option<PathBuf>,
}

/// The local albums, as the library keeping what it read in `dir` last saw them: read from
/// there, never scanned, as by the desktop's sync service, which runs apart from the app.
#[must_use]
pub fn shared(dir: &Path) -> Vec<SharedAlbum> {
    let Some(index) = fs::read(dir.join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Index>(&bytes).ok())
    else {
        return Vec::new();
    };
    let covers_dir = dir.join("covers");
    group::albums(&index)
        .into_iter()
        .map(|local| {
            let cover = cover_file(&covers_dir, &local)
                .filter(|cover| fs::metadata(cover).is_ok_and(|metadata| metadata.len() > 0));
            let mut files: Vec<PathBuf> = local
                .album
                .tracks
                .iter()
                .flat_map(|page| &page.items)
                .filter_map(|track| local.files.get(&track.id).cloned())
                .collect();
            if let Some(CoverSource::Image(image)) = &local.cover_source {
                files.push(image.clone());
            }
            SharedAlbum {
                album: local.album,
                folder: local.folder,
                files,
                cover,
            }
        })
        .collect()
}

/// The picture inside the audio file at `path`: its front cover, else the first.
fn embedded_picture(path: &Path) -> Option<Vec<u8>> {
    let file = Probe::open(path)
        .ok()?
        .options(ParseOptions::new().read_properties(false))
        .read()
        .ok()?;
    let pictures: Vec<_> = file
        .tags()
        .iter()
        .flat_map(lofty::tag::Tag::pictures)
        .collect();
    let picture = pictures
        .iter()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())?;
    Some(picture.data().to_vec())
}

#[cfg(test)]
pub(crate) mod tests;
