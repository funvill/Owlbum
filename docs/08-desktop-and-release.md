# Desktop, release and tests

This part covers what makes Owlbum a desktop program rather than a page: starting and quitting, the window, menus, the Settings dialog, the keyboard shortcut overlay, updates, About, What's new, logs and failures. It then covers how Owlbum is packaged, released and tested.

Behaviour of the grid, viewer, filters, edits and tagging belongs to parts 4 to 7. Where this part names one of their features it says which file owns it.

## Identity

| Field | Value |
|---|---|
| Product name | `Owlbum` |
| Identifier | `com.funvill.owlbum` |
| Binary name | `owlbum` (`owlbum.exe` on Windows) |
| Repository | `github.com/funvill/Owlbum` |
| Licence | MIT |
| First version | `0.1.0` |
| Description | "Look through folders of photos, star the best ones, find things by what is in them, and drag photos into other programs." |

**The version has one source.** It is `version` under `[workspace.package]` in the root `Cargo.toml`. Both crates inherit it. `src-tauri/tauri.conf.json` has no `version` key, so Tauri reads it from the crate. `ui/package.json` is private and its version is never shown; the page learns the version from `app_startup`.

**Every test build has a new version.** `scripts/build-test.sh` raises the last number of the workspace version, turns the `Unreleased` section of `CHANGELOG.md` into that version's section, commits both to `main` and pushes it (no tag: a version tag starts a real release, which only a person makes), and builds the exe. `CHANGELOG.md` follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/): each change that a user would notice is added under `Unreleased` in the same pull request as the change.

**A development build** is one compiled with debug assertions. It uses the identifier `com.funvill.owlbum.dev`, the name `Owlbum Dev` and the `OwlbumData Dev` / `owlbum-dev` app data folder (see [Data](02-data.md)), so it runs beside an installed copy and never touches its data. The identifier and name come from `src-tauri/tauri.dev.conf.json`, merged by the page's `app:dev` script (`npm --prefix ui run app:dev`); the shell picks the `Dev` app data folder when the build has debug assertions **or** carries an identifier ending in `.dev` (`owlbum_lib::is_dev_build`), so a release-profile build started with the dev config still never touches an installed copy's data.

## Starting

### Command line

```text
owlbum [--log] [--help] [folder]
```

| Rule | Detail |
|---|---|
| The folder | The first argument that does not begin with `-`. |
| A relative path | Resolved against the working directory of the launch that gave it. |
| A file instead of a folder | The folder that holds the file is opened, with that picture current and shown (owner's feedback, #184; see [Browsing](04-browsing.md#opening-a-picture)). This is how the file manager opens a picture with Owlbum: `"owlbum.exe" "%1"`. |
| `--log` (or `--log=debug`) | Turns on debug lines in the log, as `OWLBUM_LOG=debug` does, and copies every line to the terminal (stderr), as a development build does (owner's feedback on 0.2.16, #317). For a scan that looks stuck: the log then says which stage it is in, how fast it goes, which files are slow, and each command the window calls with its time. A Windows release build has no terminal, so there the lines are only in the log file. It applies to the copy that starts; given to a second launch, it changes nothing in the copy already running. |
| `--help` or `-h` | Prints the usage and the options (`owlbum_core::app::HELP`) and exits, before app data or the log are opened. A Windows release build has no terminal to print to, so there it exits showing nothing. |
| Other arguments beginning with `-` | Ignored, with two exceptions for the Windows installer (#193): `--associate-pictures` or `--forget-pictures` as the first argument registers or removes Owlbum's picture entries for the current user (see [Opening pictures](#opening-pictures)) and exits at once, with no window, no app data and no log. |
| A path that cannot be opened | Owlbum starts normally and the page shows the `album_open` error (see [Browsing](04-browsing.md)). |

### Which album opens at start

The first rule that applies wins.

| Order | Situation | Result |
|---|---|---|
| 1 | A folder (or a picture) was given on the command line | That folder opens, with the picture shown. |
| 2 | `reopen_last` is true and the newest entry in `recent` still exists | That album reopens where it was (see [Browsing](04-browsing.md)). |
| 3 | Otherwise | The start screen. |

### Startup sequence

1. Work out the app data folder: `OWLBUM_DATA_DIR`, else the location in [Data](02-data.md). Create it. Owlbum computes this path itself and does not use Tauri's default folders, which are named after the identifier.
2. Open the log (see [Logs](#logs)) and install the panic hook.
3. Register the single-instance plugin. If another copy is running, hand it the arguments and exit (see below).
4. Open `app.sqlite`. If it is damaged, rename it `app.damaged-<timestamp>.sqlite`, start with a new one, and tell the user once: "Owlbum's settings could not be read and were reset. Your photos and albums are not affected."
5. Log the start line: version, platform, package kind, app data folder, development or not.
6. Build the menu.
7. Register the `owlbum://` protocol and the commands.
8. Create the window, hidden, with the restored geometry.
9. Load the page. The page calls `app_startup` once it has drawn. The reply carries everything the page needs to begin: version, platform, the settings, the recent list, the launch folder if any, the folder to reopen if any, the first-start notice flag, and What's new notes if any are due.
10. Show the window when `app_startup` arrives, or after 3 seconds, whichever is first.
11. Start the update timer (see [Updates](#updates)).

If `app_startup` has not arrived 30 seconds after the page was asked to load, that is a fatal error of phase `page` (see [Failure handling](#failure-handling)).

### Single instance and second launches

There is one window and one running copy per app data folder.

- A second launch sends its arguments and working directory to the first copy and exits with code 0.
- The first copy restores its window from minimised, shows it and gives it focus.
- If the second launch named a folder, the first copy opens it, exactly as More > Open folder would. Opening another album asks no question, because every edit is already in the album (see [Editing and file actions](06-editing-and-file-actions.md)). If it named a picture, its folder opens with the picture shown; if that folder is already open, only the current photo changes.
- The single-instance plugin is not registered when `OWLBUM_DATA_DIR` is set, so tests can run several copies at once, each with its own data folder.

### Handing a folder to the page

A folder can arrive before the page is listening, so an event alone is not enough.

| Moment | What happens |
|---|---|
| A folder arrives before `app_startup` | It is kept as the pending folder, with the picture the launch named if any. A later one replaces it. |
| The page calls `app_startup` | The reply includes the pending folder (`launch_folder`) and picture (`launch_photo`), which are then cleared. |
| A folder arrives after `app_startup` | The `open_folder` event (`{ path, photo }`) is emitted at once. |

## The window

One window, titled `Owlbum <version>` (for example `Owlbum 0.1.3`), so a tester can always tell which build is running. While an album is open the title goes on with ` - ` and the folder the user opened: the album's root, or the scope folder inside it in a scoped open, for example `Owlbum 0.1.3 - C:\example\folder\album` (owner's feedback, #182; the folder was in the top bar before). Rust sets it when `album_open` succeeds and puts `Owlbum <version>` back when the album closes (`album_close`, or the close that starts every `album_open`). It has no child windows.

| Property | Value |
|---|---|
| Default size | 1440 × 900 |
| Minimum size | 960 × 600 |
| Background while loading | The theme's window colour (see [Visual design](09-visual-design.md)), so there is no white flash. |
| Webview data folder | `<app data>/webview`, set on the window builder (`data_directory`). Nothing Owlbum relies on is kept there. Like the rest of the app data folder, it is kept by an uninstall, even with the "delete application data" box ticked (see [Packaging](#packaging)). |
| Developer tools | Development builds only. |
| Files dropped on the window | Never navigate the webview. Rust receives the drop; a dropped folder is opened through `open_folder` (see [Browsing](04-browsing.md)). |

### Geometry

The `window` setting holds `{ "x", "y", "width", "height", "maximised" }`. The four numbers are the bounds of the window when it is not maximised, in physical pixels.

**Saving.** The shell remembers the bounds whenever the window moves or is resized while it is neither maximised, minimised nor full screen. It writes the setting 2 seconds after the last change and again when the window closes. Full screen is never saved.

**Restoring.**

| Saved value | Result |
|---|---|
| Missing or not an object | Default size, centred. |
| Any number missing or not finite | Default size, centred; `maximised` is still honoured. |
| Width or height below the minimum | Raised to the minimum. |
| Width or height larger than the display it lands on | Reduced to that display's work area. |
| Position fails the off-screen check | The size is kept and the window is centred on the primary display. |
| `maximised` is true | The window is placed, then maximised. |

**Off-screen check.** The position is used only if the title bar can be reached on some display `d`: `x + width > d.x + 100` and `x < d.x + d.width − 100` and `y >= d.y − 10` and `y < d.y + d.height − 50`.

On Linux under Wayland a program cannot read or set its window position. There only the size and the maximised state are restored.

As built (#58): the window is made hidden (`visible: false`), placed, and shown when `app_startup` arrives or 3 seconds after start, whichever is first. The saved bounds are the window's outer position and inner size, which is what Tauri sets back. On Linux the size is the webview's: under Wayland GTK draws the title bar and shadow inside the window, the inner size Tauri reports includes them, and the window grew by them (52 × 89 pixels in WSLg) at every start (found in the Linux pass of #69). Under Wayland the saved position is `0, 0` and setting it does nothing. "The display it lands on" is the display that holds the saved top-left corner, else the primary display. The loading background is `--bg` (`#161618`), set as the window's `backgroundColor` in `tauri.conf.json`; a unit test keeps the two the same.

### Closing and quitting

Closing the window quits Owlbum. Quit, the window's close button, and an update install all go through the same steps.

1. `app_closing` is emitted with an empty payload; the shell keeps the reason (close, quit or update) to itself. The page ends edit mode as Done, saves the session (see [Browsing](04-browsing.md#saving)), waits for a running save as [Editing and file actions](06-editing-and-file-actions.md#closing-and-quitting) describes, and calls `app_close_ready`. If the page has not answered within 3 seconds and no save is running, the close carries on without it.
2. Only when `edit_target` is `file`: the shell asks Rust how many photos have an edit that is not saved into its file (`waiting` from `edit_status`). If the count is above zero it shows the native question whose wording and buttons are owned by [Editing and file actions](06-editing-and-file-actions.md#closing-and-quitting). "Go back" cancels the close. An update install that has already asked does not ask again. With `edit_target = album` Done is the save, nothing is waiting, and no question is asked.
3. The window geometry is saved.
4. The open album is closed: its writer thread finishes, the `lock` file is removed, and tagging and scanning stop.
5. A downloaded AppImage update is installed, when there is one ([Install](#install)). The process exits with code 0.

As built (#47, `src-tauri/src/closing.rs`): the window's close request is held and the steps run on a thread of their own; a second close while they run is ignored. Before step 2 the shell asks a running save to stop after its current photo and waits for it (at most 2 minutes). The native question uses the dialog plugin's two custom buttons, which cannot choose the default button, so "Close anyway" is the default on Windows (Esc is "Go back"), the same limit as the trash confirm (#148). "Go back" lets saves run again and allows the next close. While it waits the page shows "Finishing saving…" in the place of Save all (#160). More > Quit (`Ctrl+Q`) and `app_quit` start these steps with `closing::requested` (#58); the update install starts them with reason `update` (`closing::requested_for`, #62). Step 3 writes the bounds the window last had (`src-tauri/src/window.rs`). Before the album closes in step 4, tagging stops: the model download is cancelled, the run in hand is told to end and the models are unloaded.

If step 4 takes longer than 5 seconds the process exits anyway and the log says so. Every typed change was already committed when its command returned, so nothing typed is lost. As built (#199): once the close question is past, a watchdog thread gives steps 3 and 4 (geometry, tagging, closing the album) 5 seconds (`closing::CLOSE_WAIT`); if they have not finished it logs "closing the album did not finish within 5 s; exiting anyway" and ends the process. Quit, the close button and an update install share it; a stalled close before an update install exits without installing (the log says so), and the next check offers the update again. Step 4 waits for an album open or close already under way (`Session::one_at_a_time`). Shell tests replace the exit with a hook (`Closing::set_exit_hook`).

## The More menu

There is no menu bar (owner's feedback on 0.1.4, #197). A **More** button (`⋯`, named "More") sits in the top bar beside the Settings gear, with or without an album, and opens a menu that holds what the menu bar and the Tidy button did. Each row shows its key from the [key table](#the-key-table), where it has one.

| Item | Key | Action |
|---|---|---|
| Open folder… | `Ctrl+O` | A native folder dialog titled "Open a folder of photos" (`app_pick_folder`); a chosen folder opens. |
| Open recent | none | A submenu of the last 10 folders of the recent list (`app.sqlite` keeps 12), each by its full path; one not found is disabled with the reason. Disabled, "No folders opened yet", while the list is empty (owner's feedback on 0.2.2, #263). |
| Close folder | `Ctrl+W` | Closes the album and shows the start screen (see [Browsing](04-browsing.md)). Disabled when no album is open. The top bar has no Close folder button (#263). |
| Rescan | none | Rescans the open album (see [Media and scanning](03-media-and-scanning.md)). Disabled when no album is open. |
| Tidy… | none | Opens the Tidy dialog (see [Organising](05-organising.md)). Disabled when no album is open, and in a view-only album, with the reason. |
| Faces | none | Opens the Faces page (see [Tagging](07-tagging.md#faces); #356). Disabled when no album is open. |
| separator | | |
| Thumbnails (checkbox) | `T` | Shows or hides the thumbnails (`panel.grid_shown`; #185, see [Browsing](04-browsing.md#hiding-and-moving-the-panels)). |
| Details panel (checkbox) | `I` | Shows or hides the details panel (`panel.details_shown`). |
| Thumbnails at the bottom (checkbox) | none | Moves the thumbnails between the left column and the bottom strip (`panel.grid_place`). Settings > Appearance has the same choice, and the preview's three-mode Thumbnails button sets the same two settings (#228). |
| Full screen | `F11` | Makes the window full screen, or returns it as it was before (`app_full_screen`). This is the window, not the full-screen viewer. The menu item is the window alone; the key F11 also has the slideshow step (see [Full screen and the slideshow](#full-screen-and-the-slideshow)). |
| Reload (development builds only) | `Ctrl+R` | Reloads the page. |
| Developer tools (development builds only) | `Ctrl+Shift+I` | Opens or closes the developer tools (`app_developer_tools`). |
| separator | | |
| Open the data folder | none | Opens the app data folder in the file manager (`app_open_data_folder`). |
| separator | | |
| Keyboard shortcuts | `?` | Opens the shortcut overlay. |
| What's new | none | Shows the notes for this version. |
| Manual | none | Opens the user manual on the project's website, `https://funvill.github.io/Owlbum/manual.html` (`MANUAL_URL`), in the user's browser (`app_open_manual`; #269). |
| The update item (see [Updates](#states)) | none | Its text follows the update state; `app_update_choose` checks, downloads or installs. Disabled while a check, download or install runs. |
| Give feedback | `F2` | Opens the feedback address in the user's browser (`app_open_feedback`). |
| About Owlbum | `F1` | Opens the About box. |
| separator | | |
| Quit | `Ctrl+Q` | Quits, through the steps in [Closing and quitting](#closing-and-quitting) (`app_quit`). |

Rules:

- **The page handles every key.** With no native menu there are no accelerators: F1, F2, F11, `Ctrl+O`, `Ctrl+W`, `Ctrl+Q` (and `Ctrl+R`, `Ctrl+Shift+I` in development builds) are ordinary `everywhere` rows marked `typing`, so they also act while focus is in a text field. Like every row they do nothing while a dialog is open.
- **Check automatically** (`updates.auto`) is in Settings only; it was a Help menu checkbox.
- **Menu text** is the page's (`ui/src/text/app.ts`, `moreText`).

As built (#197): the menu is `ui/src/features/album/MoreMenu.tsx`, and `useAppKeys` there handles the keys. The Rust menu (`src-tauri/src/menu.rs`), its copy of the key table (`keymap.rs`), the `app_menu` event and the menu text are gone. With them went T and I acting twice (once as the View menu's accelerators, once in the page). The checkboxes are drawn from the settings when the menu opens, so there is nothing to keep in step. Whether WebView2 lets the page take F11, `Ctrl+R` and `Ctrl+W` before its own browser keys is not checked in the running app (open question).

### Full screen and the slideshow

F11 cycles three steps (owner's feedback on 0.1.7, #225). Each press moves to the next:

1. **Full screen.** The window fills the screen.
2. **Slideshow.** The window stays full screen and the slideshow starts over it (see [Browsing](04-browsing.md#slideshow)). With nothing to show (no album, an empty result, edit mode) this press goes straight to step 3.
3. **Back.** The slideshow ends and the window goes back to its place and size from before step 1, maximised again if it was.

**Esc** leaves at once: in step 1 it leaves full screen, in step 2 it ends the slideshow and leaves full screen; either way the window is back as before step 1. In step 1 anything else that holds Esc goes first: a dialog, a menu, the viewer, edit mode, a map filling the window, or a text field. More > Full screen enters full screen, or leaves it (and any slideshow), without the slideshow step.

As built (#225): the page keeps the step (`ui/src/features/viewer/fullScreen.ts`). `app_full_screen { on }` only sets the window: entering remembers its outer position, inner size and maximised state (`window::BeforeFullScreen`), and leaving sets them back, so the window state survives the whole cycle. Full screen is never saved in the `window` setting. If the window leaves full screen by some other way (the system), the page's step is not told; the next F11 then moves on from the step it holds.

## Settings dialog

The gear button in the top bar opens Settings. It is a modal dialog, responsive (90% of the window up to 1440 × 1000 px, retaining the usual outer gutters) and of one height while switching tabs, so it does not jump as the tabs change. Esc, the close button or a click on the backdrop closes it. Every change is saved at once through `app_settings_set`; there is no Save button. The Photo info tab is the one that writes to the open album instead (`album_fields_set`).

The settings are grouped in seven tabs, listed down the left (owner's feedback on 0.2.2, #268; Photo info came with #311): **General**, **Editing**, **Appearance**, **Maps**, **Photo info**, **Photo tagging** and **Updates**. Only the chosen tab's settings show, and they scroll on their own when they do not fit. The tabs follow the WAI-ARIA tabs pattern (see [Visual design](09-visual-design.md#tabs)). Settings opens at General the first time, then at the tab last used for as long as Owlbum runs; the tagging notes' **Settings** link opens it at Photo tagging. In a window narrower than 720 px the tabs become a row above the settings.

```text
+------------------------------------------------------------------------+
| Settings                                                           [x] |
|                                                                        |
|  General         | [x] Reopen the last album at start                  |
|  Editing         | [ ] Open pictures with Owlbum                       |
|  Appearance      |                                                     |
|  Maps            | Thumbnail cache                                     |
|  Photo tagging   | Uses 12.4 GB of [ 20 ] GB             [Clear cache] |
|  Updates         | Thumbnails are made again when needed. Clearing     |
|                  | loses nothing.                                      |
|                  |                                                     |
|                                                                [Close] |
+------------------------------------------------------------------------+
```

| Tab | Control | Key | Rules |
|---|---|---|---|
| General | Reopen the last album at start (checkbox) | `reopen_last` | |
| General | Open pictures with Owlbum (checkbox) | none: the registry | Windows only, see [Opening pictures](#opening-pictures). Read with `app_associate_status` when the dialog opens; changed with `app_associate`. Turning it on says "Choose Owlbum in Default apps to finish." |
| General | Cache limit (whole number of GB) | `cache.limit_gb` | 1 to 1000. Saved when the field loses focus or Enter is pressed. A value outside the range is put back and the field says why. Lowering the limit prunes at once. |
| General | Cache use (text) | none | From `app_cache_usage`: the bytes held by `thumbs/` and `full/`. Read when the dialog opens and after a clear. |
| General | Clear cache (button) | none | Opens a confirm strip: "Clear 12.4 GB of thumbnails? They are made again as you browse." with **Cancel** and **Clear**. Clear calls `app_cache_clear`, which deletes `thumbs/`, `full/` and their `cache_entries` rows. Models, settings and albums are not touched. |
| Editing | When I edit a photo (two radio buttons) | `edit_target` | `album` ("Keep the edit in the album": Done is the save and the file is never touched) or `file` ("Save edits into the photo file": an edit is "Edited · not saved" until Save writes it into the file). The option text and what each does are owned by [Editing and file actions](06-editing-and-file-actions.md#what-save-means). |
| Editing | Ask before Save all overwrites the photo files (checkbox) | `save_all.ask` | On by default; off once the Save all question's "Don't ask again, always overwrite" was ticked (#209). See [Editing and file actions](06-editing-and-file-actions.md#save-all). |
| Editing | Ask before moving photos to the Recycle Bin (Trash on Linux) (checkbox) | `trash.ask` | On by default; off once the delete question's "Don't ask me again" was ticked (#236). See [Editing and file actions](06-editing-and-file-actions.md#move-to-the-recycle-bin-or-trash). |
| Appearance | Theme (three radio buttons) | `theme` | **Same as Windows** (the default: light or dark as chosen in Windows), **Dark** or **Light** (issue 75). Changes the page and the window's title bar at once. See [Visual design](09-visual-design.md#colour-tokens). |
| Appearance | Language (a list) | `language` | "Same as Windows (<language>)" (null, the default), English, and each translation found; a development build also lists the pseudo-language (issue 76). The new language is shown from the next start, and the dialog says so. See [Visual design](09-visual-design.md#languages). |
| Appearance | Thumbnails (two radio buttons) | `panel.grid_place` | **At the left** or **Along the bottom, under the preview**. Choosing also shows the thumbnails. The same setting as More > Thumbnails at the bottom. |
| Appearance | Slideshow interval (a list) | `slideshow.interval` | "Slideshow: each photo shows for" 2, 3, 5 (the default), 8, 10, 15, 20, 30 or 60 seconds; a saved value outside the list is added to it (#225). See [Browsing](04-browsing.md#slideshow). |
| Maps | Load maps from the internet (checkbox) | `maps_online` | Ticked is true, cleared is false. Unset shows as cleared. This is the same answer the Map tab's question records (see [Browsing](04-browsing.md)). |
| Photo info | The open album's [photo info fields](02-data.md#photo-info-fields) (#311). With no album open: "Open an album to choose its photo info fields." Otherwise a line of explanation, then the list in order. Each row is a check box named after the field, which turns it on or off, with a line under it such as "One line of text · in Notes · on 12 photos · written as Title · built in" (the property it is written to, #312; "written as Owlbum's own" for a field with none); **Move up** and **Move down** icon buttons (off at the ends); and, for the owner's own fields, **Change** (`pencil`) and **Delete** (`trash`) icon buttons. **Add field…** opens a form under the list: Name, What it holds (one line of text, longer text, one from a list, several from a list), Shown in (Notes or Place), **Written as** (#312: Owlbum's own field, Title, Description, Keywords, Headline, Creator, Copyright, Location, City, State or province, Country; Owlbum's own field at first; under it "Where the value goes in an exported copy or a .xmp file. Other photo programs read the standard ones; only Owlbum reads its own.") and, for a list, "Choices, one on each line", with **Add field** and **Cancel**; a note says that what a field holds cannot be changed later. Change opens the same form under the row without What it holds. The form asks for a name and for at least one choice before it sends; what the album refuses shows in the form, which stays open. Delete asks in a strip under the row, "Delete the field {name}? N photos have a value in it, and those values are deleted too. Ctrl+Z brings them back while this album stays open.", with Cancel and **Delete field**. Add field… is off at 30 fields of the owner's own. Under the list, the check box **Keep a .xmp file beside each photo** (#312; `album_sidecars`, `album_sidecars_set`; [Data](02-data.md#info-that-travels-with-the-files)), off at first, with the line "Titles, notes, people, places and tags are written to a small file next to each photo (IMG_1234.jpg.xmp), so other programs can read them and they stay with the photo when the folder is copied. The photos themselves are not changed." While files are still to be written the line reads "Writing the files: N photos to go. Untick to stop." ("Writing the files: 1 photo to go. Untick to stop."), read again every 2 seconds; there is no progress bar and no Cancel. In a view-only album every control is off with the view-only reason. | none (the album's `fields` table, and its `meta` key `sidecars`) | `ui/src/features/app/FieldsSettings.tsx`. |
| Photo tagging | The jobs, their models, downloads and removal | `tagging.describe`, `tagging.keywords`, `tagging.notice_seen` | Owned entirely by [Tagging](07-tagging.md). This part only gives it a place in the dialog. |
| Updates | Check for a new version once a day (checkbox) | `updates.auto` | The only place to change it: the Help menu's Check automatically went with the menu bar (#197). |
| Updates | Version and last check (text) | `updates.last_check` | "never" when null. |
| Updates | Check now (button) | none | The manual check, the same as the Help item. |

In a view-only album every control here still works, because none of them writes to the album.

As built (#59, `ui/src/features/app/SettingsDialog.tsx`): Check now came with the updater (#62). The tabs are the `Tabs` control (`ui/src/controls/Tabs.tsx`, #268); the tab shown is kept in `ui/src/features/app/settingsOpen.ts`, not saved as a setting. The Photo tagging tab is `ui/src/features/app/TaggingSettings.tsx` (#57). A refused change shows "Couldn't keep the setting: <reason>" as a toast. Changing `edit_target` reads `edit_status` again, because what waits to be saved depends on it. The cache limit's message reads "Use a whole number from 1 to 1000. The limit was put back."

## Opening pictures

Owner's feedback on 0.1.3 (#184): people can use Owlbum as their main picture viewer.

- **Settings > General > Open pictures with Owlbum** registers Owlbum, for the current user and with no administrator rights, as a program that opens every picture format of the media registry (stills and RAW, not video: `registry::picture_extensions`). It writes, under `HKEY_CURRENT_USER\Software`:
  - `Classes\Owlbum.Picture`: the ProgID, with `DefaultIcon` (the program's icon) and `shell\open\command` = `"<owlbum.exe>" "%1"`.
  - `Classes\<ext>\OpenWithProgids\Owlbum.Picture` for each extension, so Owlbum is offered in "Open with".
  - `Classes\Applications\owlbum.exe`, with its open command and `SupportedTypes`.
  - `Owlbum\Capabilities` (`ApplicationName`, `ApplicationDescription`, `FileAssociations`: each extension to the ProgID) and `RegisteredApplications\Owlbum` pointing at it, so Owlbum is listed in Windows' Default apps.
  Then it tells Explorer that file types changed and opens Windows' Default apps page (`ms-settings:defaultapps`), where the user chooses Owlbum. Windows 10 and 11 do not let a program make itself the default silently, so Owlbum never writes the extensions' own default or `UserChoice`.
- **Turning it off** removes every entry above, and only those: the extensions' keys and other programs' entries stay.
- **On or off** is read from the registry each time: on when the ProgID's open command names this copy of the program. Registered for another copy (an older install place, a development build) reads as off, and turning it on points it at this copy.
- **Double-clicking a picture** then starts Owlbum with the file (see [Command line](#command-line)), or hands it to the running copy.
- **Tests** never touch the real registry: the writes go through the `Registry` trait (`owlbum_core::app::assoc`), which shell tests fill with a map, as file actions use the `Desktop` trait.
- **The installer** offers it as an opt-in only (#193): a checkbox "Open pictures with Owlbum" on its welcome page, unticked by default, never a silent takeover. Ticked, the installer runs `owlbum --associate-pictures` after installing; that mode writes the entries above for the installed copy (`assoc::register`, the same code as Settings) and exits without a window. Silent, passive and update (`/UPDATE`) installs skip the welcome page, so they never register anything. The hooks are `src-tauri/windows/hooks.nsh` (`bundle.windows.nsis.installerHooks`); the checkbox is added through the welcome page's `MUI_PAGE_CUSTOMFUNCTION_SHOW`, since the hooks file is included before Tauri's template declares its pages. Tauri's own `bundle.fileAssociations` is not used: it writes the associations without asking.
- **The uninstaller** runs `owlbum --forget-pictures` first (`assoc::unregister`), so no "Open with" entry points at a removed program. An update's uninstall (`/UPDATE`) keeps them. Both modes exit 0 when they worked and 1 when not; the installer goes on either way. Whether the checkbox looks right and the entries come and go on a real install and uninstall is checked by the owner (the installer is built in the checks, not run).
- **Linux** (as built, 2026-11-28): the packages do it, not Settings. The `.deb` and the AppImage carry one `.desktop` entry, from the template `src-tauri/linux/owlbum.desktop` (`bundle.linux.deb.desktopTemplate`; Tauri's AppImage build reuses the `.deb`'s data, so both get it). Its `MimeType` line names every format Owlbum reads by itself: pictures, camera RAW and video (not HEIC and AVIF, which need a system codec Linux builds do not have). A registry test (`the_linux_desktop_entry_names_every_format_owlbum_reads_itself`) keeps the line and the media registry in step. `Exec=owlbum %F`, so the file manager hands over the chosen files and Owlbum opens the first (see [Command line](#command-line)). Installing the package makes Owlbum appear in "Open with"; making it the default is the user's choice in the file manager, as on Windows. `app_associate_status` answers `available: false` on Linux and Settings leaves the checkbox out, since there is nothing for Owlbum to write: the entry comes and goes with the package. Video is listed on Linux and not on Windows because a `.desktop` entry only adds Owlbum to "Open with", never takes a file type over.

## Keyboard shortcuts

### The key table

There is one table of keys, `ui/src/keys/keymap.json`. Three things read it and nothing else defines a key:

- the page's key handlers, which look up the pressed key in the table and run the action with that id;
- the shortcut overlay, which lists the table;
- the More menu, which shows a row's key beside its item.

A key that changes in the table changes in all three. A page test fails if a handler exists for an id that is not in the table, or a row has no handler. There is no native menu, so the shell reads no key (#197).

Each row has these fields:

| Field | Meaning |
|---|---|
| `id` | A stable name such as `browse.star`. The label shown in the overlay is the text-module entry with the same id. |
| `place` | `everywhere`, `browse`, `viewer` or `edit`. |
| `keys` | One or more keys. Each is a `KeyboardEvent.key` value, with `Ctrl+`, `Shift+` and `Alt+` in front when needed, in that order. Letters are written in upper case and match in either case. The space bar is written `Space` (its `key` is a single space). The first key is the one hints show, such as the photo menu's "F" for Star. |
| `hold` | True when the action lasts only while the key is down. |
| `repeat` | True when holding the key repeats the action. |
| `dev` | True for an `everywhere` row that exists only in development builds. The page matches it only in a development build, and the overlay leaves it out. |
| `typing` | True when the row also acts while typing in a text field (never in a dialog). |

A flag that is false is left out of the file. The page checks the file when it loads (`ui/src/keys/table.ts`) and matches keys with `ui/src/keys/match.ts`. The `menu` flag, for the native menu bar's accelerators, went with the menu bar (#197).

Matching rules, the same for every row:

| Rule | Detail |
|---|---|
| Typing | A row is ignored while focus is in a text field, a select, an editable element, a dialog or the Filters panel, unless it is marked `typing` (F6 and Shift+F6, so focus can leave the search box). Rows marked `typing` are still ignored in a dialog and the Filters panel. Edit mode's sliders do not count as typing. The Filters panel is marked `data-keys="dialog"`; a full-page layer that has its own rows, such as the viewer, is marked `data-keys="surface"` so it is not taken for a dialog. While a dialog is open the page ignores the rows wherever focus is. |
| Controls | While a button, link, checkbox, radio button, switch or tab has focus, Enter and Space are left to it. Other rows still act. A grid tile is not such a control. |
| Menus | While focus is in a menu, its own keys (arrows, Home, End, Enter, Space, Esc, Tab) are left to it. Any other row closes the menu and then acts. |
| Handled keys | A key that a control already handled (a slider's or a splitter's arrows) or that is part of composing text is ignored. |
| Modifiers | A key pressed with a modifier the row does not name is ignored. Meta (the Windows or Super key) never matches. `Ctrl+` is the Ctrl key: version 1 runs on Windows and Linux only. |
| Symbols | Every key that is a single character other than a letter (`?`, `[`, `]`, `\`, `+`, `=`, `-`, `0`) matches on the character produced, so it works on keyboards where it needs Shift or AltGr. Windows reports AltGr as Ctrl+Alt. |
| Letters | On a layout of another alphabet, where a key gives a letter that is not Latin (Cyrillic, Greek), a letter row matches the physical key (`KeyboardEvent.code`). Punctuation and symbols never do, so Dvorak's `.` is not E and AltGr+E's `€` is not E. |
| Repeat | An auto-repeated press acts only on a `repeat` row. A `hold` row starts on the first press and ends when its key is released, whatever the modifiers or focus are by then. |
| Place | `browse` rows apply in the grid, the timeline, the map and the preview. While the viewer, the slideshow or edit mode is open, only its own rows and the `everywhere` rows apply. |
| Dialogs and menus | Esc closes the topmost dialog, menu or overlay first. Nothing else reaches the rows beneath. |

### Every key

What each action does is owned by the part named in the last column. This table owns only which key reaches it.

| Id | Place | Keys | Action | Flags | Owner |
|---|---|---|---|---|---|
| `app.shortcuts` | everywhere | `?` | Open or close the shortcut overlay | | this part |
| `app.about` | everywhere | `F1` | About Owlbum | typing | this part |
| `app.feedback` | everywhere | `F2` | Give feedback on GitHub | typing | this part |
| `app.open_folder` | everywhere | `Ctrl+O` | Open folder | typing | this part |
| `app.full_screen` | everywhere | `F11` | Full screen, then the slideshow, then the window as it was (see [Full screen and the slideshow](#full-screen-and-the-slideshow)) | typing | this part |
| `app.quit` | everywhere | `Ctrl+Q` | Quit | typing | this part |
| `app.close_folder` | everywhere | `Ctrl+W` | Close folder | typing | 04 |
| `app.reload` | everywhere | `Ctrl+R` | Reload the page (development builds only) | dev, typing | this part |
| `app.developer_tools` | everywhere | `Ctrl+Shift+I` | Toggle developer tools (development builds only) | dev, typing | this part |
| `app.next_region`, `app.previous_region` | everywhere | `F6`, `Shift+F6` | Move focus to the next or previous region: top bar, filter bar, grid, preview, details panel | typing | [09](09-visual-design.md#accessibility-baseline) |
| `browse.previous`, `browse.next` | browse | `ArrowLeft`, `ArrowRight` | Previous or next photo | repeat | [04](04-browsing.md) |
| `browse.extend_previous`, `browse.extend_next` | browse | `Shift+ArrowLeft`, `Shift+ArrowRight` | Extend the selection one photo | repeat | 04 |
| `browse.up`, `browse.down` | browse | `ArrowUp`, `ArrowDown` | The photo in the row above or below, nearest by position (#319) | repeat | 04 |
| `browse.page_up`, `browse.page_down` | browse | `PageUp`, `PageDown` | The photo a viewport's height up or down | repeat | 04 |
| `browse.first`, `browse.last` | browse | `Home`, `End` | First or last photo | | 04 |
| `browse.open_viewer` | browse | `Enter`, `Space` | Open the full-screen viewer | | 04 |
| `browse.escape` | browse | `Escape` | Close the photo menu, else reduce the selection to the current photo | | 04 |
| `browse.select_all` | browse | `Ctrl+A` | Select every photo shown in the result | | 04 |
| `browse.select_none` | browse | `Ctrl+D` | Select nothing | | 04 |
| `browse.star` | browse | `F`, `S` | Star or unstar | | [05](05-organising.md) |
| `browse.hide` | browse | `H` | Hide or unhide | | 05 |
| `browse.score_up`, `browse.score_down` | browse | `Ctrl+ArrowUp`, `Ctrl+ArrowDown` | Photo score up or down one (plain Up and Down until #319 gave them to moving between rows) | | 05 |
| `browse.undo` | browse | `Ctrl+Z` | Undo | | 05 |
| `browse.edit` | browse | `E` | Edit the current photo | | [06](06-editing-and-file-actions.md) |
| `browse.rotate_left`, `browse.rotate_right` | browse | `[`, `]` | Rotate anticlockwise or clockwise | | 06 |
| `browse.boxes` | browse | `B` | Show or hide boxes | | 04 |
| `browse.before` | browse | `\` | Show the original | hold | 06 |
| `browse.copy` | browse | `Ctrl+C` | Copy the photo, or the files when several are selected | | 06 |
| `browse.trash` | browse | `Delete` | Move to the Recycle Bin or Trash | | 06 |
| `browse.toggle_grid` | browse | `T` | Show or hide the thumbnails (also More > Thumbnails) | | 04 |
| `browse.toggle_details` | browse | `I` | Show or hide the details panel (also More > Details panel) | | 04 |
| `viewer.previous`, `viewer.next` | viewer | `ArrowLeft`, `ArrowRight` | Previous or next photo | repeat | 04 |
| `viewer.first`, `viewer.last` | viewer | `Home`, `End` | First or last photo | | 04 |
| `viewer.close` | viewer | `Enter` | Close the viewer | | 04 |
| `viewer.escape` | viewer | `Escape` | Back to fit if zoomed in, else close the viewer | | 04 |
| `viewer.play` | viewer | `Space` | Play or pause a video | | 04 |
| `viewer.details` | viewer | `I` | Show or hide the details panel | | 04 |
| `viewer.zoom_in`, `viewer.zoom_out` | viewer | `+` or `=`, `-` | Zoom in or out | repeat | 04 |
| `viewer.fit` | viewer | `0` | Back to fit | | 04 |
| `viewer.star` | viewer | `F`, `S` | Star or unstar the shown photo | | 05 |
| `viewer.hide` | viewer | `H` | Hide or unhide the shown photo | | 05 |
| `viewer.score_up`, `viewer.score_down` | viewer | `ArrowUp` or `Ctrl+ArrowUp`, `ArrowDown` or `Ctrl+ArrowDown` | Photo score up or down one; Ctrl as on the review screen | | 05 |
| `viewer.undo` | viewer | `Ctrl+Z` | Undo | | 05 |
| `viewer.rotate_left`, `viewer.rotate_right` | viewer | `[`, `]` | Rotate anticlockwise or clockwise | | 06 |
| `viewer.boxes` | viewer | `B` | Show or hide boxes | | 04 |
| `viewer.before` | viewer | `\` | Show the original | hold | 06 |
| `viewer.copy` | viewer | `Ctrl+C` | Copy the shown photo | | 06 |
| `slideshow.pause` | slideshow | `Space` | Pause or resume | | [04](04-browsing.md#slideshow) |
| `slideshow.previous`, `slideshow.next` | slideshow | `ArrowLeft`, `ArrowRight` | Previous or next photo | repeat | 04 |
| `slideshow.end` | slideshow | `Escape` | End the slideshow and leave full screen | | 04 |
| `edit.done` | edit | `Enter` | Done | | 06 |
| `edit.cancel` | edit | `Escape` | Cancel | | 06 |
| `edit.rotate_left`, `edit.rotate_right` | edit | `[`, `]` | Rotate anticlockwise or clockwise | | 06 |
| `edit.before` | edit | `\` | Show the original | hold | 06 |

Delete has no `viewer` row on purpose: [Editing and file actions](06-editing-and-file-actions.md#move-to-the-recycle-bin-or-trash) keeps the key out of the viewer so a stray press removes nothing; the photo menu's item is still offered there. `E`, `Ctrl+A` and `Ctrl+D` have no `viewer` rows either. `?` opens the overlay from every place, edit mode included.

The timeline has no keys of its own. It uses the `browse` rows; Left and Right step in date order, and Home and End go to the first and last photo (see [Browsing](04-browsing.md)).

A cell that names two ids stands for two rows of the file, one per key. If this table and the key tables in parts 4 to 6 ever disagree, the owning part is right and this table and `keymap.json` are corrected.

### The overlay

`?` or More > Keyboard shortcuts opens the overlay. `?` again, Esc or a click outside closes it. It opens over the grid, the viewer, the slideshow and edit mode. It does not open while typing.

```text
+------------------------------------------------------------------+
| Keyboard shortcuts                                           [×] |
|------------------------------------------------------------------|
| Grid and preview  (where you are)   | Everywhere                 |
|  ←  →          Previous, next photo |  ?        Keyboard shortcuts|
|  Home  End     First, last photo    |  F1       About Owlbum      |
|  Enter  Space  Open the viewer      |  F2       Give feedback     |
|  S  F          Star or unstar       |  Ctrl+O   Open folder       |
|  H             Hide or unhide       |  F11      Full screen       |
|  ↑  ↓          Photo score up, down |  Ctrl+Q   Quit              |
|  …                                  |                             |
|------------------------------------------------------------------|
| Full-screen viewer                  | Edit mode                   |
|  ←  →          Previous, next photo |  Enter    Done              |
|  S  F          Star or unstar       |  Esc      Cancel            |
|  …                                  |  …                          |
+------------------------------------------------------------------+
```

- The list for the place the user is in comes first and is marked "(where you are)". "Everywhere" sits beside it. The other places follow.
- Place headings are "Grid and preview", "Full-screen viewer", "Slideshow", "Edit mode" and "Everywhere". In the timeline or map the first heading reads "Timeline" or "Map".
- Keys are drawn as key caps. Arrow keys are drawn as arrows. Two keys for one action sit side by side. A hold key reads "hold \".
- Rows whose action is unavailable on this platform (a Linux gap, see the README) are left out.
- The overlay is read-only. Keys cannot be changed in version 1.

As built (#60, `ui/src/features/app/ShortcutOverlay.tsx`): each row of the table is one line, its keys side by side as caps and its label from `ui/src/text/keys.ts`; rows are not merged into pairs such as "Previous, next photo". Focus starts on the list rather than the close button, so the first Esc closes the overlay. At the owner's request the overlay has a **Settings…** button, which closes it and opens Settings. About and Give feedback are listed since #61. No row is left out for a platform yet, because no row is known to be missing on Windows or Linux: on Linux every key's action is there (checked in the Linux pass of #69). Dragging out has no key; where it is not offered (Linux, #240) the overlay says so in a note under the list (#147).

## Updates

Owlbum uses `tauri-plugin-updater`. The feed is a static file on GitHub Releases:

```text
https://github.com/funvill/Owlbum/releases/latest/download/latest.json
```

`latest.json` is written by the release workflow. It names the newest version and, for each installer, its address and signature. A draft release is invisible at that address, so nobody is offered a version until a person publishes it.

The plugin never checks by itself. Owlbum calls it at the moments below and nowhere else.

**What a check sends.** One HTTPS request for `latest.json`, and after the user agrees, one for the installer. No identifier, no album information and nothing about the computer is added. GitHub sees the address the request came from, as any web server does.

### When it checks

| Check | When | Shows a result |
|---|---|---|
| Quiet | 10 seconds after `app_startup`, then every 6 hours while Owlbum stays open, the rule below is tested. | Only when a newer version exists. A failure is logged and never shown. |
| Manual | More > Check for updates…, the About box, or Settings > Check now. | Always. |

The quiet check runs only when all of these hold:

- the build is installed (not a development build) and the updater is set up (see [The signing key](#the-signing-key));
- `OWLBUM_NO_UPDATE_CHECK` is unset or empty;
- `updates.auto` is true;
- the first-start notice has been answered: `updates.notice_seen` is true (see below);
- `updates.last_check` is null, or is later than now (the clock was turned back), or is at least 24 hours old.

`updates.last_check` is a number, milliseconds since the epoch. It is written after any check that got an answer, including "no release has been published yet". It is not written after a failure, so a check that failed offline is tried again at the next start.

The manual check ignores `updates.auto`, the environment variable and the 24 hours.

One check, one offer, one download and one install question exist at a time. A second request joins the one in progress. A manual check while an update is already downloaded offers the install again.

### What the first start says

On the first start, the page shows a notice on the start screen. No update check runs before it is answered.

> Owlbum checks GitHub for a new version once a day. Nothing about you or your photos is sent. You can turn this off in Settings.
>
> **Turn on** · **Turn off**

Turn on (the primary button) leaves `updates.auto` true. Turn off sets it false. There is no OK and no × (owner's feedback on 0.1.7, #228, and on 0.2.0, #236). Either answer sets the setting `updates.notice_seen` to true (through `app_update_notice_answer`) so the notice is never shown again, and after Turn on the quiet check may run in the same session. If the user opens an album without answering, the notice stays as a bar above the grid until answered.

### Turning it off

| Way | Effect |
|---|---|
| Settings > Updates | Sets `updates.auto` to false. Stops the quiet check. |
| `OWLBUM_NO_UPDATE_CHECK` set to any non-empty value | Stops the quiet check for that run. Does not change the setting. |

The manual check always works.

### States

The updater is a small state machine in the shell. Each change is sent to the page as `update_state` with `{ state, version?, percent? }`.

| State | Meaning | More menu's update item |
|---|---|---|
| `unavailable` | A development build, or the updater is not set up. | `Check for updates…` (answers with the message below) |
| `idle` | Nothing in progress. | `Check for updates…` |
| `checking` | A check is running. | `Checking for updates…` (disabled) |
| `available` | A newer version was found and offered. | `Download update <version>…` |
| `downloading` | The installer is downloading. | `Downloading update… N %` (disabled) |
| `ready` | The installer is downloaded and verified. | `Install update <version>…` |
| `installing` | Owlbum is closing to install. | `Installing update…` (disabled) |

A failed check or download returns to `idle`, or to `available` when a version is already known.

### Messages

These are page dialogs titled `Owlbum`. The first button is the default.

| Moment | Message | Buttons |
|---|---|---|
| Update found | `Owlbum <latest> is available (you have <current>).` | `Download`, `Release notes`, `Later` |
| Up to date (manual check) | `You have the newest version of Owlbum (<current>).` | `OK` |
| Check failed (manual check) | `Could not check for updates: <reason>` | `OK` |
| Development build | `Updates only work in the installed Owlbum.` | `OK` |
| Updater not set up | `This copy of Owlbum cannot update itself. Download new versions from the release page.` | `Open the release page`, `Close` |
| Download failed | `The update did not download: <reason>` | `Try again`, `Close` |
| Downloaded | `Owlbum <version> is ready to install. Owlbum will close and start again.` then, for an AppImage, `If you choose Later, Owlbum installs it when you close it.`, and for other packages `If you choose Later and close Owlbum, the update has to be downloaded again.` | `Restart now`, `Later` |
| Cannot install | `Owlbum cannot install this update by itself: <problem> Download it from the release page and install it from there.` | `Open the release page`, `Close` |
| Install failed | `The update did not install: <reason>` | `Open the release page`, `OK` |

- `<reason>` is the first non-empty line of the error, trimmed, at most 300 characters.
- **Release notes** opens `https://github.com/funvill/Owlbum/releases/tag/v<version>` in the user's browser, and the offer stays open.
- **Open the release page** opens `https://github.com/funvill/Owlbum/releases/latest`.
- **Later** keeps the state while Owlbum is open. The Help item offers the download or the install again. What closing Owlbum does to a downloaded update is under [Install](#install).
- A feed that answers 404 means no release has been published yet. That is "up to date", not a failure.
- An older version is never offered.

### Download

Download starts after the user chooses it and never before. While it runs:

- the Help item reads `Downloading update… N %`;
- the taskbar or dock entry shows a progress bar where the platform has one;
- `update_state` is sent each time the rounded percentage changes.

The plugin checks the installer's signature against the public key compiled into Owlbum. A file that fails the check is deleted and reported as a failed download.

### Install

Choosing **Restart now**:

1. Check that the update can be installed (table below). A problem shows "Cannot install" and nothing is closed.
2. Run the closing steps with reason `update`. If the user chooses "Go back", the install is called off and the state stays `ready`.
3. Install, then start the new version.

| Package | How it installs | What can stop it |
|---|---|---|
| Windows (NSIS) | The installer runs quietly as the current user. No administrator prompt. It starts Owlbum again when done. | The downloaded file is gone: `the downloaded update is gone.` |
| Linux AppImage | The running AppImage file is replaced by the new one, and Owlbum starts again from it. | The folder holding the AppImage cannot be written: `it cannot write to <folder>.` |
| Linux `.deb` | The package is installed through `pkexec`, so **the system asks for an administrator password**. Owlbum says so before it closes: "Your system will ask for an administrator password to install the update." with `Continue` and `Cancel`. | `pkexec` is missing or refuses: `there is no way to ask for the administrator password (pkexec).` A password prompt that was closed, or that the system could not show, is a failed install (below). |

**Later, then closing Owlbum** (#324). An AppImage update that is downloaded is installed as Owlbum closes, after the closing steps, and nothing is started again: the next start is the new version. An AppImage needs no password and no installer, so there is nothing to ask. On Windows and for a `.deb` nothing is installed at close, and the download is lost, because it is kept in memory only; the "Downloaded" message says so. A close that stalls (step 4 of [Closing and quitting](#closing-and-quitting)) or a computer that shuts down without closing Owlbum installs nothing. If the install at close fails, the next start shows "Install failed".

The new AppImage is written in full beside the old one and then takes its name in one step, so the program is always whole, whatever interrupts it.

If the install fails after Owlbum has closed its album, Owlbum starts the current version again and shows "Install failed". For a `.deb` the reason also says how to install it by hand: download it from the release page and run `sudo apt install ./Owlbum_<version>_amd64.deb`.

### The signing key

The updater plugin cannot work without a signing key pair. It verifies every download with it, and this cannot be switched off.

| Item | Where it lives |
|---|---|
| Private key and its password | GitHub Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Never in the repository. A person keeps a copy somewhere safe; if it is lost, installed copies can never be updated again. |
| Public key | `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. |

**The key is created by a person at final review**, with `npm run tauri signer generate`. Until then:

- the public key in the configuration is an empty string;
- Owlbum treats an empty public key as "the updater is not set up": the state is `unavailable`, no check is ever made, and the manual check shows the "cannot update itself" message;
- the update rules, the state machine, the menu text and the dialogs are all built and tested against a fake updater;
- the real path (download from GitHub, verify, install, restart) **cannot be exercised end to end**. It is tested by a person once the key exists, using the test feed below, before the first release is published.

Updater artefacts are only built by the release workflow. `bundle.createUpdaterArtifacts` is false in `tauri.conf.json` and true in `src-tauri/tauri.release.conf.json`, which the workflow merges. A local `tauri build` therefore needs no key.

### Test feed

`OWLBUM_UPDATE_FEED=<url>` replaces the feed address for that run. It is logged. The files it serves must be signed with the same key, because verification still applies. A release build accepts only `https://` addresses; a development build also accepts `http://127.0.0.1`.

### As built (#62)

- **Where it lives.** The rules (when the quiet check runs, the feed address, the menu text, `<reason>`) are plain functions in `owlbum_core::app::update`. The state machine is `src-tauri/src/update.rs`; the network work is behind its `UpdateSource` trait. `run` installs `PluginSource`, which drives `tauri-plugin-updater`; shell tests install a fake, and one test runs the real plugin against a feed served on `127.0.0.1` (`src-tauri/tests/lifecycle.rs`). No test reaches the network.
- **The key.** Created on 2026-11-28 at the owner's request. `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` holds the public key, with the GitHub feed as its endpoint and `windows.installMode` `quiet`. The private key and its password are the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and the owner keeps the only other copy in a password manager. Losing them means installed copies can never update again. The plugin is registered in every build, but its commands are not granted to the page; the page calls only Owlbum's own `app_` commands.
- **Development builds** never check, unless `OWLBUM_UPDATE_FEED` is set, so the test feed can be tried from a development build.
- **Outcomes are events.** Each change is `update_state`; each message of the table above is an `update_message` event `{ kind, … }` (`found`, `up_to_date`, `check_failed`, `dev_build`, `not_set_up`, `download_failed`, `downloaded`, `cannot_install`, `install_failed`), and the page draws it. `app_update_state` answers the state for the page's first look.
- **404 and other answers that are not a success.** The plugin reports them all the same way (`ReleaseNotFound`). So when it does, Owlbum asks the feed once more itself (a GET with redirects followed, `reqwest`, the plugin's own HTTP client crate) and reads the status alone (#178): 404 or 410 means nothing is published yet (up to date); any other failure, such as 500, is a failed check, "The update server answered HTTP 500." A network failure is a failed check. A normal check makes no extra request.
- **The More menu's update item acts in Rust** (`app_update_choose`): it checks, starts the download, or offers the install again, by state. The page draws its text from `update_state`.
- **The first-start notice** is a banner under the top bar, on the start screen and above an open album alike, until answered (`app_update_notice_answer`). After the × the quiet check's clock starts in the same session.
- **The quiet clock** starts at `app_startup` (or at the notice's answer) only when the updater is set up: 10 seconds, then every 6 hours, testing the rule each time.
- **Install.** Restart now runs the closing steps with reason `update` (`closing::requested_for`); "Go back" puts the state back to `ready`. After step 4 the plugin installs; on Windows the NSIS installer takes over and the process ends. If the install fails, the log says why, the reason is written to `update-install-failed.txt` in the app data folder, and the current version starts again; at `app_startup` that copy takes the file and sends "Install failed" (`install_failed`) once (#178). A failure inside the NSIS installer after Owlbum has ended is the installer's to show.
- **Taskbar progress (#178).** While the update downloads, the window's taskbar button shows the percentage (Tauri's `set_progress_bar`, `ITaskbarList3` on Windows); every other state clears it.
- **The Linux install checks (#178).** `owlbum_core::app::update::install_check` decides from the package (`tauri::utils::platform::bundle_type`, and `$APPIMAGE` for the file an AppImage replaces), whether that file's folder takes a new file (`folder_writable` makes one and removes it) and whether `pkexec` is on `PATH`. An AppImage whose folder cannot be written says "Cannot install" (`it cannot write to <folder>.`); a `.deb` without `pkexec` says "Cannot install" (`there is no way to ask for the administrator password (pkexec).`); a `.deb` with it sends `update_message` `{ kind: "admin_password" }`, which the page draws as "Your system will ask for an administrator password to install the update." with Continue and Cancel. Continue calls `app_update_install_confirmed`, which checks again for a problem (not the question) and runs the closing steps; Cancel leaves the state `ready`. The `.deb` is installed by the shell itself with `pkexec dpkg -i`, not by the plugin, because the plugin falls back to asking for the password through zenity or kdialog: `pkexec`'s exit codes are told apart (`deb_ended`, #324): 126 is "the password prompt was closed.", 127 is "your system did not give permission, or could not ask for the administrator password." (also what `pkexec` answers at once when the desktop runs no password agent), and any other is dpkg's own. Each is a failed install with its reason shown at the next start, and what `pkexec` and dpkg wrote goes to the log. Before #324 both codes called the install off without a message, so an update that could not ask for the password looked as if it had worked. After a Linux install Owlbum starts the new version itself (`app.restart()`); on Windows the installer does. The AppImage is still replaced by the plugin.
- **Install at close (#324).** `closing::run` calls `update::install_on_close` once the album is closed and the watchdog can no longer end the process. It acts only for a source whose `installs_on_close` is true (`owlbum_core::app::update::installs_on_close`: an AppImage alone) and a download that is `ready`. `update_message` `downloaded` carries `on_close`, which picks the dialog's second sentence. `replace_appimage` puts the file in place, for Restart now too, instead of the plugin, which moves the old file away before it writes the new one.
- **Real updates tried.** Windows: 0.2.0 to 0.2.1 (the owner, 2026-11-29). Linux, under WSL (Ubuntu 22.04, 2026-12-12, #324): the AppImage from 0.2.16 and from 0.2.19 to 0.2.20, also without FUSE, on another disk than `/tmp` and the home folder, and started through a symbolic link; the `.deb` from 0.2.19 to 0.2.20 as root, where `pkexec` asks nothing. Install at close was tried the same day with an AppImage built from the fix and numbered 0.2.19: Later and Quit, then 0.2.20 at the next start; a locked folder, where the next start says why. Typing the password on a real Linux desktop is still untried (#250). The AppImage keeps its file name, so a file called `Owlbum_0.2.16_amd64.AppImage` can hold a newer version.

## About box

F1 or More > About Owlbum opens a page dialog titled `About Owlbum`. Its content comes from `app_about`. The owner's rule (#61): it shows the version and a link to the GitHub repository.

```text
+--------------------------------------------------------------+
| About Owlbum                                             [×] |
|--------------------------------------------------------------|
| [owl]   Owlbum 0.1.0                                         |
|         Version 0.1.0 (windows x86_64)                       |
|                                                              |
| Look through folders of photos, star the best ones, find     |
| things by what is in them, and drag photos into other        |
| programs.                                                    |
| Created by Steven Smethurst @funvill                         |
|                                                              |
| Its thumbnails, settings and models are kept in:             |
| C:\Users\sam\AppData\Local\OwlbumData                        |
|                                                              |
| Built from the open-source project funvill/Owlbum on GitHub, |
| under the MIT License. Copyright (c) 2026 …                  |
| It includes software from other projects, each under its own |
| licence: see "Third-party notices".                          |
|                                                              |
| [Check for updates] [Licence] [Third-party notices] [Give feedback] |
|                                                         [OK] |
+--------------------------------------------------------------+
```

The paragraphs, in order:

1. `Owlbum <version>` and `Version <version> (<platform> <architecture>)`. On Linux the package kind follows: `deb` or `AppImage`.
2. The product description.
3. "Created by Steven Smethurst @funvill", where **@funvill** is a link: choosing it calls `app_open_author`, and Rust opens the author's blog, `https://blog.abluestar.com/` (`AUTHOR_URL`), in the user's browser. The network paragraph that stood here ("Everything stays on this computer. …") was removed on the owner's feedback on 0.2.2 (#263), which also overtook #261; the network uses are listed in [Architecture](01-architecture.md#network-rules) and on the site.
4. "Its thumbnails, settings and models are kept in:" and the app data folder.
5. The credits: "Built from the open-source project funvill/Owlbum on GitHub, under the MIT License." then the copyright line from `LICENSE`, then "It includes software from other projects, each under its own licence: see "Third-party notices"."
6. The model runtime: "ONNX Runtime <version>" once tagging has loaded it, else "ONNX Runtime: loads with the first photo-tagging model" (#202; see [Tagging](07-tagging.md), "Packaging").

As built (#61, `ui/src/features/app/AboutDialog.tsx`): the logo is the owner's gold owl (see [Visual design](09-visual-design.md)), a 128 px copy at `ui/src/assets/owlbum-icon.png` drawn at 64 px and bundled with the page. Under the credits is the repository's address, `https://github.com/funvill/Owlbum`, drawn as a link; choosing it calls `app_open_repository`, and Rust opens the address in the user's browser. The buttons are **Give feedback** (as F2) and **OK** (focused; Esc also closes). The other buttons came with #62 and the rest of #61: **Check for updates** shows while the updater's state is not `unavailable`; **Licence** opens `LICENSE.txt` from the resources (`bundle.resources` copies the repository's `LICENSE` there) or, when a development build has none, a copy of the licence compiled into the program, written to the app data folder; **Third-party notices** shows only when `THIRD-PARTY-NOTICES.txt` is among the resources (`app_about` answers `has_notices`): in an installed copy, whose installer carries the file made by `scripts/notices.mjs` (#66), but not in a development build or the test exe of `scripts/build-test.sh`, which have no such resource. The credits' last sentence ("It includes software from other projects…") is always shown. On Linux the version line ends with the package kind, `deb` or `AppImage` (#69, Linux pass), from `app_about`'s `package`: `appimage` when the `APPIMAGE` variable is set, else `deb`; a development build shows none.

The buttons sit in two rows (owner's feedback on 0.2.2, #263; in one row Check for updates stuck out of the box): Check for updates, Licence, Third-party notices and Give feedback on the first, wrapping if the window is too narrow for them; OK alone at the right on the second. The box uses the wide dialog size (620 px), so the first row fits on one line.

Buttons:

| Button | Action |
|---|---|
| `OK` (default; Esc) | Closes the box. |
| `Check for updates` | Closes the box and runs the manual check. Hidden when the state is `unavailable`. |
| `Licence` | Opens `LICENSE.txt` from the program's resources. |
| `Third-party notices` | Opens `THIRD-PARTY-NOTICES.txt` from the program's resources. |

A file that cannot be opened is shown in its folder instead, and the failure is logged.

## Feedback

F2, More > Give feedback or the About box's **Give feedback** opens the project's issues page in the user's own browser. This is the owner's decision on #61; it replaces a prefilled new-issue address.

```text
https://github.com/funvill/Owlbum/issues
```

Nothing about the computer is put in the address. No folder, file name, user name or log line is ever sent. The user finds or opens an issue there and decides what to write.

## What's new

After an update, Owlbum says what changed.

**The notes** are the released sections of the repository's `CHANGELOG.md` (Keep a Changelog), compiled into the program. Nothing is fetched. Each `## [x.y.z]` section is one entry, with its `### Added`, `### Changed`, `### Fixed` and `### Removed` groups and one item per bullet (wrapped lines joined). `Unreleased` is never shown, and a version with no items has no entry. A test checks that the file parses, is newest first, and has no version above the workspace version.

As built (#63, `owlbum_core::app::whats_new`): this replaces the planned `src-tauri/whats-new.json`, so the notes are written once, in the changelog. `app_startup` carries `whats_new`, the entries to show; empty shows nothing.

**When it shows.** `app_startup` compares the running version with `whats_new.last_seen`, part by part as numbers (so `0.1.10` is newer than `0.1.9`).

| Situation | Shown | `whats_new.last_seen` afterwards |
|---|---|---|
| `last_seen` is null (a first install) | Nothing | The running version, recorded at once |
| Running version is newer, and entries exist above `last_seen` up to the running version | Those entries, newest first | The running version, recorded when the dialog is closed |
| Running version is newer, and no such entries exist | Nothing | The running version |
| Running version equals `last_seen` | Nothing | Unchanged |
| Running version is older (a downgrade) | Nothing | The running version |
| A development build, or `OWLBUM_NO_WHATS_NEW` is set and not empty | Nothing | Unchanged |

Recording on close means a crash during start shows the notes again next time.

**How it looks.** A page dialog titled `What's new in Owlbum <version>`, with one bullet per item under its group's heading, and **OK**. When more than one entry is shown, each sits under its version number.

**More > What's new** shows the running version's entry at any time, or "Nothing new to show for this version." It never changes `whats_new.last_seen`.

## Logs

| Topic | Rule |
|---|---|
| File | `<app data>/logs/owlbum.log`. |
| Fallback | If that folder cannot be written: `<system temp>/owlbum-logs/owlbum.log`. If neither works, logging is off and nothing else is affected. |
| Rotation | When the log is first opened in a run and `owlbum.log` is over 2,000,000 bytes, it is renamed `owlbum.previous.log`, replacing the older one. It is not rotated again during that run. At most two files exist. |
| Line format | `[<UTC time, ISO 8601 with milliseconds>] <LEVEL> <area> <message>` |
| Levels | `ERROR`, `WARN`, `INFO`. `DEBUG` lines are written only when `OWLBUM_LOG=debug` or with `--log` on the command line (see [Command line](#command-line)), and only from Owlbum's own areas below: a library's debug lines (the EXIF reader's) quote bytes read from photos, which the log never holds (#317). The start line says whether they are on (`debug_log=`). |
| Areas | `app`, `album`, `scan`, `thumbs`, `tagging`, `edit`, `file`, `update`, `page`, `command`. |
| Write failures | Ignored. A full disk never stops the program because of the log. |
| Development builds, and `--log` | Lines also go to the console. |

**What is logged:** the start line; an album opening and closing, with its folder and whether it is view-only; each scan stage's start and end with its counts and time, at most a line every 30 seconds while a stage's files finish, and the scan's totals (#317); with debug lines on, files that take more than 5 seconds in one scan stage, with their path, and each command the window calls, with its name and time but not its arguments (area `command`); each file that could not be read, with its path and the reason; trash, copy, reveal, drag and save-edit results as counts; model downloads starting, finishing and failing; update lines (the feed when overridden, each check and its outcome, download, install, call-off); refused navigations and new windows, with their addresses; errors and warnings the page reports through `app_log`; panics with their backtrace; fatal errors with their technical block.

As built: the log file, its fallback and its rotation are `owlbum_core::appdata::log`. `app_log` (#61) writes the page's lines under area `page`; the page sends every uncaught error and unhandled promise rejection (`ui/src/features/app/pageLog.ts`). Lines over 2,000 characters are cut, and lines past 100 in a minute are dropped.

**What is never logged:** pixels or thumbnails; descriptions, notes, people's names, keywords or tags; search text; GPS positions; anything read from a file other than its path and format.

The log does hold folder and file paths. It never leaves the computer unless the user sends it. Nothing reads it but the user.

## Failure handling

There is no crash reporter and nothing is uploaded. A failure is always a message, never a blank window.

### What counts as fatal

| Failure | Result |
|---|---|
| A command fails | Not fatal. The command returns an `AppError` and the page shows its message. |
| The album database cannot be written | Not fatal. The album becomes view-only (see [Data](02-data.md)). |
| `app.sqlite` is damaged | Not fatal. It is set aside and remade (see [Startup sequence](#startup-sequence)). |
| A panic in a scan, thumbnail, tagging or render job | Logged with its backtrace. The job reports failure for that photo; the program carries on. |
| A panic in an album's writer thread, or on the main thread | Fatal, phase `run`. |
| The app data folder cannot be created or written | Fatal, phase `start`. |
| The webview cannot be created, or the program's own files are missing | Fatal, phase `start`. |
| The page does not call `app_startup` within 30 seconds, or the webview process ends | Fatal, phase `page`. |

The release profile keeps `panic = "unwind"`, so a panic can be caught at a thread's edge and logged.

### The fatal error dialog

It is shown once. Nothing fatal is reported while Owlbum is already quitting.

| Phase | Title | Message | Advice |
|---|---|---|---|
| `run` | `Owlbum stopped working` | `The part of Owlbum that reads your photos stopped unexpectedly. Stars and notes up to your last change are saved.` | `Restart Owlbum. If this keeps happening, send the details below as feedback on GitHub.` |
| `page` | `Owlbum could not show its window` | `Owlbum started, but its window could not load.` | `Restart Owlbum. If this keeps happening, reinstall it.` |
| `start`, data folder cannot be written | `Owlbum could not start` | `Owlbum could not save to its data folder:\n<app data>` | `Check that the disk is not full and that you are allowed to save files in that folder, then start Owlbum again.` |
| `start`, files missing | `Owlbum could not start` | `Some of Owlbum's own files are missing or damaged.` | `Reinstall Owlbum.` |
| `start`, no webview | `Owlbum could not start` | `Owlbum could not open its window. A part of the system that Owlbum needs to draw its window is missing.` | Windows: `Reinstall Owlbum; the installer adds what is missing.` Linux: `Install your system's WebKitGTK 4.1 package, then start Owlbum again.` |
| `start`, anything else | `Owlbum could not start` | `Owlbum ran into a problem while starting.` | `Start it again. If this keeps happening, reinstall Owlbum or send the details below as feedback on GitHub.` |

Below the message and advice, the native message box shows the **technical block**, at most 2,500 characters. The page-drawn dialog offers it through `Copy details` only:

```text
Owlbum <version> (<platform> <architecture>, <package kind>)
Data folder: <app data>
Log file: <log file>

<the error and its backtrace>
```

| Button | Action |
|---|---|
| `Copy details` | Puts the technical block on the clipboard. The dialog stays. |
| `Open the log folder` | Opens the log's folder in the file manager. The dialog stays. |
| `Restart` | Starts Owlbum again and ends this copy with exit code 1. In phase `start` this button reads `Close` and only ends the program. |

The dialog is drawn in one of two ways:

- **By the page**, when the page is alive (phase `run`). Rust emits `app_fatal` with `{ title, message }`, where `message` holds the message and, after a blank line, the advice. The page shows the dialog over everything, with a fourth button, `Close`. The page is not sent the technical block: `Copy details` calls `app_copy_details`, and Rust puts the block on the clipboard.
- **By a native message box**, when the page cannot be trusted (phases `start` and `page`). It has the three buttons above. Closing the box by its title bar ends the program.

As built (#61, `src-tauri/src/fatal.rs`, words in `owlbum_core::app::fatal`):

- A panic hook logs every panic with its thread, place and backtrace. A panic on the main thread is shown in the **native** box at once, because it ends the event loop and the page can no longer be reached. A panic on an album's writer thread outside its jobs (a job's own panic is caught and rolled back) is sent to the page as `app_fatal`. Panics on other threads are only logged.
- Phase `page` rests on the 30-second `app_startup` rule alone: whether Tauri reports the webview process ending is not checked (open question 2).
- Phase `start`: a failure to find or open the app data folder, or Tauri failing to start, shows the native box. An error naming the webview reads as "no webview". "Files missing" is not told apart yet; it reads as "anything else".
- The native box is `rfd`'s three-button message box. Copy details and Open the log folder show it again; Restart starts the program's own file again and exits with code 1.
- The page's dialog has Copy details, Open the log folder, Close and Restart (the default). Restart is `app_restart` (Tauri's restart, which skips the closing steps); Close is `app_quit`, through the closing steps.
- Nothing fatal is reported once the closing steps have begun, and only the first fatal error is shown.

## Network policy

The rules are in [Architecture](01-architecture.md). This section gives their exact configuration.

### Content-Security-Policy

`app.security.csp` in `tauri.conf.json`, on one line:

```text
default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' owlbum: http://owlbum.localhost data: blob: https://tile.openstreetmap.org; media-src owlbum: http://owlbum.localhost blob:; font-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost owlbum:; object-src 'none'; frame-src 'none'; worker-src 'self' blob:; base-uri 'self'; form-action 'none'
```

| Directive | Why |
|---|---|
| `img-src … owlbum: http://owlbum.localhost` | Thumbnails and full-size pictures. A custom scheme is addressed as `owlbum://…` on Linux and as `http://owlbum.localhost/…` on Windows, so both forms are listed. |
| `img-src … https://tile.openstreetmap.org` | Map tiles. The only remote host in the policy. |
| `media-src` | Video through `owlbum://video/…`, in both forms of the scheme, and `blob:` for the Linux player, which WebKitGTK cannot play from a custom scheme (Tauri issue 3725): the page reads the video with `fetch` and plays it as a `Blob` (#156, see [Media and scanning](03-media-and-scanning.md#video-playback)). |
| `connect-src … ipc: http://ipc.localhost owlbum:` | Tauri's command channel, in its Linux and Windows forms, and `owlbum:` for that Linux player's `fetch`. Nothing else can be fetched. |
| `style-src … 'unsafe-inline'` | Leaflet and the grid set styles on elements. Scripts get no such exception. |
| `object-src`, `frame-src`, `form-action` | Nothing embeds, frames or posts. |

`app.security.devCsp` is a second policy used only by `tauri dev`. It adds the Vite server's address and its websocket (`http://localhost:5173`, `ws://localhost:5173`) to `connect-src`, and `'unsafe-inline'` to `script-src` for the small inline script Vite's React plugin puts in the page for hot reloading. It is never in a release build.

`app.security.dangerousDisableAssetCspModification` is `["style-src"]`. Tauri adds nonces and hashes to `script-src` and `style-src` for inline content it finds in the page; a nonce in `style-src` would make browsers ignore `'unsafe-inline'` there and break the styles Leaflet and the grid set on elements. `script-src` is still left to Tauri, which hashes nothing because the page has no inline script.

Three tests guard the policy: a shell test (`src-tauri/tests/network.rs`) compares the configured string with the text above and checks that `devCsp` only adds the Vite server; a page test (`ui/src/test/builtPage.test.ts`) builds the page and asserts it contains no remote address other than the tile host; the same test asserts the built page has no inline script. Addresses in the bundle that are never requested are allowed by name in that test: XML namespace names (`http://www.w3.org/…`), React's error-page prefix in its minified errors, and Leaflet's attribution prefix, which the map turns off.

### Navigation and new windows

| Request | Answer |
|---|---|
| Navigation to the app's own page | Allowed. |
| Navigation anywhere else, including by a redirect | Refused and logged as `refused navigation <address>`. |
| A new window or pop-up | Refused and logged as `refused new window <address>`. |
| A link the user should follow (release notes, feedback, the release page) | Never a link in the page. The page calls an `app_open_…` command, and Rust opens one of its own fixed addresses in the user's browser. |

The page cannot pass an address to be opened. Each `app_open_…` command builds its address in Rust.

The rules are the main window's navigation and new-window handlers (`src-tauri/src/navigation.rs`). The app's own page is `tauri://localhost` on Linux and `http://tauri.localhost` on Windows; under `tauri dev` the Vite server's origin (`build.devUrl`) is the app's page too.

### Map-tile consent

A Content-Security-Policy is fixed when the program is built, so the tile host is always in it. Consent is therefore kept by the page:

- The page creates the map's tile layer only when `maps_online` is true. Until then the map shows pins on a plain background and the question from [Browsing](04-browsing.md).
- No tile address appears anywhere in the page except in that one layer's set-up. A page test checks this.
- Turning `maps_online` off removes the tile layer at once.

Tile requests are made by the webview, so they carry what the webview sends. To follow OpenStreetMap's tile rules and to send as little as possible:

- the webview's user agent names Owlbum, so the tile servers can tell which program is asking. OpenStreetMap's tile policy asks for a user agent that names the app and never poses as a browser, and Tauri can only replace a user agent, not add to it, so the shell builds the main window itself (its configuration has `create: false`) with the user agent `Owlbum/<version> (<platform>; +https://github.com/funvill/Owlbum)`, for example `Owlbum/0.1.0 (Windows NT 10.0; Win64; x64; +https://github.com/funvill/Owlbum)`. It keeps the `Windows` token, which the page reads to address its custom scheme;
- tiles are cached by the webview's own HTTP cache, as the tile servers' headers say; the page never prefetches or bulk-loads tiles;
- the page sets `<meta name="referrer" content="no-referrer">`, so no referring address is sent;
- the map shows the "© OpenStreetMap contributors" credit.

### Capabilities

One capability file, `src-tauri/capabilities/main.json`, applies to the window `main` and to local content only. No remote address is given any capability. The file is generated from the command registry by `scripts/bindings.sh` (with the page's bindings), and `src-tauri/build.rs` reads the command names back from it into the app manifest. A command missing from the file therefore cannot be called, and the bindings test fails until the file is rewritten.

| Granted | Why |
|---|---|
| The app's own commands, listed by name | Commands are declared in the app manifest (`tauri_build::AppManifest::commands`), so one that is not granted here cannot be called. |
| `core:event:allow-listen`, `core:event:allow-unlisten` | The page listens for the events in [Architecture](01-architecture.md). |

| Not granted | How the page gets the feature instead |
|---|---|
| Updater, dialog, opener, clipboard, drag | Through `app_` and `file_` commands. The plugins are used from Rust only. |
| File system, shell, HTTP | Not installed at all. |
| `core:window`, `core:webview`, `core:menu` | The shell does all of this itself. |

A shell test reads the capability file and fails if it grants anything outside the first table. Another builds the app with its real permission checks and asserts that a plugin command and any call from a remote page are refused.

## Packaging

### Bundle configuration

| Key in `tauri.conf.json` | Value |
|---|---|
| `productName` | `Owlbum` |
| `identifier` | `com.funvill.owlbum` |
| `mainBinaryName` | `owlbum` |
| `bundle.targets` | `nsis` on Windows; `deb` and `appimage` on Linux. The installer builds pass `--bundles nsis` on Windows and `--bundles deb,appimage` on Linux. |
| `bundle.category` | `Photography` |
| `bundle.shortDescription` | The product description |
| `bundle.licenseFile` | `../LICENSE` (the repository's `LICENSE`) |
| `bundle.resources` | `LICENSE` only, as `LICENSE.txt`. The generated and downloaded files are added by `tauri.bundle.conf.json`: see below. |
| `bundle.icon` | The files in `src-tauri/icons/` |
| `bundle.createUpdaterArtifacts` | `false` (set true by `tauri.release.conf.json`) |
| `bundle.linux` | The `.deb`'s `depends` and `recommends` and the AppImage's `bundleMediaFramework`: see below. |
| `plugins.updater.endpoints` | The feed address above |
| `plugins.updater.pubkey` | The public key (set 2026-11-28) |

**Resources (as built, #66, #171 and #181).** Three files ship at the root of the program's resource folder, which on Windows (NSIS) is the install folder, beside `owlbum.exe`, and on Linux is `/usr/lib/Owlbum/` in the `.deb` and `usr/lib/Owlbum/` inside the AppImage:

| File in the program | Comes from |
|---|---|
| `LICENSE.txt` | The repository's `LICENSE`. |
| `THIRD-PARTY-NOTICES.txt` | `resources/THIRD-PARTY-NOTICES.txt`, made by `scripts/notices.mjs` (below). |
| `onnxruntime.dll` (Windows), `libonnxruntime.so` (Linux) | `resources/onnxruntime.dll` or `resources/libonnxruntime.so`, put there by `scripts/fetch-ort.mjs` (below). |

`tauri.conf.json` lists only `LICENSE.txt`, which is always there. The notices and the library are listed in `src-tauri/tauri.bundle.conf.json`, because Tauri's build script copies the resources on every `cargo build` and fails when one is missing: a plain build, `tauri dev` and the tests must not need the generated or downloaded files. The installer builds merge it with `--config src-tauri/tauri.bundle.conf.json`; the Linux builds use `src-tauri/tauri.bundle.linux.conf.json` instead, the same list with `libonnxruntime.so` (named so that Tauri does not merge it by itself, as it would a `tauri.linux.conf.json`). The repository's `resources/` folder holds only generated and downloaded files and is ignored by git. The About box (#61) finds the two text files with `BaseDirectory::Resource`; a build made without the bundle configuration has no notices, so the About box hides Third-party notices. When `LICENSE.txt` is missing too (a development build), Licence opens a copy of the compiled-in licence.

**Building an installer on this computer.** `./scripts/build-installer.sh` fetches ONNX Runtime for this platform, builds the notices with `--strict` (it needs `cargo install cargo-about --locked --features cli`) and runs `tauri build --bundles nsis --config src-tauri/tauri.bundle.conf.json` on Windows, or `tauri build --bundles deb,appimage --config src-tauri/tauri.bundle.linux.conf.json` on Linux (which needs the Tauri build packages and `patchelf`). The packages land in `<target>/release/bundle/nsis/`, `deb/` and `appimage/`. It has no updater files, so it needs no signing key. `scripts/build-test.sh` builds only the exe; it copies `onnxruntime.dll` beside `owlbum-test.exe`, where tagging finds it.

### ONNX Runtime

Tagging loads Microsoft's ONNX Runtime by full path ([Tagging](07-tagging.md), Packaging). The library is never committed. `scripts/fetch-ort.mjs` downloads the NuGet package `Microsoft.ML.OnnxRuntime` 1.31.1 from nuget.org, checks the package's SHA-256 (`6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a`), takes out this platform's library and checks its size and SHA-256, and writes it to `resources/` with the package's `LICENSE` and `ThirdPartyNotices.txt` beside it (for the notices). Any mismatch fails. A library already there with the right hash is kept, and nothing is downloaded. `--platform win-x64` or `--platform linux-x64` picks the library; the default is the computer's own.

| Platform | Entry in the package | Size and SHA-256 | Written to |
|---|---|---|---|
| `win-x64` | `runtimes/win-x64/native/onnxruntime.dll` | 17,253,728 bytes, `cb2fa518b18356617f6f9f460c012501da2819ec7e5c1d80bd8f5de20492db0c` | `resources/onnxruntime.dll` |
| `linux-x64` | `runtimes/linux-x64/native/libonnxruntime.so` | 29,345,384 bytes, `a96f132e5eb5ca04e23a7d2fc1078fb95aa591e8d71d0f237702ece3a1e0f4ea` | `resources/libonnxruntime.so` |

The package's `libonnxruntime_providers_shared.so` is not taken: only the GPU providers, which Owlbum does not use, need it.

At start the shell looks for `onnxruntime.dll` (Windows) or `libonnxruntime.so` (Linux) in the resource folder and, when it is there, hands its full path to tagging (`owlbum_core::tagging::onnx::set_library`) and logs it. When it is not (a development build), tagging keeps its other places: the file named by `OWLBUM_ORT_DYLIB`, then the file beside the program.

**Windows (NSIS).**

| Setting | Value |
|---|---|
| `bundle.windows.nsis.installMode` | `currentUser`. Per user, no administrator prompt, no elevation. |
| Shortcuts | Start menu and desktop. |
| `bundle.windows.webviewInstallMode` | `downloadBootstrapper`. Windows 11 already has WebView2. On a Windows 10 computer without it, the installer fetches it from Microsoft. The site says so. |
| Languages | English only. |
| Code signing | None in version 1. Windows SmartScreen warns on first run; the site explains how to continue. |
| Uninstall | Removes the program and its shortcuts. It never deletes the app data folder or any `.owlbum` folder. The uninstaller's "delete application data" box, if ticked, removes only the folders Tauri names after the identifier, where Owlbum keeps nothing; since #203 that includes the webview's data, which is in `<app data>/webview` and so is kept. |
| Install folder | The per-user default, `%LOCALAPPDATA%\Owlbum`. The app data folder is deliberately a different one, `%LOCALAPPDATA%\OwlbumData` (see [Data](02-data.md#the-app-data-folder)), so an uninstall or reinstall never touches the cache and settings. |

**Linux `.deb`.**

| Setting | Value |
|---|---|
| Package name | `owlbum`. The command `owlbum` is on the path and `owlbum.desktop` is installed. |
| `depends` | `libwebkit2gtk-4.1-0`, `libgtk-3-0` (added by Tauri), and `xdg-utils` (opens folders and addresses). |
| `recommends` | `pkexec \| policykit-1` (to install updates; Ubuntu 22.04 has `pkexec` inside `policykit-1`), `gstreamer1.0-plugins-good` and `gstreamer1.0-libav` (video through GStreamer, see [Media and scanning](03-media-and-scanning.md)). |
| ONNX Runtime | `/usr/lib/Owlbum/libonnxruntime.so`, from the resources. |
| Updates | As built (#181): a `.deb` install updates with the `.deb` (through `pkexec`) when `latest.json` has a `linux-x86_64-deb` entry: Tauri's bundler writes the package kind into each Linux program, and the updater looks for its own kind's entry before the plain `linux-x86_64` one, which points at the AppImage. Without that entry a `.deb` install would be offered the AppImage. The draft check warns when the entry is missing; confirming it needs a real draft release (open question 6). |
| Floor | Ubuntu 22.04 and Debian 12, the oldest releases with WebKitGTK 4.1. |

**Linux AppImage.**

| Setting | Value |
|---|---|
| Built on | `ubuntu-22.04`, so it runs on that release and newer. |
| `bundle.linux.appimage.bundleMediaFramework` | `true`, so video plays without extra system packages. This needs an Ubuntu build host. |
| ONNX Runtime | `usr/lib/Owlbum/libonnxruntime.so` inside the AppImage, from the resources. |
| Updates | The file replaces itself, so it must sit in a folder the user can write. The updater feed's `linux-x86_64` entry is the AppImage (Tauri's default). |

### Icons

The logo is owned by [Visual design](09-visual-design.md). One 1024 px PNG, `src-tauri/icons/source.png`, is the source. `npm run tauri icon src-tauri/icons/source.png` makes the rest (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `icon.ico`), and those files are committed. The window, the installer, the shortcuts and the Linux launcher all use them.

### File names

For version `V`:

| Platform | File |
|---|---|
| Windows | `Owlbum_V_x64-setup.exe` |
| Linux | `Owlbum_V_amd64.deb` |
| Linux | `Owlbum_V_amd64.AppImage` |
| Updater | `latest.json`, and a `.sig` signature file beside each installer |

None has a space in its name.

### Licence and third-party notices

Two text files ship in the program's resources and are opened from the About box.

- `LICENSE.txt` is a copy of the repository's `LICENSE` (MIT).
- `THIRD-PARTY-NOTICES.txt` is generated; it is never edited by hand and is not committed.

`scripts/notices.mjs` writes `resources/THIRD-PARTY-NOTICES.txt` (with Windows line ends) from four sources:

| Source | How |
|---|---|
| Rust crates | `cargo about generate --format json` on `src-tauri/Cargo.toml`, without dev and build dependencies, for Windows and Linux x64, with `about.toml` listing the accepted licences. A crate under a licence not on the list fails the build, so a new licence is always a decision. The crates are grouped by licence, each licence's text once. |
| npm packages | The production dependencies of `ui/package.json` and everything they depend on, read from `ui/node_modules`. Build-only tools are left out. |
| Things that ship but are neither | Hand-written files in `notices/`: ONNX Runtime (`onnxruntime.txt`, followed by the package's own `LICENSE` and `ThirdPartyNotices.txt` for the libraries inside it, word for word), WebView2 and WebKitGTK as system components (`webview2.txt`), OpenStreetMap's data credit, Lucide's icons, Natural Earth's borders, GeoNames' cities, rawler, and libwebp (`libwebp.txt`, #313: the lossy WebP encoder is built into the program through the crates `webp` and `libwebp-sys`, which name only their own licences, so the generated list of crates would not show libwebp's BSD-3-Clause text). |
| Models | The tagging models are downloaded on request and are not in the installer. The notices list each model in the catalogue with its licence and source, under the heading "Downloaded only when you ask". [Tagging](07-tagging.md) owns the catalogue; the script reads the labels, repositories, revisions and licences from `crates/owlbum-core/src/tagging/catalogue.rs`. |

A missing licence text fails the release build: `--strict`, used by the release workflow and `scripts/build-installer.sh`, turns every problem the script reports into a failure. Without it the file is still written and the problems are listed.

**The LGPL notice.** `rawler`, the camera RAW decoder, is under LGPL-2.1 and is linked into the program. As built, `about.toml` accepts LGPL-2.1 for it alone, so the crate and the full LGPL-2.1 text appear among the Rust crates, and the hand-written `notices/rawler.txt` adds an entry that says: Owlbum reads RAW files with rawler 0.8, from the dnglab project (https://github.com/dnglab/dnglab); it is linked unmodified; its source is available at the version named in Owlbum's `Cargo.lock`; and Owlbum's own source is public (https://github.com/funvill/Owlbum), so the program can be rebuilt with a changed rawler as the licence allows.

### Bundle size

No size is promised yet. The targets are open questions below. The release checklist records each installer's size, so growth is noticed.

## Workflows

There are three workflows. `checks.yml` runs the tests on every push to `main` and every pull request; the other two build and publish, and run no tests (the tests run locally before a tag is pushed, and in `checks.yml`; see [Tests](#tests)).

### `checks.yml`

| Topic | Detail |
|---|---|
| Trigger | A push to `main`, any pull request, and a manual run. |
| Permissions | `contents: read`. |
| Runner | Two jobs: `windows-latest`, and `ubuntu-22.04` with the Tauri build packages and GStreamer's development packages. The Linux job was left out while the owner paused Linux work (2026-11-26) and returned when it resumed (2026-11-28). |
| Steps | Check out; Node from `ui/.nvmrc`; the Rust toolchain pinned in `rust-toolchain.toml`; a cache of Cargo's downloads and build directory; `./scripts/check.sh` in bash. |
| Time limit | 60 minutes. A newer push to the same branch cancels the older run. |

It was added at the owner's request during the build (2026-11-26); earlier versions of this document said version 1 had no CI test jobs.

### `release.yml`

| Topic | Detail |
|---|---|
| Trigger | A pushed tag matching `v*`. Nothing else. |
| Permissions | `contents: write`. |
| Matrix | `windows-latest` (`--bundles nsis`, `tauri.bundle.conf.json`) and `ubuntu-22.04` (`--bundles deb,appimage`, `tauri.bundle.linux.conf.json`), `fail-fast: false`. As built (#181): `max-parallel: 1`, so the two run one after the other, because each run adds its entries to the draft's `latest.json` by downloading, merging and uploading it, and two at once could lose one's entries. |
| Result | A **draft** release named after the tag, holding the three installers, their `.sig` files and `latest.json`. |

Steps on each runner:

1. Check out the tagged commit.
2. **Version check.** Read the workspace version with `cargo metadata`. If `v<version>` is not the tag, fail with: "The tag <tag> does not match the version <version> in Cargo.toml."
3. **Secrets check.** If `TAURI_SIGNING_PRIVATE_KEY` is empty, fail with: "The updater signing key is not set. Create it and add the secrets TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD (see docs/08-desktop-and-release.md, The signing key)." The same check fails if `plugins.updater.pubkey` is empty. This runs before any build, so the failure takes seconds and says what to do.
4. Install Rust (the version pinned in `rust-toolchain.toml`) and Node (the version in `ui/.nvmrc`). On Ubuntu, install the Tauri build packages (`libwebkit2gtk-4.1-dev`, `build-essential`, `libssl-dev`, `librsvg2-dev`, `patchelf` and the others Tauri lists).
5. `npm ci` in `ui/`.
6. Fetch ONNX Runtime (`node scripts/fetch-ort.mjs`), then build the notices (`node scripts/notices.mjs --strict`; `cargo-about` comes from `taiki-e/install-action`).
7. Run `tauri-apps/tauri-action` with `tagName` set to the tag, `releaseDraft: true`, `includeUpdaterJson: true`, `tauriScript: node ui/node_modules/@tauri-apps/cli/tauri.js` and `args: --bundles <bundles> --config <bundle config> --config src-tauri/tauri.release.conf.json`. It builds the page and the program, signs the updater artefacts, creates the draft release if it does not exist, and uploads the installers and `latest.json`.

A final job, after both runners, lists the draft's files and fails if any of the three installers, a `.sig` file or `latest.json` is missing, or if `latest.json` lacks the `windows-x86_64` entry or a `linux-x86_64` entry pointing at the AppImage. A missing `linux-x86_64-deb` entry is a warning (see Linux `.deb`, Updates). It prints the entries it found.

The workflow first ran for v0.2.0 (2026-11-28). Three fixes were needed on the way, now in the file: cargo-about writes its report with `-o` because steps run under PowerShell; `tauriScript` calls the CLI's `tauri.js` with node because tauri-action rewrites an `npm` script; and the job sets `GITHUB_TOKEN` as well as `GH_TOKEN`, because tauri-action uploads with it. The fourth run built the installer, its signature and `latest.json`, and the draft check passed. The Linux job (#181) keeps all three fixes: the same steps run on both runners, with the Tauri build packages, `patchelf` and GStreamer installed first on Ubuntu. Its first run on GitHub is the next tag.

The workflow never publishes. If a release for the tag is already published, it fails rather than change files that installed copies may be downloading.

### `pages.yml`

| Topic | Detail |
|---|---|
| Trigger | A manual run only (Actions, Pages, Run workflow). As built (#68): the push trigger on `site/**` is left out until Pages is on, so that no merge can start a publish; the workflow file says what to add. |
| Permissions | `contents: read`, `pages: write`, `id-token: write`. |
| Steps | Check out; `node scripts/check-site.mjs`; a "Pages is on" check; `actions/configure-pages`; `actions/upload-pages-artifact` with `path: site`; `actions/deploy-pages`. |
| Build | None. The folder is published as it is. |

The "Pages is on" step asks the GitHub API for the repository's Pages settings and stops the run, before anything is uploaded, with "GitHub Pages is not switched on for this repository..." when Pages is off, or a similar message when its source is not GitHub Actions. The owner switched Pages on with "GitHub Actions" as the source and ran the workflow (see [The marketing site](#the-marketing-site)). Adding the push trigger is optional and waits for the owner; until then a change to `site/` is published only when someone runs the workflow.

## The marketing site

Four static pages (#269): the main page `site/index.html`, the user manual `site/manual.html`, the search help page `site/search.html` and the changelog `site/changelog.html`, with `site/style.css`, a `site/img/` folder (the approved icon at 128 px and the 32 px favicon, copied from `src-tauri/icons/`) and a `site/fonts/` folder (Inter's Latin variable file from `@fontsource-variable/inter`, with its licence as `OFL.txt`). It is hand-written HTML and CSS. There is no build step, no framework, no script, no web font from another host, no analytics and no cookie. It is published by `.github/workflows/pages.yml` (run by hand) at `https://funvill.github.io/Owlbum/`, which GitHub redirects to the owner's custom domain, `https://blog.abluestar.com/Owlbum/`. Pages was switched on by the owner on 2026-11-28.

`scripts/check-site.mjs` checks every `.html` page in `site/`, with no network: every local file and `#anchor` a page names exists (an anchor on another page, `manual.html#editing`, is looked up on that page), no id is used twice on a page, there is no script, inline handler, inline style or embedded page, nothing is loaded from another host, and links to other sites go only to `https://github.com/funvill/Owlbum`. It also fails when `site/changelog.html` differs from what `scripts/site-changelog.mjs` makes of `CHANGELOG.md`. It is a step of `scripts/check.sh` (quick and full) and of `pages.yml`.

**The other pages** share the main page's header (the icon and word, linking to `index.html`) with a nav of Home, Manual, Search help, Changelog and Download (`index.html#download`); the current page is marked `aria-current="page"`. Each starts with a heading, a short lead and a list of its sections, then one band per section; the footer links all four pages and GitHub. The main page's nav and footer link to Manual, Search help and Changelog. They follow the same writing rules as the main page, below.

- **Manual** (`manual.html`): how to use the program, drawn from these docs. The app opens it (More > Manual), so its section ids are kept stable: `getting-started`, `review-screen`, `star-and-hide`, `photo-score`, `filters`, `search`, `stacks`, `editing`, `apply-preset`, `saving-copies`, `map-and-timeline`, `viewer`, `photo-tagging`, `settings`, `keys`, `data`, `privacy`. Sub-sections have ids `<section>-<word>` (for example `editing-compare`). Update it when a feature a user would notice changes.
- **Search help** (`search.html`): every query word of [Organising](05-organising.md#query-words-in-the-search-box) with its values and examples (ids `word-<key>`, for example `word-star`), how a bad word is shown (`mistakes`), text search (`text-search`) and search by meaning (`meaning`). The search box's "More…" opens it. A new query word gets a row and a sub-section here.
- **Changelog** (`changelog.html`): generated from `CHANGELOG.md` by `node scripts/site-changelog.mjs`, never edited by hand, with no script on the page. It shows the released versions only (each with an id such as `v0-2-2`, its heading linking to the version's code on GitHub), not Unreleased, so ordinary changes to Unreleased do not touch it; `scripts/build-test.sh` rewrites it when it turns Unreleased into a version. After editing a released section of `CHANGELOG.md`, run the script and commit the page.

The page describes the program by what it does for the user (owner's request, 2026-11-30): one section per feature, each a heading, a few plain paragraphs and a screenshot below them. It does not name failings of other programs that cannot be checked. It avoids the patterns that make a page read as generated (owner's feedback, 2026-11-30): no small uppercase labels over headings, no cards with one coloured edge or side stripes, no rows of identical cards, no large shadows, no text and picture swapping sides; in the copy, no punchy two-fragment headlines, no repeated "X, not Y" lines, no bold lead-in sentences.

| Section | Content |
|---|---|
| Hero | "A photo browser for the folders you already have", a short lead, the Download button with the version, and an overview screenshot. |
| Why use it | Where Owlbum fits (between the system's viewer and a library program), in plain paragraphs: the folders stay as they are (the `.owlbum` folder), it is made for going through a folder, and nothing is uploaded. |
| Features | One section and screenshot each: star and hide with the photo score; search by what is in a photo (optional, local models, the smallest pair about 430 MB); the right-click Filter submenu; edit mode and presets (the file is changed only by Save); light, colour, levels and curve; Apply preset to many photos; map and timeline; Save copies; the full-screen viewer and slideshow. |
| Other things it does | A plain list for what has no screenshot: stacks, RAW and video, folder watching, keys, themes, notes, people and places, and a line pointing to the manual and Search help. |
| Download | The current version ("Owlbum 0.2.26"), two buttons, Download for Windows and Download for Linux, both linking to `https://github.com/funvill/Owlbum/releases/latest`, the file to take on each system, the SmartScreen note, the formats it opens (with the HEIC and AVIF limits), and "Good to know": the first scan, the Linux limits, no macOS, phone app or cloud sync, and how to uninstall. |
| Privacy and source code | Open source and privacy together, short: the MIT licence, no account or telemetry, every network use from [Architecture](01-architecture.md#network-rules) (map tiles, Hugging Face, the ONNX Runtime download, the update check), WebView2, that the page itself loads nothing, and links to the source, the issues and the third-party notices. |
| Footer | Links to the Manual, Search help, Changelog and GitHub, and the copyright line. |

The buttons link to the release page rather than to a file, because file names carry the version and a static page cannot know it.

**Screenshots.** Ten real screenshots in `site/img/shots/` (overview, keepers, search, filter, presets, levels, apply-preset, map, save-copies, viewer), taken from the 0.2.2 build in the dark theme on a folder of workshop photos the owner approved for publishing, location included. Each is a 1280 x 800 WebP (16:10, the window's shape: a 1280 x 800 crop of the 1600 x 1000 window, or the whole window scaled down), so the page shows every one at the same width; the overview is the whole window at 1600 x 1000. Each has a small "Owlbum 0.2.2" mark in a bottom corner and links to itself. Retake them when the program's look changes. The site's colours follow [Visual design](09-visual-design.md).

## Tests

### The layers

| Layer | What it covers | Where | Tool |
|---|---|---|---|
| 1. Core unit tests | Pure rules: score, stacks, query parsing, the edit model, update rules, What's new rules, window restore, feedback address, log rotation. | `crates/owlbum-core/src/**` | `cargo test` |
| 2. Core integration tests | Whole features against a real album in a temp folder: scan, thumbnails, database, queries, edits, tagging with fake models. | `crates/owlbum-core/tests/` | `cargo test`, fixtures from `owlbum-fixtures` |
| 3. Shell tests | Commands through Tauri's mock runtime (`tauri::test`) where the wiring matters: argument checks, error mapping, menu text per update state, the capability file, the CSP string, the key table against the menu. | `src-tauri/src/**`, `src-tauri/tests/` | `cargo test` |
| 4. Page tests | Components and flows against a faked `ui/src/api/` module. No Tauri, no Rust. | `ui/src/**/*.test.tsx` | Vitest, Testing Library, jsdom |
| 5. Smoke test (optional) | The release program, in its real window, against a generated `trip` album: the window title before and after opening and closing a folder, F1, F2, Ctrl+O, Ctrl+W and Ctrl+Q (F1 also while typing, and ignored inside a dialog as Typing above says), F11's three steps and the window's size after them, the `?` overlay and its Settings button, T and I, the More menu, thumbnails and the preview actually drawing, the page's and the pictures' address forms for the platform, a navigation to another site refused, starring with F, the map asking before it loads tiles, and no CSP errors (20 checks). Issue 204 lists which items of the owner's checklist (#69) it covers. | `e2e/`, `scripts/smoke.sh` | `tauri-driver`, msedgedriver (Windows) or WebKitWebDriver (Linux), and a small WebDriver client in `e2e/webdriver.mjs` (no packages) |

Rules for the layers:

- **A rule is tested at the lowest layer that can test it.** If it needs only a temp folder, it is a core test.
- **Page tests never import `@tauri-apps/api`.** They use the fake in `ui/src/api/fake/`, which implements the same TypeScript interface as the real module. The compiler therefore keeps the fake honest.
- **The updater is always faked** in tests, behind a small trait in the shell.
- **No test uses the network.** No test reads a personal photo. Model tests use tiny fake models; a test against real models runs only when `OWLBUM_TEST_MODELS_DIR` is set, and is skipped otherwise.
- **The smoke test is not required for an issue.** It is run by hand before a release, on Windows and on Linux. `scripts/check.sh` does not run it, and CI does not either: GitHub's Windows runner would need a release build and an msedgedriver matching its WebView2, which is more time than the check is worth on every push.

**Running the smoke test.** Once: `cargo install tauri-driver --locked`, and download the msedgedriver whose version matches the installed WebView2 runtime (the `pv` value under `HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`; `https://msedgedriver.microsoft.com/<version>/edgedriver_win64.zip`), outside the repository. Then `MSEDGEDRIVER=<path to msedgedriver.exe> ./scripts/smoke.sh` builds the release program and runs the checks (`--no-build` reuses the last build; `SMOKE_KEEP=1` keeps the temp folder). The program runs on a copy of the exe with `OWLBUM_DATA_DIR` in a temp folder (msedgedriver gives WebView2 a fresh profile, kept in the same folder), without update checks or What's new, with `OWLBUM_NO_BROWSER` and `OWLBUM_PICK_FOLDER` standing in for the browser and the folder dialog (WebDriver cannot reach native windows). It never uses the network or the registry. Since worktrees share the target directory, the script refuses an exe that does not know `OWLBUM_NO_BROWSER` (another branch's build), which would show the real folder dialog and open the real browser.

**The smoke test on Linux** (#69, Linux pass). Once: `cargo install tauri-driver --locked` and the packages `webkit2gtk-driver` (for `WebKitWebDriver`) and `xdotool`. Then `./scripts/smoke.sh` as on Windows (`WEBKIT_DRIVER` names another `WebKitWebDriver`). WebDriver sees only the page, and Wayland lets no other program read a window's title, so the script runs the program with `GDK_BACKEND=x11` and the test reads the title from the X server with `xdotool`: through XWayland on a Wayland desktop (WSLg included), or, with no `DISPLAY`, on an `Xvfb` of its own (`xvfb` package). The checks are the same 20 as on Windows; the page and the pictures are at `tauri://localhost` and `owlbum://…` there. All 20 passed under WSLg on Ubuntu 26.04 (2026-11-28). What the smoke test cannot reach on Linux, such as the native Wayland window, the size kept across starts, the Trash and the theme, was checked by hand once, as recorded on #69.

### Running them

Tests run locally, on Windows and on Linux under WSL, and on GitHub Actions on Windows for every push to `main` and every pull request (`checks.yml`, see [Workflows](#workflows)).

| What | Command |
|---|---|
| Everything that must pass | `./scripts/check.sh` (Git Bash on Windows, bash on Linux) |
| Rust format | `cargo fmt --all --check` |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| TypeScript bindings are current | `cargo test -p owlbum --test bindings` |
| Rust tests, all crates | `cargo test --workspace` |
| Page types | `npm --prefix ui run typecheck` (`tsc --noEmit`) |
| Page lint | `npm --prefix ui run lint` (ESLint) |
| Page tests | `npm --prefix ui test` (Vitest, one run) |
| Page build | `npm --prefix ui run build` |
| Core tests only | `cargo test -p owlbum-core` |
| Rewrite the TypeScript bindings | `./scripts/bindings.sh` |
| Smoke test (opt-in) | Windows: `MSEDGEDRIVER=<msedgedriver.exe> ./scripts/smoke.sh`; Linux: `./scripts/smoke.sh` |

`scripts/check.sh` first checks that text files are UTF-8 and that the website is sound (`node scripts/check-site.mjs`, see [The marketing site](#the-marketing-site)). It then installs the page's packages when `ui/node_modules` is missing or older than `ui/package-lock.json`, waits for any other gate run that shares the build directory (a lock folder in it), then runs the eight rows after it, in that order, and stops at the first failure. `./scripts/check.sh --quick` runs only format, lint, bindings, page types and page lint: the merge check for one issue, with the full run on `main` every few merges. There is one script for both systems; on Windows it runs under Git Bash. It points `CARGO_TARGET_DIR` at the main checkout's `target/` when the variable is not set, so every git worktree of a clone shares one build directory.

**Temporary folders.** `scripts/check.sh` runs the Rust tests with `TMP`, `TEMP` and `TMPDIR` pointing at a new folder of its own, fails when the tests leave anything in it, and then removes that folder only. Tests put albums and app data in a `tempfile::TempDir`, which deletes its folder when dropped and ignores a failure; on Windows the delete fails while a database inside is still open, so the `TempDir` must be dropped after everything that opened files in it. A fixture struct keeps its `TempDir` as its last field, since fields drop in order. Shell tests get their app from `common::window`, whose `TestApp` closes the album and takes the app data and thumbnail cache out of the app when dropped, because Tauri never frees what an app manages.

**Bindings.** The page's types for commands, events and their payloads are generated from Rust into `ui/src/api/bindings/` (with ts-rs) and committed. The command registry in `src-tauri/src/commands/` is the one source: `command!` declares a command, each area module lists its commands and events, and `src-tauri/src/bindings.rs` writes one file per type, one per area and an index. The bindings check fails when the committed files differ from what Rust would write; `scripts/bindings.sh` rewrites them. On a merge conflict inside `ui/src/api/bindings/`, take either side and run the script.

**Windows test binaries.** `src-tauri/build.rs` links `src-tauri/windows-app-manifest.xml` into every binary of the shell crate, tests included, instead of letting Tauri add it to the program only. Without it, shell test binaries fail to start (`STATUS_ENTRYPOINT_NOT_FOUND`).

**WSL.** Use a second clone inside the Linux file system (for example `~/owlbum`), not the Windows folder through `/mnt/c`. A shared folder is slow, and `node_modules` and `target` hold platform-specific files that must not be mixed. Install Tauri's Linux build packages once. Layers 1 to 4 need no display. The smoke test needs `webkit2gtk-driver`, `xdotool`, and either WSLg or `xvfb`.

### Fixtures

`owlbum-fixtures` is described in [Data](02-data.md). Integration tests call it as a library and generate what they need into a temp folder, so no step has to run first and nothing generated is committed. For looking at by hand:

```text
cargo run -p owlbum-fixtures -- trip <folder>
cargo run -p owlbum-fixtures -- large 100000 <folder> [--seed <n>] [--megapixels <n>[-<n>]]
cargo run -p owlbum-fixtures -- extras <folder>
```

The folder must be missing or empty; the generator never writes over existing files. The same seed gives the same bytes on Windows and Linux. A test pins the `trip` album's file list, sizes and a hash of every byte, so that an accidental change to the generator is noticed. The generator and the image crates it uses are built optimised even in the dev profile (a `trip` album takes about half a second); `large 100000` took 103 seconds on Windows and about 430 MB of disk (mostly file-system overhead: the files average 1.5 KB).

### Definition of done

An issue is done when all of these are true:

1. **Tests were written first.** The first commit on the issue adds tests that fail for the right reason. The commits after make them pass. The issue's closing comment names the test files.
2. The behaviour matches these documents. Where it could not, the document is changed in the same piece of work and the reason is a comment on the issue.
3. `scripts/check.sh` passes on Windows (Git Bash) and in WSL. Both results are stated in the closing comment.
4. Every new interface string is in the text module, and every new key is in the key table.
5. Nothing new uses the network. If it must, [Architecture](01-architecture.md)'s network table and the About statement change with it.
6. A feature that cannot be made reliable on Linux ships disabled there with an issue open, as the README allows.
7. A change a user would notice has a line in the `Unreleased` section of `CHANGELOG.md`.

### Versions and releasing

Versions follow `major.minor.patch` and start at `0.1.0`. The version is not bumped on every commit. It is bumped by each test build (`scripts/build-test.sh`, the last number) and when a release is made.

1. Run `scripts/check.sh` on Windows and in WSL. Run the smoke test on both (see The layers).
2. Set the new version in the root `Cargo.toml` and run `cargo check` so `Cargo.lock` follows.
3. Rename `CHANGELOG.md`'s `Unreleased` section to the version and its date; What's new shows it.
4. Commit as `chore: version <version>`.
5. Tag that commit `v<version>` and push the tag.
6. `release.yml` builds the installers and creates the draft release.
7. **A person** installs each installer from the draft on a clean Windows and Linux machine, checks that Owlbum starts and opens a folder, and records the installer sizes.
8. **A person** edits the release notes and presses Publish. From then on installed copies are offered the update.

Done (2026-11-28): the signing key, the two secrets and the public key; Owlbum 0.2.0 (beta) published as the first release, and 0.2.1 (beta) with the first Linux packages (2026-11-28). Still to do: one real update, from 0.2.0 to 0.2.1, checked on an installed copy.

## Environment variables

| Variable | Read by | Effect |
|---|---|---|
| `OWLBUM_DATA_DIR` | Shell, tests | The app data folder. Also switches off single-instance handling. |
| `OWLBUM_NO_UPDATE_CHECK` | Shell | Any non-empty value stops the quiet update check. An empty value is the same as unset. |
| `OWLBUM_UPDATE_FEED` | Shell | Replaces the update feed address. For testing. |
| `OWLBUM_NO_WHATS_NEW` | Shell | Any non-empty value stops What's new from showing at start. |
| `OWLBUM_LOG` | Shell | `debug` adds debug lines to the log. `--log` on the command line does the same and also copies the lines to the terminal. |
| `OWLBUM_PICK_FOLDER` | Shell, smoke test | The folder dialog is not shown and answers this folder. An empty value is the same as unset. |
| `OWLBUM_NO_BROWSER` | Shell, smoke test | Any non-empty value logs the addresses the program would open (Give feedback, release notes) instead of opening the browser. |
| `OWLBUM_TEST_MODELS_DIR` | Tests | Points the real-model test at downloaded models. Unset skips it. |
| `OWLBUM_ORT_DYLIB` | Shell, tests | The full path of ONNX Runtime, used when the program's resources hold none (a development build). See [ONNX Runtime](#onnx-runtime). |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | `release.yml` | The updater signing key. Secrets; never set on a developer's computer for ordinary work. |
| `LOCALAPPDATA` | Shell (Windows) | The default app data location. |
| `XDG_DATA_HOME` | Shell (Linux) | The default app data location. |
| `APPIMAGE` | Shell (Linux) | Set by the AppImage runtime. Tells the updater which file to replace. |

## Commands and events this part adds

The events `open_folder` and `update_state` are listed in [Architecture](01-architecture.md#events). Other `app_` commands are defined by the part that owns their behaviour: `app_settings_get`, `app_settings_set`, `app_recent_list`, `app_recent_remove` and `app_session_save` in [Browsing](04-browsing.md#commands-and-events); `app_formats` in [Media and scanning](03-media-and-scanning.md#commands-events-and-urls); `app_capabilities` in [Editing and file actions](06-editing-and-file-actions.md#commands-and-events). A value outside its range given to `app_settings_set` answers `setting_out_of_range` and changes nothing.

| Command | Arguments → reply | Purpose |
|---|---|---|
| `app_startup` | → `{ version, platform, arch, package, dev, settings, recent: Recent[], launch_folder: string \| null, launch_photo: string \| null, reopen: string \| null, show_update_notice, whats_new? }` | The page has drawn. Shows the window and hands over what the page needs to begin. `settings` and `Recent` are the shapes in Browsing. `package` is `nsis`, `deb`, `appimage`, or `dev` for a development build. `launch_folder` is a folder from the command line, or one that arrived before this call (a folder dropped while the page loaded, or a second launch). `launch_photo` is the picture the launch named, when it named a file (#184). `reopen` is the folder to reopen by the rule in [Which album opens at start](#which-album-opens-at-start). `show_update_notice` is true while `updates.notice_seen` is false. |
| `app_associate_status` | → `{ available, on }` | Whether Owlbum opens pictures, read from the registry ([Opening pictures](#opening-pictures)). `available` is false where it is not offered (Linux, for now). |
| `app_associate` | `{ on }` → `{ available, on }` | Registers Owlbum to open pictures and opens Default apps, or removes the registration. `internal` when the registry refused a change. |
| `app_version` | → `{ version }` | The running version. Added by the scaffold (#1) to prove the command pattern end to end; `app_startup` carries the same value. |
| `app_pick_folder` | → `path` or null | The native "Open a folder of photos" dialog, for the page's own Open folder button. |
| `app_close_ready` | | The page has finished edit mode, the session save and any running save, after `app_closing`. |
| `app_check_updates` | | The manual check. Its result arrives as `update_state` events and the dialogs under [Messages](#messages). |
| `app_update_notice_answer` | `keep_on` | Records the answer to the first-start notice. |
| `app_update_download` | | Starts the download of the offered version. |
| `app_update_install` | | Runs the install steps. |
| `app_about` | → `{ version, platform, arch, package, data_dir, copyright, repository, has_notices }` | The About box's facts; the page holds the words. `copyright` is the line from `LICENSE`; `repository` is the project's address, shown as the link's text; `has_notices` says whether the notices file is among the resources. Whether the updater can run comes from `app_update_state`. |
| `app_update_state` | → `{ state, version?, percent? }` | The updater's state now. |
| `app_whats_new` | → entries | The running version's notes. |
| `app_whats_new_seen` | | Records `whats_new.last_seen`. |
| `app_cache_usage` | → `{ bytes, limit_bytes }` | For Settings. |
| `app_cache_clear` | → `{ bytes_freed }` | Empties the thumbnail cache. |
| `app_open_log_folder` | | Opens the log's folder in the file manager. |
| `app_open_data_folder` | | More > Open the data folder: the app data folder in the file manager (#197). |
| `app_open_licence`, `app_open_notices` | | Open a resource text file. |
| `app_open_feedback`, `app_open_repository`, `app_open_author`, `app_open_manual`, `app_open_search_help`, `app_open_release_page`, `app_open_release_notes` | the last takes no address, only the offered version held by Rust | Open one fixed address in the user's browser. `app_open_feedback` and `app_open_repository` are built (#61); `app_open_author` opens `AUTHOR_URL`, the author's blog, from the About box's "@funvill" (#263); `app_open_manual` opens `MANUAL_URL` (`https://funvill.github.io/Owlbum/manual.html`) from More > Manual, and `app_open_search_help` opens `SEARCH_HELP_URL` (`https://funvill.github.io/Owlbum/search.html`) from the search box's "More…" (#269); the opener is the shell's `Browser` state, which shell tests replace. |
| `app_copy_details` | | Copies the fatal error's technical block. |
| `app_restart`, `app_quit` | | Used by the fatal dialog and More > Quit (`Ctrl+Q`). |
| `app_full_screen` | `{ on }` | F11 and More > Full screen: the window enters (`on`) or leaves full screen. Entering remembers the window's place, size and maximised state; leaving puts them back (#225). Asking for the state the window is in changes nothing. |
| `app_developer_tools` | | More > Developer tools (`Ctrl+Shift+I`), development builds only; a release build does nothing. |
| `app_update_choose` | | More's update item: check, download or install, by the state. |
| `app_log` | `level`, `message` | The page reports an error or warning for the log. Limited to 2,000 characters a line and 100 lines a minute. |

| Event | Payload | When |
|---|---|---|
| `app_closing` | `{}` | The window is about to close, for a close, a quit or an update install. The page answers with `app_close_ready`. |
| `app_fatal` | `{ title, message }` | A fatal error of phase `run` that the page should show. `message` holds the message and the advice. |
| `update_message` | `{ kind, … }` | What a check, download or install came to; the page shows the matching message of [Messages](#messages). |

`update_state.state` is one of `unavailable`, `idle`, `checking`, `available`, `downloading`, `ready`, `installing`.

Error codes this part adds to `AppError`: `setting_out_of_range`. As built (#62), the update commands return nothing and every outcome is an `update_message` event, so there are no update error codes; a file or folder that cannot be opened answers `internal`.

## Open questions

1. **The browser's own keys.** Settled in part by #197: there is no native menu, and the page handles F1, F2, F11, `Ctrl+O`, `Ctrl+W` and `Ctrl+Q` from the key table. Whether WebView2 lets the page take F11, `Ctrl+R` and `Ctrl+W` before its own browser keys is not checked in the running app.
2. **The native fatal message box.** Tauri's dialog plugin offers at most three custom buttons. Whether that form behaves the same on Windows and Linux, and what closing it by the title bar returns, needs checking. So does whether Tauri reports the webview process ending; if not, phase `page` rests on the 30-second `app_startup` rule alone. Answered in part (#61): the native box is `rfd`'s three-button message box, not the dialog plugin's, and closing it by its title bar ends the program; whether Tauri reports the webview process ending is not checked, so phase `page` rests on the 30-second rule. Linux is paused.
3. **OpenStreetMap's tile rules.** The old program sent a bare `User-Agent` and almost no other headers. Owlbum cannot rewrite the webview's request headers, so it adds its name to the user agent and sends no referrer. Whether that satisfies the tile usage policy for a desktop program, and whether the webview's own tile cache is enough to meet its caching rule, should be confirmed before release.
4. **Installer sizes.** Answered at 0.2.0: the Windows NSIS installer is 15,473,647 bytes (about 15 MB), most of it `onnxruntime.dll` (17,253,728 bytes, compressed). Linux, from a local build of 0.2.0 under WSL (Ubuntu 26.04, #181): the `.deb` is 30,536,668 bytes (about 29 MB) and the AppImage 184,875,512 bytes (about 176 MB, most of it WebKitGTK and the GStreamer plug-ins of `bundleMediaFramework`); the release job builds on Ubuntu 22.04, so its sizes will differ a little. From the release workflow at 0.2.1 (ubuntu-22.04 and windows-latest): Windows installer 15,972,054 bytes, `.deb` 31,158,876 bytes, AppImage 117,729,784 bytes.
5. **AppImage video.** Bundling the media framework makes the AppImage much larger. If video through the system's own codecs proves reliable without it, the setting can be turned off. This depends on the video work in [Media and scanning](03-media-and-scanning.md).
6. **Entries in `latest.json`.** The updater must pick the `.deb` on a `.deb` install and the AppImage on an AppImage. The exact entry names that the pinned `tauri-action` and updater versions agree on need confirming with a real draft release, and the final job's check should name them.
7. **Symbol keys on other keyboards.** `[`, `]` and `\` need AltGr on several European layouts, and AltGr reaches the page as Ctrl+Alt on Windows. The matching rule allows for it, but whether these keys are comfortable enough, or need alternatives, should be decided with [Editing and file actions](06-editing-and-file-actions.md).
8. **Windows 10 without WebView2.** The installer downloads WebView2 from Microsoft when it is missing. That is a network request Owlbum's own statement does not cover, because the installer makes it, not Owlbum. The site says so. Whether to ship the larger offline installer instead is open.
