//! The settings, a page beside the tabs, from the main menu: the language, playing albums at
//! the same loudness, the folders of the user's own music, and the devices the plays sync with.

use std::path::{Path, PathBuf};

use relm4::{
    Component, ComponentController, ComponentParts, ComponentSender, Controller,
    gtk::{self, prelude::*},
};

use pochette_core::i18n::LANGUAGES;

use crate::{
    choice_picker::ChoicePicker,
    clamp::Clamp,
    devices::{self, Devices, DevicesMsg},
    i18n::tr,
    player::Player,
    settings::Settings,
};

/// The widest the settings get, so their text stays readable.
const MAX_WIDTH: i32 = 680;

pub struct SettingsPage {
    devices: Controller<Devices>,
    /// The language picked when Pochette opened, as a tag, `None` for the system's.
    language_at_start: Option<String>,
    /// The language picked.
    language: Option<String>,
    /// Kept, as its rows only hold on to it weakly.
    language_picker: ChoicePicker,
    player: Player,
    /// The folders of the user's own music, and their list.
    folders: Vec<PathBuf>,
    folder_list: gtk::Box,
}

#[derive(Debug)]
pub enum SettingsMsg {
    /// The page shows.
    Show,
    /// The page no longer shows.
    Hidden,
    /// A language was picked, by its place in the picker: the system's first.
    PickLanguage(usize),
    /// Albums play at the same loudness, or each at its own.
    Normalize(bool),
    /// Pick a folder of music to add.
    AddFolder,
    FolderPicked(PathBuf),
    /// Stop looking in the folder at this place in the list.
    RemoveFolder(usize),
}

#[relm4::component(pub)]
impl Component for SettingsPage {
    type Init = Player;
    type Input = SettingsMsg;
    type Output = ();
    type CommandOutput = ();

    view! {
        gtk::ScrolledWindow {
            set_hscrollbar_policy: gtk::PolicyType::Never,
            set_vexpand: true,

            Clamp {
                set_max_width: MAX_WIDTH,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_spacing: 36,
                    set_margin_top: 18,
                    set_margin_bottom: 48,
                    set_margin_start: 36,
                    set_margin_end: 36,

                    gtk::Label {
                        set_label: &tr!("settings"),
                        set_xalign: 0.0,
                        add_css_class: "pochette-heading",
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,

                        gtk::Label {
                            set_label: &tr!("settings-language"),
                            set_xalign: 0.0,
                            add_css_class: "pochette-subheading",
                        },
                        #[local_ref]
                        language_picker -> gtk::MenuButton {
                            set_halign: gtk::Align::Start,
                        },
                        gtk::Label {
                            set_label: &tr!("settings-language-restart"),
                            #[watch]
                            set_visible: model.language != model.language_at_start,
                            set_wrap: true,
                            set_xalign: 0.0,
                            add_css_class: "dim-label",
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,

                        gtk::Label {
                            set_label: &tr!("settings-playback"),
                            set_xalign: 0.0,
                            add_css_class: "pochette-subheading",
                        },
                        gtk::Box {
                            set_spacing: 24,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 4,
                                set_hexpand: true,

                                #[name = "normalize_label"]
                                gtk::Label {
                                    set_label: &tr!("settings-normalize"),
                                    set_xalign: 0.0,
                                },
                                gtk::Label {
                                    set_label: &tr!("settings-normalize-detail"),
                                    set_wrap: true,
                                    set_xalign: 0.0,
                                    add_css_class: "dim-label",
                                },
                            },
                            #[name = "normalize"]
                            gtk::Switch {
                                set_valign: gtk::Align::Center,
                                set_active: Settings::load().normalize,
                                connect_active_notify[sender] => move |switch| {
                                    sender.input(SettingsMsg::Normalize(switch.is_active()));
                                },
                            },
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,

                        gtk::Label {
                            set_label: &tr!("settings-local"),
                            set_xalign: 0.0,
                            add_css_class: "pochette-subheading",
                        },
                        gtk::Label {
                            set_label: &tr!("settings-local-detail"),
                            set_wrap: true,
                            set_xalign: 0.0,
                            add_css_class: "dim-label",
                        },
                        #[local_ref]
                        folder_list -> gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_spacing: 6,
                            #[watch]
                            set_visible: !model.folders.is_empty(),
                        },
                        gtk::Button {
                            set_label: &tr!("settings-local-add"),
                            set_halign: gtk::Align::Start,
                            connect_clicked => SettingsMsg::AddFolder,
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,

                        gtk::Label {
                            set_label: &tr!("settings-devices"),
                            set_xalign: 0.0,
                            add_css_class: "pochette-subheading",
                        },
                        #[local_ref]
                        devices -> gtk::Stack {},
                    },
                },
            },
        }
    }

    fn init(
        player: Player,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let language = Settings::load().language;
        let picker = ChoicePicker::new(&tr!("settings-language"));
        let names: Vec<String> = std::iter::once(tr!("settings-language-system"))
            .chain(LANGUAGES.iter().map(|(_, name)| (*name).to_owned()))
            .collect();
        let current = language.as_deref().map_or(0, |language| {
            LANGUAGES
                .iter()
                .position(|(tag, _)| *tag == language)
                .map_or(0, |index| index + 1)
        });
        picker.set_choices(&names, current);
        let input = sender.input_sender().clone();
        picker.connect_picked(move |index| input.emit(SettingsMsg::PickLanguage(index)));

        let model = Self {
            devices: Devices::builder().launch(()).detach(),
            language_at_start: language.clone(),
            language,
            language_picker: picker,
            player,
            folders: Settings::load().library_folders,
            folder_list: gtk::Box::default(),
        };
        model.show_folders(&sender);
        let devices = model.devices.widget();
        let language_picker = model.language_picker.widget();
        let folder_list = &model.folder_list;

        let widgets = view_output!();
        widgets
            .normalize
            .update_relation(&[gtk::accessible::Relation::LabelledBy(&[widgets
                .normalize_label
                .upcast_ref()])]);
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: SettingsMsg, sender: ComponentSender<Self>, root: &Self::Root) {
        match msg {
            SettingsMsg::Show => self.devices.emit(DevicesMsg::Open),
            SettingsMsg::Hidden => self.devices.emit(DevicesMsg::Closed),
            SettingsMsg::PickLanguage(index) => {
                let language = index
                    .checked_sub(1)
                    .and_then(|index| LANGUAGES.get(index))
                    .map(|(tag, _)| (*tag).to_owned());
                Settings::update(|settings| settings.language.clone_from(&language));
                self.language = language;
            }
            SettingsMsg::Normalize(normalize) => {
                Settings::update(|settings| settings.normalize = normalize);
                self.player.set_normalize(normalize);
            }
            SettingsMsg::AddFolder => pick_folder(root, &sender),
            SettingsMsg::FolderPicked(folder) => {
                if !self.folders.contains(&folder) {
                    self.folders.push(folder);
                    self.folders_changed(&sender);
                }
            }
            SettingsMsg::RemoveFolder(index) => {
                if index < self.folders.len() {
                    self.folders.remove(index);
                    self.folders_changed(&sender);
                }
            }
        }
    }
}

impl SettingsPage {
    /// Look in the folders as they are now, and say so.
    fn folders_changed(&self, sender: &ComponentSender<Self>) {
        let folders = self.folders.clone();
        Settings::update(|settings| settings.library_folders.clone_from(&folders));
        crate::local::set_folders(folders);
        self.show_folders(sender);
    }

    /// List the folders, each with a button to stop looking in it.
    fn show_folders(&self, sender: &ComponentSender<Self>) {
        while let Some(child) = self.folder_list.first_child() {
            self.folder_list.remove(&child);
        }
        for (index, folder) in self.folders.iter().enumerate() {
            let remove = gtk::Button::builder()
                .label(tr!("settings-local-remove"))
                .valign(gtk::Align::Center)
                .build();
            let sender = sender.clone();
            remove.connect_clicked(move |_| sender.input(SettingsMsg::RemoveFolder(index)));
            self.folder_list.append(&devices::row(
                &display(folder),
                // The folder's own name, at the end, matters most.
                gtk::pango::EllipsizeMode::Middle,
                None,
                &remove,
            ));
        }
    }
}

/// Ask for a folder of music, in the system's dialog.
fn pick_folder(root: &gtk::ScrolledWindow, sender: &ComponentSender<SettingsPage>) {
    let dialog = gtk::FileDialog::builder()
        .title(tr!("settings-local-pick"))
        .modal(true)
        .build();
    if let Some(home) = home() {
        dialog.set_initial_folder(Some(&gtk::gio::File::for_path(home)));
    }
    let window = root.root().and_downcast::<gtk::Window>();
    let sender = sender.clone();
    dialog.select_folder(
        window.as_ref(),
        gtk::gio::Cancellable::NONE,
        move |picked| {
            if let Some(folder) = picked.ok().and_then(|file| file.path()) {
                sender.input(SettingsMsg::FolderPicked(folder));
            }
        },
    );
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// The folder as people read it: `~/Music` rather than `/home/someone/Music`.
pub(crate) fn display(folder: &Path) -> String {
    match home().and_then(|home| folder.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(inside) if inside.as_os_str().is_empty() => "~".to_owned(),
        Some(inside) => format!("~/{}", inside.display()),
        None => folder.display().to_string(),
    }
}
