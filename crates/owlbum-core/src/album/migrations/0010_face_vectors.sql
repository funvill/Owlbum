-- What a model made of a face, to find the same person elsewhere (issue
-- 356). It goes with its box.
CREATE TABLE face_vectors (
  region_id INTEGER PRIMARY KEY REFERENCES regions(id) ON DELETE CASCADE,
  model_id  TEXT NOT NULL,   -- only vectors of one model can be compared
  vector    BLOB NOT NULL    -- little-endian float32, length 1
);

-- "This is not Ada": the name is not suggested for this face again.
CREATE TABLE face_refusals (
  region_id INTEGER NOT NULL REFERENCES regions(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  PRIMARY KEY (region_id, name)
) WITHOUT ROWID;
