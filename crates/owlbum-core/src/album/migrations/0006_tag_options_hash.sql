-- Version 6 (issue 289): a tagger's options can change while its id stays
-- (docs/07-tagging.md, "Taggers"). Each row of `tags` keeps a hash of the
-- options it was made with, so the queue tags a photo again when the
-- tagger's options are no longer those. Rows written before this version
-- have NULL, which counts as made with the tagger's options of the
-- moment, so nothing already tagged is tagged again on upgrade.
ALTER TABLE tags ADD COLUMN options_hash TEXT;
