//! The albums in the user's own files, in the folders they picked on the phone: see
//! [`pochette_core::local`]. They show among the user's albums, and play from their files.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use pochette_core::local::{self, LocalLibrary};

use crate::{Pochette, Stream, lock};

/// What Kotlin hears of when the local albums change: see [`Pochette::observe_local`].
#[uniffi::export(foreign)]
pub trait LocalObserver: Send + Sync {
    /// The local albums changed: what shows them should ask again.
    fn local_changed(&self);
}

/// Who hears of the local albums' changes, if anyone: shared with the library's thread.
pub(crate) type LocalObservers = Arc<Mutex<Option<Arc<dyn LocalObserver>>>>;

/// The library, keeping what it read in `dir`, telling `observers` of its changes.
pub(crate) fn library(dir: PathBuf, observers: LocalObservers) -> LocalLibrary {
    LocalLibrary::new(dir, move || {
        let observer = lock(&observers).clone();
        if let Some(observer) = observer {
            observer.local_changed();
        }
    })
}

/// Whether the album with this id is from the user's own files.
#[uniffi::export]
#[must_use]
pub fn is_local_album(id: &str) -> bool {
    local::is_local(id)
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

    /// Tell `observer` when the local albums change, until another observer replaces it, or
    /// none.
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
}
