//! Tagging's sentences (docs/07-tagging.md).

/// "Couldn't download {label}: {reason}".
pub fn download_failed(label: &str, reason: &str) -> String {
    format!("Couldn't download {label}: {reason}")
}

/// A status other than 200 or 206.
pub fn bad_status(status: u16, path: &str) -> String {
    format!("Hugging Face answered {status} for {path}.")
}

/// A redirect to a host that is not allowed.
pub fn host_not_allowed(host: &str) -> String {
    format!("Download host not allowed: {host}")
}

pub const REDIRECT_WITHOUT_LOCATION: &str = "Hugging Face sent a redirect without a location.";
pub const TOO_MANY_REDIRECTS: &str = "Too many redirects from Hugging Face.";
pub const UNREACHABLE: &str =
    "Couldn't reach Hugging Face. Check the internet connection and try again.";
pub const STALLED: &str = "The download stalled. Try again.";

/// The disk is full.
pub fn disk_full(path: &str) -> String {
    format!("Not enough disk space for {path}. Free some space and download again.")
}

/// Any other write error.
pub fn write_failed(path: &str, message: &str) -> String {
    format!("Couldn't write {path}: {message}")
}

/// Wrong size or hash.
pub fn failed_check(path: &str) -> String {
    format!("{path} did not pass its check (wrong size or SHA-256); it was deleted. Try again.")
}

pub const NO_SUCH_MODEL: &str = "No such model.";
pub const DOWNLOAD_BUSY: &str = "Another model is downloading. Wait for it, or cancel it.";
pub const MODEL_NOT_READY: &str = "Choose a downloaded model of the right kind, or Off.";

/// A load of a model that is not `ok`.
pub fn incomplete(label: &str, paths: &str) -> String {
    format!("{label} is incomplete ({paths}). Download it again.")
}

/// "Couldn't download the model runtime: {reason}" (docs/07-tagging.md,
/// "Downloading the runtime").
pub fn runtime_download_failed(reason: &str) -> String {
    format!("Couldn't download the model runtime: {reason}")
}

pub const RUNTIME_UNREACHABLE: &str =
    "Couldn't reach NuGet. Check the internet connection and try again.";
pub const RUNTIME_BAD_ANSWER: &str = "NuGet sent an answer Owlbum did not expect.";
pub const RUNTIME_CUT_SHORT: &str = "The download was cut short. Try again.";
pub const RUNTIME_BAD_PACKAGE: &str = "The ONNX Runtime package could not be read.";
pub const RUNTIME_CHECK_FAILED: &str =
    "The downloaded library did not pass its check (wrong size or SHA-256), so it was not kept.";
pub const RUNTIME_DOWNLOAD_BUSY: &str = "The model runtime is already downloading.";

/// A status other than 206 for a part of the package.
pub fn runtime_bad_status(status: u16) -> String {
    format!("NuGet answered {status}.")
}

/// The package lacks a file.
pub fn runtime_missing_entry(name: &str) -> String {
    format!("The ONNX Runtime package has no {name}.")
}

/// The runtime library would not start.
pub fn runtime_failed(reason: &str) -> String {
    format!("The model runtime would not start: {reason}")
}

pub const COULD_NOT_READ_PHOTO: &str = "Couldn't read the photo.";
pub const TOOK_TOO_LONG: &str = "Tagging this photo took too long.";
pub const UNUSABLE_VECTOR: &str = "The model returned an unusable vector.";

pub const NO_DESCRIBE_MODEL: &str =
    "There is no working descriptions model. Choose one in Settings.";

pub fn not_described_yet(label: &str) -> String {
    format!("{label} has not described this photo yet.")
}

pub fn model_load_failed(label: &str) -> String {
    format!("{label} would not load. See Settings.")
}

pub fn empty_description(label: &str) -> String {
    format!("{label} wrote an empty description. Try again.")
}

pub fn tagging_timeout(label: &str) -> String {
    format!("{label} took too long. Try again.")
}

pub fn tagging_lost(label: &str) -> String {
    format!("{label} stopped working. Try again.")
}

pub const TAGGING_STOPPED: &str = "Tagging stopped.";

// Custom models (docs/07-tagging.md, "Custom models").

pub const SEARCH_TOO_SHORT: &str = "Type at least 2 letters to search.";

pub fn hf_answered(status: u16) -> String {
    format!("Hugging Face answered {status}. Try again later.")
}

pub const HF_BAD_ANSWER: &str = "Hugging Face sent an answer Owlbum did not expect.";

pub fn hf_no_model(repo: &str) -> String {
    format!("Hugging Face has no model {repo}.")
}

pub const BAD_REPO: &str = "That is not a Hugging Face model name (owner/name).";

pub fn not_usable(repo: &str, reason: &str) -> String {
    format!("{repo} can't be used: {reason}")
}

pub const ALREADY_ADDED: &str = "This model is already added.";

// Why a search result is not usable (each is the `reason` above).

pub const WHY_GATED: &str = "it needs a Hugging Face account (gated)";
pub const WHY_NOT_CLASSIFIER: &str = "it is not an image classifier";
pub const WHY_NO_ONNX: &str = "it has no ONNX file";
pub const WHY_NO_CONFIG: &str = "it has no config.json";
pub const WHY_EXTERNAL_DATA: &str = "its weights are in a separate file";
pub const WHY_NO_LICENCE: &str = "its licence is not stated";
pub const WHY_NO_CHECKSUM: &str = "Hugging Face gives no checksum for its ONNX file";
pub const WHY_NO_ENCODERS: &str = "it has no image and text encoder ONNX files";
pub const WHY_NO_TOKENIZER: &str = "it has no tokenizer.json";
pub const WHY_BAD_TOKENIZER: &str = "its tokenizer.json can't be read";

pub fn why_too_large(size: &str, limit: &str) -> String {
    format!("it is too large ({size}; the limit is {limit})")
}

pub fn file_too_large(path: &str) -> String {
    format!("{path} is larger than Owlbum reads")
}

pub fn file_changed(path: &str) -> String {
    format!("{path} is not the size Hugging Face lists")
}

pub fn not_a_classifier(reason: &str) -> String {
    format!("This model is not an image classifier Owlbum can run: {reason}.")
}

/// The names of the taggers made from the three fixed parts of earlier
/// versions (docs/07-tagging.md, "Taggers").
pub const DEFAULT_DESCRIBE_NAME: &str = "Description";
pub const DEFAULT_KEYWORDS_NAME: &str = "Keywords";
pub const DEFAULT_SPECIES_NAME: &str = "Species";

pub const NO_SUCH_TAGGER: &str = "That tagger is not in the list any more.";
pub const TAGGER_NAME_EMPTY: &str = "Give the tagger a name.";
pub const TAGGER_NAME_LONG: &str = "A tagger's name can be at most 60 characters.";
pub const TAGGER_NAME_CHARACTERS: &str = "A tagger's name can't hold a colon or a quotation mark.";

/// A name another tagger already has, ignoring case.
pub fn tagger_name_taken(name: &str) -> String {
    format!("There is already a tagger called {name}.")
}

/// A name search already uses as a word (`tag`, `star`…).
pub fn tagger_name_reserved(name: &str) -> String {
    format!("{name} is a search word; choose another name for the tagger.")
}

pub const LOCAL_PROGRAM_LATER: &str =
    "Taggers that run a program on this computer come in a later version.";
pub const TAGGER_MODEL_WRONG: &str = "Choose a model that this kind of tagger can run.";
pub const TAGGER_WORDS_WRONG: &str = "This model can't use that word list. CLIP models take the keyword list or your own words; species models take the species list.";
pub const TAGGER_WORDS_EMPTY: &str = "Give at least one word to look for.";
pub const TAGGER_WORDS_MANY: &str = "A word list can have at most 1,000 words.";
pub const TAGGER_THRESHOLD: &str = "The threshold must be above 0 and at most 1.";
pub const TAGGER_MAX_LABELS: &str = "The most labels to keep must be from 1 to 100.";
pub const TAGGER_MEANING_WRONG: &str =
    "Search by meaning can only use a Match words tagger whose model makes vectors.";
