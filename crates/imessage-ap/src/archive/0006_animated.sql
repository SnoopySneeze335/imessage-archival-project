-- archive.db, schema version 6: animated GIFs and files typed by their bytes
-- (Milestone 4c-2b-1). See docs/decisions/0016-animated-gifs-typed-files.md.
--
-- SQLite cannot change a CHECK constraint in place, so `derivative` is
-- rebuilt with every row and column kept, in the same column order:
-- kind gains 'anim' (an animated WebP made from an animated GIF), and
-- action gains 'still' (a GIF with one frame: nothing to animate, no file).

CREATE TABLE derivative_v6 (
    sha256 TEXT NOT NULL REFERENCES blob (sha256),
    kind TEXT NOT NULL CHECK (kind IN ('thumb', 'preview', 'audio', 'video', 'anim')),
    status TEXT NOT NULL CHECK (status IN ('pending', 'done', 'failed')),
    recipe INTEGER NOT NULL,
    path TEXT,
    bytes INTEGER,
    error TEXT,
    made_at INTEGER,
    decoder INTEGER NOT NULL DEFAULT 1,
    action TEXT CHECK (action IN ('original', 'remux', 'transcode', 'still')),
    PRIMARY KEY (sha256, kind)
);
INSERT INTO derivative_v6 (sha256, kind, status, recipe, path, bytes, error, made_at, decoder, action)
    SELECT sha256, kind, status, recipe, path, bytes, error, made_at, decoder, action FROM derivative;
DROP TABLE derivative;
ALTER TABLE derivative_v6 RENAME TO derivative;
CREATE INDEX derivative_status ON derivative (status, kind);

-- The type the file's first bytes show (`image/gif`, ...), or
-- 'application/octet-stream' when they match no type this version knows.
-- NULL until read: `attachments` reads blobs whose record named no type it
-- knows (media_kind 'other'), and every newly copied file.
ALTER TABLE blob ADD COLUMN byte_type TEXT;
-- 1 when media_kind came from the bytes because the record named no type
-- (link-preview images stored as `.pluginPayloadAttachment`).
ALTER TABLE blob ADD COLUMN typed_by_bytes INTEGER NOT NULL DEFAULT 0;

-- Animated GIFs already in the archive: queue an animated copy for every
-- web image whose attachment record says GIF. `derive --kind gif` reads the
-- file and marks one-frame GIFs 'still'. GIFs found by their bytes are
-- queued by `attachments`.
INSERT OR IGNORE INTO derivative (sha256, kind, status, recipe)
    SELECT DISTINCT b.sha256, 'anim', 'pending', 1
    FROM blob b JOIN attachment a ON a.sha256 = b.sha256
    WHERE b.media_kind = 'web_image'
      AND (lower(a.mime_type) = 'image/gif'
           OR lower(a.uti) = 'com.compuserve.gif'
           OR lower(a.transfer_name) LIKE '%.gif');
