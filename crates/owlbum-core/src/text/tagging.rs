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

// Adding a model from this computer (issue 310).

pub const LOCAL_CHANGED: &str = "The model folder changed. Check it again before adding it.";
pub const LOCAL_PICK_TITLE: &str = "Choose the model's folder";
pub const LOCAL_NO_ONNX: &str = "That folder has no ONNX file (.onnx).";
pub const LOCAL_MANY_ONNX: &str =
    "That folder has more than one ONNX file. Keep only the model's, then try again.";
pub const LOCAL_NO_CONFIG: &str = "That folder has no config.json, which names the model's labels.";
pub const LICENCE_NOT_STATED: &str = "Not stated";
pub const LICENCE_NO_TEXT: &str = "Owlbum does not know where this licence can be read. The model's own folder or web page may say.";
pub const LOCAL_ADD_AGAIN: &str =
    "This model was added from this computer. Remove it, then add its folder again.";

pub fn local_too_large(size: &str, limit: &str) -> String {
    format!("That model is too large ({size}; the limit is {limit}).")
}

pub fn local_copy_failed(reason: &str) -> String {
    format!("The model's files could not be copied: {reason}")
}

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

pub const PROGRAM_NEEDED: &str = "Give the program to run or the address to send the photo to.";
pub const PROGRAM_EMPTY: &str = "Give the program to run.";
pub const PROGRAM_ARGS: &str =
    "A program can have at most 50 arguments, each at most 4,096 characters.";
pub const PROGRAM_TIME_LIMIT: &str = "The time limit must be from 1 to 600 seconds.";
pub const PROGRAM_BODY: &str = "The request body must be JSON of at most 64 KB, for example with \"{image}\" where the photo goes.";
pub const LOCAL_URL_SCHEME: &str =
    "Use an http:// address on this computer, such as http://localhost:11434/api/generate.";
pub const LOCAL_URL_BAD: &str = "That is not an address Owlbum can use.";

/// An address whose host is not this computer.
pub fn local_url_not_loopback(host: &str) -> String {
    format!(
        "{host} is not this computer. Only localhost, 127.0.0.1 and [::1] are allowed, so the photo never leaves the computer."
    )
}

/// The program could not be started.
pub fn program_not_started(program: &str, reason: &str) -> String {
    format!("Couldn't start {program}: {reason}")
}

/// The program ended with an error code; `said` is the end of what it
/// wrote to stderr.
pub fn program_failed(code: Option<i32>, said: &str) -> String {
    let code = code.map_or_else(
        || "was stopped".to_owned(),
        |c| format!("ended with code {c}"),
    );
    if said.is_empty() {
        format!("The program {code}.")
    } else {
        format!("The program {code}: {said}")
    }
}

pub const PROGRAM_OUTPUT_OPEN: &str = "The program ended, but its output did not.";
pub const PROGRAM_TOO_MUCH: &str = "The reply is larger than 1 MB.";
pub const PROGRAM_TIMEOUT: &str = "The program took longer than its time limit.";
pub const PROGRAM_NEEDS_PATH: &str =
    "This photo's file can't be found, so {path} has nothing to name.";
pub const ENDPOINT_REDIRECT: &str = "The address answered with a redirect. Owlbum does not follow redirects; give the final address.";

/// The local address could not be reached.
pub fn endpoint_unreachable(reason: &str) -> String {
    format!("Couldn't reach the address on this computer: {reason}")
}

/// The local address answered with an error status.
pub fn endpoint_status(status: u16, said: &str) -> String {
    if said.is_empty() {
        format!("The address answered {status}.")
    } else {
        format!("The address answered {status}: {said}")
    }
}

pub const REPLY_NOT_JSON: &str =
    "The reply is not JSON. Expected {\"text\": \"…\", \"labels\": [\"…\"]}.";
pub const REPLY_NOT_OBJECT: &str =
    "The reply must be a JSON object with \"text\", \"labels\" or both.";
pub const REPLY_TEXT: &str = "In the reply, \"text\" must be a string.";
pub const REPLY_LABELS: &str = "In the reply, \"labels\" must be a list.";
pub const REPLY_TOO_MANY: &str = "The reply has more than 1,000 labels.";
pub const REPLY_EMPTY: &str = "The reply has no text and no labels.";

/// A label of the reply that is neither a string nor {"label", "score"}.
pub fn reply_label(n: usize) -> String {
    format!(
        "Label {n} of the reply must be a string or {{\"label\": \"…\", \"score\": 0.9}} with a score from 0 to 1."
    )
}

pub const PROGRAM_NO_PHOTO: &str = "Select a photo to test on.";
pub const PROGRAM_NO_ALBUM: &str = "Open an album to test on one of its photos.";
pub const TAGGER_MODEL_WRONG: &str = "Choose a model that this kind of tagger can run.";
pub const TAGGER_WORDS_WRONG: &str =
    "This model can't use a word list. Choose a Match words model.";
pub const TAGGER_WORDS_EMPTY: &str = "Give at least one word to look for.";
pub const TAGGER_WORDS_MANY: &str = "A word list can have at most 1,000 words.";
pub const TAGGER_THRESHOLD: &str = "The threshold must be above 0 and at most 1.";
pub const TAGGER_MAX_LABELS: &str = "The most labels to keep must be from 1 to 100.";
pub const TAGGER_MEANING_WRONG: &str =
    "Search by meaning can only use a Match words tagger whose model makes vectors.";

/// A forced run needs its chosen output to be available on this computer.
pub const TAGGER_NOT_READY: &str = "This output is not ready. Download or resume it in Settings.";
pub const LIST_NOT_READY: &str =
    "Its word list is not ready. Test again to continue preparing it, or use Start tagging.";
pub const PHOTO_CHANGED: &str = "The photo changed while it was being tagged. Try again.";
