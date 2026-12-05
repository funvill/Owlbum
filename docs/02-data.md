# Data

Owlbum keeps data in two places:

- **The album database**, `.owlbum/owlbum.sqlite` in the album root. It is the only copy of what is known about the photos.
- **The app data folder**, per user. It is a cache plus settings; deleting it loses nothing about any photo.

## The album database

### Where it lives

```text
<album root>/
  photo files and subfolders…
  .owlbum/
    owlbum.sqlite            the database
    lock                     who has the album open for writing (present only while open)
    backup/
      owlbum-2026-11-25.sqlite   daily copies, newest three kept
```

On Windows the `.owlbum` folder is given the hidden attribute when it is created. The scanner never looks inside it.

### Finding the album root

When the user opens folder `F`:

1. Walk upward from `F` to the drive root. The nearest folder that contains `.owlbum/owlbum.sqlite` is the album root. `F` itself counts.
2. If none is found, `F` becomes a new album root and the database is created there.
3. If the root is an ancestor of `F`, the album opens **scoped** to `F`: only photos under `F` are scanned and shown. The top bar shows both the album root and the scope; there is no banner for it.

If a folder inside an album later gets its own `.owlbum` (for example a subfolder that was an album before its parent was opened), the nearest one wins for photos beneath it, and the outer album skips that subtree. Rows the outer album already held for that subtree become missing there. Owlbum never merges two databases and never moves rows between them.

### Opening, locking and view-only

The database is opened with `journal_mode = DELETE` and `synchronous = FULL`. Write-ahead logging is not used, because its extra files do not work on network shares and confuse sync tools. Between sessions the only file is `owlbum.sqlite`.

The `lock` file is JSON: `{ "host", "pid", "user", "app_version", "opened_at", "heartbeat" }`, with times in milliseconds since the epoch. The holder rewrites `heartbeat` every 30 seconds (writing a temporary file and renaming it into place) and deletes the file on close. A new lock is created only if there is none (created empty, then filled), so two computers opening at once do not both take it; a lock file that does not read as a lock is read again after a quarter of a second before it counts as junk. Two computers can still both believe they hold the lock in rarer races (a heartbeat landing on another computer's fresh lock); the next heartbeat on each side settles it, and the one that loses turns view-only.

| Situation on open | Result |
|---|---|
| No lock file | Take the lock; open for writing. |
| Lock from this host whose process is no longer running | Stale: replace it; open for writing. |
| Lock from another host with a heartbeat under 2 minutes old | Open **view-only**. The banner names the other computer. |
| Lock from another host with an older heartbeat | Ask: "This album looks open on <host>, last seen <time>." with **Open anyway** (replaces the lock) and **Open view-only**. |
| The folder or the database cannot be written | Open **view-only**. The banner says the folder is read-only. |
| No database and the folder cannot be written | Open view-only with an in-memory database for this session; nothing is saved. |

Cases the table leaves out:

- A lock of this host whose process is still running (another Owlbum, such as a development build) is judged by its heartbeat, like a lock of another host. A lock naming this very process is treated as its own and replaced.
- Host names compare without regard to case. A heartbeat in the future (the other computer's clock is ahead) counts as just now.
- A `lock` file that is still empty or not the JSON above after the second read is replaced without asking.
- **Open anyway** (`take_lock`) never replaces a lock whose heartbeat is under 2 minutes old; the album opens view-only (`locked`) instead.
- If the heartbeat finds that the lock now names another computer (someone chose Open anyway there), the album becomes view-only (`locked`, naming that computer) from then on, and the lock file is left as the other computer wrote it.
- If a write fails because the database cannot take it (SQLite answers `SQLITE_READONLY`, `SQLITE_IOERR`, `SQLITE_FULL` or `SQLITE_CANTOPEN`, for example a full disk or a drive that turned read-only), the album becomes view-only (`read_only`) from then on. The write that failed answers its own error. A busy or locked database, a constraint, and any other failure of the job itself leave the album writable.
- Either change raises the album's revision and sends `album_changed` with reason `status`, so the page reads `album_status` and shows the banner.

The checks run in this order, and a view-only open writes nothing in the album folder: the header's `user_version` (a newer database opens view-only without touching the lock), whether the database file can be written, the lock, then `PRAGMA quick_check` with the lock held. When several reasons apply, the first wins: `newer`, `read_only`, `locked`, `chosen`, `damaged`. **Open view-only** on an album with no old lock gives `damaged` when the database fails the check and `chosen` otherwise; its banner then reads "View only: you opened this album view-only."

**View-only** means browsing, filtering, the viewer, the map, copy, drag-out, Save as… (to another place) and search by meaning over existing vectors all work. Star, hide, notes, edits, moving to the Recycle Bin, tagging and tidy are disabled. Each disabled control's tooltip is the first sentence of the banner in force. Scan facts for files the database does not know are kept in memory for the session, with ids above the database's largest.

`album_status` reports why an album is view-only, as one of: `read_only` (the folder cannot be written), `locked` (another computer has it), `chosen` (the user picked Open view-only; the banner offers **Open for changes**), `newer` (made by a newer Owlbum), `damaged` (the check failed).

### Backups and damage

- On the first writable open of each calendar day (local time), the database is copied to `.owlbum/backup/owlbum-<YYYY-MM-DD>.sqlite` using SQLite's backup API, after the damage check and before any migration. When no migration is waiting (the usual case), the copy is made on a thread of its own after the open answers, so the album shows its photos without waiting for it (about 1.7 s for 100,000 photos, #124); it reads the database taking turns with the album's writer, so a write made meanwhile waits for the copy, and closing the album waits for it to finish. When a migration is waiting, or after a restore, the copy is made before the open answers, as before. The open that creates an album makes no copy (there is nothing to copy yet); the next open makes that day's copy. The newest three are kept, judged by the date in the name. The copy leaves out the `vectors` table (it is there, empty), which can be made again by tagging and would otherwise add hundreds of megabytes to each backup of a large album. A backup that fails does not stop the album opening.
- On every open that would write, and on **Open view-only** without an old lock, `PRAGMA quick_check` runs (not when the album is already view-only for another reason: a damaged database there shows as read errors, not the `damaged` banner) (a file that is not an SQLite database at all counts as failing). If it fails, Owlbum does not write to the database. It offers: restore the newest backup that itself passes the check (the damaged file is renamed `owlbum.damaged-<YYYYMMDD-HHMMSS>.sqlite`, and a journal beside it `….sqlite-journal`, never deleted), or open view-only. Asked to restore when there is no sound backup, it answers `album_damaged` again and changes nothing.
- If a file matching a sync tool's conflict naming sits beside the database (for example `owlbum (conflicted copy).sqlite`, `owlbum-PC-NAME.sqlite`), the banner warns that another computer changed this album at the same time and names the file. Owlbum does not merge it. The rule: a file in `.owlbum` whose name starts with `owlbum` and ends with `.sqlite` (any case), other than `owlbum.sqlite` and `owlbum.damaged-…`. When there are several, the first by name is named.

### Schema

`PRAGMA user_version` holds the schema version, starting at 1. Migrations are numbered SQL scripts (`crates/owlbum-core/src/album/migrations/`) compiled into the program and run in a transaction on open; a file at version 0 is treated as new. A database with a version newer than the program knows opens view-only with the message "This album was last used by a newer Owlbum."

| Version | Script | What it does |
|---|---|---|
| 1 | `0001_initial.sql` | The schema below. |
| 2 | `0002_notes_take_description.sql` | Owner's feedback, #208: the typed Description and Notes became one field, Notes. Each photo's non-blank typed `description` is folded into `notes` once (the description, a blank line, then the notes; or the description alone), `description` is set to NULL, and those photos' `search` entries are written again. The `description` column stays, always NULL from then on; the model's description in `tags` is untouched. Like every migration it runs after the day's backup copy, so the old values are in that backup. |
| 3 | `0003_exif_overrides.sql` | Owner's feedback on 0.2.3, #280: the new table `photo_exif_overrides` for EXIF values typed in the details panel ([EXIF section](04-browsing.md#editing-an-exif-value)). Nothing else changes. |
| 4 | `0004_taggers.sql` | Issue 283: tagging's fixed parts became a list of taggers ([Tagging](07-tagging.md), "Taggers"). `tags.part` becomes `tags.tagger` (the tagger's id; the old part names are the ids of the taggers made from them) and each row also keeps `tagger_name` ("Description", "Keywords", "Species" for the old rows); the key becomes (photo, tagger, model). `photo_labels` gains `tagger`: objects get `describe`, a keyword gets each tagger whose newest done row holds it, and any other keyword is the colour keyword (`colour`). No photo is tagged again. |
| 5 | `0005_label_tagger_index.sql` | Issue 285: the index `photo_labels_tagger` on `photo_labels(tagger, label)`, for the `<tagger name>:value` search ([Organising](05-organising.md#query-words-in-the-search-box)). Nothing else changes. |
| 7 | `0007_fields.sql` | Issue 311: [photo info fields](#photo-info-fields). `photos` gains `title`; the new tables `fields` (seeded with Title, Notes and Place name, all on) and `field_values`; and the `search` table, which cannot gain a column, is made again with `title` and `fields` and filled from the rows. Nothing typed changes. An older Owlbum opens a version 7 album view-only. |
| 6 | `0006_tag_options_hash.sql` | Issue 289: `tags` gains `options_hash`, the hash of the tagger's options a row was made with, so a photo is tagged again when its tagger's options change ([Tagging](07-tagging.md), "Taggers"). Every existing row gets NULL, which is never current (#305): those photos count as not tagged yet and are tagged again at the next Start tagging, keeping their results shown until then. An older Owlbum opens a version 6 album view-only ("This album was last used by a newer Owlbum."). |

```sql
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- keys: album_id (a UUID made at creation), created_at (ms since the epoch, as text),
--       created_by (app version),
--       save:<photo id> (a save-into-file in progress; see Editing and file actions)

CREATE TABLE photos (
  id            INTEGER PRIMARY KEY,
  rel_path      TEXT NOT NULL UNIQUE,   -- relative to the album root, '/' separators
  rel_dir       TEXT NOT NULL,          -- '' for the root
  file_name     TEXT NOT NULL,
  missing       INTEGER NOT NULL DEFAULT 0,  -- 1 when the file is gone: not found by a scan, or moved to the Recycle Bin

  -- identity and change detection
  size          INTEGER NOT NULL,
  mtime_ms      INTEGER NOT NULL,
  file_key      TEXT NOT NULL,          -- 'fk1:<size>:<sha1 of size, first 16 KiB, last 16 KiB>'
  thumb_key     TEXT NOT NULL,          -- sha1(album_id | file_key | mtime_ms), hex; names the thumbnails

  -- scan facts
  kind          TEXT NOT NULL,          -- 'image' | 'raw' | 'video'
  format        TEXT NOT NULL,          -- registry id: 'jpeg', 'png', 'cr3', 'mp4', …
  width         INTEGER NOT NULL,       -- upright, after orientation; 0 when the file could not be read
  height        INTEGER NOT NULL,
  duration_ms   INTEGER,                -- video, and animated stills (kind 'image' with a duration is animated)
  captured_at   TEXT,                   -- 'YYYY-MM-DDTHH:MM:SS', wall-clock, no zone
  gps_lat       REAL,
  gps_lon       REAL,
  camera        TEXT,
  exif          TEXT,                   -- JSON; key names are fixed in Media and scanning
  analysis      TEXT,                   -- JSON; key names are fixed in Media and scanning.
                                        -- NULL with no scan_error means "waiting for the pixels pass"
  scan_version  INTEGER NOT NULL,       -- bumped in code when the analysis changes, to force a re-read
  scan_error    TEXT,                   -- '<code>: <sentence>' when the file could not be read

  -- typed info
  star          INTEGER NOT NULL DEFAULT 0,
  hidden        INTEGER NOT NULL DEFAULT 0,
  score_adjust  INTEGER NOT NULL DEFAULT 0,
  date_override TEXT,                   -- same form as captured_at
  loc_lat       REAL,                   -- overrides GPS when both are set
  loc_lon       REAL,
  loc_name      TEXT,
  description   TEXT,                   -- unused since version 2 (folded into notes, #208)
  notes         TEXT,
  title         TEXT,                   -- one line, at most 200 characters (version 7, #311)
  edit          TEXT,                   -- JSON PhotoEdit applied when the photo is shown; NULL for none
  info_updated_at INTEGER               -- ms since the epoch, last change to typed info
);
CREATE INDEX photos_dir       ON photos(rel_dir);
CREATE INDEX photos_file_key  ON photos(file_key);
CREATE INDEX photos_thumb_key ON photos(thumb_key);
CREATE INDEX photos_captured  ON photos(coalesce(date_override, captured_at));

CREATE TABLE people (
  id   INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE      -- first spelling wins
);
CREATE TABLE photo_people (
  photo_id  INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  person_id INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
  PRIMARY KEY (photo_id, person_id)
) WITHOUT ROWID;

CREATE TABLE tags (
  photo_id    INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  tagger      TEXT NOT NULL,            -- the id of the tagger that made the row
  tagger_name TEXT NOT NULL,            -- its name when the row was written
  model_id    TEXT NOT NULL,
  status      TEXT NOT NULL,            -- 'done' | 'failed'
  description TEXT,                     -- Describe
  objects     TEXT,                     -- Describe: JSON [{label, count}]
  keywords    TEXT,                     -- Match words, Classify: JSON [{label, score}]
  error       TEXT,
  made_at     INTEGER NOT NULL,
  options_hash TEXT,                    -- hash of the tagger's options it was made with; NULL: made before version 6, never current
  PRIMARY KEY (photo_id, tagger, model_id)
) WITHOUT ROWID;

CREATE TABLE vectors (
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  model_id TEXT NOT NULL,
  dim      INTEGER NOT NULL,
  vector   BLOB NOT NULL,               -- little-endian float32, unit length, dim × 4 bytes
  PRIMARY KEY (photo_id, model_id)
) WITHOUT ROWID;

CREATE TABLE photo_labels (             -- one row per keyword or object, for exact tag filters
  kind     TEXT NOT NULL,               -- 'keyword' | 'object'
  label    TEXT NOT NULL,               -- lower case
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  tagger   TEXT NOT NULL,               -- the tagger the label came from; 'colour' for the colour keyword
  PRIMARY KEY (kind, label, photo_id, tagger)
) WITHOUT ROWID;
CREATE INDEX photo_labels_tagger ON photo_labels(tagger, label);   -- one tagger's labels (version 5, issue 285)

CREATE TABLE photo_exif_overrides (     -- EXIF values typed in the details panel (version 3, #280)
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  grp      TEXT    NOT NULL,             -- the tag's group: 'Image' or 'Exif'
  tag      INTEGER NOT NULL,             -- the tag's number, such as 0x013b (Artist)
  value    TEXT    NOT NULL,             -- the value as the panel shows it
  PRIMARY KEY (photo_id, grp, tag)
) WITHOUT ROWID;

CREATE TABLE fields (                   -- the album's photo info fields (version 7, #311)
  id       TEXT PRIMARY KEY,            -- 'title' | 'notes' | 'place_name' | 'f-<8 hex>'
  name     TEXT NOT NULL,               -- built-in fields: '' (the program's words name them)
  kind     TEXT NOT NULL,               -- 'short' | 'long' | 'one' | 'many'
  section  TEXT NOT NULL,               -- 'notes' | 'place'
  position INTEGER NOT NULL,            -- order in settings and in its section
  enabled  INTEGER NOT NULL DEFAULT 1,
  property TEXT NOT NULL,               -- the metadata property it is written to; 'owlbum' for Owlbum's own
  choices  TEXT NOT NULL DEFAULT '[]'   -- JSON list of the choices of 'one' and 'many'
) WITHOUT ROWID;

CREATE TABLE field_values (             -- values of the owner's own fields; one row per value
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  field_id TEXT NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
  ord      INTEGER NOT NULL,            -- 0 for text and 'one'; the order picked for 'many'
  value    TEXT NOT NULL,
  PRIMARY KEY (photo_id, field_id, ord)
) WITHOUT ROWID;
CREATE INDEX field_values_field ON field_values(field_id, value);

CREATE VIRTUAL TABLE search USING fts5(
  file_name, description, notes, people, place, tag_description, keywords, objects, title, fields,
  content='', contentless_delete=1, prefix='2 3',
  tokenize='unicode61 remove_diacritics 2'
);
-- rowid = photos.id; kept in step by the writer thread whenever a source field changes
```

`photo_labels` and the three tag columns of `search` are derived from `tags`. When a photo has results from more than one model for a tagger, they use the newest `done` row for that tagger. The details panel prefers the row of the tagger's current model, so the two can differ briefly after a model is switched back.

Rules:

- **Effective values.** The date shown and sorted by is `date_override`, else `captured_at`. The place is `loc_lat`/`loc_lon` when both are set, else the GPS pair.
- **Booleans** are 0 or 1. **Empty text** is stored as NULL, never `''`.
- **`edit`** is never an identity edit; an edit that changes nothing is stored as NULL.
- **`photo_exif_overrides`** holds only tags on the EXIF allow-list ([Browsing](04-browsing.md#editing-an-exif-value)) and never a value equal to the file's; the date taken is `date_override`, never a row here. A row stays until the user goes back to the file's value or the photo's row is deleted: once a save has written the value into the file, the two agree and the panel no longer shows the row as changed.
- **`score_adjust`** is an integer with absolute value at most 100,000.
- **Vectors** are checked on write: `length(vector) = dim * 4`, `dim` equals the model's `dim` in the catalogue, and every value is finite. Search by meaning ignores vectors whose `dim` differs from the query's.
- **Tag rows.** An empty `objects` or `keywords` list is stored as NULL. A `done` keywords row and its `vectors` row are written in one transaction. A `done` describe row may have a NULL description.
- **Duplicate pictures** (same bytes under two names) are two rows. Tagging copies results between rows that have the same `file_key` **and** the same `dHash`, instead of running the model twice. The `file_key` alone reads only 32 KiB of the file and is not enough to call two pictures the same.
- **A file that changes in place.** When a scan finds a known path with a new `file_key`, the writer deletes that photo's `tags`, `vectors` and `photo_labels` rows and clears its analysis. Typed info is kept.
- **People.** A name no photo uses any more is deleted from `people`.
- **Rows with `scan_error`** are left out of every result, like missing rows. They are counted and listed (see [Media and scanning](03-media-and-scanning.md)).
- **Unsupported files** (HEIC and AVIF where the system has no codec for them, and other recognised but unsupported types) get no row. Each scan counts and lists them in memory. The one exception is a file with a supported extension whose content is an unsupported type (a HEIC named `.jpg`): it gets a row with `scan_error` code `unsupported`.
- **An album with no database on disk** (a read-only folder opened for the first time) is reported by `album_status` as `in_memory`, alongside the `read_only` reason.
- **Everything goes through the writer thread** in short transactions. A typed change is committed before the command that made it returns.
- **Reads take turns with the writer** on a lock inside the program: each read holds it shared, each write transaction holds it alone. A read that arrives during a commit waits for that commit to end, not on SQLite's busy handler, which polls and could miss every gap between a scan's back-to-back commits until its timeout ran out ("database is locked"). The 10-second busy timeout remains for other programs that open the file.

### Photo info fields

Owner's request (#311): the text fields of a photo are not fixed. Each album keeps a list of **fields**: the built-in **Title**, **Notes** and **Place name**, which can be turned off, and up to 30 of the owner's own. The list lives in the album, because the values do: an album opened on another computer keeps its fields. (A new album starts with the three built-in fields; copying the list from another album is not built.)

**A field** is `{ id, name, kind, section, enabled, property, choices, builtin, used }` (`owlbum_core::info::fields::Field`):

| Part | Meaning |
|---|---|
| `id` | `title`, `notes` or `place_name` for the built-in fields; `f-` and 8 hex digits, made by Rust, for the owner's own. |
| `name` | The owner's name for the field: trimmed, runs of spaces made one, 1 to 40 characters, no `:`, `"` or control character, not the name of another field (ignoring case), and not `title`, `notes`, `place`, `place name`, `field` or a known key of the search box, because a field's name is a query word ([Organising](05-organising.md#known-keys)). Empty for a built-in field, which the program's own words name. |
| `kind` | `short` (one line of text, at most 200 characters), `long` (text of any length), `one` (one of the field's choices) or `many` (any number of them). Set when the field is made and never changed. |
| `section` | `notes` or `place`: the section of the details panel it shows in. |
| `enabled` | A field that is off is not shown in the details panel, not searched and not a query word. Its values are kept and come back when it is turned on. |
| `property` | The metadata property the value is written to when photos are exported (#312): `title`, `description`, `keywords`, `headline`, `creator`, `copyright`, `location`, `city`, `state`, `country`, or `owlbum` for Owlbum's own. Title is `title`, Notes `description`, Place name `location`; a new field is `owlbum`. Stored now; nothing reads it until #312, and Settings does not show it yet. |
| `choices` | For `one` and `many`: 1 to 50 choices of at most 100 characters each, cleaned like a name, without repeats (ignoring case), in the owner's order. Empty for text. |
| `used` | How many photos that are not missing have a value. Read only. |

**Commands.** `album_fields()` answers the list in order. `album_fields_set(fields)` replaces it whole and answers `{ fields, revision }`: a field with an empty id is added; a field of the owner's own that the list leaves out is deleted **with its values**; the order of the list is the order kept. A built-in field keeps everything but its place in the list and whether it is on, whatever is sent, and all three must be in the list. A list that breaks a rule is refused whole with `invalid_field` and a sentence that says which; `view_only` in a view-only album. The search text of every photo that held a value of a field deleted, turned on or turned off is written again in the same transaction. The revision is raised and `album_changed` is sent with reason `info`. Deleting fields is one undo step ([Organising](05-organising.md#what-can-be-undone)); the other changes to the list are not. The page asks before it deletes a field and says how many photos lose a value.

**Values.** Title is the column `photos.title`. A value of one of the owner's own fields is one row of `field_values`, or one row per choice picked for `many`. Both are set with `photo_set_info` ([Browsing](04-browsing.md#how-typed-fields-save)): `{ title }`, and `{ fields: { <id>: [values] } }`, where an empty list clears the field. Rust checks again: a `short` value has its line ends made spaces and is refused over 200 characters; a `one` or `many` value must be one of the field's choices, or a value the photo already has (so a choice taken off the list stays on the photos that have it until changed); `one` keeps the first value; a field the album lacks is `invalid_field`. `photo_detail` answers `title` and `fields` (`{ <id>: [values] }`, fields with no value left out). Each is an undo step, labelled `title` or `field`; undoing a value of a field deleted since writes nothing.

### Identity: renames, moves and missing files

A photo's row is found by `rel_path`. The scanner keeps rows attached to files that were renamed or moved outside Owlbum:

1. After the walk, any row whose path was not found is a candidate **missing** row.
2. Any file found with no row is a candidate **new** file. Its `file_key` is computed (this reads at most 32 KiB).
3. Missing rows with the same `file_key` are the candidates for that file. Rows already marked missing by an earlier scan count too, so a move seen in two halves by the folder watcher still keeps its row. A candidate with the same file name is preferred; then the first in path order. Each row is given to at most one file, and files are taken in walker order. The chosen row's `rel_path`, `rel_dir` and `file_name` are updated and everything else is kept.
4. A file with no candidate gets a new row, and unmatched missing rows are marked `missing = 1`.

Missing rows keep their typed info and tags. They are left out of every result. If the file comes back, the row is used again. Moving a photo to the Recycle Bin marks its row missing at once, so restoring the file from the bin restores its star and notes. **Tidy** (see Organising) lists missing rows and deletes the ones the user confirms. In a scoped open, only rows under the scope are considered.

### What the database never holds

- Thumbnails or any pixels.
- Absolute paths, computer names or user names (the `lock` file does, and it is removed on close).
- App settings.

## The app data folder

| Platform | Location |
|---|---|
| Windows | `%LOCALAPPDATA%\OwlbumData` |
| Linux | `$XDG_DATA_HOME/owlbum`, else `~/.local/share/owlbum` |

On Windows the folder is deliberately not `%LOCALAPPDATA%\Owlbum`, because a per-user installer puts the program itself there. A development build uses `OwlbumData Dev` / `owlbum-dev` so it never touches an installed copy. `OWLBUM_DATA_DIR` overrides the location and switches off single-instance handling (used by tests). Uninstalling leaves app data alone.

```text
<app data>/
  README.md                what each file and folder here is, and whether it is safe to delete
  app.sqlite               settings, presets, recent albums, session, thumbnail index
  app.damaged-<time>.sqlite  a damaged app.sqlite set aside (see below)
  thumbs/<aa>/<thumb_key>_s.jpg, _m.jpg     thumbnails, fanned out by the key's first two characters
  full/<thumb_key>.jpg     full-size upright copies made for zooming
  renders/                 edited files waiting to be moved into place; swept after an hour,
                           except a file named by a save record in an album's meta table
  models/<model id>/…      downloaded tagging models, their .part files and a verified.json marker
  models/custom.json       the custom models added from Hugging Face, with their pins
  runtime/                 the downloaded ONNX Runtime (docs/07, "Downloading the runtime")
  webview/                 the webview's own data
  logs/owlbum.log          and owlbum.previous.log; rotated at 2,000,000 bytes when first opened in a run
  update-install-failed.txt  only after an update failed to install: its reason, read and deleted at the next start
  LICENSE.txt              development builds only: the licence, written when the About box's Licence is opened
```

`README.md` is written by every start when it is missing (owner's feedback on 0.2.3, #278), from `text::appdata::README`. It says, in plain words, what each entry is and whether it is safe to delete. A README the user changed is left alone; one that cannot be written is logged and never stops the start. What it says:

| Entry | Safe to delete? |
|---|---|
| `app.sqlite` | No: settings, presets and the recent list are lost. |
| `app.damaged-*.sqlite` | Yes. |
| `thumbs/`, `full/` | Yes: made again on demand, as **Clear cache** does. |
| `renders/` | Only while Owlbum is closed: an interrupted save may still need its file. |
| `models/` | Yes, but the models must be downloaded again to tag, and `models/custom.json`, the list of models the user added, goes with it. |
| `runtime/` | Yes, but it must be downloaded again to tag. |
| `webview/` | Yes, while Owlbum is closed. |
| `logs/`, `update-install-failed.txt`, `LICENSE.txt`, `README.md` | Yes. |

`app.sqlite` also marks the folder as Owlbum's app data: the walker skips any folder that holds it, so an app data folder placed inside an album is never scanned (#215).

If the app data folder cannot be written, logs go to a folder in the system temp directory. A damaged `app.sqlite` (not a database, or failing `PRAGMA quick_check`) is renamed `app.damaged-<timestamp>.sqlite` (the UTC time as `YYYYMMDD-HHMMSS`, with `-2`, `-3`, … if taken) and a new one is made; only preferences and the recent list are lost. Any other failure to open it (the folder cannot be written, the file is busy) leaves the file alone and is fatal at start.

`app.sqlite` follows the album database's patterns: `PRAGMA user_version` holds its schema version, its migrations are numbered SQL scripts (`crates/owlbum-core/src/appdata/migrations/`) run in one transaction, and it uses `journal_mode = DELETE` and `synchronous = FULL`. Its migrations only ever add, so a file made by a newer Owlbum is used as it is, without migrating, rather than set aside.

### Thumbnail keys and the cache

`thumb_key = sha1(album_id | file_key | mtime_ms)` in hex, stored on the photo's row. The hashed bytes are the UTF-8 text `{album_id}|{file_key}|{mtime_ms}`, with `mtime_ms` in decimal. `file_key` is `fk1:<size>:` followed by the hex SHA-1 of: `size` as 8 bytes little-endian, then the first `min(16 KiB, size)` bytes, then the last `min(16 KiB, size)` bytes (the two samples overlap in a file under 32 KiB). It changes when the file's content or modified time changes, and it is the same for a file that was only renamed or moved, so a rename costs no new thumbnail.

`app.sqlite` has a table of cache entries (`thumb_key`, `kind`, `bytes`, `last_used`), where `kind` is `s`, `m` or `full`. The cache has a size limit, 20 GB by default and changeable in Settings (whole gigabytes, 1 to 1000; a gigabyte is 1,000,000,000 bytes). When it is exceeded, the least recently used entries are deleted, `full` first, until the cache is down to 90% of the limit (so a full cache is not pruned on every new thumbnail). A thumbnail that is missing is made again on demand, so pruning is always safe. A scan stops making medium thumbnails ahead of need once the cache is 70% full; they are then made on demand. Settings shows the cache's size and has **Clear cache**, which deletes `thumbs/`, `full/` and their entries.

### `app.sqlite`

```sql
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);   -- JSON values
CREATE TABLE recent (
  root       TEXT PRIMARY KEY,     -- absolute path of the folder that was opened
  opened_at  INTEGER NOT NULL,
  session    TEXT                  -- JSON: the Query's per-album fields (view, sort, filter, search),
                                   -- `selected` (the current photo's rel_path, or null) and `scroll`
                                   -- (the index of the first photo in view). Unknown fields are kept.
);
CREATE TABLE cache_entries (
  thumb_key TEXT NOT NULL, kind TEXT NOT NULL, bytes INTEGER NOT NULL, last_used INTEGER NOT NULL,
  PRIMARY KEY (thumb_key, kind)
) WITHOUT ROWID;
```

Settings keys (each has a default in code; an unknown key is ignored and kept). `app_settings_set` checks the whole patch before writing any of it: a value of the wrong kind or outside its range answers `setting_out_of_range` with `details.key`, and nothing is written. A stored value this version cannot use reads as the default and is left in the table. A setting whose default is null or unset can be set back to null.

| Key | Default | Meaning |
|---|---|---|
| `thumb_size` | 160 | Tile size in the grid, 96 to 320. |
| `panel.grid_width`, `panel.details_width` | 420, 340 | Column widths. |
| `panel.grid_shown`, `panel.details_shown` | true, true | Whether the thumbnails and the details panel are shown (docs/04, "Hiding and moving the panels"). |
| `panel.grid_place` | `left` | Where the thumbnails sit: `left` (a column) or `bottom` (a strip under the preview that scrolls sideways). |
| `panel.strip_height` | 200 | The bottom strip's height in pixels. The page shows it within one to two rows of tiles at the thumbnail size (see [Browsing](04-browsing.md#hiding-and-moving-the-panels)); the stored value is not changed. |
| `sections` | all open | Which details sections are folded. Also holds the edit panel's sections ([Editing](06-editing-and-file-actions.md#layout)): `edit.presets`, `edit.crop`, `edit.light`, `edit.levels_curve` and `edit.colour`, each whether that section is open. A missing entry means open, except `edit.levels_curve`, which means folded. |
| `sections.order` | `photo`, `camera`, `histogram`, `place`, `people`, `notes`, `exif` | The order of the details sections, a list of section ids, set by dragging a section header (issue 266). A tagger's section is `tagger:{id}` (issue 285): `tagger:` and 1 to 64 ASCII letters, digits, `-` and `_`, at most 200 of them, kept where they were put; one the list lacks is shown at the end. The `date` section (#278) and `whatsinit` ("What's in it", issue 285) were taken out; a saved order that holds them reads without them. Saving takes known ids only, each once. Reading drops unknown ids and repeats and adds every missing fixed id at the end in the default order, so a section a later version adds still shows. |
| `view` | `grid` | `grid`, `timeline` or `map`. Used for an album with no saved session; a reopened album uses its session's view. |
| `timeline_unit` | unset | `day` or `month`, once the user has picked one. |
| `stack_similar` | true | |
| `maps_online` | unset | The answer to "Load maps from the internet?". |
| `edit_target` | `album` | Where an edit ends up: `album` (kept in the database; the file is never touched until Save all, #209) or `file` (Save writes it into the photo file). |
| `save_all.ask` | true | Save all asks "Save N edits into their photo files?" before it overwrites the files (#209). Set false by the question's "Don't ask again, always overwrite"; Settings > Editing > "Ask before Save all overwrites the photo files" turns it back on. |
| `trash.ask` | true | Delete asks "Move … to the Recycle Bin?" before it moves photos (#236). Set false by the question's "Don't ask me again" (ticked, then the Move button); Settings > Editing > "Ask before moving photos to the <bin>" turns it back on. |
| `reopen_last` | true | Reopen the last album at start. |
| `updates.auto` | true | Check for updates once a day. |
| `updates.last_check` | null | Milliseconds since the epoch. |
| `updates.notice_seen` | false | The first-start note about the update check has been shown. |
| `tagging.taggers` | none | The tagger list, a JSON array in run order ([Tagging](07-tagging.md), "Taggers"). Kept and checked by the tagging service, not part of `settings_get`. With no row, the first read makes it from the settings `tagging.describe`, `tagging.keywords` and `tagging.species` of earlier versions, which are then left unread. There is deliberately no saved "paused" setting for tagging as a whole; pause lasts until Resume or the next album. |
| `tagging.meaning` | null | The id of the tagger search by meaning uses, or null for the first that can. Kept by the tagging service. |
| `cache.limit_gb` | 20 | Whole number, 1 to 1000. |
| `slideshow.interval` | 5 | Seconds each photo stays in the slideshow, a whole number from 1 to 60 (docs/04, "Slideshow", #225). |
| `window` | 1440 × 900 | `{ x, y, width, height, maximised }` in physical pixels. |
| `whats_new.last_seen` | null | The last version whose notes were shown. |
| `theme` | `system` | `system` (follow the system's light or dark setting), `dark` or `light` (docs/09, "Colour tokens", issue 75). |
| `language` | null | The interface language as a BCP 47 tag (`fr`, `pt-BR`), or null to use the system's language when a translation of it exists, else English (docs/09, "Languages", issue 76). |
| `save_copies` | `{ folder: null, mode: "original", edits: true, resize: false, long_edge: 2048, limit: false, max_mb: 20, format: "keep", quality: 90, metadata: "keep" }` | The choices of the photo menu's Save as… dialog, remembered when Save is pressed (docs/06, "Save copies", #238). `mode` is `original` or `changed`; `format` is `keep`, `jpeg`, `png` or `webp` (the last two since #279; every earlier value still loads); `metadata` is `keep`, `no_location` or `none`; `long_edge` 16 to 100,000, `max_mb` 1 to 10,000, `quality` 50 to 100. A missing field takes its default. |
| `edit.presets` | `[]` | The owner's own edit presets, `[{ name, colour, tone }]` in the order saved (docs/06, "Presets", #255). A name is 1 to 60 characters, unique ignoring case; at most 100. Writing a list that breaks a rule is refused; reading drops a stored preset that cannot be used and keeps the rest. |

The recent list keeps 12 entries, newest first by `opened_at`; an entry can be removed from the start screen. Opening a folder or saving its session moves it to the top, with an `opened_at` later than every other entry's even when the clock gives the same millisecond. `root` is matched exactly as given. Saving a session keeps fields of the stored one that the new one does not have. The page keeps nothing in `localStorage`; every preference goes through `app_settings_get` and `app_settings_set`.

## Test fixtures

`owlbum-fixtures` generates three albums. Everything is painted and encoded at test time, with integer arithmetic and pure-Rust encoders, so the same call gives the same bytes on Windows and Linux. No personal photos and no generated files are ever committed.

- **`trip`** (24 files): three days of a made-up trip. It covers landscape, portrait and square photos, a panorama, a burst of five near-duplicates one second apart, a blurred frame, an EXIF-rotated file (orientation 6), an exact duplicate in another folder, a low-resolution file, a PNG with no metadata, one file per supported still format (JPEG, PNG, WebP, GIF, TIFF, BMP, JPEG XL), a small DNG, a two-second video, a corrupt `.jpg` and a `.heic` file. Photos carry camera metadata (make, model, lens, date with offset, exposure, GPS on some). Two file names carry words for the fake tagger: `lake` and `harbour`. Every other photo is a different random arrangement of shapes, taken hours apart, so the burst and the exact duplicate are meant to be the only near-duplicate groups; a test checks that every other pair of pictures is more than 12 apart by a 9 × 8 dHash.
- **`large-N`**: N small JPEGs from a seed, spread evenly over 2016 to 2025 in `YYYY/MM` folders, with bursts of 3 to 5 shots, about 5% undated (in `undated/`), about 30% with GPS, and four cameras. Every file's bytes differ. The same album can be painted at camera sizes (`large_sized`, or `--megapixels 12-24` on the command line: each photo between 12 and 24 megapixels, same paths, dates and shapes) to time a scan against real decode and encode costs.
- **`extras`**: the further files single parts' tests ask for, kept out of `trip` so its counts stay simple: all eight EXIF orientations of one four-colour picture, an animated GIF, WebP and PNG (three frames each), a transparent PNG, a wide-gamut PNG with a Display P3 ICC profile, a 16-bit PNG, a PNG named `.jpg`, a HEIC signature named `.jpg`, random bytes named `.jpg`, a PNG header claiming 400,000,000 pixels, unsupported `.heic`, `.avif`, `.crw` and `.mts` files, a video stored landscape with a quarter-turn display matrix, every name the walker skips (dotfiles, `._` files, dot-folders and the named system folders, each holding a real photo), and a nested album root.

Each function returns a manifest: every file's path, what it is there to test, its real format id, its upright size, and the date and place its metadata gives. Tests read that instead of hard-coding paths. Some cases are made by the test that needs them rather than by the generator, because they depend on the system or are a few pixels: links and junctions, unreadable folders, files still being written, and tiny hand-made pictures (flat colours, ramps, quadrants). The video is Motion JPEG in MP4, which needs no patented codec to write; where the system cannot decode it, poster tests skip as [Media and scanning](03-media-and-scanning.md#tests) allows. The `lake` and `harbour` pictures are simple painted scenes; if a real model does not recognise them, the real-model tests in [Tagging](07-tagging.md) need other pictures.
