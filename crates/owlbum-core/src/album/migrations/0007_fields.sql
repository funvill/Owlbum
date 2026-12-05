-- Version 7 (issue 311): photo info fields. The typed text fields of a
-- photo are a list the owner keeps in settings (docs/02-data.md, "Photo
-- info fields"): the built-in Title, Notes and Place name, which can be
-- turned off, and the owner's own.
ALTER TABLE photos ADD COLUMN title TEXT;

CREATE TABLE fields (
  id       TEXT PRIMARY KEY,            -- 'title' | 'notes' | 'place_name' | 'f-<8 hex>'
  name     TEXT NOT NULL,               -- built-in fields: '' (the program's words name them)
  kind     TEXT NOT NULL,               -- 'short' | 'long' | 'one' | 'many'
  section  TEXT NOT NULL,               -- 'notes' | 'place'
  position INTEGER NOT NULL,            -- order in settings and in its section
  enabled  INTEGER NOT NULL DEFAULT 1,
  property TEXT NOT NULL,               -- the metadata property it is written to; 'owlbum' for Owlbum's own
  choices  TEXT NOT NULL DEFAULT '[]'   -- JSON list of the choices of 'one' and 'many'
) WITHOUT ROWID;

INSERT INTO fields (id, name, kind, section, position, enabled, property) VALUES
  ('title',      '', 'short', 'notes', 0, 1, 'title'),
  ('notes',      '', 'long',  'notes', 1, 1, 'description'),
  ('place_name', '', 'short', 'place', 2, 1, 'location');

CREATE TABLE field_values (             -- the owner's own fields; one row per value
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  field_id TEXT NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
  ord      INTEGER NOT NULL,            -- 0 for text and 'one'; the order picked for 'many'
  value    TEXT NOT NULL,
  PRIMARY KEY (photo_id, field_id, ord)
) WITHOUT ROWID;
CREATE INDEX field_values_field ON field_values(field_id, value);

-- The contentless search table cannot gain a column, so it is made again
-- with `title` and `fields` and filled from the rows.
DROP TABLE search;
CREATE VIRTUAL TABLE search USING fts5(
  file_name, description, notes, people, place, tag_description, keywords, objects, title, fields,
  content='', contentless_delete=1, prefix='2 3',
  tokenize='unicode61 remove_diacritics 2'
);
INSERT INTO search (rowid, file_name, description, notes, people, place,
                    tag_description, keywords, objects, title, fields)
SELECT p.id, p.file_name, p.description, p.notes,
       (SELECT group_concat(n.name, ' ') FROM photo_people pp
          JOIN people n ON n.id = pp.person_id WHERE pp.photo_id = p.id),
       p.loc_name,
       (SELECT group_concat(d.description, ' ') FROM (
          SELECT t.description,
                 row_number() OVER (PARTITION BY t.tagger ORDER BY t.made_at DESC) AS n
            FROM tags t WHERE t.photo_id = p.id AND t.status = 'done') d
          WHERE d.n = 1 AND d.description IS NOT NULL),
       (SELECT group_concat(l.label, ' ') FROM photo_labels l
          WHERE l.photo_id = p.id AND l.kind = 'keyword'),
       (SELECT group_concat(l.label, ' ') FROM photo_labels l
          WHERE l.photo_id = p.id AND l.kind = 'object'),
       NULL, NULL
  FROM photos p;
