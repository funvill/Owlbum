//! Sentences of the scan report (docs/03-media-and-scanning.md, "Nested
//! album roots").

/// A subfolder that is an album of its own. `path` is relative to the
/// album root.
pub fn nested_album(path: &str) -> String {
    format!("{path} is its own album and is not shown here.")
}

/// The walk found videos, but this computer cannot read their frames
/// (Linux without GStreamer or its base plug-ins).
pub const NO_GSTREAMER: &str = "Video previews need GStreamer, which was not found.";
