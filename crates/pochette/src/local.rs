//! The albums in the user's own files: see [`pochette_core::local`]. One library for the
//! app, looking in the folders the settings name. With the albums of the user's other
//! devices, which they can fetch: see [`pochette_core::sync::catalog`].

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, PoisonError, RwLock},
};

use pochette_core::{
    local::LocalLibrary,
    sync::catalog::{self, RemoteAlbum},
};
use tokio::sync::watch;

pub use pochette_core::local::{is_local, is_local_track};

struct Local {
    library: LocalLibrary,
    /// Counts the changes, for whoever follows them.
    changes: Arc<watch::Sender<u64>>,
    /// The other devices' albums that aren't here, once read, until they change.
    remote: Arc<RwLock<Option<Vec<RemoteAlbum>>>>,
    /// Watches the other devices' albums, while it's kept.
    _watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

static LOCAL: OnceLock<Local> = OnceLock::new();

fn local() -> &'static Local {
    LOCAL.get_or_init(|| {
        let changes = Arc::new(watch::Sender::new(0));
        let remote = Arc::new(RwLock::new(None));
        // Either changing changes which of the others' albums are here.
        let on_change = {
            let (changes, remote) = (Arc::clone(&changes), Arc::clone(&remote));
            move || {
                *remote.write().unwrap_or_else(PoisonError::into_inner) = None;
                changes.send_modify(|count| *count += 1);
            }
        };
        let library = LocalLibrary::new(
            crate::covers::app_cache_dir().join("local"),
            on_change.clone(),
        );
        library.set_folders(crate::settings::Settings::load().library_folders);
        let watcher = catalog::watch(&pochette_core::sync::peers_dir(), on_change);
        Local {
            library,
            changes,
            remote,
            _watcher: Mutex::new(watcher),
        }
    })
}

/// The library, looking in the folders the settings name from the first call on.
pub fn library() -> &'static LocalLibrary {
    &local().library
}

/// Changes each time the local albums do, or the other devices'.
pub fn changes() -> watch::Receiver<u64> {
    local().changes.subscribe()
}

/// Look in `folders` from now on.
pub fn set_folders(folders: Vec<PathBuf>) {
    library().set_folders(folders);
}

/// The albums of the user's other devices that aren't here, with their tracks.
pub fn remote_albums() -> Vec<RemoteAlbum> {
    let local = local();
    if let Some(albums) = &*local.remote.read().unwrap_or_else(PoisonError::into_inner) {
        return albums.clone();
    }
    let albums = catalog::remote_albums(&pochette_core::sync::peers_dir(), |id| {
        local.library.album(id).is_some()
    });
    *local.remote.write().unwrap_or_else(PoisonError::into_inner) = Some(albums.clone());
    albums
}

/// Whether the album with this id is on another device, and not here.
pub fn is_remote(id: &str) -> bool {
    is_local(id) && library().album(id).is_none()
}

/// The album with this id on another device, if it isn't here.
pub fn remote(id: &str) -> Option<RemoteAlbum> {
    remote_albums()
        .into_iter()
        .find(|remote| remote.album.id == id)
}

/// `album`, as the play history keeps it, with its cover for one of the user's own: the
/// history keeps none, as each device has its own, here or on another device.
pub fn with_cover(mut album: qobuz::models::Album) -> qobuz::models::Album {
    if is_local(&album.id) {
        let image = library()
            .album(&album.id)
            .map(|here| here.image)
            .or_else(|| remote(&album.id).map(|there| there.album.image));
        if let Some(image) = image {
            album.image = image;
        }
    }
    album
}

/// The album with this id, with its tracks: from the user's files for a local one, else from
/// Qobuz.
pub async fn album(client: &qobuz::Client, id: &str) -> qobuz::Result<qobuz::models::Album> {
    if !is_local(id) {
        return client.album(id).await;
    }
    library()
        .album(id)
        .ok_or_else(|| qobuz::Error::UnexpectedResponse(crate::i18n::tr!("album-local-gone")))
}
