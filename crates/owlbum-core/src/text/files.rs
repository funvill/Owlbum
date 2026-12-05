//! Messages and native dialog wording for file actions: the Recycle Bin or
//! Trash, show in folder, copying and dragging photos out
//! (docs/06-editing-and-file-actions.md, "File actions").

/// `photo_not_found` for a command on one photo.
pub const NOT_FOUND_ONE: &str = "That photo is not in the album any more.";

/// `photo_not_found` for a command on several photos.
pub const NOT_FOUND_MANY: &str = "Those photos are not in the album any more.";

/// `file_missing`: the photo's file is gone.
pub const FILE_MISSING: &str = "That photo's file is not there any more.";

/// `file_missing` for a drag: none of the files is left.
pub const DRAG_GONE: &str = "Couldn't drag the photos: the files are not there any more.";

/// `drag_failed`: the system refused the drag.
pub fn drag_failed(reason: &str) -> String {
    format!("Couldn't drag the photos: {reason}")
}

/// `trash_failed`: the command could not run at all.
pub fn trash_failed(reason: &str) -> String {
    format!("Couldn't delete: {reason}")
}

/// `internal`: show in folder failed.
pub fn reveal_failed(reason: &str) -> String {
    format!("Couldn't show the photo: {reason}")
}

/// `clipboard_failed` for copy path.
pub fn copy_text_failed(reason: &str) -> String {
    format!("Couldn't copy the text: {reason}")
}

pub fn copy_path_failed(reason: &str) -> String {
    format!("Couldn't copy the path: {reason}")
}

/// `clipboard_failed` for copy image.
pub fn copy_image_failed(reason: &str) -> String {
    format!("Couldn't copy the photo: {reason}")
}

/// `clipboard_failed` for copy files.
pub fn copy_files_failed(reason: &str) -> String {
    format!("Couldn't copy the photos: {reason}")
}

/// `view_only`: the album's files cannot be changed.
pub const VIEW_ONLY: &str = "This album is view-only.";

/// `not_supported`: the platform does not offer this action.
pub const NOT_SUPPORTED: &str = "This is not supported on this platform yet.";

/// `internal`: the photo could not be decoded for copying.
pub const READ_FAILED: &str = "Couldn't read that photo.";

/// What was being done, for an `internal` error.
pub const TRASHING: &str = "moving photos to the bin";
/// What was being done, for an `internal` error.
pub const COPYING: &str = "copying photos";
pub const COPYING_TEXT: &str = "copying text";
/// What was being done, for an `internal` error.
pub const DRAGGING: &str = "dragging photos";
/// What was being done, for an `internal` error.
pub const REVEALING: &str = "showing the photo in its folder";

/// The bin's name on this platform.
pub const fn bin() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

/// A per-file failure: the drive has no bin, so the file is left where it
/// is rather than deleted for good.
pub fn no_bin() -> String {
    format!("This drive has no {}.", bin())
}

/// The trash confirm's message.
pub fn trash_message(count: usize, first_name: &str) -> String {
    if count == 1 {
        format!("Move \"{first_name}\" to the {}?", bin())
    } else {
        format!("Move {count} photos to the {}?", bin())
    }
}

/// The trash confirm's detail line.
pub fn trash_detail(count: usize) -> String {
    let them = if count == 1 { "it" } else { "them" };
    format!("You can restore {them} from the {}.", bin())
}

/// The trash confirm's accepting button.
pub fn trash_button() -> String {
    format!("Move to {}", bin())
}

/// The trash confirm's refusing button.
pub const CANCEL: &str = "Cancel";

/// Save frame as photo on something that is not a video.
pub const NOT_A_VIDEO: &str = "Only a video has frames to save.";

/// Save frame as photo found no free name.
pub const NO_FREE_NAME: &str = "every name for it is taken";

/// Save frame as photo failed.
pub fn frame_failed(reason: &str) -> String {
    format!("Couldn't save the frame: {reason}")
}

/// What `file_save_frame` was doing, for an unexpected failure.
pub const SAVING_FRAME: &str = "saving a frame";

// Save copies (docs/06-editing-and-file-actions.md, "Save copies").

/// A copy that cannot be made small enough for the size limit.
pub const COPY_TOO_BIG: &str = "it could not be made small enough for the size limit";

/// A picture too large for a WebP file.
pub const WEBP_TOO_LARGE: &str = "a WebP cannot be larger than 16,383 pixels on a side";

/// A file chosen to read a preset from that is not one.
pub const PRESET_NOT_ONE: &str = "That file is not an Owlbum export preset.";
/// A preset file a newer Owlbum wrote.
pub const PRESET_NEWER: &str = "That preset was made by a newer Owlbum. Update Owlbum to use it.";
/// A preset file with a name or a choice this version cannot use.
pub const PRESET_UNUSABLE: &str = "That preset has a choice this Owlbum cannot use.";
/// The titles of the two preset file dialogs.
pub const PRESET_WRITE_TITLE: &str = "Write the preset to a file";
pub const PRESET_READ_TITLE: &str = "Read a preset from a file";
/// What the file dialogs call a preset file.
pub const PRESET_FILES: &str = "Owlbum export preset";

/// `not_a_folder`: no folder was chosen for the copies.
pub const COPIES_NO_FOLDER: &str = "Choose a folder for the copies.";

/// `not_a_folder`: the folder for the copies cannot be made or written.
pub fn copies_folder_failed(reason: &str) -> String {
    format!("Couldn't use that folder for the copies: {reason}")
}

/// `internal`: copies are already being saved.
pub const COPIES_BUSY: &str = "Copies are already being saved.";

/// `setting_out_of_range`: an option of the dialog is outside its range.
pub const COPIES_BAD_OPTIONS: &str = "One of the choices for the copies is out of range.";

/// A copy that could not be written, for the failure list.
pub fn copy_failed(reason: &str) -> String {
    format!("Couldn't save the copy: {reason}")
}

/// The title of the folder picker for the copies.
pub const COPIES_PICK_TITLE: &str = "Choose the folder for the copies";

/// `internal`: Show in folder after saving copies found no copy.
pub const COPIES_NOTHING_TO_SHOW: &str = "There is no saved copy to show.";

/// What `file_save_copies` was doing, for an unexpected failure.
pub const SAVING_COPIES: &str = "saving copies";
/// The label of a failure to write a preset file.
pub const WRITING_PRESET: &str = "writing the preset";
