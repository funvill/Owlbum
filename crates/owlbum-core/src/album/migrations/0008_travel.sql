-- Version 8 (issue 312): info that travels with the files. What Owlbum
-- last saw of a photo's own XMP packet and of its sidecar file
-- (`<file name>.xmp`), so it can tell a change another program made from
-- its own writes (docs/02-data.md, "Info that travels with the files").
ALTER TABLE photos ADD COLUMN xmp_key TEXT;        -- the file_key whose own XMP packet was read; NULL: not read yet
ALTER TABLE photos ADD COLUMN xmp_hash TEXT;       -- sha1 of that packet, hex; NULL when the file has none
ALTER TABLE photos ADD COLUMN sidecar_stamp TEXT;  -- '<size>:<mtime_ms>' of the sidecar last read or written
ALTER TABLE photos ADD COLUMN sidecar_hash TEXT;   -- sha1 of its bytes then, hex; NULL: no sidecar seen
