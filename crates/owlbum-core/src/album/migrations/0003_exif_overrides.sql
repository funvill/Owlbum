-- Version 3 (owner's feedback on 0.2.3, issue 280): EXIF values typed in
-- the details panel. The album keeps them; the file is not touched until it
-- is saved (docs/06). One row per photo and tag; the date taken is not here,
-- it is `photos.date_override`.
CREATE TABLE photo_exif_overrides (
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  grp      TEXT    NOT NULL,             -- the tag's group: 'Image' or 'Exif'
  tag      INTEGER NOT NULL,             -- the tag's number, such as 0x013b (Artist)
  value    TEXT    NOT NULL,             -- the value as the panel shows it
  PRIMARY KEY (photo_id, grp, tag)
) WITHOUT ROWID;
