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

**View-only** means browsing, filtering, the viewer, the map, copy, drag-out, Save as… (to another place) and search by meaning over existing vectors all work. Star, hide, notes, edits, moving to the Recycle Bin, tagging and tidy are disabled, no `.xmp` file is written beside a photo and no info is read back from the files (#312). Each disabled control's tooltip is the first sentence of the banner in force. Scan facts for files the database does not know are kept in memory for the session, with ids above the database's largest.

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
| 8 | `0008_travel.sql` | Issue 312: [info that travels with the files](#info-that-travels-with-the-files). `photos` gains `xmp_key`, `xmp_hash`, `sidecar_stamp` and `sidecar_hash`, all NULL at first: what Owlbum last saw of a photo's own XMP packet and of its `.xmp` file, so it can tell a change another program made from its own writes. Nothing else changes; the first scan after it reads every picture's packet once. An older Owlbum opens a version 8 album view-only. |
| 9 | `0009_regions.sql` | Issue 330: the new table `regions`, where things are in a photo ([Boxes](07-tagging.md#boxes)), and `photo_labels.count`, how many of an object a tagger counted, filled from the counts already in `tags`. No photo is tagged again; the table starts empty, as the boxes of earlier runs were never kept. An older Owlbum opens a version 9 album view-only. |
| 10 | `0010_face_vectors.sql` | Issue 356: the new tables `face_vectors`, what a model made of a face, and `face_refusals`, names a person said a face is not ([Faces](07-tagging.md#faces)). Both start empty. An older Owlbum opens a version 10 album view-only. |

```sql
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- keys: album_id (a UUID made at creation), created_at (ms since the epoch, as text),
--       created_by (app version),
--       save:<photo id> (a save-into-file in progress; see Editing and file actions),
--       sidecars ('1' while the album keeps a .xmp file beside each photo; absent when off, #312),
--       sidecars_resume ('1' when the album closed with .xmp files still to write)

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
  info_updated_at INTEGER,              -- ms since the epoch, last change to typed info

  -- info that travels with the files (version 8, #312)
  xmp_key       TEXT,                   -- parser generation + file_key whose own XMP was read; NULL: not read yet
  xmp_hash      TEXT,                   -- sha1 of that packet, hex; NULL when the file has none
  sidecar_stamp TEXT,                   -- 'mwg2:<size>:<mtime_ms>' of the sidecar last read or written
  sidecar_hash  TEXT                    -- sha1 of its bytes then, hex; NULL: no sidecar seen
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
  count    INTEGER NOT NULL DEFAULT 1,  -- how many of an object the tagger counted (version 9, issue 330); 1 for a keyword
  PRIMARY KEY (kind, label, photo_id, tagger)
) WITHOUT ROWID;
CREATE INDEX photo_labels_tagger ON photo_labels(tagger, label);   -- one tagger's labels (version 5, issue 285)

-- where things are in a photo (version 9, issue 330)
CREATE TABLE regions (
  id        INTEGER PRIMARY KEY,
  photo_id  INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  kind      TEXT NOT NULL,                -- 'object' | 'face' | 'part'
  origin    TEXT NOT NULL,                -- 'model' | 'file' | 'person'
  tagger    TEXT,                         -- origin 'model': as in `tags`
  model_id  TEXT,                         -- origin 'model': as in `tags`
  label     TEXT,                         -- lower case
  score     REAL,                         -- NULL when the model gives none
  x         REAL NOT NULL,
  y         REAL NOT NULL,
  w         REAL NOT NULL,
  h         REAL NOT NULL,
  points    TEXT,                         -- JSON [[x, y], ...]: a face's five points
  person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
  state     TEXT NOT NULL DEFAULT 'found' -- 'found' | 'guessed' | 'confirmed' | 'removed'
);
CREATE INDEX regions_photo ON regions(photo_id);
CREATE INDEX regions_person ON regions(person_id) WHERE person_id IS NOT NULL;

-- what a model made of a face, to find the same person elsewhere (version 10, issue 356)
CREATE TABLE face_vectors (
  region_id INTEGER PRIMARY KEY REFERENCES regions(id) ON DELETE CASCADE,
  model_id  TEXT NOT NULL,                -- only vectors of one model can be compared
  vector    BLOB NOT NULL                 -- little-endian float32, length 1
);

-- "This is not Ann": the name is not suggested for this face again (version 10, issue 356)
CREATE TABLE face_refusals (
  region_id INTEGER NOT NULL REFERENCES regions(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  PRIMARY KEY (region_id, name)
) WITHOUT ROWID;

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
- **A file that changes in place.** When a scan finds a known path with a new `file_key`, the writer deletes that photo's `tags`, `vectors` and `photo_labels` rows and the `regions` its models found, and clears its analysis. Typed info is kept.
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
| `property` | The metadata property the value is written to when photos are exported (#312): `title`, `description`, `keywords`, `headline`, `creator`, `copyright`, `location`, `city`, `state`, `country`, or `owlbum` for Owlbum's own. Title is `title`, Notes `description`, Place name `location`, and those three cannot be changed; a new field is `owlbum`. Settings shows it as **Written as** on each field of the owner's own. Which XMP property each one is, and what is read back into the field, is under [Info that travels with the files](#info-that-travels-with-the-files). |
| `choices` | For `one` and `many`: 1 to 50 choices of at most 100 characters each, cleaned like a name, without repeats (ignoring case), in the owner's order. Empty for text. |
| `used` | How many photos that are not missing have a value. Read only. |

**Commands.** `album_fields()` answers the list in order. `album_fields_set(fields)` replaces it whole and answers `{ fields, revision }`: a field with an empty id is added; a field of the owner's own that the list leaves out is deleted **with its values**; the order of the list is the order kept. A built-in field keeps everything but its place in the list and whether it is on, whatever is sent, and all three must be in the list. A list that breaks a rule is refused whole with `invalid_field` and a sentence that says which; `view_only` in a view-only album. The search text of every photo that held a value of a field deleted, turned on or turned off is written again in the same transaction. The revision is raised and `album_changed` is sent with reason `info`. Deleting fields is one undo step ([Organising](05-organising.md#what-can-be-undone)); the other changes to the list are not. The page asks before it deletes a field and says how many photos lose a value.

**Values.** Title is the column `photos.title`. A value of one of the owner's own fields is one row of `field_values`, or one row per choice picked for `many`. Both are set with `photo_set_info` ([Browsing](04-browsing.md#how-typed-fields-save)): `{ title }`, and `{ fields: { <id>: [values] } }`, where an empty list clears the field. Rust checks again: a `short` value has its line ends made spaces and is refused over 200 characters; a `one` or `many` value must be one of the field's choices, or a value the photo already has (so a choice taken off the list stays on the photos that have it until changed); `one` keeps the first value; a field the album lacks is `invalid_field`. `photo_detail` answers `title` and `fields` (`{ <id>: [values] }`, fields with no value left out). Each is an undo step, labelled `title` or `field`; undoing a value of a field deleted since writes nothing.

### Info that travels with the files

Owner's request (#312): what the album knows about a photo must be able to follow the file out of Owlbum, in a form other programs read. It travels as **XMP**, in two places: inside each changed copy that Save as… writes ([Save copies](06-editing-and-file-actions.md#save-copies)), and in a **sidecar file**, a `.xmp` file beside a copy or beside the album's own photos. Owlbum also **reads the same properties back** from a picture's own XMP packet and from a sidecar. The original files are still changed only by Save. IPTC IIM (a JPEG's APP13) is neither written nor read, and Owlbum has no faces or regions to write.

**Which property holds what** (`owlbum_core::xmp::Prop`; gathered for a photo by `owlbum_core::info::travel::gather`). The six groups are the six check boxes of Save as… (`AlbumInfo`: `typed`, `star`, `place`, `people`, `keywords`, `description`; the star was part of `typed` until #313 gave it a box of its own, so that an export preset can leave the rating out); a sidecar of the album carries all six.

| Album value | Group | XMP property | Form |
|---|---|---|---|
| Title | `typed` | `dc:title` | Language alternative with one `x-default` item. |
| Notes | `typed` | `dc:description` | Language alternative. |
| Star | `star` | `xmp:Rating`, `5` | Text. A photo without a star gets no property. |
| The typed date (copies only, #314) | `date_override` | `photoshop:DateCreated` | Text, `YYYY-MM-DDTHH:MM:SS`. Not in a sidecar of the album, and never read back. |
| City, state and country of the position (copies only, #314) | looked up | `photoshop:City`, `photoshop:State`, `photoshop:Country` | Text, each only when no field gave it. Not in a sidecar of the album. |
| A field of the owner's shown in Notes | `typed` | By its `property`, below. | |
| Place name | `place` | `Iptc4xmpCore:Location` | Text. |
| The place: the one set in the album (`loc_lat`, `loc_lon`), else the camera's (`gps_lat`, `gps_lon`) | `place` | `exif:GPSLatitude`, `exif:GPSLongitude` | Text: degrees, minutes to six decimals and the hemisphere, `49,16.980000N`. |
| A field of the owner's shown in Place | `place` | By its `property`, below. | |
| People | `people` | `Iptc4xmpExt:PersonInImage` | Bag, the names in alphabetical order. |
| Keywords and species the taggers found (`photo_labels` rows of kind `keyword`, without the colour keyword, which is the scan's) | `keywords` | `dc:subject` | Bag, each label once. |
| The describe text (the newest done `tags` row that has a description) | `description` | `Iptc4xmpCore:AltTextAccessibility` | Language alternative. It never goes into `dc:description`, which is the Notes. |

A field's `property` names one of these:

| `property` | Settings shows | XMP property | Form |
|---|---|---|---|
| `title` | Title | `dc:title` | Language alternative |
| `description` | Description | `dc:description` | Language alternative |
| `keywords` | Keywords | `dc:subject` | Bag |
| `headline` | Headline | `photoshop:Headline` | Text |
| `creator` | Creator | `dc:creator` | Sequence |
| `copyright` | Copyright | `dc:rights` | Language alternative |
| `location` | Location | `Iptc4xmpCore:Location` | Text |
| `city` | City | `photoshop:City` | Text |
| `state` | State or province | `photoshop:State` | Text |
| `country` | Country | `photoshop:Country` | Text |
| `owlbum` | Owlbum's own field | `owlbum:Fields` | Bag of structures, one for each value: `owlbum:name` (the field's name) and `owlbum:value`. Other programs show it only as raw XMP. |

The namespaces: `dc` is `http://purl.org/dc/elements/1.1/`, `xmp` `http://ns.adobe.com/xap/1.0/`, `photoshop` `http://ns.adobe.com/photoshop/1.0/`, `Iptc4xmpCore` `http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/`, `Iptc4xmpExt` `http://iptc.org/std/Iptc4xmpExt/2008-02-29/`, `exif` `http://ns.adobe.com/exif/1.0/`, and `owlbum` is Owlbum's own, `https://github.com/funvill/Owlbum/ns/1.0/`.

- **Only a field that is on is written.** A list property (`dc:subject`, `dc:creator`) takes every value once, so a field written as Keywords and the taggers' keywords share `dc:subject`. A text property takes one text: the picks of a `many` field joined with ", ", and, when two fields are written as the same property, their values in field order with a blank line between.
- **Values are cleaned**: the characters XML 1.0 cannot hold are dropped and the ends trimmed; a blank value is not written.

**Writing a packet** (`xmp::build`, with `quick-xml`). A packet that is already there belongs to someone else and is never built again. Owlbum cuts out of the packet's own text the byte ranges of the properties it is about to write, in either form (an attribute or an element of any top-level `rdf:Description`; a description left with nothing goes whole), and puts one new `rdf:Description` with its values before `</rdf:RDF>`. Every other byte stays, so a property Owlbum does not know comes out as it went in. A packet that is not well-formed UTF-8 XML, has no `rdf:RDF`, or is over 4 MiB (`xmp::MAX_PACKET`) cannot be changed this way: a copy then gets a packet with Owlbum's values alone, and a sidecar is left as it is. A new packet is an `x:xmpmeta` with `x:xmptk="Owlbum"`, inside `<?xpacket?>` in a picture and after an XML declaration in a `.xmp` file.

Which properties are replaced differs. In a **copy** it is only the properties the photo has a value for, so the file's own keywords stay when the album has none. The properties of a part the owner unticked in Save copies are cut as well and nothing is put in their place (#314, `AlbumInfo::left_out`; [Save copies](06-editing-and-file-actions.md#save-copies)). In a **sidecar of the album** it is every property the album speaks for (`travel::owned`): `Iptc4xmpExt:PersonInImage`, the two GPS properties, `owlbum:Fields`, the property of every field that is on, and, with the three exceptions below, `xmp:Rating`, `dc:subject` and `Iptc4xmpCore:AltTextAccessibility`. The property of a field that is off is left to whoever wrote it. Three things another program wrote and the album cannot hold are kept (`sidecar::keep_theirs`): a **rating** is replaced only where it and the star disagree about the star (a rating of 1 to 3 on a photo without a star stays; a star turns it into 5; taking the star off takes a rating of 4 or 5 out); **alternative text** stays while no model has described the photo; and **keywords**, in an album with no field that is on and written as Keywords, stay beside the taggers' keywords.

**The sidecar file.** Named after the whole file name, `IMG_1234.jpg.xmp`, so a RAW and a JPEG that share a name each have their own. darktable, digiKam, Immich and PhotoPrism read this form; the `IMG_1234.xmp` form that Lightroom reads is neither written nor read. A file is a sidecar when its name ends in `.xmp` (in any case) and the rest is the name of a supported file (`sidecar::photo_of`).

**Keeping sidecars in the album** is an album setting, off at first: the `meta` key `sidecars`, shown in Settings → Photo info as **Keep a .xmp file beside each photo**. `album_sidecars()` answers `{ enabled, waiting }`, where `waiting` is the photos whose file is still to be written; `album_sidecars_set(enabled)` sets it and answers the same (`view_only` in a view-only album; `no_album`).

- **What is written.** All six groups, for photos, RAW files and videos alike. A photo with no info and no sidecar gets no file.
- **When.** Every write through `Album::write_photos` marks the photos it touched in the album's `sidecar::Queue`, and each write of tags marks its photo. A thread (`sidecar::Keeper`, started with the album's scanner) writes the files once no photo has been marked for 3 seconds (`sidecar::QUIET`): one write per photo however many changes came, 100 photos between two looks at the queue. A file that already holds exactly what would be written is not written again.
- **Turning it on** queues every photo that is not missing and has no scan error. There is no progress bar and no Cancel: the line under the check box reads "Writing the files: N photos to go. Untick to stop." (read again every 2 seconds) while any wait, and N counts every queued photo, not only those with info. Unticking empties the queue.
- **Closing the album** writes what still waits first, unless more than 500 photos wait: then the `meta` key `sidecars_resume` is set, and the next open queues every photo again.
- **A sidecar that is already there** is merged as above, and written through a file beside it (`<sidecar>.owlbum-tmp`) and a rename, so a crash leaves the old file whole. A file that cannot be read as XMP, or is over 4 MiB, is left as it is.
- **Info emptied.** Owlbum's properties are taken out. When nothing is left (every `rdf:Description` holds only `rdf:about` and namespace declarations) the file is removed. This is the one place Owlbum erases a file rather than moving it to the bin, since the file holds nothing. What another program wrote and Owlbum keeps (above) keeps the file. A sidecar that was already empty before Owlbum touched it is left alone.
- **Not written**: in a view-only album; for a missing photo; into a folder that cannot be written (tried again at the photo's next change).
- **Turning it off** stops the writing and leaves every file where it is.
- **The list of fields.** Changing a field's Written as, turning a field on or off, deleting one or bringing one back with Undo queues every photo (`sidecar::mark_all`), as turning the setting on does. A tagging result that is also given to a photo's exact copies queues the copies too.
- **A photo renamed or moved by another program** keeps its row ([Identity](#identity-renames-moves-and-missing-files)); a sidecar left behind under the old name is not touched, and the new name gets a file at the photo's next write.
- **The Recycle Bin**: [Editing and file actions](06-editing-and-file-actions.md#move-to-the-recycle-bin-or-trash).

**Reading back** (`owlbum_core::readback::after_scan`). At the end of every scan that was not cancelled and did not fail, in an album that is not view-only, two passes run ([Media and scanning](03-media-and-scanning.md#read-back)):

1. **Sidecars.** The walker lists them. A sidecar is read whether or not the album's setting is on, when its photo has a row that is not missing and its size and modified time are not the ones in `sidecar_stamp`. Its bytes are hashed; when the hash is not `sidecar_hash` its values are taken, and the photo is marked for a write, so with the setting on the file then gains what the album holds and it does not. The stamp and the hash are stored.
2. **The pictures' own packets.** For every row of kind `image` that is not missing, has no scan error and whose `xmp_key` is not the current parser generation followed by its `file_key` (anywhere in the opened folder, not only in the folders this scan walked; a scoped open reads no row outside its folder), the first 256 KiB of the file are read and the packet of a JPEG (the APP1 XMP segment), a PNG (the uncompressed `iTXt` chunk) or a WebP (the `XMP ` chunk) is looked for. `xmp_key` and `xmp_hash` are stored, 200 rows to a transaction. RAW files, videos and the other formats are read back only through a sidecar. A packet that does not lie whole within the first 256 KiB is not found: a WebP keeps its packet after the pixels (Owlbum's own copies too), so a WebP over 256 KiB is not read back, and neither is a PNG whose `iTXt` chunk comes after that much picture data, nor a JPEG whose XMP segment follows that much else. Owlbum's own JPEG and PNG copies keep the packet at the start.

One rule for both:

1. **First seen** (no sidecar hash is stored; the photo's own packet was never looked for): a value fills a field that is empty. Nothing typed in Owlbum is replaced.
2. **Changed later** (the hash differs from the one stored, which is the one Owlbum last read or wrote): another program changed it, and the properties it holds replace the album's values. A property that is absent changes nothing, so another program cannot clear a field by deleting the property.

The sidecar wins over the picture's own packet. The sidecar pass runs first, so where both are first seen and both hold a property, the sidecar's value fills the field. A photo that has a sidecar Owlbum has read takes from its own packet only what fills an empty field, first seen or changed.

| Property read | What it changes |
|---|---|
| The property of a field that is on | That field. When two fields are written as the same property, the first in the list takes it and the other takes nothing. Title: one line, at most 200 characters. Notes: the text. A `short` field: the first value as one line of at most 200 characters; `long`: the first value; `one`: the first value when it is one of the field's choices (ignoring case); `many`: the values, and the comma-separated parts of a text, that are choices. A value that is not a choice is ignored. |
| `owlbum:Fields` | Each pair goes to the field of that name (ignoring case) that is on and written as Owlbum's own. |
| `dc:subject` | Owlbum has no typed keywords, and a model's tags stay as the model wrote them. The keywords go to the first field that is on and written as Keywords, by the rule of its kind above (so a `many` field takes the ones that are its choices). An album with no such field ignores them. A keyword Owlbum itself wrote for a model (one `gather` would write now and the field does not hold) is left out, so a model's keyword in a file Owlbum wrote never comes back as a typed value. |
| `xmp:Rating` | 4 or more sets the star, first seen or changed. A lower rating, or none, never clears it. |
| `Iptc4xmpExt:PersonInImage` | Names the photo does not have (ignoring case, at most 100 characters) are added, making a person when the name is new. A packet never takes a person off a photo. |
| MWG `Regions / RegionList`, `Type=Face`, `Name` | The same additive People rule as PersonInImage (#328). Attribute and child-element RDF structures, including an explicit `rdf:Description`, are read using namespace URIs. Blank, unnamed, non-Face and wrong-namespace entries are ignored. Where each named face is comes in too, as a box ([Boxes](07-tagging.md#boxes), #330); recognition is separate work (#338). Reading or writing People leaves the original MWG properties untouched. Synthetic standard fixtures cover sidecar and embedded packets; real program-file validation is pending. |
| `exif:GPSLatitude`, `exif:GPSLongitude` | Read as `49,16.98N`, `49,16,58.8N` or a signed number. First seen: the photo keeps its place (the album's, else the camera's) and takes the packet's only when it has neither. Changed later: the packet's place becomes the album's when it is more than 0.00001° from the photo's. |
| `Iptc4xmpCore:Location` (the Place name field) | Taken only when the photo has a place to name: the album's, the camera's or the packet's. First seen it fills an empty name; changed later it replaces the name. |
| `Iptc4xmpCore:AltTextAccessibility` | Not read: the description is the model's. |

A value for a field that is off, or that the album does not have, is ignored. Each photo's changes go through `photo_set_info`'s own checks in one write (`typed::set_info_step`), and a patch the album refuses changes nothing on that photo. They are **not on the undo list**. When any photo changed, the scan's last `album_changed` carries it and `info_read_back { photos }` is sent, which the page shows as the toast "Read info from N files" ("Read info from 1 file").

**No loop.** The folder watch does not ignore Owlbum's own sidecar writes: a `.xmp` file that changes is a reason to scan like any photo. What stops the loop is the stamp: after each write Owlbum stores the file's size and modified time and the hash of its bytes, so the scan the watch starts finds the stamp it knows and reads nothing. A file whose time changed and whose bytes did not gets its new stamp and nothing else. In the same way `xmp_key` holds the parser generation and the `file_key` the packet was read from. A new generation causes one reread of previously seen embedded packets and sidecars. `mwg1:` added the names of MWG faces (#328) and `mwg2:` their places (#330). When the hash is unchanged, only what the newer generation added is taken: names and places from an unversioned stamp, places alone from `mwg1:`, so a name removed since does not come back. Old titles, places and other fields never replay over later edits. A sidecar Owlbum writes before that reread keeps its old generation. After that, unchanged packets are skipped as before. No album schema migration is needed.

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
| `boxes.visible` | true | The boxes over the preview and viewer are shown; B changes it (docs/04, "Object boxes", #354). |
| `boxes.hidden` | `[]` | The groups of boxes that are off: tagger ids, `#faces`, and `person` for the drawn ones (docs/04, "Object boxes", #358). |
| `tagging.notice_seen` | false | The line above the album saying that Owlbum can tag photos was closed or followed (#329). |
| `tagging.taggers` | none | The tagger list, a JSON array in run order ([Tagging](07-tagging.md), "Taggers"). Kept and checked by the tagging service, not part of `settings_get`. With no row, the first read makes it from the settings `tagging.describe`, `tagging.keywords` and `tagging.species` of earlier versions, which are then left unread. There is deliberately no saved "paused" setting for tagging as a whole; pause lasts until Resume or the next album. |
| `tagging.meaning` | null | The id of the tagger search by meaning uses, or null for the first that can. Kept by the tagging service. |
| `cache.limit_gb` | 20 | Whole number, 1 to 1000. |
| `slideshow.interval` | 5 | Seconds each photo stays in the slideshow, a whole number from 1 to 60 (docs/04, "Slideshow", #225). |
| `faces.alike` | 80 | How alike, in per cent, faces nobody was found for must be for the Faces page to group them, a whole number from 50 to 99 ([Tagging](07-tagging.md#faces), #361). |
| `window` | 1440 × 900 | `{ x, y, width, height, maximised }` in physical pixels. |
| `whats_new.last_seen` | null | The last version whose notes were shown. |
| `theme` | `system` | `system` (follow the system's light or dark setting), `dark` or `light` (docs/09, "Colour tokens", issue 75). |
| `language` | null | The interface language as a BCP 47 tag (`fr`, `pt-BR`), or null to use the system's language when a translation of it exists, else English (docs/09, "Languages", issue 76). |
| `save_copies` | `{ folder: null, preset: null, mode: "original", edits: true, resize: false, long_edge: 2048, limit: false, max_mb: 20, format: "keep", quality: 90, lossless: true, srgb: false, names: "original", metadata: "keep", private: false, album: { typed: true, star: true, place: true, people: true, keywords: true, description: true }, sidecar: false, manifest: false, need_keywords: [], check: false }` | The choices of the photo menu's Save as… dialog, remembered when Save is pressed (docs/06, "Save copies", #238). `mode` is `original` or `changed`; `format` is `keep`, `jpeg`, `png`, `webp` or `tiff` (PNG and WebP since #279, TIFF since #309; every earlier value still loads); `metadata` is `keep`, `no_location` or `none`; `long_edge` 16 to 100,000, `max_mb` 1 to 10,000, `quality` 50 to 100. `album` is which of the album's info is written into a copy and `sidecar` whether a `.xmp` file goes beside each copy (#312, [Info that travels with the files](#info-that-travels-with-the-files)). Since #313 ([Export presets](06-editing-and-file-actions.md#export-presets)): `preset` is the name of the export preset these choices are, while none was changed after picking it, else null; `lossless` says a WebP copy is lossless (false makes it lossy at `quality`, which is now the quality of a JPEG and of a lossy WebP); `srgb` is Convert to sRGB; `names` is `original` (the photo's name) or `title` (made from the title); `private` is Remove private camera details; and `album.star` is the star's own box. A missing field takes its default, inside `album` too, so a value stored by 0.2.11 opens with WebP lossless, names as before and nothing new turned on. The one exception is `album.star`: where it is missing it follows `album.typed`, the box the star was part of. |
| `save_copies.presets` | `[]` | The owner's own export presets, `[{ name, options }]` in the order saved (docs/06, "Export presets", #313). `options` has the shape of `save_copies`, with `folder` and `preset` null. A name is 1 to 60 characters, unique ignoring case and not a built-in preset's; at most 100; the numbers in `options` are within the ranges of `save_copies`. Writing a list that breaks a rule is refused; reading drops a stored preset that cannot be used and keeps the rest. |
| `save_copies.folders` | `{}` | The folder last used with each export preset on this computer, `{ <preset name>: <folder> }` (#313). Written when Save is pressed with a preset picked; a renamed preset's entry moves with it and a deleted preset's is removed. At most 1,000 entries, every value text. Never part of a preset or of a preset file. |
| `edit.presets` | `[]` | The owner's own edit presets, `[{ name, colour, tone }]` in the order saved (docs/06, "Presets", #255). A name is 1 to 60 characters, unique ignoring case; at most 100. Writing a list that breaks a rule is refused; reading drops a stored preset that cannot be used and keeps the rest. |

The recent list keeps 12 entries, newest first by `opened_at`; an entry can be removed from the start screen. Opening a folder or saving its session moves it to the top, with an `opened_at` later than every other entry's even when the clock gives the same millisecond. `root` is matched exactly as given. Saving a session keeps fields of the stored one that the new one does not have. The page keeps nothing in `localStorage`; every preference goes through `app_settings_get` and `app_settings_set`.

## Test fixtures

`owlbum-fixtures` generates three albums. Everything is painted and encoded at test time, with integer arithmetic and pure-Rust encoders, so the same call gives the same bytes on Windows and Linux. No personal photos and no generated files are ever committed.

- **`trip`** (24 files): three days of a made-up trip. It covers landscape, portrait and square photos, a panorama, a burst of five near-duplicates one second apart, a blurred frame, an EXIF-rotated file (orientation 6), an exact duplicate in another folder, a low-resolution file, a PNG with no metadata, one file per supported still format (JPEG, PNG, WebP, GIF, TIFF, BMP, JPEG XL), a small DNG, a two-second video, a corrupt `.jpg` and a `.heic` file. Photos carry camera metadata (make, model, lens, date with offset, exposure, GPS on some). Two file names carry words for the fake tagger: `lake` and `harbour`. Every other photo is a different random arrangement of shapes, taken hours apart, so the burst and the exact duplicate are meant to be the only near-duplicate groups; a test checks that every other pair of pictures is more than 12 apart by a 9 × 8 dHash.
- **`large-N`**: N small JPEGs from a seed, spread evenly over 2016 to 2025 in `YYYY/MM` folders, with bursts of 3 to 5 shots, about 5% undated (in `undated/`), about 30% with GPS, and four cameras. Every file's bytes differ. The same album can be painted at camera sizes (`large_sized`, or `--megapixels 12-24` on the command line: each photo between 12 and 24 megapixels, same paths, dates and shapes) to time a scan against real decode and encode costs.
- **`extras`**: the further files single parts' tests ask for, kept out of `trip` so its counts stay simple: all eight EXIF orientations of one four-colour picture, an animated GIF, WebP and PNG (three frames each), a transparent PNG, a wide-gamut PNG with a Display P3 ICC profile, a 16-bit PNG, a PNG named `.jpg`, a HEIC signature named `.jpg`, random bytes named `.jpg`, a PNG header claiming 400,000,000 pixels, unsupported `.heic`, `.avif`, `.crw` and `.mts` files, a video stored landscape with a quarter-turn display matrix, every name the walker skips (dotfiles, `._` files, dot-folders and the named system folders, each holding a real photo), and a nested album root.

Each function returns a manifest: every file's path, what it is there to test, its real format id, its upright size, and the date and place its metadata gives. Tests read that instead of hard-coding paths. Some cases are made by the test that needs them rather than by the generator, because they depend on the system or are a few pixels: links and junctions, unreadable folders, files still being written, and tiny hand-made pictures (flat colours, ramps, quadrants). The video is Motion JPEG in MP4, which needs no patented codec to write; where the system cannot decode it, poster tests skip as [Media and scanning](03-media-and-scanning.md#tests) allows. The `lake` and `harbour` pictures are simple painted scenes; if a real model does not recognise them, the real-model tests in [Tagging](07-tagging.md) need other pictures.
