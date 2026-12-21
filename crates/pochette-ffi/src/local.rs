//! The albums in the user's own files, in the folders they picked on the phone: see
//! [`pochette_core::local`]. They show among the user's albums, and play from their files.
//! With those of the user's other devices, which they can fetch: see
//! [`pochette_core::sync::catalog`].

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, RwLock},
};

use pochette_core::{
    local::{self, LocalLibrary},
    sync::{
        self as core_sync,
        catalog::{self, RemoteAlbum},
        channel::Error,
    },
};

use qobuz::models::Album;

use crate::{
    Inner, Pochette, PochetteError, Result, Stream, downloads::DownloadProgress, lock, run,
};

/// What Kotlin hears of when the local albums change: see [`Pochette::observe_local`].
#[uniffi::export(foreign)]
pub trait LocalObserver: Send + Sync {
    /// The local albums changed, or those of the other devices: what shows them should ask
    /// again.
    fn local_changed(&self);
}

/// Who hears of the local albums' changes, if anyone: shared with the library's thread.
pub(crate) type LocalObservers = Arc<Mutex<Option<Arc<dyn LocalObserver>>>>;

/// The other devices' albums that aren't here, once read, until they or the local ones change.
pub(crate) type RemoteAlbums = Arc<RwLock<Option<Vec<RemoteAlbum>>>>;

/// What to do when the local albums change, or the other devices': forget which of theirs
/// aren't here, and tell `observers`.
fn on_change(observers: LocalObservers, remote: RemoteAlbums) -> impl Fn() + Clone + Send + Sync {
    move || {
        *remote.write().unwrap_or_else(PoisonError::into_inner) = None;
        let observer = lock(&observers).clone();
        if let Some(observer) = observer {
            observer.local_changed();
        }
    }
}

/// The library, keeping what it read in `dir`, telling `observers` of its changes.
pub(crate) fn library(
    dir: PathBuf,
    observers: LocalObservers,
    remote: RemoteAlbums,
) -> LocalLibrary {
    LocalLibrary::new(dir, on_change(observers, remote))
}

/// Watch the other devices' albums, telling `observers` of their changes, for as long as
/// what this returns is kept.
pub(crate) fn watch_remote(
    observers: LocalObservers,
    remote: RemoteAlbums,
) -> Option<notify::RecommendedWatcher> {
    catalog::watch(&core_sync::peers_dir(), on_change(observers, remote))
}

/// Where albums from other devices come before they move to a library folder, all there:
/// Android lets an app put only audio files in the music folders.
fn staging() -> PathBuf {
    pochette_core::platform().cache_dir.join("incoming")
}

/// Where their covers go when Android won't take them beside the tracks: where the local
/// library looks.
fn kept_covers() -> PathBuf {
    pochette_core::platform()
        .cache_dir
        .join("local")
        .join(local::RECEIVED)
}

/// Have the tracks added to the albums received come as these do, through the staging
/// folder, and the library look again once they're here.
pub(crate) fn receive_through_staging(inner: &Arc<Inner>) {
    let Ok(engine) = &inner.engine else {
        return;
    };
    let inner = Arc::downgrade(inner);
    engine.set_receiving(core_sync::Receiving {
        staging: Some((staging(), kept_covers())),
        on_received: Box::new(move || {
            if let Some(inner) = inner.upgrade() {
                inner.local.rescan();
            }
        }),
    });
}

/// Whether an error of this kind is the network's, which may go away.
fn is_network(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind;

    matches!(
        kind,
        ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::BrokenPipe
            | ErrorKind::TimedOut
            | ErrorKind::UnexpectedEof
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
            | ErrorKind::AddrNotAvailable
    )
}

/// Whether the album with this id is from the user's own files, here or on another device.
#[uniffi::export]
#[must_use]
pub fn is_local_album(id: &str) -> bool {
    local::is_local(id)
}

impl Inner {
    /// The albums of the user's other devices that aren't here, with their tracks.
    pub(crate) fn remote_albums(&self) -> Vec<RemoteAlbum> {
        if let Some(albums) = &*self.remote.read().unwrap_or_else(PoisonError::into_inner) {
            return albums.clone();
        }
        let albums =
            catalog::remote_albums(&core_sync::peers_dir(), |id| self.local.album(id).is_some());
        *self.remote.write().unwrap_or_else(PoisonError::into_inner) = Some(albums.clone());
        albums
    }

    /// `album`, as the play history keeps it, with its cover for one of the user's own: the
    /// history keeps none, as each device has its own, here or on another device.
    pub(crate) fn with_cover(&self, mut album: Album) -> Album {
        if local::is_local(&album.id) {
            let image = self
                .local
                .album(&album.id)
                .map(|here| here.image)
                .or_else(|| self.remote_album(&album.id).map(|there| there.album.image));
            if let Some(image) = image {
                album.image = image;
            }
        }
        album
    }

    /// The album with this id on another device, if it isn't here.
    pub(crate) fn remote_album(&self, id: &str) -> Option<RemoteAlbum> {
        if !local::is_local(id) {
            return None;
        }
        self.remote_albums()
            .into_iter()
            .find(|remote| remote.album.id == id)
    }
}

#[uniffi::export]
impl Pochette {
    /// Look for albums in `folders`, paths on the phone, and in nothing else, from now on.
    pub fn set_local_folders(&self, folders: Vec<String>) {
        self.inner
            .local
            .set_folders(folders.into_iter().map(PathBuf::from).collect());
    }

    /// Look at the folders again, as when the app comes back: changes may have been missed.
    pub fn rescan_local(&self) {
        self.inner.local.rescan();
    }

    /// Whether there are albums in the user's own files.
    #[must_use]
    pub fn has_local_albums(&self) -> bool {
        !self.inner.local.is_empty()
    }

    /// Whether the user's other devices have albums of their own that aren't here.
    #[must_use]
    pub fn has_remote_albums(&self) -> bool {
        !self.inner.remote_albums().is_empty()
    }

    /// Whether the album with this id is on another device, and not here: it plays once
    /// fetched.
    #[must_use]
    pub fn is_remote_album(&self, id: &str) -> bool {
        local::is_local(id) && self.inner.local.album(id).is_none()
    }

    /// Tell `observer` when the local albums change, or those of the other devices, until
    /// another observer replaces it, or none.
    pub fn observe_local(&self, observer: Option<Arc<dyn LocalObserver>>) {
        *lock(&self.inner.local_observer) = observer;
    }

    /// Where a local track plays from: its file. `None` for any other track, or once its file
    /// is gone.
    #[must_use]
    pub fn local_stream(&self, track_id: u64) -> Option<Stream> {
        if !local::is_local_track(track_id) {
            return None;
        }
        let mut stream = Stream::new(track_id, self.inner.local.stream(track_id)?);
        stream.local = true;
        Some(stream)
    }

    /// Remove what came of album `album_id`, fetched into one of the library folders
    /// `folders` and stopped before the end.
    pub fn discard_fetch(&self, album_id: &str, folders: Vec<String>) {
        let folders: Vec<PathBuf> = folders.into_iter().map(PathBuf::from).collect();
        core_sync::transfer::remove_incomplete(&folders, album_id);
        core_sync::transfer::remove_staged(&staging(), album_id);
    }

    /// Whether album `album_id` came from another device, and is here: its copy can be
    /// removed.
    #[must_use]
    pub fn is_received_album(&self, album_id: &str) -> bool {
        self.inner.local.album(album_id).is_some()
            && core_sync::received::folder(album_id).is_some()
    }

    /// Remove album `album_id`, which came from another device, from the phone: its files,
    /// and the folders that leaves empty in the library folders `folders`. It shows again
    /// as on that device, if it still is.
    ///
    /// # Errors
    ///
    /// When it can't all be removed.
    pub fn remove_received_album(&self, album_id: &str, folders: Vec<String>) -> Result<()> {
        let folders: Vec<PathBuf> = folders.into_iter().map(PathBuf::from).collect();
        let local_dir = pochette_core::platform().cache_dir.join("local");
        core_sync::received::remove(album_id, &local_dir, &folders).map_err(|err| {
            PochetteError::Failed {
                message: format!("Can't remove the album: {err}"),
            }
        })?;
        core_sync::transfer::remove_staged(&staging(), album_id);
        if let Some(cover) = core_sync::transfer::kept_cover(&kept_covers(), album_id) {
            let _ = std::fs::remove_file(cover);
        }
        self.inner.local.rescan();
        Ok(())
    }

    /// Fetch album `album_id` from device `device_id` into the library folder `folder`, a
    /// path on the phone, telling `progress` how it goes: see [`core_sync::transfer`]. One
    /// that stopped picks up where it was. Cancel the call to stop it.
    pub async fn fetch_album(
        &self,
        device_id: String,
        album_id: String,
        folder: String,
        progress: Arc<dyn DownloadProgress>,
    ) -> Result<()> {
        let inner = Arc::clone(&self.inner);
        run(async move {
            let engine = inner.start_syncing().await?;
            engine
                .fetch(
                    &device_id,
                    &album_id,
                    Path::new(&folder),
                    Some(core_sync::transfer::Staging {
                        dir: &staging(),
                        covers: &kept_covers(),
                    }),
                    |fraction| progress.progress(fraction),
                )
                .await
                .map_err(|err| {
                    let message = err.to_string();
                    // To try again later, unlike a folder it can't write in.
                    let network = match &err {
                        Error::Io(err) => is_network(err.kind()),
                        Error::Timeout | Error::Closed | Error::Unreachable(_) => true,
                        _ => false,
                    };
                    if network {
                        PochetteError::Network { message }
                    } else {
                        PochetteError::Failed { message }
                    }
                })?;
            inner.local.rescan();
            Ok(())
        })
        .await
    }
}
