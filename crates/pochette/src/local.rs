//! The albums in the user's own files: see [`pochette_core::local`]. One library for the
//! app, looking in the folders the settings name.

use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use pochette_core::local::LocalLibrary;
use tokio::sync::watch;

pub use pochette_core::local::{is_local, is_local_track};

struct Local {
    library: LocalLibrary,
    /// Counts the changes, for whoever follows them.
    changes: Arc<watch::Sender<u64>>,
}

static LOCAL: OnceLock<Local> = OnceLock::new();

fn local() -> &'static Local {
    LOCAL.get_or_init(|| {
        let changes = Arc::new(watch::Sender::new(0));
        let told = Arc::clone(&changes);
        let library = LocalLibrary::new(crate::covers::app_cache_dir().join("local"), move || {
            told.send_modify(|count| *count += 1);
        });
        library.set_folders(crate::settings::Settings::load().library_folders);
        Local { library, changes }
    })
}

/// The library, looking in the folders the settings name from the first call on.
pub fn library() -> &'static LocalLibrary {
    &local().library
}

/// Changes each time the local albums do.
pub fn changes() -> watch::Receiver<u64> {
    local().changes.subscribe()
}

/// Look in `folders` from now on.
pub fn set_folders(folders: Vec<PathBuf>) {
    library().set_folders(folders);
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
