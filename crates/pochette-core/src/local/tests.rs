//! The library with real files: WAV files made here, tagged with lofty.

use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use lofty::{
    config::WriteOptions,
    file::{AudioFile, TaggedFileExt},
    picture::{MimeType, Picture, PictureType},
    tag::{Accessor, ItemKey, Tag, TagType},
};

use super::*;

/// How long a change may take to show: the folders settle first.
pub(crate) const WAIT: Duration = Duration::from_secs(15);

pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pochette-local-{name}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A second of silence, as a WAV file, with these tags.
pub(crate) fn song(
    path: &Path,
    title: &str,
    album: &str,
    artist: &str,
    track: u32,
    picture: Option<&[u8]>,
) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (rate, samples) = (8000u32, 8000u32);
    let data = samples * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.resize(wav.len() + data as usize, 0);
    fs::write(path, wav).unwrap();

    let mut file = lofty::read_from_path(path).unwrap();
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title(title.into());
    tag.set_album(album.into());
    tag.set_artist(artist.into());
    tag.insert_text(ItemKey::AlbumArtist, artist.into());
    tag.set_track(track);
    tag.insert_text(ItemKey::RecordingDate, "1979-03-29".into());
    tag.set_genre("Rock".into());
    if let Some(picture) = picture {
        tag.push_picture(
            Picture::unchecked(picture.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
    }
    file.insert_tag(tag);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

/// A library of `folders`, and what tells when it changed.
pub(crate) fn library(name: &str, folders: &[&Path]) -> (LocalLibrary, mpsc::Receiver<()>) {
    let (tell, changes) = mpsc::channel();
    let library = LocalLibrary::new(scratch(name), move || {
        let _ = tell.send(());
    });
    library.set_folders(folders.iter().map(|folder| folder.to_path_buf()).collect());
    (library, changes)
}

#[test]
fn reads_the_albums_in_the_folders() {
    let music = scratch("music");
    let picture = b"\x89PNG\r\n\x1a\n not really".as_slice();
    song(
        &music.join("Supertramp/Breakfast/01.wav"),
        "Gone Hollywood",
        "Breakfast in America",
        "Supertramp",
        1,
        Some(picture),
    );
    song(
        &music.join("Supertramp/Breakfast/02.wav"),
        "The Logical Song",
        "Breakfast in America",
        "Supertramp",
        2,
        Some(picture),
    );
    fs::write(music.join("Supertramp/Breakfast/notes.txt"), "not music").unwrap();

    let (library, changes) = library("reads", &[&music]);
    changes.recv_timeout(WAIT).expect("the albums show");

    let albums = library.albums();
    assert_eq!(albums.len(), 1);
    let listed = &albums[0];
    assert!(is_local(&listed.id));
    assert!(listed.tracks.is_none(), "listed without their tracks");
    assert_eq!(listed.title, "Breakfast in America");
    assert_eq!(listed.artist.name, "Supertramp");
    assert_eq!(listed.year(), Some("1979"));
    assert_eq!(listed.genre.as_ref().unwrap().name, "Rock");

    let album = library.album(&listed.id).unwrap();
    let tracks = album.tracks.unwrap().items;
    let titles: Vec<&str> = tracks.iter().map(|track| track.title.as_str()).collect();
    assert_eq!(titles, ["Gone Hollywood", "The Logical Song"]);
    assert_eq!(tracks[0].duration, 1);
    assert_eq!(tracks[0].maximum_bit_depth, Some(16));
    assert!(is_local_track(tracks[1].id));
    assert_eq!(
        library.file(tracks[1].id),
        Some(music.join("Supertramp/Breakfast/02.wav"))
    );

    // The picture inside, taken out.
    let cover = album.image.large.unwrap();
    let cover = cover.strip_prefix("file://").unwrap();
    assert_eq!(fs::read(cover).unwrap(), picture);
}

#[test]
fn an_image_in_the_folder_comes_before_the_picture_inside() {
    let music = scratch("music");
    song(&music.join("A/01.wav"), "One", "A", "B", 1, Some(b"inside"));
    fs::write(music.join("A/Folder.JPG"), b"beside").unwrap();
    let (library, changes) = library("image", &[&music]);
    changes.recv_timeout(WAIT).unwrap();
    let cover = library.albums()[0].image.large.clone().unwrap();
    assert_eq!(
        fs::read(cover.strip_prefix("file://").unwrap()).unwrap(),
        b"beside"
    );
}

#[test]
fn follows_the_folders_as_they_change() {
    let music = scratch("music");
    song(
        &music.join("Queen/Jazz/01.wav"),
        "Mustapha",
        "Jazz",
        "Queen",
        1,
        None,
    );
    let (library, changes) = library("live", &[&music]);
    changes.recv_timeout(WAIT).unwrap();
    assert_eq!(library.albums().len(), 1);
    assert_eq!(library.albums()[0].image.large, None, "no cover anywhere");

    // Copied in while it runs.
    song(
        &music.join("Lael Neale/As Killers Do/01.wav"),
        "Some Song",
        "As Killers Do",
        "Lael Neale",
        1,
        None,
    );
    changes.recv_timeout(WAIT).expect("the new album shows");
    let titles: Vec<String> = library
        .albums()
        .into_iter()
        .map(|album| album.title)
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");

    fs::remove_dir_all(music.join("Queen")).unwrap();
    changes.recv_timeout(WAIT).expect("the album removed goes");
    let titles: Vec<String> = library
        .albums()
        .into_iter()
        .map(|album| album.title)
        .collect();
    assert_eq!(titles, ["As Killers Do"]);
}

#[test]
fn only_the_folders_picked() {
    let (one, two) = (scratch("one"), scratch("two"));
    song(&one.join("A/01.wav"), "One", "A", "B", 1, None);
    song(&two.join("C/01.wav"), "Two", "C", "D", 1, None);
    let (library, changes) = library("folders", &[&one, &two]);
    changes.recv_timeout(WAIT).unwrap();
    assert_eq!(library.albums().len(), 2);
    library.set_folders(vec![two.clone()]);
    changes.recv_timeout(WAIT).unwrap();
    let titles: Vec<String> = library
        .albums()
        .into_iter()
        .map(|album| album.title)
        .collect();
    assert_eq!(titles, ["C"]);
}

#[test]
fn leaves_an_album_alone_until_it_has_all_come() {
    let music = scratch("music");
    song(
        &music.join("Queen/Jazz/01.wav"),
        "Mustapha",
        "Jazz",
        "Queen",
        1,
        None,
    );
    song(
        &music.join("Queen/Jazz/CD2/01.wav"),
        "Jealousy",
        "Jazz",
        "Queen",
        1,
        None,
    );
    fs::write(music.join("Queen/Jazz").join(INCOMPLETE), "local-1").unwrap();
    song(
        &music.join("Queen/News/01.wav"),
        "We Will Rock You",
        "News",
        "Queen",
        1,
        None,
    );
    let index = scan::scan(std::slice::from_ref(&music), &Index::new());
    let paths: Vec<_> = index.keys().collect();
    assert_eq!(paths, [&music.join("Queen/News/01.wav")]);
}
