# Changelog

All notable changes to Owlbum are written down in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and Owlbum uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Versions below 1.0.0 are test builds: each one raises the last number, and
the window's title shows the version that is running.

## [Unreleased]

## [0.2.27] - 2026-12-15

### Added

- A slider on the Faces page sets how alike faces must be to go in one "The same person?" group. Slide it right when one group holds two people, left when one person is spread over several groups. Owlbum remembers where you left it (#361).

### Changed

- A face you pick on the Faces page is easy to see: a thick ring, a tint and a tick. Pick faces from as many groups as you like and name them together (#361).

### Fixed

- The photos no longer jump down and up while Owlbum picks up new or changed files. The progress of a rescan now shows at the right end of the row with Filters, instead of in a line that came and went (#360).

## [0.2.26] - 2026-12-14

### Added

- Rename a person on the Faces page: open the person and press "Rename…". The name changes on all their photos and faces at once. If the new name is already somebody in the album, the two become one person. Ctrl+Z takes it back (#359).

- An eye beside the title People in the details panel shows or hides the boxes of the faces (#359).

### Changed

- Objects get better names. When the model of Tags is on this computer, it looks at each box again and picks from about 400 names instead of 80, so a crocodile is a crocodile and not a sheep. Boxes that look like nothing in particular go, and one thing no longer has two names. Press Start tagging to have the objects in your photos found again (#359).

- In the details panel, only a person you are filtering by has an x beside the name, and it takes the person out of the filter. Before, the x took the name off the photo. The minus button after the names does that now (#359).

## [0.2.25] - 2026-12-14

### Added

- The Faces page starts with People: a stack for everybody you named. Open a stack to see all the photos of that person, with the face outlined (#358).

### Changed

- Each model's boxes have their own eye, beside the model's title in the details panel: one for Faces, another for Objects. It takes the place of the one in the photo's corner. B still shows or hides all the boxes (#358).

## [0.2.24] - 2026-12-14

### Added

- Owlbum suggests who a face is. Name somebody on a few photos, and the list under "Who is this?" starts with the likeliest person, with a percentage beside each name. It only suggests: you give the names. The model is new, so Faces asks for a 39 MB download once, and then looks at your photos again (#356, #338).

- More > Faces opens a page with every face in the album: the faces that look like somebody you named, ready to confirm one by one or together; faces that look like each other, to name in one go; and the rest. "Delete face data…" there removes it all again (#356, #338).

- Click a person in the details panel to see only the photos with that person. Click a second person for the photos with both. In the search box, "Ann and Bo" finds both too (#356).

### Changed

- Albums opened with this version can only be viewed, not changed, in 0.2.23 and older (#356).

## [0.2.23] - 2026-12-14

### Changed

- Boxes show from the start, around everything tagging found. Point at a box to see what it is. Its card has Correct, to keep the box when the photo is tagged again; an x for wrong, which also takes the photo out of a search for that object; and buttons to rename, move and look again. An eye in the bottom left corner shows or hides the boxes, and Owlbum remembers the choice (#354).

- A box you draw or rename is found when you search for that object (#354).

- The area Look closer looked at is no longer drawn among the boxes. It shows when you point at the name it gave (#354).

- Regenerate is a small button beside its label, and the (i) button is gone: point at a section's title to see which model made it (#354).

### Added

- Find the faces in your photos and name them. Turn on Faces in Settings > Photo tagging: each face gets a box, and its card asks "Who is this?". The name joins the photo's People, so you can search for that person. Owlbum does not guess who someone is, and faces and names stay on this computer (#354, #338).

- Named faces from other photo programs show where they are. When a photo or its .xmp file holds standard face regions with names, each face is outlined and People lists them under "Faces". Albums that already have the names get the boxes at the next scan, and names you removed stay removed (#330).

## [0.2.22] - 2026-12-14

### Added

- Look closer shows where it looked. When a part of the photo gave a name, such as a bird's, that part appears with a dotted line in Boxes, when you point at the name, and in the details. Photos already tagged need Regenerate first (#330).

- Draw, move, rename and remove object boxes in the preview and viewer. Corrections survive tagging again and can be reversed with album Undo (#330).

- Local program taggers can return object boxes with their labels. The boxes appear on the photo and contribute to object counts (#330).

- Show stored object boxes over the preview and viewer with Boxes or B. Object chips and the details list can highlight individual finds (#345).

- Objects is a separate photo-tagging job, with D-FINE small recommended. It finds and counts everyday objects without writing descriptions, and stores their scored boxes for the coming overlay. Compatible D-FINE models can also be added from Hugging Face or a local folder. The model's size and original-model Apache-2.0 licence are shown before downloading; album speed and accuracy are not yet measured (#342).

- Names stored in standard MWG face regions are read from photo metadata and sidecars. They join the photo's people without removing existing names; face boxes and recognition are separate work (#328).

- The Sort control says which way it runs, such as "Oldest first", and a press turns it round: newest first, lowest score first, Z to A. Photos without a date or a score stay last either way (#326).

- Generated results have an information button showing the model that made them. Labels and objects can be regenerated for one photo, and model jobs in Settings have Test on this photo. Successful tests save the result to that photo and its identical copies without starting the rest of the album (#335).

- The first album you open has one line saying that Owlbum can tag photos,
  with a button to Settings, Photo tagging. It downloads nothing, and it
  does not come back once you follow it or close it (#329).
- A model's licence is shown when you download it and when you choose it,
  even when it is on your computer already. Its name opens the licence's
  text in your browser, and a model that is not for commercial use says so
  (#329).
- Search by how many of an object a photo has: `object:dog>=2` shows the
  photos with two dogs or more. It works at once for photos that are
  already tagged (#330).

### Changed

- The "Has people" filter is now "Has named people". While no photo has a name, a note explains where names come from and that Owlbum does not recognise faces (#328).

- Add Model starts with suggested models, a checked Hugging Face link or a local folder, then asks for the output name and shows the inferred method. Downloads and local copies wait for confirmation; local programs have their own button.

- Settings grows with the window. Advanced tagging, Change model and tagger forms open in separate dialogs over Settings, keeping their place and keyboard focus.

- Photo tagging does the fast jobs, such as Tags, for the whole album
  first, and then the slow ones, such as Descriptions, so you can search by
  tags in minutes. The photo you select still gets every job at once. The
  tagging bar says which step it is at (#329).
- The species list for birds and insects no longer holds up the other jobs
  while it is read for the first time. It is read after them, the tagging
  bar counts the names, and Regenerate, Pause and new photos do not wait
  for it (#329).
- Settings, Photo tagging now asks what you would like to know about your
  photos: Tags, Descriptions, or Birds and animals. Each has a recommended
  model with its size, licence and an estimate of the time for the open
  album, and one button downloads the model and starts tagging. Set up
  recommended does Tags and Descriptions together, and Change model shows
  only the models that can do that job. Your taggers are listed as your
  jobs with nothing changed, and the form with the method, word list and
  threshold is under Advanced (#329).
- Photo tagging now remembers where in the photo each object is, not only
  how many there are. Nothing shows these places yet. Photos tagged before
  have none until they are tagged again. An older Owlbum opens an album
  used by this version view-only (#330).

### Fixed

- A model download started right after another one ended could be refused
  with "Another model is downloading" (#329).
- On Linux, when the `.deb` update could not ask for the administrator
  password, or the password prompt was closed, Owlbum started the old
  version again without a word. It now says that the update did not
  install, why, and how to install it by hand (#324).
- With the Linux AppImage, choosing Later after downloading an update and
  then closing Owlbum lost the update without a word, and the old version
  started again. Owlbum now installs it as it closes, so the next start is
  the new version. On Windows and with the `.deb`, the message now says
  that the update has to be downloaded again (#324).
- An AppImage update that is interrupted, as when the computer shuts down,
  can no longer leave a broken program file (#324).

## [0.2.21] - 2026-12-10

### Fixed

- On Windows, copying a photo could fail with "Couldn't copy the photo:
  ... Thread does not have a clipboard open. (os error 1418)", and copying
  big photos one after another failed when another program, such as
  clipboard history, was still reading the last one. Owlbum now owns the
  clipboard while it writes, prepares the picture before opening it, waits
  for it to be free and tries again (#322).

## [0.2.20] - 2026-12-09

### Changed

- Thumbnails in the grid and the timeline are no longer cropped to
  squares. Each row is one height and each photo is as wide as its own
  shape, so portrait, landscape and panorama photos are shown whole; the
  rows fill the width, and the last row is left at its size. The
  thumbnail size slider now sets the height of the rows. A very tall
  strip or a very wide panorama is fitted inside a tile of at most 1:3
  or 4:1. In the bottom strip the tiles stay one size, with each picture
  fitted whole inside (#319).
- Up and Down in the grid and the timeline now move to the photo in the
  row above or below, the one nearest in position; a run of presses keeps
  its column. Page Up and Page Down move by a screen. Nudging the photo
  score moved to Ctrl+Up and Ctrl+Down on the review screen; in the
  viewer plain Up and Down still nudge it, and Ctrl+Up and Ctrl+Down work
  there too (#319).

## [0.2.19] - 2026-12-06

### Fixed

- On a large album the reading bar could sit at its full count ("Making
  thumbnails 20,000 / 20,000") for a long time with nothing moving, and
  the log said nothing meanwhile: the photos were read, but saving them
  had fallen far behind. Reading now waits for saving, so the count
  moves at the speed photos are saved and the 30-second log lines keep
  coming until the end (#317).

## [0.2.18] - 2026-12-06

### Fixed

- With debug lines on (`--log` or `OWLBUM_LOG=debug`), the photo reading
  library's own debug lines went into the log too: thousands of them,
  quoting bytes read from the photos. Debug lines now come only from
  Owlbum itself.
- `owlbum --help` pointed to a Help menu that does not exist. It now
  says the log is in the logs folder of the data folder (More menu >
  Open the data folder).

## [0.2.17] - 2026-12-06

### Added

- `owlbum --log` writes a detailed log: what each step of a scan is
  doing and how fast, files that are slow to read, and each command the
  window calls. The lines also go to the terminal it was started from.
  `owlbum --help` lists the options.

### Changed

- The bar under the top bar now says which step of reading a folder is
  running, with a count that moves in each: "Scanning the folder…
  12,400 found", "Checking for moved photos", "Reading photo details",
  "Making thumbnails", then "Reading info in the files". A first scan of
  a very large folder used to show "Reading photos 0 / 295813" for a
  long time while it read every photo's details.

## [0.2.16] - 2026-12-05

### Fixed

- Save copies opened with the choices remembered by an older version,
  still named after the built-in Website gallery preset. A version that
  saved with it before 0.2.13 kept the keywords and had no list of the
  copies and no check, though the name said Website gallery. The dialog
  now opens on the preset's choices as they are now, in the folder last
  used.
- Toasts had a coloured stripe down their left side. They now have an
  even border in the same colour.

## [0.2.15] - 2026-12-05

### Added

- A Local program tagger can be told the photo's title: `{title}` in its
  arguments or request body becomes the typed title, and Owlbum's own
  request body now carries a `title`. Telling a describing model "a bald
  eagle" can stop it guessing. It is not turned on for you, and it has
  not been tried against a real model yet: a model told the answer can
  repeat it without looking (#316).

## [0.2.14] - 2026-12-05

### Added

- Save as can write a list of the copies, export-manifest.json, once
  they are all saved, so a program that reads the folder knows the
  copies are complete. Tick "Write a list of the copies when they are
  all saved"; the Website gallery preset has it ticked (issue 314).
- A copy now carries the city, state or province and country of its
  position, looked up on your computer, unless a field of yours or the
  original file already gives them. They go with Place (issue 314).
- A date you typed for a photo is written into its copy even when the
  original file has no camera data to hold it (issue 314).
- Check before saving, a new part of Save as for changed copies. Type
  the keywords each photo needs one of, or tick "Check for photos with
  no date or smaller than the size", and Save first lists the photos to
  fix under Before you save. Back returns to the choices and Save anyway
  saves them all. The Website gallery preset checks dates and sizes
  (issue 315).

## [0.2.13] - 2026-12-05

### Changed

- The Website gallery preset leaves out the keywords and species photo
  tagging made, because many of them were wrong and a published file is
  public. Your own keyword fields, such as categories, are still
  written. A preset you saved from the old one keeps its choice
  (issue 314).
- Save as writes each copy as a file ending in .part and gives it its
  name once it is whole, so a program watching the folder never reads a
  half-written copy (issue 314).

### Fixed

- A changed copy no longer carries a rating, keywords, people, a
  description or a title that was already in the original file when
  that part of Info from the album is unticked. Before, unticking a
  part only stopped the album's own value from being written
  (issue 314).

## [0.2.12] - 2026-12-05

### Added

- Presets in Save as. A preset is a named set of every choice in the
  dialog except the folder. Choose one in the new Preset list at the top
  and the dialog is filled in. Save as preset… keeps up to 100 of your
  own, and the menu beside it renames or deletes one. Owlbum remembers
  the folder you last used with each preset (issue 313).
- Website gallery, a preset that comes with Owlbum, makes copies ready
  for a website: lossy WebP at quality 85, at most 2,560 pixels on the
  longest side and under 3 MB, in sRGB, named from the title, with the
  camera's data and the place, and without serial numbers, people or the
  star. Photos for a website, a new part of the manual, walks through it
  (issue 313).
- Write to a file… and Read from a file…, in the preset menu, save a
  preset as a small file to share and add the preset in such a file to
  your list (issue 313).
- Save as can write lossy WebP. With WebP chosen, untick Lossless for
  much smaller files at the Quality number. Lossless is ticked to start
  with, so WebP copies are as before until you change it (issue 313).
- Convert to sRGB, in Save as, changes a copy's colours to sRGB, which
  is what web browsers expect (issue 313).
- File names, in Save as, can name each copy from the photo's title, in
  lower case with hyphens, such as great-blue-heron-at-dusk.webp. A name
  already in the folder gets -2 (issue 313).
- Remove private camera details, in Save as, leaves out the camera and
  lens serial numbers, the owner's name and the maker's notes, and keeps
  the rest of the camera's data (issue 313).
- The star has its own check box in Save as, Star, as a rating of 5, so
  it can be left out while the title and notes go along (issue 313).

### Changed

- JPEG quality, in Save as, is now named Quality, since it also sets
  the quality of a lossy WebP, and the format WebP (lossless) is now
  named WebP (issue 313).
- Title, notes, star and your fields, in Save as, became two boxes:
  Title, notes and your fields, and Star, as a rating of 5 (issue 313).

## [0.2.11] - 2026-12-05

### Added

- Save as can write what the album knows about a photo into each copy:
  title, notes, star, your own fields, place, people, the keywords and
  species from photo tagging, and the description. It is written as XMP,
  which other photo programs read. The new Info from the album section
  of the dialog has a check box for each (issue 312).
- Also write a .xmp file beside each copy, in the same section, puts the
  info in a small file named after the copy, such as IMG_1234.jpg.xmp.
  That is how an exact copy, a RAW file or a video takes its info along
  (issue 312).
- Keep a .xmp file beside each photo, in Settings > Photo info, keeps
  such a file next to every photo of the album that has info and writes
  it again a few seconds after the info changes. A file that is already
  there keeps what other programs wrote in it (issue 312).
- Owlbum reads titles, descriptions, people, places, ratings and
  keywords that other programs wrote into JPEG, PNG and WebP pictures
  or into .xmp files beside the photos. A value fills an empty box the
  first time, and replaces Owlbum's when another program changes the
  file later. Keywords need a field of your own written as Keywords
  (issue 312).
- Written as, on each field of your own in Settings > Photo info,
  chooses where its value goes in a copy or a .xmp file: a standard
  place such as Title, Keywords, Creator, Copyright or City, or
  Owlbum's own (issue 312).

### Changed

- Remove location only, in Save as, now takes just the place out of a
  photo's XMP data and keeps the rest. Before, it left out all of the
  XMP data when any of it named a place (issue 312).
- Moving a photo to the Recycle Bin moves its .xmp file with it
  (issue 312).

## [0.2.10] - 2026-12-05

### Added

- Title: a one-line title for each photo, above Notes in the details
  panel. Search finds it, and `title:heron` in the search box shows the
  photos whose title has that word (issue 311).
- Your own photo info fields. Settings > Photo info lists the boxes you
  can fill in for each photo of the open album: turn Title, Notes or
  Place name off, or add fields of your own that hold a line of text,
  longer text, one choice from a list or several. A field's name is a
  query word too, such as `category:birds` (issue 311).
- `has:title` and `no:title` in the search box show the photos that
  have a title and the ones that still need one (issue 311).

## [0.2.9] - 2026-12-05

### Added

- A Birds template in Settings > Photo tagging names the bird, insect,
  plant or other wildlife in a photo with EVA02 trained on iNaturalist
  (10,000 species), the most accurate model Owlbum can run for this. Its
  model is made once on your computer with a script that comes with
  Owlbum; the manual shows how (issue 310).
- Add from this computer… adds an image classifier from a folder on your
  computer, such as the Birds model (issue 310).
- Look closer, an option of Classify taggers, also looks at parts of each
  photo, so a small bird or insect is seen larger. It is about 20 times
  slower (issue 310).

### Changed

- A classifier that names species by their scientific names now shows
  the common name of birds and insects, such as "great blue heron".
- Models from Hugging Face can be up to 2 GB (was 600 MB), and may keep
  their weights in a separate file beside the ONNX file (issue 310).

## [0.2.8] - 2026-12-03

### Added

- Save as… can write 16-bit TIFF copies: choose TIFF (16-bit) under
  Format. RAW photos are developed from the sensor data, so the copy has
  the camera's full range of tones; colours can differ from the preview.
  Edits are drawn in 16 bits, and the metadata and colour profile are
  kept (issue 309).

## [0.2.7] - 2026-12-01

### Changed

- Photos tagged before Owlbum 0.2.6 now count as not tagged yet, so the
  tagging bar offers Start tagging for them and they are tagged again
  with each tagger's current options. Their old tags stay shown until
  then. Before, changing a tagger's options never re-tagged them
  (issue 305).

## [0.2.6] - 2026-11-30

### Added

- A photo tagger's model, word list, own words, threshold and most
  labels can be changed in Settings > Photo tagging: the tagger's menu
  has Edit…, which opens its fields as Add tagger… shows them. The
  tagger keeps its place and its results (issue 294).
- A Match words tagger can use any word list with any CLIP model: the
  species list with CLIP base or large, and the keyword list or your own
  words with a species model such as BioCLIP. The first time a model
  uses a long list, it reads the whole list once and keeps the result;
  the tagging bar shows the model loading meanwhile (issue 290).
- A species model such as BioCLIP can serve search by meaning when its
  tagger is picked for it. It finds the photos it tags from this version
  on (issue 290).

### Changed

- When a photo tagger's options change (its word list, own words,
  threshold, most labels or local program), the photos it already tagged
  are tagged again with the new options: the tagging bar counts them as
  not tagged yet, and Start tagging tags them. Their old tags stay until
  then. Renaming, pausing or moving a tagger tags nothing again. Photos
  tagged before this version are not tagged again by such a change.
  Albums are upgraded (schema version 6), so earlier versions of Owlbum
  open them view-only (issue 289).

### Fixed

- The tagging bar offers to download ONNX Runtime when it is missing
  and the tagger list holds Local programs as well as model taggers. The
  Local programs keep tagging meanwhile; before, the model taggers only
  showed as not working (issue 298).
- A Local program tagger that passes its time limit is now stopped with
  every program it started. A wrapper such as a `.cmd` file, a shell
  script or `python script.py` used to leave the program it ran still
  working in the background; now whatever a command leaves running is
  stopped when its photo is done (issue 297).

## [0.2.5] - 2026-11-30

### Changed

- Photo tagging no longer starts by itself when a folder opens. When
  photos are not tagged yet, the tagging bar says how many and offers
  Start tagging; pressing it shows the progress bar and tags the folder
  until it is closed, new photos included. Nothing is tagged before,
  not even the photos on screen; Regenerate and Test on this photo still
  work. The bar's x hides it for that folder until Owlbum starts again,
  and pauses tagging if it was running (issue 299).

### Fixed

- "Rescanning the folder…" no longer stays up after a small folder's
  scan has ended. When the scan finished before the folder was open, the
  bar was kept while thumbnails were still being made, and nothing took
  it down again; it also could come back from the folder open before
  (issue 299).

## [0.2.4] - 2026-11-30

### Added

- Photo tagging has a Local program method: a tagger can send each photo
  to a program of your own on this computer, run with its arguments (the
  photo's file as `{path}`, or a JPEG of it as `{image}`), or to an
  address on this computer such as a vision model in Ollama
  (`http://localhost:11434/api/generate`). It answers JSON with text and
  labels, which show and search like any tagger's. Only `localhost`,
  `127.0.0.1` and `[::1]` are allowed, so photos never leave the
  computer. Settings has a time limit and Test on this photo, which shows
  the answer or the error. The manual shows the answer format and an
  Ollama example (issue 286).
- Save as… can turn the copies into PNG or lossless WebP as well as
  JPEG. Choosing a format saves changed copies (issue 279).
- EXIF values can be changed in the details panel's EXIF section. Point
  at a row such as Artist, Copyright, Model, the lens or the exposure and
  click the pencil; Enter saves and Esc puts the value back. The new value
  is kept in the album and marked "changed", with "Use the file's value"
  to go back. The photo file only changes when it is saved: when its edit
  is saved into the file, or in Save as copies that keep their metadata.
  Rows that cannot be changed say why. DateTimeOriginal is the date taken,
  the same as the Taken row (issue 280).
- Owlbum's app data folder has a `README.md` that says what each file and
  folder in it is, and whether it is safe to delete. Owlbum writes it
  again at the next start if it is missing.
- Settings > Photo tagging shows the list of taggers. Each row has the
  tagger's name, method and model, the model's size and speed, Download
  and its progress, a Pause switch, and a menu with Rename, Move up,
  Move down and Remove. **Add tagger…** starts from a template
  (Description, Objects, Keywords, Species, Your own words or Blank),
  then sets the name, method, model (built in, or found on Hugging
  Face) and options: the word list, your own words, a threshold and the
  most labels to keep. A choice sets which tagger search by meaning
  uses, and "Models on this computer" lists the downloaded models with
  the taggers that use them (issue 284).
- Search one tagger by its name: `species:heron` shows the photos where
  the Species tagger named a heron, and `description:dog` those whose
  description has the word "dog". Put a name with a space in quotes:
  `"bird id":owl`. The chip reads "Species: heron". `tag:` and `object:`
  still match what any tagger found (issue 285).

### Changed

- The details panel's "What's in it" section is replaced by one section
  for each tagger that found something, named after the tagger, with its
  description, Regenerate, keywords and objects. These sections can be
  dragged into place like the others; a new one starts at the bottom.
  Results from a tagger this computer does not have show under the name
  they were saved with. The photo's colour keyword is now a chip in the
  Photo section (issue 285).
- Right-click > Filter lists each tagger's keywords and objects under the
  tagger's name, instead of one Keyword and one Object submenu
  (issue 285).
- Albums move to database version 5, which adds an index for searching
  one tagger. An older Owlbum opens such an album view-only (issue 285).
- A typed date taken is now written into the file as DateTimeOriginal
  when the photo's edit is saved into the file, and into Save as copies
  that keep their metadata (issue 280).
- The Save as… dialog is wider and split into sections: Where, What to
  save, Size, Format and quality, and Metadata. What does not apply to
  original files is greyed out with the reason, JPEG quality shows only
  when a copy can be a JPEG, and a line by the buttons says what will be
  written. A click beside the dialog no longer drops changed choices
  (issue 279).
- Photo tagging is now a list of taggers kept on this computer: each one
  has a name, a method (Describe, Match words or Classify), a model and
  its options, and runs in turn on every photo. Your model choices from
  earlier versions become the taggers "Description", "Keywords" and
  "Species", and photos already tagged keep their results, with nothing
  tagged again.
- Albums are upgraded to version 4 of their database when opened. Each
  tagging result now records which tagger made it and the tagger's name.
- Leaving edit mode with Esc or Cancel after changing the photo now asks
  "Discard your changes to this photo?" first, with **Keep editing** and
  **Discard**. With no changes it still leaves at once.
- The thumbnails' button at the preview's top left stays while editing.
  Pressing it leaves edit mode (asking first if there are changes) and
  shows the thumbnails.
- The edit panel is in named sections, Presets, Crop and turn, Light,
  Levels and curve and Colour. Click a section's header to fold it away;
  Owlbum remembers which sections are open. The buttons from Auto to Done
  stay at the end.
- Each slider in the edit panel has its own line, and the names, sliders
  and values line up in columns.
- The preset pictures are as large as the thumbnails in the grid and wrap
  onto more rows instead of scrolling sideways. **Save as preset…** has
  its own line under them.
- Levels and curve is one chart: the curve is drawn over a clearer
  histogram, and the Levels handles sit right under it on the same scale.
  The chart is as wide as the panel.
- The date a photo was taken is changed in place: point at the **Taken**
  row in the Photo section and click the pencil beside the copy button,
  then type a date or pick one with the calendar button. **Enter** or
  clicking away saves it, **Esc** puts it back. **Use the camera's date**
  stays under the row while a typed date exists.
- The filter bar starts with the **Filters** button, then the photo count
  (or "Showing X of Y"), then **Clear filters** and the filter chips.

### Removed

- The separate **Date and time** section of the details panel. A saved
  section order that held it still works.

## [0.2.3] - 2026-11-30

### Added

- Edit mode has a **Show original** toggle beside Before. While it is on,
  the preview shows the original and the edited photo together: side by
  side in a wide preview, one above the other in a tall one. It stays on
  until you turn it off or finish editing.
- In the details panel, each value (the Photo, Camera and Place rows,
  every EXIF value and the "What's in it" description) has a small copy
  button that shows when you point at the row. It copies that one value,
  since the panel's text cannot be selected.
- The photo score card in the details panel shows a gold star left of
  the score when the photo is starred.
- **More > Open recent** lists the last ten folders you opened. A folder
  that is not there now is greyed out.
- The About box says who made Owlbum: "Created by Steven Smethurst
  @funvill", with @funvill opening the author's blog in your browser.
- You can put the details panel's sections in your own order: drag a
  section by its header, or right-click the header for **Move up**,
  **Move down** and **Reset order** (Alt+Up and Alt+Down also move a
  focused header). The order is kept in your settings.
- Owlbum's website has a user manual, a search help page that lists
  every search word with examples, and a changelog page. **More >
  Manual** opens the manual in your browser, and a **More…** link at the
  end of the search examples under the search box opens the search help
  page.

### Changed

- In edit mode the edit controls take the thumbnail panel's place, so the
  photo keeps the whole preview. With the thumbnails at the left the
  controls are a column that scrolls down; with them along the bottom the
  groups sit side by side in a taller strip that scrolls across. Hidden
  thumbnails show for editing and hide again after. Done or Cancel brings
  the thumbnails back.
- Settings is wider and groups its settings in tabs down the left:
  General, Editing, Appearance, Maps, Photo tagging and Updates. It
  opens at the tab you used last, and the tagging notes' Settings link
  opens it at Photo tagging. The arrow keys move between the tabs.
- On a tile, the star now sits in the bottom-right corner, left of the
  photo score. Video and GIF badges stay in the bottom-left corner.
- In the details panel's Place section, the **Country** row is now
  called **Location**, and shows the city, state or province and country,
  such as "Vancouver, British Columbia, Canada". The city is the nearest
  one of 15,000 people or more within 25 km; parts that are not known are
  left out. It is all worked out on your computer from data bundled with
  Owlbum, which makes the installer about 1.6 MB larger.
- The top bar's **Open folder** button is now **Open**, and the **Close
  folder** button is gone from the top bar. Close folder is still in the
  More menu and on Ctrl+W.
- The search box fills the width of the top bar.
- The About box's buttons are in two rows, so none sticks out of the
  box, and OK sits alone on the second.

### Removed

- The **Copy** button in the details panel's Photo section, which copied
  all of the panel's details at once. Each value has its own copy button
  instead.
- The About box no longer has the "Everything stays on this computer"
  paragraph.

### Fixed

- A search where no photo matches the words, but some match by meaning,
  no longer shows an empty band above them. The grid starts with "No
  photos match the words. Also matching by meaning:" and the photos.

## [0.2.2] - 2026-11-29

### Added

- The photo menu has a **Filter** item with a submenu of ways to show
  only photos like the one you right-clicked: the same day or month, the
  same folder, with a location, the same kind or file format, the same
  shape, starred or not, and, in their own submenus, each person,
  keyword and object on it. A choice adds to the filter you already
  have, and its chip takes it off again.
- Edit mode has new sliders. **Light**: Exposure, Contrast, Highlights,
  Shadows, Whites, Blacks and Brightness. **Colour**: Warmth, Tint and
  Saturation, and a **Colour / B&W / Sepia** choice. Tiles, the preview,
  the viewer, the map and saved files all show them the same way. Edits
  made before keep their look and are not drawn again.
- Edit mode has a **Levels and curve** section below the Light sliders,
  folded until you open it. **Levels** shows the photo's histogram with
  black point, midtones and white point handles. **Curve** is a tone
  curve: click the line to add a point, drag it, and double-click or
  press Delete to remove it. Both work from the keyboard and each has
  its own Reset.
- Edit presets. Edit mode has a **Presets** row at the top: Warm, Cool,
  Punchy, Soft, Vivid, Matte, B&W, B&W high contrast and Sepia, each
  shown on a small copy of the photo, then your own. A click sets the
  light and colour; the crop and turn stay. **Save as preset…** keeps
  the current light and colour under a name, for every album on this
  computer, and your presets can be renamed and deleted. The photo menu
  has **Apply preset**, which gives the selected photos a preset in one
  step that Ctrl+Z takes back.

### Changed

- Esc on the review screen first sends a zoomed-in or zoomed-out preview
  back to fit, as it already did in the full-screen viewer; the next Esc
  selects only the current photo, as before.
- An album edited with this build and opened in 0.2.1 shows its edits
  without exposure, highlights, shadows, whites, blacks, tint or
  black-and-white, and saving there writes them that way.
- Edit mode's **Auto** is better. It stretches the photo's darkest and
  lightest tones towards black and white (Whites and Blacks), brightens
  an underexposed photo (Exposure), lifts or tames the middle tones
  (the levels gamma), and balances the colour from the middle tones
  (Warmth and Tint), so a grey stays grey. A flat or foggy photo is
  stretched only gently. Auto sets these sliders and leaves
  black-and-white, sepia and the crop as they were.

## [0.2.1] - 2026-11-28

### Added

- Save as… in the photo menu now saves copies of the selected photos
  into a folder you choose: the original files unchanged, or changed
  copies that can be made smaller (longest side in pixels), kept under a
  file size such as 20 MB, turned into JPEG, drawn with your edits, and
  saved without their location or without any metadata (EXIF, XMP,
  IPTC). Files are never overwritten, a bar shows the progress with
  Cancel, and the toast at the end offers Show in folder. Your choices
  are remembered.
- Settings > Photo tagging has a third part, Species: search Hugging Face
  for an image-classification model (for example a bird species
  classifier), see which results Owlbum can run and why the others
  cannot, then add and download one. Its species names become keywords
  that search and the keyword filter find, and show as a Species row in
  "What's in it". Each added model is pinned to the version you chose
  and checked before it runs.
- The Species part can also use a CLIP model such as BioCLIP (search for
  "bioclip"), which names birds and insects from a list of about 31,000
  species built into Owlbum: every bird species, and every insect species
  that has a common name. Its first start reads the whole list once and
  can take half an hour or more; closing the album stops it and the next
  start goes on from there. Photos with no bird or insect get no species.
- Linux packages: a .deb for Ubuntu and Debian and an AppImage for most
  other distributions, both with ONNX Runtime for photo tagging, built by
  the release workflow beside the Windows installer.
- On Linux, videos get poster frames, the frame strip and Save frame,
  read with the system's GStreamer. Without GStreamer's plug-ins the
  album's notices say "Video previews need GStreamer, which was not
  found." and videos keep their placeholder tiles.
- On Linux, videos play inside Owlbum (up to 256 MB each; a larger one
  offers Show in folder).
- On Linux, Ctrl+C with several photos selected now copies the files, so
  they paste into GNOME Files, Nemo, Dolphin and other programs that take
  files; before, only their paths were copied.
- On Linux, the packages offer Owlbum in the file manager's "Open with"
  list for pictures, camera RAW files and videos.
- On Linux, updates check before closing: an AppImage in a folder Owlbum
  cannot write to, or a .deb on a system without pkexec, says "Cannot
  install" instead; a .deb first says that the system will ask for an
  administrator password, with Continue and Cancel.
- On Linux, About names the package kind after the version: deb or
  AppImage.
- The delete question has a "Don't ask me again" box; once ticked, Delete
  moves photos to the Recycle Bin or Trash straight away. Settings >
  General > "Ask before moving photos to the Recycle Bin" turns the
  question back on.
- A photo whose picture is mostly one colour gets that colour as a
  keyword ("blue", "green", "black"…), with no tagging model needed. It
  shows among the photo's keywords, search finds it, and clicking it
  filters the grid. Albums already scanned get theirs at the next scan.
- Thumbnails of photos with a place (GPS or a set place) show a small pin.

### Changed

- On Linux, the shortcut overlay says that dragging photos out to other
  programs works on Windows only for now.
- The first-start notice about update checks has "Turn on" and "Turn off"
  buttons instead of a close ×.
- Starred thumbnails show a gold star instead of a brown one.
- The photo score looks at more: how sharp the sharpest part of the
  photo is (a bird sharp on a soft background no longer counts as
  blurry), contrast, grain in smooth areas and how vivid the colours
  are. Size is now a smooth scale against the album's own range of
  sizes, so photos from one camera no longer all get the same points and
  a small crop scores below zero. The best shot of a burst gets 5 points.
  The score card explains each line. The next scan reads every photo
  again to measure the new lines; until then the card says so.

### Removed

- The old one-photo "Save as" command that no menu used any more (Save
  as… saves copies).

### Fixed

- On Linux under Wayland, the window no longer grows a little every time
  Owlbum starts.
- On Linux, the offer to download ONNX Runtime for tagging now fetches the
  Linux library instead of the Windows one.
- "Save all (1)" no longer stays after Save all when an edited photo's
  format can only be saved as a copy (such as RAW): Save all counts only
  the photos it can write, and its message names the ones to save with
  Save as….

## [0.2.0] - 2026-11-28

The first public release, a beta for Windows 10 and 11. The installer is not code-signed yet, so Windows SmartScreen asks once: choose More info, then Run anyway. Updates after this one install from inside Owlbum and are checked against the project's signature.

### Added

- F11 now steps through three states: the window full screen, then a
  slideshow, then the window back as it was. Esc leaves full screen or
  the slideshow at once.
- A slideshow of the photos as shown (filters, sort and stacks as in the
  grid), one at a time with edits applied and a small caption that fades.
  Space pauses, Left and Right step. A video shows its poster. Settings >
  View sets how long each photo shows (5 seconds to start with).

- You can zoom out below fit, down to a quarter of the fitted size, with
  the mouse wheel or the viewer's minus key; the photo stays centred and
  the mini map is hidden. Double-click or Esc goes back to fit.
- The tagging bar shows how long is left after the count, for example
  "Tagging 12 of 220 (estimate: 15 min)".
- A playing video shows a strip of frames along its bottom, in the
  preview and the full-screen viewer. Click a frame to jump there.
  "Save frame as photo" saves the frame on screen as a new JPEG next to
  the video, named after it and the time (such as
  `clip_00-01-23.jpg`); it never replaces a file, and the new photo
  appears in the album.
- When ONNX Runtime, the library that runs the tagging models, is
  missing, the tagging bar offers to download it (about 6.4 MB from
  Microsoft's NuGet package, the same version the installer bundles)
  instead of only saying the runtime would not start. Nothing is
  downloaded until you choose Download; the library is checked before
  it is used.

### Changed

- The update notice has "Turn off" and a close button instead of OK.
  Closing it keeps the daily check on, and the notice does not come back.
- The top bar's buttons line up with the top of the search box.
- The scan message says "Scanning the folder…" for a new album and
  "Rescanning the folder…" when an album is checked again, instead of
  "Looking for photos…".
- The thumbnails button is now at the preview's top left and has three
  modes: each click moves the thumbnails from the left, to the bottom,
  to hidden, and back to the left. Its icon shows the mode now. T still
  hides and shows them.
- The Filters button has moved from the top bar into the filter row, in
  this order: "Showing X of Y", Filters, Clear filters, then the chips.
  "Clear filter" is now "Clear filters".
- While editing, the "Original" caption of Before is at the top centre.

## [0.1.7] - 2026-11-28

### Added

- The Windows installer offers "Open pictures with Owlbum" as a
  checkbox on its first page, unticked unless you tick it. Uninstalling
  Owlbum removes its "Open with" entries for pictures.
- While an update downloads, Owlbum's taskbar button shows the progress.
- If an update could not be installed, Owlbum says "Install failed"
  with the reason when it starts again, instead of only writing it to
  the log.
- HEIC, HEIF and AVIF photos show like any other photo on Windows when
  the free Microsoft Store extensions are installed (HEIF Image
  Extensions, plus HEVC Video Extensions from Device Manufacturer for
  HEIC or AV1 Video Extension for AVIF). Owlbum checks for them when it
  starts; without them the Files not shown list says which extensions
  to install.
- CMYK JPEG pictures (from print work) are converted through their
  CMYK colour profile, so their colours are right instead of
  approximate. CMYK JPEG XL pictures open instead of failing.
- About lists the ONNX Runtime version once photo tagging has loaded
  it, and the log names the version at the first model load.
- A light theme. Settings > View > Theme chooses Same as Windows (the
  default, which follows Windows' light or dark setting), Dark or
  Light; the window's title bar and background follow too.
- Owlbum can now be translated: Settings > View > Language chooses the
  language (Same as Windows by default), and numbers, dates and month
  names follow it. Only English exists so far; docs/translating.md says
  how a translator adds a language.

### Changed

- Checking for updates when the update server has a problem now says
  the check failed, instead of saying Owlbum is up to date.
- Moving photos to the Recycle Bin or Trash now asks in Owlbum's own
  dialog, where Cancel is the default button: Enter and Esc both keep
  the photos.
- In a window narrower than 1100 px the thumbnail-size slider drops
  from the grid icon instead of taking room in the top bar.
- The window's web view keeps its own data inside Owlbum's data folder
  (the `webview` folder) rather than in a separate folder.

### Fixed

- An album that holds Owlbum's own data folder (when the data folder
  is moved inside an album for testing) no longer shows its own
  thumbnails as photos, or keeps looking for photos while it makes
  them.
- With the thumbnails along the bottom, the strip is a filmstrip again:
  one row of tiles (two when the strip is tall enough at the tile
  size) that scrolls sideways, and it never grows past two rows or half
  the window, so the preview keeps most of the room. A double-click on
  its splitter sets it to one row. Timeline dates show as small
  separators between the groups.
- The map keeps its photo markers when the thumbnails move between the
  left and the bottom (they used to vanish until the next search).
- The update notice and the About box no longer send you to the Help menu, which is gone; the setting is in Settings.
- Edit (the E key, the photo menu and the preview's Edit) is turned off
  for a photo while it is being saved, with "This photo is being saved".
- The Low quality filter and `is:lowquality` found nothing: blurry,
  dark, bright and small photos are now flagged as described.

### Removed

- The unused country search left over from the details panel.

## [0.1.6] - 2026-11-27

### Added

- In a view-only album, a key that would change something (star, hide,
  score, edit, delete, undo) now says "This album is view-only." instead
  of doing nothing silently. It says so at most once every 4 seconds.
- The About box says that Owlbum includes software from other projects,
  each under its own licence, and points to Third-party notices.
- A More menu (the ⋯ button beside the Settings gear) holds what the menu
  bar did: Open folder, Close folder, Rescan, Tidy, the panel choices, Full
  screen, Open the data folder, Keyboard shortcuts, What's new, Check for
  updates, Give feedback, About and Quit. Every key still works.
- An active search shows as a chip, "Photos with 'lake'", beside the
  filter chips. Its × clears the search and keeps the filters.
- Pointing at the tagging bar says what it is doing, which models it uses,
  how far it has got and about how long is left, or why it is paused or
  stopped. Screen readers read the same words.
- Dragging a side panel or the bottom strip well past its smallest size
  hides it. A hidden panel has a small button at the edge of the photo
  where it was, to bring it back at its old size.
- The map has a Full screen button: the map fills the window, and Esc or
  the button again puts it back. The place picker's map has one too.
- The date and time in the details panel has a calendar button that opens
  a date and time picker; typing still works.
- Save all is in the top bar whenever any photo has an edit, whichever
  "When I edit a photo" choice is set. It asks first, because it
  overwrites the photo files, with a "Don't ask again, always overwrite"
  box; Settings can turn the question back on.

### Changed

- The Filters button sits beside the search box, and Stack similar is now
  in the Filters panel. The photo count, "Showing X of Y" and Clear filter
  sit just below the search box. The Owlbum name by the search box is gone.
- There is no menu bar and no Tidy button any more: both moved into the
  More menu. Check automatically for updates is in Settings.
- The details panel's Place section has only the Place name box; the
  Coordinates and Country are shown as labels, and Pick on map sets the
  place. The country search and the Latitude and Longitude boxes are gone.
- Description and Notes are one box, Notes. A description you typed
  before is kept: opening the album moves it into the notes once, above
  what the notes held. The description the tagging model writes is apart
  and stays.
- Keywords and objects share one row of chips in What's in it.
- Long EXIF names are cut short with "…" (the full name shows on
  pointing) and never run over their values.

### Fixed

- Pressing T or I now shows or hides the thumbnails or the details panel
  once; before, the menu bar answered the key too and undid it.
- Resizing the thumbnails no longer makes them shake: the grid keeps room
  for its scrollbar, so a width settles.
- Quitting no longer leaves Owlbum running in the background when
  closing the album gets stuck: it exits after 5 seconds, and the log
  says so.
- The window is the theme's dark colour while it loads, with no white
  flash before the page draws.
- The same message is no longer shown twice at once: a repeat replaces
  the one on screen and starts its time again.
- T and I hide and show the thumbnails and the details panel again; one
  press used to act twice and change nothing.
- Clear filter after a search or filter that matched nothing brings the
  thumbnails back at once; before, the grid stayed empty until the window
  was resized.

## [0.1.5] - 2026-11-27

### Added

- Owlbum can be the program that opens your pictures: Settings > Open
  pictures with Owlbum offers it for every kind of picture it shows, then
  opens Windows' Default apps, where you choose Owlbum. Turning it off
  removes it again. No administrator rights are needed.
- Opening a picture with Owlbum (double-click in File Explorer, or a
  picture on the command line) opens its folder with that picture
  selected and shown. With Owlbum already running, the picture goes to its
  window.
- The thumbnails and the details panel can each be hidden and shown again:
  with the buttons at the preview's top right, with T and I, or from the
  View menu. Owlbum remembers the choice.
- The thumbnails can sit in a strip along the bottom, under the preview,
  that scrolls sideways (View > Thumbnails at the bottom, or Settings >
  View). Drag the line above the strip to make it taller or shorter.

## [0.1.4] - 2026-11-27

### Added

- Show on map: beside Pick on map in the details panel, for a photo with a
  place. It switches to the map with the photo's marker in the middle.
- The photo menu opens with a right-click in the full-screen viewer and on
  a photo's marker on the map.
- Photos can be dragged out of the preview into other programs, as from a
  tile, while the preview is not zoomed in.
- Videos the system shell has no thumbnail for get their poster frame
  from Windows' own video decoders (Media Foundation), a second into the
  video.
- The details of MKV and WebM videos name their video and audio codecs.

### Changed

- The window title names the open folder after the version, for example
  "Owlbum 0.1.3 - C:/Photos/Trip"; the folder is no longer shown in the
  top bar.
- The search box moved into the top bar, at its left, in line with Open
  folder and Close folder.
- Sort moved beside the Grid / Timeline / Map switch, shown while the grid
  is the view, the way Day / Month sit there for the timeline.
- The details panel's Copy button moved into the Photo section, under the
  photo score. Its buttons have icons as well as words, including
  Regenerate and the date's "Use the camera's date".
- Copy (Ctrl+C) of one photo copies the picture with its edit applied,
  as Owlbum shows it.
- A key that does something on the review screen closes the photo menu
  and then does it, instead of being ignored while the menu is open.
- Large albums open about twice as fast (under a second to the first
  screen at 100,000 photos), and sorting by score, most interesting or
  colour with stacks on is several times quicker.

## [0.1.3] - 2026-11-27

### Added

- Search by meaning: when a keywords model is chosen, searching for words
  of 3 letters or more also finds photos whose picture is close to what you
  typed, even when no word matches. They follow the word matches on a fresh
  row under "Also matching by meaning", best match first, at most 200, and
  respect the other filters. Copies of one picture show once.
- After an update, Owlbum shows what changed since the version you last
  ran. Help > What's new shows this version's notes at any time.
- Updates: Help > Check for updates, Check now in Settings and the About
  box look for a new version on GitHub. A new version can be downloaded
  and installed from Owlbum, which closes and starts again. The daily check
  starts only after you answer the notice on the first start, and can be
  turned off. Until the project's release signing is set up, Owlbum says
  it cannot update itself.
- The About box has a Licence button.
- If Owlbum fails badly it shows a message, with Copy details, Open the
  log folder and Restart, instead of vanishing. Errors in the window are
  written to Owlbum's log.
- F6 and Shift+F6 move the keyboard focus between the top bar, the filter
  bar, the grid, the preview and the details panel, and back to where it
  was in each.
- Settings > Photo tagging: choose Off or a model for descriptions and for
  keywords, download a model from Hugging Face after a yes, follow its
  progress, cancel it, and remove a model you no longer want.
- A tagging bar under the top bar while photos are being tagged, with
  Pause and Resume, the count of photos that could not be tagged and Try
  failed photos again, and a clear line when tagging stopped or a model is
  not working.
- "What's in it" in the details panel: the description of the photo, its
  keywords and the objects in it. Click a keyword or object to show only
  photos with it; click again to stop. Regenerate asks the model for a
  new description.
- The photos you are looking at are tagged first.
- A Windows installer (Owlbum_<version>_x64-setup.exe) that installs for
  the current user without an administrator prompt, fetches WebView2 from
  Microsoft if Windows 10 lacks it, and carries the licence, the
  third-party notices and ONNX Runtime, so photo tagging works in an
  installed Owlbum.

### Changed

- The app window is locked down: it loads nothing from the internet except
  map tiles (after you say yes), never leaves its own page or opens new
  windows, and the page can only call Owlbum's own commands. Links such as
  the project page still open in your browser.

### Fixed

- Closing Owlbum stops photo tagging and any model download first, and
  does not wait forever for a model that hangs.

## [0.1.2] - 2026-11-27

### Added

- Pick on map, in the Place section of the photo info: a map with the
  album's other located photos, where a click sets where the photo was
  taken (or the whole selection's place). Ctrl+Z undoes it. Map tiles still
  load only after you say yes.
- F1 or Help > About Owlbum shows the About box, with the owl logo, the
  version, where Owlbum keeps its data and a link to the project on
  GitHub.
- F2 or Help > Give feedback on GitHub opens the project's issues page in
  your browser.
- A menu bar: File (Open folder, Close folder, Rescan, Open the data
  folder, Quit), View (Full screen) and Help (Keyboard shortcuts, Check
  automatically, What's new). Ctrl+O opens a folder, Ctrl+W closes it and
  goes back to the start screen, Ctrl+Q quits and F11 makes the window full
  screen.
- Settings, from the gear at the right of the top bar: reopen the last
  album, the thumbnail cache's size, limit and Clear cache, whether edits
  stay in the album or are saved into the photo file, loading maps from the
  internet, and checking for updates.
- Filter by media type: tick off Stills, Animated, RAW or Videos in the
  new Type group of the filter panel (for example, no videos), or pick
  file formats to show only those (for example, only PNGs). Each has its
  count, shows as a chip, and can be typed in the search box as
  kind:video, no:video or format:png.
- The details panel has a Copy button that copies everything it shows as
  plain text, a Path row with the file's full path and a button to copy
  it, and an EXIF section listing every tag in the file.
- Press ? for a list of every keyboard shortcut, with the keys for where
  you are first. It has a button that opens Settings.
- Starting Owlbum again, or opening a folder with it, brings the running
  window to the front and opens that folder there.

### Changed

- New program icon: a gold owl on a dark tile.
- The window opens where it was last closed, at the same size, maximised if
  it was. It starts at 1440 by 900 and cannot be made smaller than 960 by
  600.
- Quit from the menu finishes edits and saves, and asks about unsaved edits,
  just as closing the window does.
- The search box is now at the left of the filter bar, with Sort, Stack
  similar, Filters and the count at the right. Sort shows only in the grid;
  the timeline and the map no longer show it.
- After Up or Down the photo shows only the change, such as +1, and quick
  taps in one direction add up (+5), rather than the new total.
- The star, hide and score marks that flash over a photo are now 40% of
  the photo's shown size, so they are much easier to see.
- In the photo score's pop-up each label sits at the top of its row, and a
  total below zero is shown in red.

### Removed

- The file name at the top of the details panel and its Close details
  button. Ctrl+D still clears the selection.

### Fixed

- A right-click on the preview showed two menus on top of each other:
  Owlbum's photo menu and the window's own. Only the photo menu shows now.

## [0.1.1] - 2026-11-27

### Added

- The photo menu (right-click or the menu key): Show in folder, Copy path,
  Rotate left and right, Flip, Edit, Save, Save as, Save all and Revert to
  original.
- Delete moves photos to the Recycle Bin, after asking. A drive without a
  Recycle Bin refuses, so nothing is ever deleted outright.
- Ctrl+C copies one photo as a picture or several as files. Photos can be
  dragged out of the grid into Explorer and other programs.
- Edit mode (E): crop, straighten, rotate, flip, light and colour, and Auto.
  Hold `\` or press Before to see the original. Edits show on tiles, in the
  preview, the viewer, the map and the zoom mini map.
- `[` and `]` rotate the selected photos without opening edit mode.
- Saving edits: Save, Save as, Save all with progress, and Revert. Saved
  files keep the original's EXIF, XMP and colour profile, and PNG keeps
  16-bit colour. An interrupted save is finished or undone the next time the
  album opens, and the original goes to the Recycle Bin.
- Closing the window while a photo is being edited asks first, instead of
  losing the edit.
- Animated GIF and WebP play in the preview and the viewer.
- Camera RAW files, using the camera's own preview when it is big enough.
- Video files: length, size, date and place, a thumbnail from Windows, and
  playback through the system's codecs.
- A notice for files Owlbum cannot show yet (HEIC, AVIF) or could not read,
  with a list that can be copied.
- The review screen's panels can be resized by dragging, and keep their
  widths.
- The timeline has a month rail for jumping between months.
- The window title shows Owlbum's version. This changelog.

### Changed

- In a narrow window the search box shrinks first, then the hint line
  hides, so the filter bar still fits.
- Opening or folding a stack keeps the grid where it was. A selected photo
  that gets folded is replaced by the stack's top photo.
- The map adds its markers a slice at a time, so 100,000 photos no longer
  hold the window up.

## [0.1.0] - 2026-11-26

The first test build: milestones 0 (foundation), 1 (browse) and 2
(organise).

### Added

- Open a folder as an album; it is scanned into `.owlbum/owlbum.sqlite` and
  watched for changes. Recent albums on the start screen.
- The grid, selection, preview with zoom, full-screen viewer and details
  panel, with typed info (description, notes, people, date, place).
- Star, hide, photo score, sorting, bursts and stacks, filters, query words,
  text search, undo, and Tidy.
- Timeline and map views, and reopening where you were.

[Unreleased]: https://github.com/funvill/Owlbum/compare/f182537...HEAD
[0.2.27]: https://github.com/funvill/Owlbum/tree/f182537
[0.2.26]: https://github.com/funvill/Owlbum/tree/de742a7
[0.2.25]: https://github.com/funvill/Owlbum/tree/0c97c08
[0.2.24]: https://github.com/funvill/Owlbum/tree/386744f
[0.2.23]: https://github.com/funvill/Owlbum/tree/0ad6160
[0.2.22]: https://github.com/funvill/Owlbum/tree/018bdb2
[0.2.21]: https://github.com/funvill/Owlbum/tree/83b0c0e
[0.2.20]: https://github.com/funvill/Owlbum/tree/1c7808e
[0.2.19]: https://github.com/funvill/Owlbum/tree/1588bff
[0.2.18]: https://github.com/funvill/Owlbum/tree/5ffb49a
[0.2.17]: https://github.com/funvill/Owlbum/tree/2f75ff2
[0.2.16]: https://github.com/funvill/Owlbum/tree/c249ba2
[0.2.15]: https://github.com/funvill/Owlbum/tree/3478da5
[0.2.14]: https://github.com/funvill/Owlbum/tree/bc269d8
[0.2.13]: https://github.com/funvill/Owlbum/tree/946f0b1
[0.2.12]: https://github.com/funvill/Owlbum/tree/c633902
[0.2.11]: https://github.com/funvill/Owlbum/tree/f59db43
[0.2.10]: https://github.com/funvill/Owlbum/tree/ff81371
[0.2.9]: https://github.com/funvill/Owlbum/tree/77a3bb2
[0.2.8]: https://github.com/funvill/Owlbum/tree/8fa465a
[0.2.7]: https://github.com/funvill/Owlbum/tree/2b1b9f8
[0.2.6]: https://github.com/funvill/Owlbum/tree/d2ca41c
[0.2.5]: https://github.com/funvill/Owlbum/tree/2cb4af9
[0.2.4]: https://github.com/funvill/Owlbum/tree/bd2e891
[0.2.3]: https://github.com/funvill/Owlbum/tree/2ff88ce
[0.2.2]: https://github.com/funvill/Owlbum/tree/6b54429
[0.2.1]: https://github.com/funvill/Owlbum/tree/460f83e
[0.2.0]: https://github.com/funvill/Owlbum/releases/tag/v0.2.0
[0.1.7]: https://github.com/funvill/Owlbum/tree/f0e5ed1
[0.1.6]: https://github.com/funvill/Owlbum/tree/9c97718
[0.1.5]: https://github.com/funvill/Owlbum/tree/b5d6009
[0.1.4]: https://github.com/funvill/Owlbum/tree/609a21a
[0.1.3]: https://github.com/funvill/Owlbum/tree/6ffea27
[0.1.2]: https://github.com/funvill/Owlbum/tree/308f9d2
[0.1.1]: https://github.com/funvill/Owlbum/tree/485f1a7
[0.1.0]: https://github.com/funvill/Owlbum/tree/7060f13
