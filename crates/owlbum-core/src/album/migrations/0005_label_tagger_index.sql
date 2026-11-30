-- Version 5 (issue 285): the `<tagger name>:value` search looks up one
-- tagger's labels. The primary key of `photo_labels` starts with the kind,
-- so it does not serve that lookup; this index does.
CREATE INDEX photo_labels_tagger ON photo_labels(tagger, label);
