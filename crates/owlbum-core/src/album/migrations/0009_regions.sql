-- Version 9 (issue 330): where things are in a photo. `regions` holds every
-- kind of box: what a model found, what a file said and what a person drew
-- (docs/07-tagging.md, "Boxes"). x, y, w and h are fractions of the upright
-- picture before any edit, from its top left corner. The boxes of photos
-- tagged before this version were never kept, so the table starts empty.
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

-- How many of an object a tagger counted, for `object:dog>=2`. The counts
-- are already in each tagger's newest done row, so no photo is tagged again.
ALTER TABLE photo_labels ADD COLUMN count INTEGER NOT NULL DEFAULT 1;

UPDATE photo_labels SET count = coalesce(
  (SELECT max(1, sum(json_extract(j.value, '$.count')))
     FROM (SELECT objects FROM tags t
            WHERE t.photo_id = photo_labels.photo_id AND t.tagger = photo_labels.tagger
              AND t.status = 'done'
            ORDER BY made_at DESC LIMIT 1) n,
          json_each(CASE WHEN json_valid(n.objects) THEN n.objects ELSE '[]' END) j
    WHERE lower(json_extract(j.value, '$.label')) = photo_labels.label), 1)
 WHERE kind = 'object';
