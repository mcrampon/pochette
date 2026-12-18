//! The files of the library folders as albums, as Jellyfin and Navidrome see them: by their
//! tags first, by their folders when tags are missing.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use qobuz::models::{Album, AlbumImage, ArtistSummary, AudioInfo, Genre, Label, Page, Track};

use super::{ALBUM_PREFIX, TRACK_BIT, scan::FileInfo, scan::Index};
use crate::{i18n::tr, library::fold};

/// Images in an album's folder taken for its cover, best first, whatever their case, as
/// `.jpg`, `.jpeg` or `.png`.
const COVER_NAMES: &[&str] = &["cover", "folder", "front", "album"];
const COVER_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png"];

/// A local album: as Qobuz's albums are, with its tracks, and where they are.
#[derive(Debug, Clone)]
pub struct LocalAlbum {
    pub album: Album,
    /// Each track's file, by the track's id.
    pub files: HashMap<u64, PathBuf>,
    /// The folder it's in: the one above, for discs in folders of their own.
    pub folder: PathBuf,
    /// The file the cover comes from, an image or a track with it inside, if there's one.
    pub cover_source: Option<CoverSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverSource {
    Image(PathBuf),
    /// A track's embedded picture, to take out to a file.
    Embedded(PathBuf),
}

/// The albums of `index`, most recently added first.
#[must_use]
pub fn albums(index: &Index) -> Vec<LocalAlbum> {
    // By what tells albums apart, in the order the files come in: by path.
    let mut groups: BTreeMap<String, Vec<(&PathBuf, &FileInfo)>> = BTreeMap::new();
    for (path, info) in index {
        groups
            .entry(key(path, info))
            .or_default()
            .push((path, info));
    }
    // The same album on another device has the same id: two here that would, a clash, keep
    // apart by their folder, but the first.
    let mut taken = HashSet::new();
    let mut albums: Vec<LocalAlbum> = groups
        .into_iter()
        .map(|(key, files)| {
            let mut identity = identity(&key, &files);
            if !taken.insert(identity.clone()) {
                identity = format!("{identity}\u{1f}{}", album_dir(files[0].0).display());
            }
            album(&identity, &files)
        })
        .collect();
    albums.sort_by_key(|album| std::cmp::Reverse(album.album.favorited_at));
    albums
}

/// What tells a file's album apart: `MusicBrainz`'s release, else the album artist and title,
/// else the title in its folder, as a compilation's tracks each have their own artist.
fn key(path: &Path, info: &FileInfo) -> String {
    if let Some(release) = &info.release_id {
        return format!("mb:{}", release.to_lowercase());
    }
    let title = fold(&album_title(path, info));
    match &info.album_artist {
        Some(artist) => format!("tag:{}\u{1f}{title}", fold(artist)),
        None => format!("dir:{}\u{1f}{title}", album_dir(path).display()),
    }
}

/// What tells the album of `files`, grouped by `key`, apart from any other on every device,
/// wherever its folder is, for its id: `key` when tagged so, else its one artist's name, as
/// an album artist, else, as for a compilation, its folder's name.
fn identity(key: &str, files: &[(&PathBuf, &FileInfo)]) -> String {
    if !key.starts_with("dir:") {
        return key.to_owned();
    }
    let (path, info) = files[0];
    let title = fold(&album_title(path, info));
    let mut artists = files.iter().filter_map(|(_, info)| info.artist.as_deref());
    match artists.next() {
        Some(one) if artists.all(|artist| artist == one) => {
            format!("tag:{}\u{1f}{title}", fold(one))
        }
        _ => format!("dir:{}\u{1f}{title}", fold(&name_of(&album_dir(path)))),
    }
}

/// The album's title: its tag, else its folder's name.
fn album_title(path: &Path, info: &FileInfo) -> String {
    info.album
        .clone()
        .unwrap_or_else(|| name_of(&album_dir(path)))
}

/// The album's folder: the file's, or the one above it for a disc's folder, as `CD2`.
fn album_dir(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or(Path::new(""));
    match dir.parent() {
        Some(parent) if disc_of_folder(dir).is_some() => parent.to_owned(),
        _ => dir.to_owned(),
    }
}

/// The disc a folder is, from its name: 2 for `Disc 2`, `CD2` or `disk 02`.
fn disc_of_folder(dir: &Path) -> Option<u32> {
    let name = name_of(dir).to_lowercase();
    let rest = ["disc", "disk", "cd"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))?;
    rest.trim_start_matches([' ', '-', '_', '.']).parse().ok()
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A stable 64-bit hash of `text`, the same from one run to the next and on every device:
/// FNV-1a.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The id of the track in the file at `path`: unlike any of Qobuz's, which fit in 32 bits.
#[must_use]
pub fn track_id(path: &Path) -> u64 {
    TRACK_BIT | (hash(&path.to_string_lossy()) & !TRACK_BIT)
}

/// The most common of `values`, if any; the first seen of the most common.
fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(seen, _)| *seen == value) {
            Some((_, count)) => *count += 1,
            None => counts.push((value, 1)),
        }
    }
    let best = counts.iter().map(|(_, count)| *count).max()?;
    counts
        .into_iter()
        .find(|(_, count)| *count == best)
        .map(|(value, _)| value)
}

fn album(identity: &str, files: &[(&PathBuf, &FileInfo)]) -> LocalAlbum {
    let (first_path, first) = files[0];
    let dir = album_dir(first_path);
    let title = album_title(first_path, first);
    let artist = most_common(
        files
            .iter()
            .filter_map(|(_, info)| info.album_artist.as_deref()),
    )
    .map(str::to_owned)
    .or_else(|| {
        // All the tracks by the same artist, or by many.
        let mut artists = files.iter().filter_map(|(_, info)| info.artist.as_deref());
        let one = artists.next()?;
        Some(if artists.all(|artist| artist == one) {
            one.to_owned()
        } else {
            tr!("local-various-artists")
        })
    })
    .unwrap_or_else(|| tr!("local-unknown-artist"));
    let text = |field: fn(&FileInfo) -> Option<&String>| {
        most_common(
            files
                .iter()
                .filter_map(|(_, info)| field(info).map(String::as_str)),
        )
        .map(str::to_owned)
    };

    let tracks = tracks(files);

    let bit_depth = tracks
        .iter()
        .filter_map(|(track, _)| track.maximum_bit_depth)
        .max();
    let sampling_rate = tracks
        .iter()
        .filter_map(|(track, _)| track.maximum_sampling_rate)
        .reduce(f32::max);
    let cover_source = cover_source(&dir, files);
    let album = Album {
        id: format!("{ALBUM_PREFIX}{:016x}", hash(identity)),
        title,
        version: None,
        artist: ArtistSummary {
            id: 0,
            name: artist,
        },
        // Once the cover is in its place: see [`super::LocalLibrary`].
        image: AlbumImage::default(),
        release_date_original: text(|info| info.date.as_ref()),
        tracks_count: u32::try_from(tracks.len()).unwrap_or(u32::MAX),
        duration: tracks.iter().map(|(track, _)| track.duration).sum(),
        genre: text(|info| info.genre.as_ref()).map(|name| Genre { id: 0, name }),
        label: text(|info| info.label.as_ref()).map(|name| Label { id: 0, name }),
        streamable: true,
        hires_streamable: bit_depth.is_some_and(|depth| depth > 16),
        maximum_bit_depth: bit_depth,
        maximum_sampling_rate: sampling_rate,
        parental_warning: false,
        // Added as its newest file was.
        favorited_at: files.iter().map(|(_, info)| info.modified).max(),
        release_type: None,
        media_count: tracks.iter().map(|(track, _)| track.media_number).max(),
        description: None,
        copyright: None,
        awards: Vec::new(),
        tracks: None,
    };
    let files = tracks
        .iter()
        .map(|(track, path)| (track.id, path.clone()))
        .collect();
    let items: Vec<Track> = tracks.into_iter().map(|(track, _)| track).collect();
    LocalAlbum {
        album: Album {
            tracks: Some(Page {
                offset: 0,
                limit: items.len(),
                total: items.len(),
                items,
            }),
            ..album
        },
        files,
        folder: dir,
        cover_source,
    }
}

/// The album's tracks, in order, with their files.
fn tracks(files: &[(&PathBuf, &FileInfo)]) -> Vec<(Track, PathBuf)> {
    let mut tracks: Vec<(Track, PathBuf)> = files
        .iter()
        .map(|(path, info)| (track(path, info), (*path).clone()))
        .collect();
    tracks.sort_by(|(a, path_a), (b, path_b)| {
        (a.media_number, a.track_number, path_a).cmp(&(b.media_number, b.track_number, path_b))
    });
    // Untagged, in the order of their files, on each disc.
    let mut previous_disc = 0;
    let mut position = 0;
    for (track, _) in &mut tracks {
        if track.media_number != previous_disc {
            previous_disc = track.media_number;
            position = 0;
        }
        position += 1;
        if track.track_number == 0 {
            track.track_number = position;
        }
    }
    // The album's ReplayGain, when tagged, stands for each track: what plays the album at it.
    if let Some(gain) = files.iter().find_map(|(_, info)| info.album_gain) {
        let peak = files
            .iter()
            .filter_map(|(_, info)| info.album_peak.or(info.track_peak))
            .reduce(f64::max);
        for (track, _) in &mut tracks {
            track.audio_info = Some(AudioInfo {
                gain: Some(gain),
                peak,
            });
        }
    }
    tracks
}

fn track(path: &Path, info: &FileInfo) -> Track {
    let title = info.title.clone().unwrap_or_else(|| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let bit_depth = info.bit_depth.map(u32::from);
    #[allow(clippy::cast_precision_loss)]
    let sampling_rate = info.sample_rate.map(|rate| rate as f32 / 1000.0);
    let person = |name: &Option<String>| name.clone().map(|name| ArtistSummary { id: 0, name });
    Track {
        id: track_id(path),
        title,
        version: None,
        media_number: info
            .disc
            .or_else(|| path.parent().and_then(disc_of_folder))
            .unwrap_or(1),
        track_number: info.track.unwrap_or(0),
        duration: u32::try_from(info.duration_ms.div_ceil(1000)).unwrap_or(u32::MAX),
        performer: person(&info.artist),
        composer: person(&info.composer),
        work: None,
        performers: None,
        streamable: true,
        hires_streamable: bit_depth.is_some_and(|depth| depth > 16),
        maximum_bit_depth: bit_depth,
        maximum_sampling_rate: sampling_rate,
        parental_warning: false,
        album: None,
        audio_info: (info.track_gain.is_some() || info.track_peak.is_some()).then_some(AudioInfo {
            gain: info.track_gain,
            peak: info.track_peak,
        }),
    }
}

/// Where the cover comes from: an image in the album's folder, else a track's own picture.
/// Which tracks have one isn't known before reading them: the first track stands for all.
fn cover_source(dir: &Path, files: &[(&PathBuf, &FileInfo)]) -> Option<CoverSource> {
    let images: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    for name in COVER_NAMES {
        let found = images.iter().find(|path| {
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_lowercase());
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase());
            stem.as_deref() == Some(*name)
                && extension.is_some_and(|extension| COVER_EXTENSIONS.contains(&extension.as_str()))
        });
        if let Some(found) = found {
            return Some(CoverSource::Image(found.clone()));
        }
    }
    files
        .first()
        .map(|(path, _)| CoverSource::Embedded((*path).clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(album: Option<&str>, album_artist: Option<&str>, artist: &str, track: u32) -> FileInfo {
        FileInfo {
            album: album.map(str::to_owned),
            album_artist: album_artist.map(str::to_owned),
            artist: Some(artist.to_owned()),
            title: Some(format!("Song {track}")),
            track: Some(track),
            duration_ms: 180_000,
            modified: i64::from(track),
            ..FileInfo::default()
        }
    }

    fn index(files: &[(&str, FileInfo)]) -> Index {
        files
            .iter()
            .map(|(path, info)| (PathBuf::from(path), info.clone()))
            .collect()
    }

    #[test]
    fn groups_by_album_artist_and_title() {
        let albums = albums(&index(&[
            (
                "/m/Supertramp/Breakfast/01.flac",
                info(
                    Some("Breakfast in America"),
                    Some("Supertramp"),
                    "Supertramp",
                    1,
                ),
            ),
            (
                "/m/Supertramp/Breakfast/02.flac",
                info(
                    Some("Breakfast in America"),
                    Some("Supertramp"),
                    "Supertramp",
                    2,
                ),
            ),
            (
                "/m/Queen/Jazz/01.flac",
                info(Some("Jazz"), Some("Queen"), "Queen", 1),
            ),
        ]));
        assert_eq!(albums.len(), 2);
        let breakfast = albums
            .iter()
            .find(|album| album.album.title == "Breakfast in America")
            .unwrap();
        assert_eq!(breakfast.album.artist.name, "Supertramp");
        assert_eq!(breakfast.album.artist.id, 0, "no artist page to link to");
        assert_eq!(breakfast.album.tracks_count, 2);
        assert_eq!(breakfast.album.duration, 360);
        assert!(breakfast.album.id.starts_with(ALBUM_PREFIX));
        let tracks = &breakfast.album.tracks.as_ref().unwrap().items;
        assert_eq!(tracks[0].title, "Song 1");
        assert!(tracks.iter().all(|track| track.id & TRACK_BIT != 0));
        assert_eq!(
            breakfast.files[&tracks[1].id],
            PathBuf::from("/m/Supertramp/Breakfast/02.flac")
        );
    }

    #[test]
    fn a_compilation_without_album_artist_stays_together_in_its_folder() {
        let albums = albums(&index(&[
            ("/m/Hits/01.mp3", info(Some("Hits"), None, "Someone", 1)),
            (
                "/m/Hits/02.mp3",
                info(Some("Hits"), None, "Someone Else", 2),
            ),
            (
                "/m/Other/Hits/01.mp3",
                info(Some("Hits"), None, "Another", 1),
            ),
        ]));
        assert_eq!(albums.len(), 2, "same title, other folder: another album");
        let hits = albums
            .iter()
            .find(|album| album.album.tracks_count == 2)
            .unwrap();
        assert_eq!(hits.album.artist.name, tr!("local-various-artists"));
    }

    #[test]
    fn disc_folders_make_one_album() {
        let albums = albums(&index(&[
            ("/m/Big Album/CD1/01.flac", info(None, None, "Band", 1)),
            ("/m/Big Album/CD2/01.flac", info(None, None, "Band", 1)),
            ("/m/Big Album/Disc 3/01.flac", info(None, None, "Band", 1)),
        ]));
        assert_eq!(albums.len(), 1);
        let album = &albums[0].album;
        assert_eq!(album.title, "Big Album", "named after its folder, untagged");
        assert_eq!(album.artist.name, "Band");
        assert_eq!(album.media_count, Some(3));
        let discs: Vec<u32> = album
            .tracks
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|track| track.media_number)
            .collect();
        assert_eq!(discs, [1, 2, 3]);
    }

    #[test]
    fn untagged_tracks_number_in_file_order() {
        let mut untagged = info(Some("A"), Some("B"), "B", 0);
        untagged.track = None;
        untagged.title = None;
        let albums = albums(&index(&[
            ("/m/a/b - one.ogg", untagged.clone()),
            ("/m/a/c - two.ogg", untagged),
        ]));
        let tracks = &albums[0].album.tracks.as_ref().unwrap().items;
        assert_eq!((tracks[0].track_number, tracks[1].track_number), (1, 2));
        assert_eq!(tracks[1].title, "c - two", "named after its file");
    }

    #[test]
    fn the_album_gain_stands_for_every_track() {
        let mut first = info(Some("A"), Some("B"), "B", 1);
        first.track_gain = Some(-9.0);
        first.album_gain = Some(-7.5);
        first.album_peak = Some(0.9);
        let mut second = info(Some("A"), Some("B"), "B", 2);
        second.track_gain = Some(-5.0);
        second.album_gain = Some(-7.5);
        let albums = albums(&index(&[("/m/1.flac", first), ("/m/2.flac", second)]));
        let tracks = &albums[0].album.tracks.as_ref().unwrap().items;
        let factor = crate::loudness::album_gain(tracks).unwrap();
        assert!((20.0 * factor.log10() + 7.5).abs() < 1e-9);
    }

    #[test]
    fn musicbrainz_releases_tell_same_named_albums_apart() {
        let mut one = info(Some("Greatest Hits"), Some("Queen"), "Queen", 1);
        one.release_id = Some("aaa".into());
        let mut two = info(Some("Greatest Hits"), Some("Queen"), "Queen", 1);
        two.release_id = Some("bbb".into());
        assert_eq!(
            albums(&index(&[("/m/1.flac", one), ("/m/2.flac", two)])).len(),
            2
        );
    }

    fn ids(files: &[(&str, FileInfo)]) -> Vec<String> {
        albums(&index(files))
            .into_iter()
            .map(|album| album.album.id)
            .collect()
    }

    #[test]
    fn an_album_has_the_same_id_wherever_its_folder_is() {
        // Tagged with its album artist, only with its artist, or a compilation in its folder.
        for files in [
            [
                (
                    "/m/Queen/Jazz/01.flac",
                    info(Some("Jazz"), Some("Queen"), "Queen", 1),
                ),
                (
                    "/m/Queen/Jazz/02.flac",
                    info(Some("Jazz"), Some("Queen"), "Queen", 2),
                ),
            ],
            [
                (
                    "/m/Queen/Jazz/01.flac",
                    info(Some("Jazz"), None, "Queen", 1),
                ),
                (
                    "/m/Queen/Jazz/02.flac",
                    info(Some("Jazz"), None, "Queen", 2),
                ),
            ],
            [
                ("/m/Hits/01.mp3", info(Some("Hits"), None, "Someone", 1)),
                (
                    "/m/Hits/02.mp3",
                    info(Some("Hits"), None, "Someone Else", 2),
                ),
            ],
        ] {
            let moved: Vec<(String, FileInfo)> = files
                .iter()
                .map(|(path, info)| {
                    (
                        path.replacen("/m/", "/sdcard/Music/Received/", 1),
                        info.clone(),
                    )
                })
                .collect();
            let moved: Vec<(&str, FileInfo)> = moved
                .iter()
                .map(|(path, info)| (path.as_str(), info.clone()))
                .collect();
            assert_eq!(ids(&files), ids(&moved));
        }
        // Only with its artist, the album is the one tagged with its album artist too.
        assert_eq!(
            ids(&[("/a/1.flac", info(Some("Jazz"), Some("Queen"), "Queen", 1))]),
            ids(&[("/b/1.flac", info(Some("Jazz"), None, "Queen", 1))]),
        );
    }

    #[test]
    fn two_copies_of_an_album_keep_apart() {
        let ids = ids(&[
            ("/m/a/Jazz/01.flac", info(Some("Jazz"), None, "Queen", 1)),
            ("/m/b/Jazz/01.flac", info(Some("Jazz"), None, "Queen", 1)),
        ]);
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn reads_disc_folders() {
        assert_eq!(disc_of_folder(Path::new("/m/a/CD2")), Some(2));
        assert_eq!(disc_of_folder(Path::new("/m/a/Disc 02")), Some(2));
        assert_eq!(disc_of_folder(Path::new("/m/a/disk-3")), Some(3));
        assert_eq!(disc_of_folder(Path::new("/m/a/Discography")), None);
        assert_eq!(disc_of_folder(Path::new("/m/a/CDs")), None);
    }

    #[test]
    fn hashes_the_same_everywhere() {
        assert_eq!(hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
