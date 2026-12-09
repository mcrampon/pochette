//! An album's page: its cover and details, its tracks, then its review.

use std::{cell::RefCell, rc::Rc, time::Duration};

use qobuz::{
    Client,
    models::{Album, Track},
};
use relm4::{
    Component, ComponentParts, ComponentSender,
    gtk::{self, gdk, glib, pango, prelude::*},
};
use tokio::task::JoinHandle;

use crate::{
    album_tile,
    clamp::Clamp,
    covers,
    favorites::{Favorites, Heart, with_heart},
    format, history,
    i18n::tr,
    navigation::{Destination, PageOutput},
    path_icon::{self, PathIcon},
    player::{Player, State, Status},
    plays::Plays,
};

/// The widest the page's content gets, so it stays readable in a wide window.
const MAX_WIDTH: i32 = 960;

/// The side of the cover, in logical pixels.
const COVER_SIZE: i32 = 280;

/// How long the share button says the link was copied.
const LINK_COPIED_FOR: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tracks {
    Loading,
    Failed,
    Loaded,
}

pub struct AlbumPage {
    client: Option<Client>,
    /// What the grid knew of the album at first, then all of it once loaded.
    album: Option<Album>,
    tracks: Tracks,
    error: String,
    task: Option<JoinHandle<()>>,
    cover: gtk::Picture,
    /// Over the cover, to add the album to the favorites or remove it.
    heart: Heart,
    favorites: Favorites,
    track_list: gtk::Box,
    /// The track rows, with the id of their track.
    rows: Vec<(u64, gtk::ListBoxRow)>,
    plays: Plays,
    player: Player,
    playback: Status,
    /// While the button says the link was copied: the count of copies, so only the last
    /// one's end stops saying it.
    link_copied: Option<u32>,
    copies: u32,
}

#[derive(Debug)]
pub enum AlbumPageMsg {
    /// Show `album`, as much as is known of it, then load the rest.
    Show {
        client: Client,
        album: Album,
    },
    Retry,
    Back,
    OpenArtist,
    Loaded {
        id: String,
        result: qobuz::Result<Album>,
    },
    CoverLoaded {
        url: String,
        texture: Option<gdk::Texture>,
    },
    /// Play the album, or pause or resume it if it's the one playing.
    PlayPressed,
    /// Play the album from this track.
    PlayTrack(u64),
    PlaybackChanged(Status),
    PlaysChanged,
    /// Copy the album's link, to share it.
    CopyLink,
    /// The link copied a while ago, by the count of copies then: no longer worth saying.
    LinkCopiedShown(u32),
}

#[relm4::component(pub)]
impl Component for AlbumPage {
    type Init = (Player, Favorites, Plays);
    type Input = AlbumPageMsg;
    type Output = PageOutput;
    type CommandOutput = ();

    view! {
        gtk::ScrolledWindow {
            set_hscrollbar_policy: gtk::PolicyType::Never,
            set_vexpand: true,

            add_controller = gtk::GestureClick {
                // The mouse's back button.
                set_button: 8,
                connect_pressed[sender] => move |_, _, _, _| sender.input(AlbumPageMsg::Back),
            },
            add_controller = gtk::ShortcutController {
                set_scope: gtk::ShortcutScope::Managed,
                add_shortcut = gtk::Shortcut {
                    set_trigger: gtk::ShortcutTrigger::parse_string("<Alt>Left"),
                    set_action: Some(gtk::CallbackAction::new({
                        let sender = sender.clone();
                        move |page, _| {
                            // Every open page has the shortcut: only the one shown takes it.
                            if !page.is_mapped() {
                                return gtk::glib::Propagation::Proceed;
                            }
                            sender.input(AlbumPageMsg::Back);
                            gtk::glib::Propagation::Stop
                        }
                    })),
                },
            },

            Clamp {
                set_max_width: MAX_WIDTH,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_spacing: 24,
                    set_margin_top: 12,
                    set_margin_bottom: 48,
                    set_margin_start: 24,
                    set_margin_end: 24,

                    gtk::Button {
                        set_icon_name: "go-previous-symbolic",
                        set_tooltip_text: Some(&tr!("back")),
                        set_halign: gtk::Align::Start,
                        add_css_class: "flat",
                        add_css_class: "circular",
                        connect_clicked => AlbumPageMsg::Back,
                    },

                    // Cover and details.
                    gtk::Box {
                        set_spacing: 32,

                        #[local_ref]
                        cover_box -> gtk::Overlay {
                            set_valign: gtk::Align::Start,
                        },

                        gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_spacing: 6,
                            set_valign: gtk::Align::End,
                            set_hexpand: true,

                            gtk::Box {
                                set_spacing: 8,
                                set_halign: gtk::Align::Start,
                                set_margin_bottom: 12,

                                gtk::Button {
                                    add_css_class: "suggested-action",
                                    add_css_class: "pochette-play",
                                    #[watch]
                                    set_sensitive: model.can_play(),
                                    connect_clicked => AlbumPageMsg::PlayPressed,

                                    gtk::Box {
                                        set_spacing: 8,

                                        gtk::Image {
                                            #[watch]
                                            set_icon_name: Some(if model.is_playing() {
                                                "media-playback-pause-symbolic"
                                            } else {
                                                "media-playback-start-symbolic"
                                            }),
                                        },
                                        gtk::Label {
                                            #[watch]
                                            set_label: &if model.is_playing() { tr!("pause") } else { tr!("play") },
                                        },
                                    },
                                },
                                // Copies the album's link, and says so for a moment.
                                gtk::Button {
                                    set_valign: gtk::Align::Center,
                                    add_css_class: "circular",
                                    #[watch]
                                    set_sensitive: model.album.is_some(),
                                    // A local album has no link.
                                    #[watch]
                                    set_visible: !model.is_local(),
                                    #[watch]
                                    set_tooltip_text: Some(&if model.link_copied.is_some() {
                                        tr!("album-link-copied")
                                    } else {
                                        tr!("album-copy-link")
                                    }),
                                    connect_clicked => AlbumPageMsg::CopyLink,

                                    #[wrap(Some)]
                                    set_child = &PathIcon::new(path_icon::SHARE) {
                                        #[watch]
                                        set_path: if model.link_copied.is_some() {
                                            path_icon::CHECK
                                        } else {
                                            path_icon::SHARE
                                        },
                                    },
                                },
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.playback_error(),
                                #[watch]
                                set_visible: !model.playback_error().is_empty(),
                                set_xalign: 0.0,
                                set_wrap: true,
                                add_css_class: "error",
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.kicker(),
                                set_xalign: 0.0,
                                add_css_class: "pochette-kicker",
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.text(Album::full_title),
                                set_xalign: 0.0,
                                set_wrap: true,
                                set_wrap_mode: pango::WrapMode::WordChar,
                                add_css_class: "pochette-album-page-title",
                            },
                            // A link to the artist's page.
                            gtk::Label {
                                #[watch]
                                set_markup: &model.artist_link(),
                                set_xalign: 0.0,
                                set_wrap: true,
                                add_css_class: "pochette-album-page-artist",
                                connect_activate_link[sender] => move |_, _| {
                                    sender.input(AlbumPageMsg::OpenArtist);
                                    gtk::glib::Propagation::Stop
                                },
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.details(),
                                #[watch]
                                set_visible: !model.details().is_empty(),
                                set_xalign: 0.0,
                                set_wrap: true,
                                set_margin_top: 6,
                                add_css_class: "dim-label",
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.length(),
                                set_xalign: 0.0,
                                add_css_class: "dim-label",
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.played(),
                                #[watch]
                                set_visible: !model.played().is_empty(),
                                set_xalign: 0.0,
                                add_css_class: "dim-label",
                            },
                            gtk::Label {
                                #[watch]
                                set_label: &model.quality(),
                                #[watch]
                                set_visible: !model.quality().is_empty(),
                                set_halign: gtk::Align::Start,
                                set_margin_top: 6,
                                add_css_class: "pochette-badge",
                            },
                        },
                    },

                    // Tracks.
                    gtk::Box {
                        #[transition = "Crossfade"]
                        match model.tracks {
                            Tracks::Loading => gtk::Box {
                                set_hexpand: true,
                                set_halign: gtk::Align::Center,
                                set_margin_top: 24,

                                gtk::Spinner {
                                    set_spinning: true,
                                    set_size_request: (32, 32),
                                },
                            },
                            Tracks::Failed => gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 12,
                                set_hexpand: true,
                                set_halign: gtk::Align::Center,
                                set_margin_top: 24,

                                gtk::Label {
                                    #[watch]
                                    set_label: &tr!("album-cannot-load", error = model.error.as_str()),
                                    add_css_class: "dim-label",
                                    set_wrap: true,
                                    set_justify: gtk::Justification::Center,
                                },
                                gtk::Button {
                                    set_label: &tr!("try-again"),
                                    set_halign: gtk::Align::Center,
                                    connect_clicked => AlbumPageMsg::Retry,
                                },
                            },
                            Tracks::Loaded => gtk::Box {
                                #[local_ref]
                                track_list -> gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,
                                    set_hexpand: true,
                                },
                            },
                        }
                    },

                    // Review.
                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,
                        #[watch]
                        set_visible: !model.review().is_empty(),

                        gtk::Label {
                            set_label: &tr!("album-about"),
                            set_xalign: 0.0,
                            add_css_class: "pochette-heading",
                        },
                        gtk::Label {
                            #[watch]
                            set_label: &model.review(),
                            set_xalign: 0.0,
                            set_wrap: true,
                            add_css_class: "pochette-review",
                        },
                    },

                    gtk::Label {
                        #[watch]
                        set_label: &model.copyright(),
                        #[watch]
                        set_visible: !model.copyright().is_empty(),
                        set_xalign: 0.0,
                        set_wrap: true,
                        add_css_class: "dim-label",
                        add_css_class: "pochette-caption",
                    },
                },
            },
        }
    }

    fn init(
        (player, favorites, plays): (Player, Favorites, Plays),
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        follow_playback(&player, &sender);
        let input = sender.input_sender().clone();
        plays.connect_changed(move || {
            // Until the page closes.
            if input.send(AlbumPageMsg::PlaysChanged).is_ok() {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
        let model = Self {
            client: None,
            album: None,
            tracks: Tracks::Loading,
            error: String::new(),
            task: None,
            cover: gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .overflow(gtk::Overflow::Hidden)
                .css_classes(["pochette-cover", "pochette-cover-large"])
                .build(),
            heart: Heart::new(),
            favorites,
            track_list: gtk::Box::default(),
            rows: Vec::new(),
            plays,
            playback: player.status().borrow().clone(),
            player,
            link_copied: None,
            copies: 0,
        };
        // Framed: alone, the picture asks for its image's size, and grows toward it when the
        // page is shorter than the window.
        let cover_box = &with_heart(
            &album_tile::CoverFrame::new(&model.cover, COVER_SIZE),
            &model.heart,
        );
        let track_list = &model.track_list;
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: AlbumPageMsg, sender: ComponentSender<Self>, root: &Self::Root) {
        match msg {
            AlbumPageMsg::Show { client, album } => {
                root.vadjustment().set_value(0.0);
                self.show_cover(&album, &sender);
                self.heart
                    .show(Some(Rc::new(album.clone())), &self.favorites);
                self.client = Some(client);
                self.album = Some(album);
                self.load(&sender);
            }
            AlbumPageMsg::Retry => self.load(&sender),
            AlbumPageMsg::CopyLink => {
                if let Some(album) = &self.album {
                    root.clipboard()
                        .set_text(&pochette_core::album_link(&album.id));
                    self.copies += 1;
                    self.link_copied = Some(self.copies);
                    let (input, copy) = (sender.input_sender().clone(), self.copies);
                    glib::timeout_add_local_once(LINK_COPIED_FOR, move || {
                        let _ = input.send(AlbumPageMsg::LinkCopiedShown(copy));
                    });
                }
            }
            AlbumPageMsg::LinkCopiedShown(copy) => {
                if self.link_copied == Some(copy) {
                    self.link_copied = None;
                }
            }
            AlbumPageMsg::Back => {
                let _ = sender.output(PageOutput::Back);
            }
            AlbumPageMsg::OpenArtist => {
                if let Some(album) = &self.album {
                    let _ = sender.output(PageOutput::Open(Destination::Artist {
                        id: album.artist.id,
                        name: album.artist.name.clone(),
                    }));
                }
            }
            AlbumPageMsg::Loaded { id, result } => {
                // Another album was opened meanwhile.
                if self.album.as_ref().is_none_or(|album| album.id != id) {
                    return;
                }
                self.task = None;
                match result {
                    Ok(album) => {
                        // Opened from its id alone, as from a link, its cover is known now.
                        if self
                            .album
                            .as_ref()
                            .is_none_or(|shown| shown.image.large.is_none())
                        {
                            self.show_cover(&album, &sender);
                        }
                        self.rows = fill_track_list(&self.track_list, &album, &sender);
                        self.highlight_playing_track();
                        self.album = Some(album);
                        self.tracks = Tracks::Loaded;
                    }
                    Err(qobuz::Error::Unauthorized { .. }) => {
                        let _ = sender.output(PageOutput::SessionExpired);
                    }
                    Err(err) => {
                        tracing::warn!("cannot load album {id}: {err}");
                        self.error = err.to_string();
                        self.tracks = Tracks::Failed;
                    }
                }
            }
            AlbumPageMsg::CoverLoaded { url, texture } => {
                let still_shown = self
                    .album
                    .as_ref()
                    .and_then(|album| album.image.large.as_ref())
                    .is_some_and(|large| *large == url);
                if still_shown && texture.is_some() {
                    self.cover.set_paintable(texture.as_ref());
                }
            }
            AlbumPageMsg::PlayPressed => {
                let is_current = self
                    .album
                    .as_ref()
                    .is_some_and(|album| self.playback.is_current(&album.id));
                if is_current {
                    self.player.toggle_pause();
                } else {
                    self.play(None);
                }
            }
            AlbumPageMsg::PlayTrack(track_id) => self.play(Some(track_id)),
            // The plays show again, as the page does after any message.
            AlbumPageMsg::PlaysChanged => {}
            AlbumPageMsg::PlaybackChanged(status) => {
                self.playback = status;
                self.highlight_playing_track();
            }
        }
    }
}

impl AlbumPage {
    fn play(&self, track_id: Option<u64>) {
        if let (Some(client), Some(album)) = (&self.client, &self.album) {
            self.player
                .play_album(client.clone(), album.clone(), track_id);
        }
    }

    /// Whether the album has tracks to play.
    fn can_play(&self) -> bool {
        self.tracks == Tracks::Loaded
            && self
                .album
                .as_ref()
                .and_then(|album| album.tracks.as_ref())
                .is_some_and(|tracks| tracks.items.iter().any(|track| track.streamable))
    }

    /// Whether this album is playing, or about to.
    fn is_playing(&self) -> bool {
        self.album.as_ref().is_some_and(|album| {
            self.playback.is_current(&album.id)
                && matches!(self.playback.state, State::Playing | State::Loading)
        })
    }

    fn playback_error(&self) -> String {
        let ours =
            self.album.as_ref().map(|album| album.id.as_str()) == self.playback.album_id.as_deref();
        match &self.playback.error {
            Some(error) if ours => error.clone(),
            _ => String::new(),
        }
    }

    /// "12 plays · last played yesterday"
    fn played(&self) -> String {
        let Some(album) = &self.album else {
            return String::new();
        };
        let plays = self.plays.history().album(&album.id);
        let Some(last) = plays.last else {
            return String::new();
        };
        let last = format::ago(last, history::now());
        tr!(
            "album-played",
            plays = format::play_count(plays.count),
            last = last
        )
    }

    fn highlight_playing_track(&self) {
        let playing = self
            .album
            .as_ref()
            .filter(|album| self.playback.is_current(&album.id))
            .and(self.playback.track_id);
        for (track_id, row) in &self.rows {
            if Some(*track_id) == playing {
                row.add_css_class("pochette-playing");
            } else {
                row.remove_css_class("pochette-playing");
            }
        }
    }

    fn load(&mut self, sender: &ComponentSender<Self>) {
        let (Some(client), Some(album)) = (self.client.clone(), self.album.as_ref()) else {
            return;
        };
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.tracks = Tracks::Loading;
        let id = album.id.clone();
        if crate::local::is_local(&id) {
            let result = crate::local::library()
                .album(&id)
                .ok_or_else(|| qobuz::Error::UnexpectedResponse(tr!("album-local-gone")));
            sender.input(AlbumPageMsg::Loaded { id, result });
            return;
        }
        let sender = sender.clone();
        self.task = Some(relm4::spawn(async move {
            let result = client.album(&id).await;
            // Unless the page was closed meanwhile.
            let _ = sender
                .input_sender()
                .send(AlbumPageMsg::Loaded { id, result });
        }));
    }

    /// Whether the album is one of the user's own files.
    fn is_local(&self) -> bool {
        self.album
            .as_ref()
            .is_some_and(|album| crate::local::is_local(&album.id))
    }

    /// Show the grid's cover right away if it's in memory, then the large one.
    fn show_cover(&self, album: &Album, sender: &ComponentSender<Self>) {
        let image = &album.image;
        let instant = [&image.large, &image.small]
            .into_iter()
            .flatten()
            .find_map(|url| covers::cached(url));
        self.cover.set_paintable(instant.as_ref());

        if let Some(url) = image.large.clone() {
            let sender = sender.clone();
            relm4::spawn_local(async move {
                let texture = covers::load(url.clone()).await;
                let _ = sender
                    .input_sender()
                    .send(AlbumPageMsg::CoverLoaded { url, texture });
            });
        }
    }

    fn text(&self, f: impl Fn(&Album) -> String) -> String {
        self.album.as_ref().map(f).unwrap_or_default()
    }

    /// The artist's name, as a link to their page when Qobuz knows them.
    fn artist_link(&self) -> String {
        self.text(|album| {
            let name = gtk::glib::markup_escape_text(&album.artist.name);
            if album.artist.id == 0 {
                name.to_string()
            } else {
                format!("<a href=\"artist\">{name}</a>")
            }
        })
    }

    /// "ALBUM · 2026"
    fn kicker(&self) -> String {
        self.text(|album| {
            let kind = album
                .release_type
                .as_deref()
                .map_or_else(|| format::release_type(""), format::release_type);
            match album.year() {
                Some(year) => format!("{kind} · {year}").to_uppercase(),
                None => kind.to_uppercase(),
            }
        })
    }

    /// "Alternatif et Indé · Rough Trade"
    fn details(&self) -> String {
        self.text(|album| {
            let genre = album.genre.as_ref().map(|genre| genre.name.as_str());
            let label = album.label.as_ref().map(|label| label.name.as_str());
            [genre, label]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        })
    }

    /// "9 tracks · 59 min"
    fn length(&self) -> String {
        self.text(|album| {
            let tracks = format::track_count(album.tracks_count);
            if album.duration > 0 {
                format!("{tracks} · {}", format::album_duration(album.duration))
            } else {
                tracks
            }
        })
    }

    /// "Hi-Res · 24-bit / 96 kHz"
    fn quality(&self) -> String {
        self.text(|album| {
            let quality =
                format::audio_quality(album.maximum_bit_depth, album.maximum_sampling_rate);
            match (album.hires_streamable, quality) {
                (true, Some(quality)) => format!("{} · {quality}", tr!("hi-res")),
                (true, None) => tr!("hi-res"),
                (false, Some(quality)) => quality,
                (false, None) => String::new(),
            }
        })
    }

    fn review(&self) -> String {
        self.text(|album| {
            album
                .description
                .as_deref()
                .map(format::html_to_text)
                .unwrap_or_default()
        })
    }

    fn copyright(&self) -> String {
        self.text(|album| album.copyright.clone().unwrap_or_default())
    }
}

/// How a release type reads: "epk" is "EP".
/// List the tracks, under a heading per disc when there are several, and per work when
/// tracks are movements of a larger piece. Activating a track plays the album from it.
///
/// Returns the rows, with the id of their track.
fn fill_track_list(
    list: &gtk::Box,
    album: &Album,
    sender: &ComponentSender<AlbumPage>,
) -> Vec<(u64, gtk::ListBoxRow)> {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let tracks = album
        .tracks
        .as_ref()
        .map_or(&[][..], |page| page.items.as_slice());
    let several_discs = tracks.iter().any(|track| track.media_number > 1);

    let mut disc = None;
    let mut work = None;
    let mut all_rows = Vec::new();
    // The current list of rows, with the ids of its tracks by position.
    let mut rows: Option<(gtk::ListBox, Rc<RefCell<Vec<u64>>>)> = None;
    for track in tracks {
        if disc != Some(track.media_number) {
            disc = Some(track.media_number);
            work = None;
            if several_discs {
                list.append(&heading(
                    &tr!("album-disc", number = track.media_number),
                    "pochette-disc",
                ));
            }
            rows = None;
        }
        if track.work.is_some() && track.work != work {
            work.clone_from(&track.work);
            list.append(&heading(
                track.work.as_deref().unwrap_or_default(),
                "pochette-work",
            ));
            rows = None;
        }
        let (rows, ids) = rows.get_or_insert_with(|| {
            let rows = gtk::ListBox::new();
            rows.set_selection_mode(gtk::SelectionMode::None);
            rows.add_css_class("pochette-tracks");
            let ids: Rc<RefCell<Vec<u64>>> = Rc::default();
            let (sender, row_ids) = (sender.clone(), ids.clone());
            rows.connect_row_activated(move |_, row| {
                let id = usize::try_from(row.index())
                    .ok()
                    .and_then(|index| row_ids.borrow().get(index).copied());
                if let Some(id) = id {
                    sender.input(AlbumPageMsg::PlayTrack(id));
                }
            });
            list.append(&rows);
            (rows, ids)
        });
        let row = track_row(track, &album.artist.name);
        rows.append(&row);
        ids.borrow_mut().push(track.id);
        all_rows.push((track.id, row));
    }
    all_rows
}

fn heading(text: &str, css_class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.add_css_class(css_class);
    label
}

fn track_row(track: &Track, album_artist: &str) -> gtk::ListBoxRow {
    // Name the performer only when it isn't the album's artist, as on compilations.
    let performer = track
        .performer
        .as_ref()
        .map(|performer| performer.name.as_str())
        .filter(|name| *name != album_artist);

    relm4::view! {
        row = gtk::ListBoxRow {
            set_activatable: track.streamable,
            set_cursor_from_name: track.streamable.then_some("pointer"),

            gtk::Box {
                set_spacing: 12,
                add_css_class: "pochette-track",

                gtk::Label {
                    set_label: &track.track_number.to_string(),
                    set_width_chars: 3,
                    set_xalign: 1.0,
                    add_css_class: "dim-label",
                    add_css_class: "pochette-numeric",
                },
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_hexpand: true,
                    set_valign: gtk::Align::Center,

                    gtk::Label {
                        set_label: &track.full_title(),
                        set_xalign: 0.0,
                        set_wrap: true,
                        set_wrap_mode: pango::WrapMode::WordChar,
                    },
                    gtk::Label {
                        set_label: performer.unwrap_or_default(),
                        set_visible: performer.is_some(),
                        set_xalign: 0.0,
                        set_wrap: true,
                        add_css_class: "dim-label",
                        add_css_class: "pochette-caption",
                    },
                },
                gtk::Label {
                    set_label: &format::track_duration(track.duration),
                    add_css_class: "dim-label",
                    add_css_class: "pochette-numeric",
                },
            },
        }
    }

    if !track.streamable {
        row.add_css_class("pochette-unavailable");
        row.set_tooltip_text(Some(&tr!("track-unavailable")));
    }
    row
}

/// Pass the player's status changes on to the page.
fn follow_playback(player: &Player, sender: &ComponentSender<AlbumPage>) {
    let mut status = player.status();
    let sender = sender.clone();
    relm4::spawn(async move {
        while status.changed().await.is_ok() {
            let current = status.borrow_and_update().clone();
            // The page was closed.
            if sender
                .input_sender()
                .send(AlbumPageMsg::PlaybackChanged(current))
                .is_err()
            {
                break;
            }
        }
    });
}
