//! The real platform calls behind file actions
//! ([`crate::commands::file::Desktop`]): the bin, the file manager, the
//! clipboard, dragging out and the native Save and close dialogs.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::commands::file::Desktop;
use tauri::{AppHandle, Manager, Runtime};

/// The platform calls, over the main window.
pub struct NativeDesktop<R: Runtime> {
    app: AppHandle<R>,
    /// Kept for the life of the program: on Linux the clipboard's content
    /// is served by this object and goes when it is dropped.
    clipboard: Mutex<Option<arboard::Clipboard>>,
}

impl<R: Runtime> NativeDesktop<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            clipboard: Mutex::new(None),
        }
    }

    fn with_clipboard(
        &self,
        job: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
    ) -> Result<(), String> {
        let mut held = self.clipboard.lock().unwrap_or_else(|p| p.into_inner());
        if held.is_none() {
            *held = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        let clipboard = held.as_mut().ok_or_else(String::new)?;
        job(clipboard).map_err(|e| e.to_string())
    }

    /// One write of a picture to the Windows clipboard, owned by the main
    /// window: the PNG first, then the bitmap (issue 322).
    #[cfg(windows)]
    fn write_picture(&self, png: &[u8], dib: &[u8]) -> Result<(), String> {
        /// `CF_DIBV5`.
        const DIBV5: u32 = 17;
        let owner = self
            .app
            .get_webview_window("main")
            .and_then(|w| w.hwnd().ok())
            .map_or(std::ptr::null_mut(), |h| h.0);
        // 200 tries 5 ms apart: a clipboard viewer reading the last
        // picture holds it for a moment.
        let _open =
            clipboard_win::Clipboard::new_attempts_for(owner, 200).map_err(|e| e.to_string())?;
        clipboard_win::raw::empty().map_err(|e| e.to_string())?;
        if let Some(format) = clipboard_win::register_format("PNG") {
            clipboard_win::raw::set_without_clear(format.get(), png).map_err(|e| e.to_string())?;
        }
        clipboard_win::raw::set_without_clear(DIBV5, dib).map_err(|e| e.to_string())
    }
}

impl<R: Runtime> Desktop for NativeDesktop<R> {
    fn pick_folder(&self, title: &str, start: Option<&Path>) -> Option<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        let mut dialog = self.app.dialog().file().set_title(title);
        if let Some(start) = start.filter(|p| p.is_dir()) {
            dialog = dialog.set_directory(start);
        }
        if let Some(window) = self.app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog.blocking_pick_folder()?.into_path().ok()
    }

    fn save_file(&self, title: &str, name: &str, kind: &str, extension: &str) -> Option<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        let mut dialog = self
            .app
            .dialog()
            .file()
            .set_title(title)
            .set_file_name(name)
            .add_filter(kind, &[extension]);
        if let Some(window) = self.app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog.blocking_save_file()?.into_path().ok()
    }

    fn open_file(&self, title: &str, kind: &str, extension: &str) -> Option<PathBuf> {
        use tauri_plugin_dialog::DialogExt;
        let mut dialog = self
            .app
            .dialog()
            .file()
            .set_title(title)
            .add_filter(kind, &[extension]);
        if let Some(window) = self.app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        dialog.blocking_pick_file()?.into_path().ok()
    }

    fn confirm_close(&self, message: &str, detail: &str) -> bool {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        let mut dialog = self
            .app
            .dialog()
            .message(format!(
                "{message}

{detail}"
            ))
            .title("Owlbum")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                owlbum_core::text::edit::CLOSE_ANYWAY.to_owned(),
                owlbum_core::text::edit::GO_BACK.to_owned(),
            ));
        if let Some(window) = self.app.get_webview_window("main") {
            dialog = dialog.parent(&window);
        }
        dialog.blocking_show()
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        trash::delete(path).map_err(|e| match e {
            trash::Error::Os { description, .. } => description,
            other => other.to_string(),
        })
    }

    fn reveal(&self, path: &Path) -> Result<(), String> {
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        self.with_clipboard(|c| c.set_text(text))
    }

    /// Windows (issue 322): written by Owlbum, not arboard. arboard opens
    /// the clipboard with no owner window, and then `SetClipboardData`
    /// may fail ("Thread does not have a clipboard open", os error 1418);
    /// it also encodes the PNG while holding the clipboard, and gives up
    /// after 25 ms when a clipboard viewer is reading the last picture.
    /// Here both formats are made first, the main window owns the
    /// clipboard, opening waits up to a second, and a failed write is
    /// tried again.
    #[cfg(windows)]
    fn copy_image(&self, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
        use std::time::Duration;
        let png = owlbum_core::files::clipboard_png(width, height, &rgba)?;
        let dib = owlbum_core::files::clipboard_dibv5(width, height, &rgba);
        drop(rgba);
        // One write at a time with the other clipboard actions.
        let _held = self.clipboard.lock().unwrap_or_else(|p| p.into_inner());
        let mut last = String::new();
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            match self.write_picture(&png, &dib) {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    #[cfg(not(windows))]
    fn copy_image(&self, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
        self.with_clipboard(|c| {
            c.set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: rgba.into(),
            })
        })
    }

    #[cfg(windows)]
    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String> {
        let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        let _open = clipboard_win::Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
        // The list replaces whatever the clipboard held.
        clipboard_win::raw::empty().map_err(|e| e.to_string())?;
        clipboard_win::raw::set_file_list(&list).map_err(|e| e.to_string())
    }

    #[cfg(target_os = "linux")]
    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String> {
        linux::copy_files(&self.app, paths)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn copy_files(&self, _paths: &[PathBuf]) -> Result<(), String> {
        Err(owlbum_core::text::files::NOT_SUPPORTED.to_owned())
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn start_drag(&self, paths: Vec<PathBuf>, icon: Vec<u8>) -> Result<(), String> {
        let window = self
            .app
            .get_webview_window("main")
            .ok_or_else(|| "no window".to_owned())?;
        // Linux: not offered yet (`Capabilities::current`), so not reached
        // until a drag is shown to land on a real desktop (issue 147). The
        // GTK path of `drag` writes `file://` and the path as it is, so a
        // space or `#` would break the URI: it is given the path already
        // percent-encoded.
        #[cfg(target_os = "linux")]
        let paths: Vec<PathBuf> = paths
            .iter()
            .map(|p| {
                let uri = owlbum_core::files::file_uri(p);
                PathBuf::from(uri.trim_start_matches("file://"))
            })
            .collect();
        let (send, receive) = std::sync::mpsc::channel();
        self.app
            .run_on_main_thread(move || {
                #[cfg(target_os = "linux")]
                let target = match window.gtk_window() {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = send.send(Err(e.to_string()));
                        return;
                    }
                };
                #[cfg(windows)]
                let target = window;
                // Copy only: the receiving program never moves the original.
                let started = drag::start_drag(
                    &target,
                    drag::DragItem::Files(paths),
                    drag::Image::Raw(icon),
                    |_, _| {},
                    drag::Options {
                        skip_animatation_on_cancel_or_failure: false,
                        mode: drag::DragMode::Copy,
                    },
                );
                let _ = send.send(started.map_err(|e| e.to_string()));
            })
            .map_err(|e| e.to_string())?;
        receive.recv().map_err(|e| e.to_string())?
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn start_drag(&self, _paths: Vec<PathBuf>, _icon: Vec<u8>) -> Result<(), String> {
        Err(owlbum_core::text::files::NOT_SUPPORTED.to_owned())
    }
}

/// Linux: files on the clipboard through the window's GTK (issue 147).
#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;

    use tauri::{AppHandle, Runtime};

    /// The formats offered, in order of preference: GNOME Files, Nemo and
    /// Caja read the first; Dolphin, browsers and chat programs the second.
    const TARGETS: [&str; 2] = ["x-special/gnome-copied-files", "text/uri-list"];

    /// Puts the files on the CLIPBOARD selection. GTK serves them while
    /// Owlbum runs, on X11 and Wayland alike; after Owlbum quits they stay
    /// only where a clipboard manager took a copy.
    pub fn copy_files<R: Runtime>(app: &AppHandle<R>, paths: &[PathBuf]) -> Result<(), String> {
        let gnome = owlbum_core::files::gnome_copied_files(paths);
        let uris = owlbum_core::files::uri_list(paths);
        let (send, receive) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            let targets: Vec<gtk::TargetEntry> = TARGETS
                .iter()
                .zip(0u32..)
                .map(|(name, info)| gtk::TargetEntry::new(name, gtk::TargetFlags::empty(), info))
                .collect();
            let set = clipboard.set_with_data(&targets, move |_, data, info| {
                let bytes = if info == 0 {
                    gnome.as_bytes()
                } else {
                    uris.as_bytes()
                };
                data.set(&data.target(), 8, bytes);
            });
            let _ = send.send(set);
        })
        .map_err(|e| e.to_string())?;
        if receive.recv().map_err(|e| e.to_string())? {
            Ok(())
        } else {
            Err("the system clipboard did not take the files".to_owned())
        }
    }
}
