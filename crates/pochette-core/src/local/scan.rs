//! Finding the audio files in the library folders, and reading their tags. What was read is
//! kept, by path, with the file's size and time: a scan only reads the files that changed.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use lofty::{
    config::ParseOptions,
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::{Accessor, ItemKey, Tag},
};
use serde::{Deserialize, Serialize};

/// The kinds of audio files looked at, by extension, in lower case.
const AUDIO: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "aif", "aiff", "wv", "ape", "mpc",
];

/// How deep folders are looked into: deep enough for any library, not so deep that a loop of
/// links goes on for ever.
const MAX_DEPTH: usize = 16;

/// What a file's tags and properties say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileInfo {
    /// When it last changed, in Unix time, and its size: whether it needs reading again.
    pub modified: i64,
    pub size: u64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub composer: Option<String>,
    pub genre: Option<String>,
    pub label: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    /// `YYYY-MM-DD`, or `YYYY` when that's all it says.
    pub date: Option<String>,
    /// `MusicBrainz`'s id of the release it's on: the surest way to tell albums apart.
    pub release_id: Option<String>,
    pub duration_ms: u64,
    pub bit_depth: Option<u8>,
    /// In Hz.
    pub sample_rate: Option<u32>,
    /// `ReplayGain`'s, in dB, and its peaks, where 1 is full scale.
    pub track_gain: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_gain: Option<f64>,
    pub album_peak: Option<f64>,
}

/// Every audio file in the folders, by path, with what it says.
pub type Index = BTreeMap<PathBuf, FileInfo>;

/// The audio files in `folders` and what they say: from `previous` for those unchanged since,
/// read again otherwise. Files that can't be read are left out.
#[must_use]
pub fn scan(folders: &[PathBuf], previous: &Index) -> Index {
    let mut index = Index::new();
    for folder in folders {
        walk(folder, 0, &mut |path, metadata| {
            if index.contains_key(path) {
                return;
            }
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX));
            let size = metadata.len();
            let known = previous
                .get(path)
                .filter(|info| info.modified == modified && info.size == size);
            let info = match known {
                Some(info) => info.clone(),
                None => match read(path) {
                    Ok(info) => FileInfo {
                        modified,
                        size,
                        ..info
                    },
                    Err(err) => {
                        tracing::debug!("cannot read {}: {err}", path.display());
                        return;
                    }
                },
            };
            index.insert(path.to_owned(), info);
        });
    }
    index
}

/// Call `found` with each audio file under `dir`. Hidden files and folders are left out.
fn walk(dir: &Path, depth: usize, found: &mut impl FnMut(&Path, &fs::Metadata)) {
    // An album still coming from another device, not to show until it's all there.
    if depth > MAX_DEPTH || dir.join(INCOMPLETE).exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Hidden, or with a name that isn't text, which the index can't keep.
        if entry
            .file_name()
            .to_str()
            .is_none_or(|name| name.starts_with('.'))
        {
            continue;
        }
        // Through links, to what they point to.
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            walk(&path, depth + 1, found);
        } else if metadata.is_file() && is_audio(&path) {
            found(&path, &metadata);
        }
    }
}

/// In an album's folder while it comes from another device: see
/// [`crate::sync::transfer`].
pub const INCOMPLETE: &str = ".pochette-incomplete";

/// Whether the file at `path` is one the library reads, by its extension.
#[must_use]
pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| AUDIO.contains(&extension.to_ascii_lowercase().as_str()))
}

/// What the file at `path` says, without its pictures.
fn read(path: &Path) -> Result<FileInfo, String> {
    let file = Probe::open(path)
        .map_err(|err| err.to_string())?
        .options(ParseOptions::new().read_cover_art(false))
        .read()
        .map_err(|err| err.to_string())?;
    let properties = file.properties();
    let mut info = FileInfo {
        duration_ms: u64::try_from(properties.duration().as_millis()).unwrap_or(u64::MAX),
        bit_depth: properties.bit_depth(),
        sample_rate: properties.sample_rate(),
        ..FileInfo::default()
    };
    // The main tag first, then the others for what it lacks: an MP3 can have ID3v2 and APE.
    let primary = file.primary_tag();
    let others = file
        .tags()
        .iter()
        .filter(|tag| !primary.is_some_and(|primary| std::ptr::eq(primary, *tag)));
    let tags: Vec<&Tag> = primary.into_iter().chain(others).collect();
    for tag in tags {
        fill(&mut info, tag);
    }
    Ok(info)
}

/// What `tag` says that `info` doesn't yet.
fn fill(info: &mut FileInfo, tag: &Tag) {
    let text = |key: ItemKey| {
        tag.get_string(key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let set = |field: &mut Option<String>, value: Option<String>| {
        if field.is_none() {
            *field = value;
        }
    };
    set(
        &mut info.title,
        tag.title()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
    );
    set(
        &mut info.artist,
        tag.artist()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
    );
    set(
        &mut info.album,
        tag.album()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
    );
    set(
        &mut info.genre,
        tag.genre()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
    );
    set(&mut info.album_artist, text(ItemKey::AlbumArtist));
    set(&mut info.composer, text(ItemKey::Composer));
    set(
        &mut info.label,
        text(ItemKey::Label).or_else(|| text(ItemKey::Publisher)),
    );
    set(&mut info.release_id, text(ItemKey::MusicBrainzReleaseId));
    set(
        &mut info.date,
        tag.date().map(|date| match (date.month, date.day) {
            (Some(month), Some(day)) => format!("{:04}-{month:02}-{day:02}", date.year),
            _ => format!("{:04}", date.year),
        }),
    );
    info.track = info.track.or_else(|| tag.track());
    info.disc = info.disc.or_else(|| tag.disk());
    let number = |key: ItemKey| text(key).as_deref().and_then(decibels);
    info.track_gain = info
        .track_gain
        .or_else(|| number(ItemKey::ReplayGainTrackGain));
    info.track_peak = info
        .track_peak
        .or_else(|| number(ItemKey::ReplayGainTrackPeak));
    info.album_gain = info
        .album_gain
        .or_else(|| number(ItemKey::ReplayGainAlbumGain));
    info.album_peak = info
        .album_peak
        .or_else(|| number(ItemKey::ReplayGainAlbumPeak));
}

/// The number at the start of `value`: -7.08 for "-7.08 dB", 0.98 for "0.988".
fn decibels(value: &str) -> Option<f64> {
    let number: String = value
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .collect();
    number
        .parse()
        .ok()
        .filter(|number: &f64| number.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_replaygain_values() {
        assert_eq!(decibels("-7.08 dB"), Some(-7.08));
        assert_eq!(decibels("+2.50 dB"), Some(2.5));
        assert_eq!(decibels("0.988"), Some(0.988));
        assert_eq!(decibels("loud"), None);
    }

    #[test]
    fn knows_audio_files_by_their_extension() {
        assert!(is_audio(Path::new("/music/a/01 Song.FLAC")));
        assert!(is_audio(Path::new("song.opus")));
        assert!(!is_audio(Path::new("cover.jpg")));
        assert!(!is_audio(Path::new("notes")));
    }
}
