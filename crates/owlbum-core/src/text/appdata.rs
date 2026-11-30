//! Sentences of the app data area: the app data folder, `app.sqlite`,
//! settings and the recent list (docs/02-data.md, "The app data folder").

/// What was being done, for an `internal` error while working out where the
/// app data folder is.
pub const FINDING_FOLDER: &str = "finding the folder for Owlbum's settings";

/// What was being done, for an `internal` error while creating the app data
/// folder.
pub const CREATING_FOLDER: &str = "creating the folder for Owlbum's settings";

/// What was being done, for an `internal` error while opening `app.sqlite`.
pub const OPENING_SETTINGS: &str = "opening Owlbum's settings";

/// What was being done, for an `internal` error while setting a damaged
/// `app.sqlite` aside.
pub const RESETTING_SETTINGS: &str = "resetting Owlbum's damaged settings";

/// What was being done, for an `internal` error while reading `app.sqlite`.
pub const READING_SETTINGS: &str = "reading Owlbum's settings";

/// What was being done, for an `internal` error while writing `app.sqlite`.
pub const SAVING_SETTINGS: &str = "saving Owlbum's settings";

/// Told once after a damaged `app.sqlite` was set aside and a new one made
/// (docs/08-desktop-and-release.md, "Startup sequence", step 4).
pub const SETTINGS_RESET: &str =
    "Owlbum's settings could not be read and were reset. Your photos and albums are not affected.";

/// `setting_out_of_range`: `app_settings_set` was given a value the setting
/// cannot hold.
pub fn setting_out_of_range(key: &str) -> String {
    format!("That value can't be used for the setting {key}.")
}

/// What was being done, for an `internal` error when the folder dialog
/// could not be shown.
pub const PICKING_FOLDER: &str = "showing the folder dialog";

/// What failed when the browser could not be opened.
pub const OPENING_ADDRESS: &str = "opening the address in your browser";

/// Doing: opening a file or folder in the user's own program (the licence,
/// the notices, the log folder).
pub const OPENING_FILE: &str = "opening the file";

/// The window could not enter or leave full screen.
pub const FULL_SCREEN: &str = "changing to or from full screen";

/// The name Windows shows for a picture Owlbum opens (docs/08, "Opening
/// pictures").
pub const PICTURE_TYPE: &str = "Picture";

/// Owlbum's line in Windows' Default apps page.
pub const APP_DESCRIPTION: &str = "Look through folders of photos and star the best ones.";

/// What was being done, for an `internal` error while making Owlbum the
/// program that opens pictures, or no longer.
pub const ASSOCIATING: &str = "changing which program opens pictures";

/// The name of the note that explains the app data folder.
pub const README_FILE: &str = "README.md";

/// The note written into the app data folder when it is missing
/// (docs/02-data.md, "The app data folder"). Plain words for someone who
/// found the folder and wonders what may be deleted.
pub const README: &str = "\
# Owlbum's app data folder

This folder holds Owlbum's settings and its cache. Your photos, stars,
tags, notes and edits are not kept here: they live in each album folder, in its
`.owlbum` folder. Deleting this whole folder loses your settings and
presets, but nothing about any photo.

Close Owlbum before you delete anything here.

| What | What it is | Safe to delete? |
|---|---|---|
| `app.sqlite` | Your settings, your edit presets, the recent albums, where you were in each album, and the list of cached thumbnails. | No. Deleting it resets your settings and loses your presets and the recent list. |
| `app.damaged-*.sqlite` | An old copy of `app.sqlite` that could not be read and was set aside. | Yes. |
| `thumbs/` | Thumbnails. | Yes. They are made again as you browse, the same as **Clear cache** in Settings. |
| `full/` | Full-size copies made for zooming. | Yes. They are made again when needed. |
| `renders/` | Edited photos on their way to being saved. | Only while Owlbum is closed. A save that was cut short may still need its file here; Owlbum clears old ones itself. |
| `models/` | Downloaded tagging models. | Yes, but you will need to download them again in Settings to tag photos. This also deletes `models/custom.json`. |
| `models/custom.json` | The list of models you added yourself. | Yes, but you lose that list and have to add them again. |
| `runtime/` | The downloaded program that runs the tagging models. | Yes, but you will need to download it again to tag photos. |
| `webview/` | The window's own browser data. | Yes, while Owlbum is closed. It is made again. |
| `logs/` | Log files, for reporting problems. | Yes. |
| `update-install-failed.txt` | Why the last update failed to install. Owlbum reads and deletes it at the next start. | Yes. |
| `LICENSE.txt` | A copy of the licence, written by a development build. | Yes. |
| `README.md` | This note. | Yes. It is written again at the next start. |
";
