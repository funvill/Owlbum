-- Version 4 (issue 283): taggers. Tagging's three fixed parts became a list
-- of taggers the user builds (docs/07-tagging.md, "Taggers").
--
-- `tags.part` becomes `tags.tagger`, the id of the tagger that made the
-- row, and each row also keeps the tagger's name, so an album opened on a
-- computer that does not have the tagger can still show its results under
-- that name. The key becomes (photo, tagger, model): two taggers may run
-- one model. The taggers made from the old parts have the part names as
-- ids, so every row keeps its results and nothing is tagged again.
--
-- `photo_labels` gains `tagger`, the id of the tagger the label came from
-- (`colour` for the colour keyword, which comes from the scan). `kind`
-- stays 'keyword' or 'object', so the `tag:` and `object:` filters and an
-- album read view-only by an older version work as before. The `search`
-- table's text does not change.

CREATE TABLE tags_v3 (
  photo_id    INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  tagger      TEXT NOT NULL,
  tagger_name TEXT NOT NULL,
  model_id    TEXT NOT NULL,
  status      TEXT NOT NULL,
  description TEXT,
  objects     TEXT,
  keywords    TEXT,
  error       TEXT,
  made_at     INTEGER NOT NULL,
  PRIMARY KEY (photo_id, tagger, model_id)
) WITHOUT ROWID;

INSERT INTO tags_v3 (photo_id, tagger, tagger_name, model_id, status, description, objects,
                     keywords, error, made_at)
SELECT photo_id, part,
       CASE part WHEN 'describe' THEN 'Description'
                 WHEN 'keywords' THEN 'Keywords'
                 WHEN 'species'  THEN 'Species'
                 ELSE part END,
       model_id, status, description, objects, keywords, error, made_at
  FROM tags;

DROP TABLE tags;
ALTER TABLE tags_v3 RENAME TO tags;

CREATE TABLE photo_labels_v3 (
  kind     TEXT NOT NULL,
  label    TEXT NOT NULL,
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  tagger   TEXT NOT NULL,
  PRIMARY KEY (kind, label, photo_id, tagger)
) WITHOUT ROWID;

-- Objects came only from the describe part.
INSERT OR IGNORE INTO photo_labels_v3 (kind, label, photo_id, tagger)
SELECT 'object', label, photo_id, 'describe' FROM photo_labels WHERE kind = 'object';

-- A keyword belongs to each tagger whose newest done row holds it.
WITH newest AS (
  SELECT photo_id, tagger, keywords FROM (
    SELECT photo_id, tagger, keywords,
           row_number() OVER (PARTITION BY photo_id, tagger ORDER BY made_at DESC) AS n
      FROM tags WHERE status = 'done')
   WHERE n = 1 AND keywords IS NOT NULL)
INSERT OR IGNORE INTO photo_labels_v3 (kind, label, photo_id, tagger)
SELECT 'keyword', l.label, l.photo_id, w.tagger
  FROM photo_labels l JOIN newest w ON w.photo_id = l.photo_id
 WHERE l.kind = 'keyword'
   AND EXISTS (SELECT 1 FROM json_each(w.keywords) j
                WHERE lower(json_extract(j.value, '$.label')) = lower(l.label));

-- Any other keyword is the photo's colour keyword.
INSERT OR IGNORE INTO photo_labels_v3 (kind, label, photo_id, tagger)
SELECT 'keyword', l.label, l.photo_id, 'colour'
  FROM photo_labels l
 WHERE l.kind = 'keyword'
   AND NOT EXISTS (SELECT 1 FROM photo_labels_v3 x
                    WHERE x.kind = 'keyword' AND x.label = l.label AND x.photo_id = l.photo_id);

DROP TABLE photo_labels;
ALTER TABLE photo_labels_v3 RENAME TO photo_labels;
