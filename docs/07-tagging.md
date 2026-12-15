# Tagging

Owlbum can look at each photo of the open album with machine-learning models that run on the computer, and record what it finds:

- a **description**: a sentence or a short paragraph about the photo;
- **objects**: labels with counts (`dog ×2`);
- **keywords**: up to 12 words from a fixed list of 564;
- a **vector**: a list of numbers that places the picture near pictures and phrases that mean similar things. It powers **search by meaning**.

Nothing about a photo leaves the computer. The only network use is downloading a model's files, and only after the user asks for it in Settings. A Local program tagger may send a photo to an address, but only to one on this computer (see Local program).

This part builds on [Architecture](01-architecture.md) and [Data](02-data.md). Results live in the album database tables `tags` and `vectors`, keyed by photo id; the `photo_labels` table and three columns of the `search` table are derived from `tags` for filters and text search. There are no other files.

## Taggers

Tagging is a list of **taggers** the user builds (issue 270). A tagger is one job: a name, a **method**, a model and the method's options. The list runs in order, one photo at a time. It belongs to the computer and is kept in `app.sqlite` as the setting `tagging.taggers` (a JSON array); the results belong to the album. An album tagged on one computer shows its tags on another computer where tagging is off, under the names stored with them.

| Method | Id | What it does | Models today |
|---|---|---|---|
| Describe | `describe` | A sentence about the photo, and the things in it with their counts. | Florence-2 |
| Match words | `match_words` | Compares the picture with a word list and keeps the closest words; it also stores the picture's vector, which search by meaning uses. | CLIP or a CLIP species model, each with any list: the keywords, the species list or own words (issue 290) |
| Classify | `classify` | Runs an image classifier and keeps its best labels. | a custom image classifier (Custom models) |
| Detect objects | `detect` | Finds objects, their boxes, scores and counts, without a sentence. | a supported D-FINE detector |
| Find faces | `find_faces` | Finds where faces are, and what the same person's other faces look like. A person names them on the photo or on the Faces page ([Faces](#faces), #338, #356). | YuNet and SFace |
| Local program | `local_program` | Sends the photo to a program on this computer (a command, or an `http://localhost` address) and keeps the text and labels it answers (see Local program). | none: the program is the user's |

```rust
pub struct Tagger {
    pub id: String,              // made once, never changed
    pub name: String,            // unique ignoring case
    pub method: Method,
    pub model_id: Option<String>,// the catalogue model it runs (null for a Local program)
    pub options: TaggerOptions,
    pub paused: bool,            // kept, but not run
}

pub struct TaggerOptions {       // each optional: a missing one takes the default below
    pub words: Option<WordList>, // Match words: keywords | species | own; null: the model's own list
    pub own_words: Vec<String>,  // with words = own: cleaned to lower case, no repeats
    pub threshold: Option<f32>,  // the smallest score a label needs, above 0 and at most 1
    pub max_labels: Option<u32>, // the most labels kept, 1 to 100
    pub program: Option<Program>,// Local program: the command or the address (Local program)
    pub time_limit: Option<u32>, // Local program: seconds a photo may take, 1 to 600; null is 60
}
```

**Ids.** The taggers made from earlier versions' parts have the part names as ids: `describe`, `keywords` and `species`. Any other tagger gets `t-` and 12 hex digits. A new tagger that does the job of a part (Describe; Match words with the keyword list; Classify or the species list) takes that part's id when no tagger has it, so results already in an album are its own and nothing is tagged again. `colour` is reserved for the colour keyword in `photo_labels`.

**Names.** 1 to 60 characters after trimming, unique ignoring case, with no `:`, `"` or control characters, and not one of the search's filter words (`tag`, `object`, `has` and the rest), so a `<tagger name>:value` search ([Organising](05-organising.md#query-words-in-the-search-box), issue 285) can never be mistaken for a filter. The defaults are "Description", "Keywords" and "Species". Every result row keeps the tagger's name as it was when the row was written; the page shows this computer's name for a tagger it has, and the stored name for one it does not, so renaming a tagger rewrites no album.

**What a tagger keeps.** By default, as each part did before:

| Tagger | Threshold | Cosine floor | Most labels |
|---|---|---|---|
| Match words, keyword list | the model's keyword threshold (0.05 for CLIP) | none | 12 |
| Match words, species list | the model's (0.25) | the model's minimum cosine (0.30) | 3 |
| Match words, own words | 0.25 | the model's meaning threshold (CLIP base 0.27, large 0.24; a CLIP species model its minimum cosine, 0.30) | 5 |
| Classify | the model's (0.25) | none | 3 |
| Detect | 0.5 | none | 100 objects |
| Find faces | 0.7 | none | 100 faces |

A model's own thresholds are for its own list (a built-in CLIP model's for the keywords, a CLIP species model's for the species). With another list (issue 290) a tagger takes that list's defaults: the keyword list on a CLIP species model 0.05, no floor, 12; the species list on a built-in CLIP model a share of 0.10 with a floor 0.03 above the model's meaning threshold (CLIP base 0.30, CLIP large 0.27), 3. These were chosen on 2026-11-30 from CLIP base on the 7 workshop photos of the demo album, none with a bird or insect: their best species had a share of at most 0.004 over the 31,344 names and a cosine of 0.248 to 0.280. No photo with a bird or insect, no CLIP large and no CLIP species model was on the build machine, so the values for real matches, for CLIP large and for the keyword list and search by meaning on a CLIP species model are not measured yet (the opt-in tests under "Real-model tests" print them). Embedding the species list took 168 s with CLIP base (about 5 ms a name, release build).

The threshold is the softmax share among the list with CLIP's logit scale of 100 (or the classifier's score). An own word list is turned into vectors by the model's text encoder ("a photo of {word}") the first time a tagger uses it, and kept while the model is loaded.

**Other lists** (issue 290). Every CLIP model, built in or a CLIP species model, takes every list. Before a Match words tagger's first photo the tagging thread makes its list **ready** on the loaded model (`TagBackend::prepare`): the keyword list on a built-in CLIP model is ready from the load; any other list is embedded by the model's text encoder, or read from its cache. The keyword list and the species list are cached in the model's folder (so per model, and removed with it), in the format of the species cache (Custom models, layout (b)): BioCLIP's species list keeps its name `species-<list hash>.f32`; any other list is `words-<first 16 hex of the SHA-256 of its prompts>.f32`, so a changed list or prompt is embedded again. Own words are kept in memory only. Making a list ready runs like a load: the tagging bar shows the step (a species list: how many names are read), the log counts the names every 8 batches, it has the `species_list` limit (2 hours), closing the album stops it without marking the tagger not working, and the next run goes on from the `.part` file. A list that cannot be made ready puts only that tagger in the not-working set. On a built-in CLIP model the species list is given as "a photo of a {name}, a type of {bird or insect}." (CLIP's own prompt for bird datasets) rather than BioCLIP's taxonomic text. A CLIP species model opens its text encoder only when it must embed something (a list not cached yet, own words, or a search), and keeps it while it is loaded.

**Checks.** `tagging_tagger_add` and `tagging_tagger_update` refuse, with `tagger_invalid` and `details.field`, a bad name (`name`), a Local program with no command or address, or one that is not on this computer (`program`), a time limit outside 1 to 600 seconds (`time_limit`), a model that is not in the catalogue or not of the method (`model`), a list the model cannot use or an empty or too long own list (`words`), a threshold outside (0, 1] (`threshold`) and a most-labels outside 1 to 100 (`max_labels`). A model that is not downloaded may be chosen: the tagger waits until it is.

**Active.** A tagger runs when it is not paused, its model is in the catalogue, of its method and installed (`ok`), and it is not in the not-working set. A Local program has no model: it is active when it is not paused and not in the not-working set. With no active tagger, tagging is off. Each model is loaded once, whatever number of taggers use it.

**Search by meaning** uses one Match words tagger whose model keeps vectors (CLIP, or a CLIP species model since issue 290): the one the setting `tagging.meaning` names when it can, otherwise the first on a built-in CLIP model, otherwise the first that can. Vectors are kept per model, not per tagger. A CLIP species model's vectors have its encoder's length (512 for BioCLIP), and its threshold for search is its minimum cosine (0.30). It stores vectors only for photos it tags from this version on; photos it tagged before have none until they are tagged again (for example after its options change).

**Upgrade.** The first time this version reads the list and finds no `tagging.taggers` row, it makes the list from the settings `tagging.describe`, `tagging.keywords` and `tagging.species` of earlier versions: "Description", "Keywords" and "Species", each only when its part had a model that is still in the catalogue, and saves it. The old settings are left as they were and never read again; an emptied list stays empty.

**Options changed** (issue 289). Changing a tagger's options keeps its id. Each row of `tags` keeps `options_hash`, a hash of the options it was made with: 16 hex digits of SHA-256 over the word list in use (a missing list counts as the model's own), the own words (with the own list only), the threshold, the most labels and the program, as saved (not as their defaults, so a later version with other defaults tags nothing again). The name, the pause, the model (part of the row's key) and the time limit are left out, so renaming, pausing, moving or a longer time limit tags nothing again. A row is **current** for a tagger only when its hash is the tagger's. A NULL hash (made before album version 6) is never current (owner's decision on #305, which overrides #289's "nothing is tagged again on upgrade": older results need not be kept compatible), so those photos count as not tagged yet and are tagged again once Start tagging is pressed, keeping their old results shown until then. A photo whose row for an active tagger is not current needs work **at once**: there is no "Tag again" action. The tagging bar counts it as not tagged yet, and once Start tagging has been pressed the queue tags it again with the new options. Its old row stays, and is shown, until the new run replaces it. The decision is the album's, from the hash stored in it; a computer only compares the hash of its tagger's options. Consequence: two computers that share an album and give one tagger id different options tag each other's photos again. Changing the model tags again too, because the model is part of the key.

Terms used below:

| Term | Meaning |
|---|---|
| Active tagger | A tagger that runs now (above). |
| Not working | The set of taggers whose model is damaged, would not load, or kept failing. Kept in memory. A model that would not load puts every tagger that uses it in the set. |
| Eligible photo | A row of `photos` inside the open scope with `missing = 0` and `scan_error` NULL. Stills, RAW files and videos are all eligible. Rows with `scan_error`, rows with `missing = 1` and rows outside the scope are not tagged; the photo score in [Organising](05-organising.md#inputs) uses the same rule, so the same rows are not scored. A video is tagged from its poster frame, the picture [Media and scanning](03-media-and-scanning.md#the-video-handler) analyses and makes the medium thumbnail from. |

The sections below were written for the three parts; where they say "part", read the tagger with that part's id.

## The model catalogue

The catalogue is a table compiled into `owlbum-core`. It is never fetched. Adding or replacing a built-in model is a code change: a new entry, with a new id. Custom models the user added (see Custom models) are appended to it at run time from `custom.json`, as Classify models of the family `Classifier`, Match words models of the family `ClipSpecies`, or Detect models of the family `Detector` with the licence their repository states; the rules below are for the compiled-in models. An id is never reused for different files, because rows in `tags` and `vectors` are keyed by it.

```rust
pub enum Method { Describe, MatchWords, Classify, Detect, LocalProgram }   // what its taggers do
pub enum Family { Florence2, Clip, Classifier, ClipSpecies, Detector, Fake, Program }
pub enum Size { Smaller, Larger }
pub enum Licence { Mit, Apache2, Bsd3Clause }

pub struct ModelFile {
    pub path: &'static str,     // inside the repo, and inside <app data>/models/<id>/
    pub bytes: u64,
    pub sha256: &'static str,   // 64 hex characters
}

pub struct ModelChoice {
    pub id: &'static str,            // [a-z0-9-]+
    pub method: Method,
    pub family: Family,
    pub size: Size,
    pub label: &'static str,
    pub repo: &'static str,          // Hugging Face repository
    pub revision: &'static str,      // 40 hex characters: a pinned commit
    pub files: &'static [ModelFile],
    pub licence: Licence,
    pub seconds_per_photo: f32,      // typical, six-core desktop processor; shown in Settings
    pub dim: Option<u32>,            // keywords models: length of the vector
    pub keyword_threshold: Option<f32>,  // keywords models: smallest softmax share for a keyword
    pub meaning_threshold: Option<f32>,  // keywords models: smallest cosine for search by meaning
}
```

`model_bytes(m)` is the sum of `files[].bytes`. `choices_for(method)` returns that method's models, smaller first. `makes_vectors()` is true for a Match words model with `dim` and a meaning threshold: the models search by meaning can use.

Rules checked by a unit test:

| Rule |
|---|
| Ids are unique and match `[a-z0-9-]+`. |
| Every `revision` is 40 hex characters. Every `sha256` is 64 hex characters. Every `bytes` is above zero. No `path` contains `..`, a backslash, a drive letter or a leading `/`. |
| Describe and Match words each have exactly one `Smaller` and one `Larger` built-in model in version 1. |
| A keywords model has `dim` and both thresholds, each threshold strictly between 0 and 1. A describe model has none of the three. |
| The licence is one of the three listed. |
| No repository lives under `deepinsight/` or has `insightface` in its name. Their models do not allow commercial use. |

### The built-in models

| id | method | size | label | repo @ revision | total bytes | s per photo | licence | dim | keyword threshold | meaning threshold |
|---|---|---|---|---|---|---|---|---|---|---|
| `florence2-base-q8` | describe | smaller | Florence-2 base | `onnx-community/Florence-2-base-ft` @ `e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f` | 277,470,179 (277 MB) | 6 | MIT | | | |
| `florence2-large-q8` | describe | larger | Florence-2 large | `onnx-community/Florence-2-large-ft` @ `04ace74913c28d7ec94af32cee5c111a10126b6f` | 832,001,774 (832 MB) | 20 | MIT | | | |
| `clip-base-q8` | keywords | smaller | CLIP base | `Xenova/clip-vit-base-patch32` @ `6b7c523703ae26e39be4b03774966f8571c7f523` | 155,851,446 (156 MB) | 0.1 | MIT | 512 | 0.05 | 0.27 |
| `clip-large-q8` | keywords | larger | CLIP large | `Xenova/clip-vit-large-patch14` @ `c307790166907339eed5a9a53a249af534102536` | 434,215,233 (434 MB) | 0.5 | MIT | 768 | 0.05 | 0.24 |

The fifth model, YuNet and SFace, is under [Faces](#faces). The four above all use the 8-bit quantised ONNX files (`q8` in the id). The seconds-per-photo figures and the thresholds were measured with the old program's runtime on 2026-11-24. The prototype (#52) measured the base models with the Rust runtime on a four-core Intel i5-3550 without AVX2, two threads: Florence-2 base 12 to 25 s a photo (caption and objects; load 3 to 7 s), CLIP base 0.4 to 0.6 s a photo (load 6 to 11 s, most of it the 564 vocabulary prompts). That processor is far slower than the six-core reference, so the catalogue keeps the old figures until they are measured on one; the large models were not measured. The `dim` values are what these two CLIP shapes normally produce; the prototype confirms them.

### Files of each model

**florence2-base-q8**

| path | bytes | sha256 |
|---|---|---|
| `config.json` | 5432 | `d90c22ed72eb55291f183fcd9b98ebd3bd3d92bfcffb6c7f6e1606085e793525` |
| `generation_config.json` | 292 | `7b8eb17bbd6cf8a07f619ad83ae03881eff05b6b9237bab89005b40e77783c29` |
| `onnx/decoder_model_merged_quantized.onnx` | 98177697 | `f22f52f980c33df0efa15932c2f3db6d9d3595ce6387eca938b8cfe23dc4c641` |
| `onnx/embed_tokens_quantized.onnx` | 39390433 | `6b2258db1c8ee9b160576ccde3cd3814d83a2edaed0dd1c6ca9ff3c38fa62214` |
| `onnx/encoder_model_quantized.onnx` | 43651493 | `f4ad7a68f1fb875d3bcf735ea14a7021b7ba7e83baf7cf10289881b4ed6d9b85` |
| `onnx/vision_encoder_quantized.onnx` | 93746540 | `3b79d54f23f666f731549db23cb070c35a979ce19cbd9720e90e67a78dc9768c` |
| `preprocessor_config.json` | 2673 | `c892857e34a7082284983a7717717d39c9bf7e574f1f41d80d4c918c97502efa` |
| `tokenizer.json` | 2297961 | `d69dcdb2323e124ac4f800cb9863ddccea0d7bb11e16125e8df3bd60f2f8aeac` |
| `tokenizer_config.json` | 197658 | `d8e64607233cb53b619fb46664f6cad08176c26e0e8735b2d30d888364f19600` |

**florence2-large-q8**

| path | bytes | sha256 |
|---|---|---|
| `config.json` | 5460 | `226291bd5b65c932b01704838489cdc810f0f4949f182abc3de67d7a6ab3632a` |
| `generation_config.json` | 62 | `6257874d1d2fd60a5c0786253005d9dfa46f5287903fdb079ca9829ec13cf8b4` |
| `onnx/decoder_model_merged_quantized.onnx` | 257619824 | `167e7807fb1e5b8d693138f84bc81e1368ea11833264131c1ea96eafc9d13222` |
| `onnx/embed_tokens_quantized.onnx` | 52520480 | `dab1d09ab449f1302df6e439b35ec9e93fb037134bf6bed9ffeaa93a5b35d43c` |
| `onnx/encoder_model_quantized.onnx` | 152985855 | `9fe30b02cc8c2247631f8f0b9bc4d6613df1c33da0afe4087abff2f940bc2fe0` |
| `onnx/vision_encoder_quantized.onnx` | 366371802 | `0dbf2172ef1dc6fbb4da0f02498ef9e3a009bf84e8f2e0d971f39cc5b7e053ce` |
| `preprocessor_config.json` | 2672 | `3adbbeec44c2b8f41a1e97b3ab2197227fb24be1fc1779c9d0d925f4e77d6559` |
| `tokenizer.json` | 2297961 | `d69dcdb2323e124ac4f800cb9863ddccea0d7bb11e16125e8df3bd60f2f8aeac` |
| `tokenizer_config.json` | 197658 | `d8e64607233cb53b619fb46664f6cad08176c26e0e8735b2d30d888364f19600` |

**clip-base-q8**

| path | bytes | sha256 |
|---|---|---|
| `config.json` | 4524 | `493ef57ff783e42d1530c91b53469b7fdf8db8a9c1408e86998fcb7899a4f495` |
| `onnx/text_model_quantized.onnx` | 64504507 | `73baab855d406190da9faa498cfedf65f15cf309f4cc7385b7b032e6d08e5c3a` |
| `onnx/vision_model_quantized.onnx` | 89117001 | `583fd1110a514667812fee7d684952aaf82a99b959760c8d7dca7e0ab9839299` |
| `preprocessor_config.json` | 520 | `6f638fb9401a6d6296feff533ee7efe657b787c49f954f82f5906b36ef2a1b1f` |
| `tokenizer.json` | 2224119 | `f7f3b7af117d467b58374797691a6438d3e6b9e9cef800dfd5dced7f697a90cd` |
| `tokenizer_config.json` | 775 | `60ba2912bc6344c94bc16bbdec27fa1209409167b6f2fdf3cfe9e65462ea3967` |

**clip-large-q8**

| path | bytes | sha256 |
|---|---|---|
| `config.json` | 694 | `99d2f15ccaf4f72c1e4c656dc77ae0fa487696860617ea50626d3a14a018185d` |
| `onnx/text_model_quantized.onnx` | 124987663 | `6d31c7a212681c3918d78193b6b4f98c70fe540577f9a0a57fe7ba8c7439244c` |
| `onnx/vision_model_quantized.onnx` | 307001500 | `9a658de8944a2001719beabf6c5030cfe7b3dc80e85983f69fc648d6b4d7ec0f` |
| `preprocessor_config.json` | 520 | `6f638fb9401a6d6296feff533ee7efe657b787c49f954f82f5906b36ef2a1b1f` |
| `tokenizer.json` | 2224081 | `72ed5c96db5729294468543e4bc75fce14ca63f58e37300290189ba1c1e52b85` |
| `tokenizer_config.json` | 775 | `60ba2912bc6344c94bc16bbdec27fa1209409167b6f2fdf3cfe9e65462ea3967` |

The two CLIP models share one `preprocessor_config.json` and one `tokenizer_config.json`.

The prototype (#52) ran the base models' files as they are in the Rust runtime, so the lists stand; the large models are the same exports of larger weights. A different export would change the file lists, and with them the byte counts, hashes and the ids.

## Model files on disk

| Item | Location |
|---|---|
| A model's files | `<app data>/models/<id>/<file.path>`. The layout mirrors the repository, so ONNX files sit in `onnx/`. |
| A partial download | `<app data>/models/<id>/<file.path>.part` |
| The verified marker | `<app data>/models/<id>/verified.json` |

`verified.json` records what Owlbum has hashed: `{ "revision": "<40 hex>", "files": { "<path>": { "bytes": n, "mtime_ms": n, "sha256": "<64 hex>" } } }`. It is written with a temporary file and a rename.

### Install state

A model is in exactly one state. Working it out reads file sizes and times only, so it is quick.

| State | Rule | Can be chosen |
|---|---|---|
| `absent` | The folder does not exist, or holds none of the catalogue's files and no `.part` file. | No |
| `partial` | Some files are missing, or a `.part` file exists, and no file is known to be damaged. | No |
| `unverified` | Every file is present with the catalogue's size, but a file has no marker entry, or its size or modified time differs from its entry, or the marker's revision differs. | No |
| `checking` | An `unverified` model is being hashed. | No |
| `ok` | Every file is present, has the catalogue's size, and matches its marker entry (size, modified time, and the catalogue's SHA-256). | Yes |
| `damaged` | A file has the wrong size, or failed its SHA-256 check. | No |

A model becomes `ok` only after every file's SHA-256 has been computed and matched. Hashing 832 MB takes a few seconds, so it is not repeated on every start: the marker carries the result, and the size and modified time say whether the file has been touched since.

An `unverified` model is hashed in the background the first time `tagging_models` sees it. It then becomes `ok` or `damaged`. Files that fail are deleted, so "Download again" fetches only those.

### Verification after a failed load

When a model fails to load, every present file is hashed again whatever the marker says. A file whose size or SHA-256 differs is deleted and its marker entry removed. The model then reports `damaged` or `partial`, its part joins the not-working set, and Settings offers "Download again". If every file passes, the files are sound and the fault is elsewhere: the part still joins the not-working set, and the load error is written to the log.

### Removal

`tagging_remove(model)` cancels that model's download if one is running, deletes `<app data>/models/<id>` with everything in it, and drops the taggers that use it from the list (and a search-by-meaning pick among them). If the model is loaded it is unloaded first. Results already in album databases are kept.

## Model download

One download runs at a time, on its own thread. It never runs unless the user chose Download and confirmed.

### Allowed hosts

A URL may be fetched only when all of these hold:

| Rule |
|---|
| It parses, and its scheme is `https`. |
| It has no explicit port. |
| It has no user name and no password. |
| Its host, lower-cased, is `huggingface.co`, or ends in `.huggingface.co`, or ends in `.hf.co`. |

| URL | Allowed |
|---|---|
| `https://huggingface.co/x/resolve/abc/model.onnx` | yes |
| `https://cdn-lfs.huggingface.co/...` | yes |
| `https://cas-bridge.xethub.hf.co/...` | yes |
| `https://cdn-lfs.hf.co/...` | yes |
| `http://huggingface.co/x` | no |
| `https://huggingface.co.evil.com/x` | no |
| `https://evilhuggingface.co/x` | no |
| `https://huggingface.co:8443/x` | no |
| `https://user:pw@huggingface.co/x` | no |

### Redirects

The HTTP client follows no redirect by itself. Owlbum follows them by hand, at most 5 hops. Every hop's URL must pass the allowed-hosts rule. The `Range` header is sent on every hop. No cookie and no credential is ever sent.

### Algorithm

```text
download(model):
  total = sum(files.bytes); received = 0
  for each file f, in catalogue order:
    if cancelled: stop with "Download cancelled."
    target = <dir>/<f.path>
    if target exists with size f.bytes:
      if its marker entry matches, or sha256(target) == f.sha256:
        write its marker entry; received += f.bytes; report; continue
    delete target
    download_file(f)
  state is now ok

download_file(f):
  part = target + ".part"; create the parent folders
  have = size(part), or 0; if have > f.bytes: delete part; have = 0
  received += have; report
  if have < f.bytes:
    url = https://huggingface.co/<repo>/resolve/<revision>/<f.path>
    res = get(url, Range: "bytes=<have>-" when have > 0)
    if have > 0 and res.status is 200 or 416:        // the server ignored or refused the range
      delete part; received -= have; have = 0
      if res.status is 416: res = get(url)
    if res.status is not 200 or 206: fail "Hugging Face answered <status> for <path>."
    if res.status is 206 and its Content-Range does not start at <have>: delete part; fail the same way
    copy the body to part (append when have > 0), in chunks:
      received += chunk length; report
      if cancelled: stop with "Download cancelled."          // part is kept
      if more than f.bytes have arrived: stop reading         // the check below fails it
      if no byte arrives for 60 s: fail "The download stalled. Try again."   // part is kept
      on a write error: fail (see wording)                    // part is kept
  if size(part) != f.bytes or sha256(part) != f.sha256:
    delete part; fail "<path> did not pass its check (wrong size or SHA-256); it was deleted. Try again."
  flush part to disk; rename part to target; write its marker entry
```

A file found already complete is hashed unless its marker entry already vouches for it. Nothing is trusted on size alone.

### Resume and cancel

A cancelled or failed download leaves its `.part` files. The next download of the same model continues them with a `Range` request. `tagging_download_cancel()` stops the download and returns only after it has stopped. Cancel is not an error and leaves no error text. Closing Owlbum cancels a running download the same way.

### Progress

`download_progress { model, received, total, error, finished }` is emitted at most 10 times a second while bytes arrive, and once when the download ends, with `finished: true`. `received` can go down when a server ignores a range. The last event is sent once Owlbum has room for the next download, so the page may start one from it. On it, `received == total` with `error` null means installed, and a non-null `error` means failed. After a cancel the page learns the state from the reply to `tagging_download_cancel` and re-reads `tagging_models`.

### Error wording

A failed download is reported as "Couldn't download {label}: {reason}" in `download_progress.error` and in `tagging_models().error`, with code `download_failed`. Starting another download clears it.

| Cause | Reason text |
|---|---|
| A status other than 200 or 206 | "Hugging Face answered {status} for {path}." |
| A redirect to a host that is not allowed | "Download host not allowed: {host}" |
| A redirect with no `Location` | "Hugging Face sent a redirect without a location." |
| More than 5 redirects | "Too many redirects from Hugging Face." |
| No connection, DNS failure, TLS failure | "Couldn't reach Hugging Face. Check the internet connection and try again." |
| No bytes for 60 s | "The download stalled. Try again." |
| The disk is full | "Not enough disk space for {path}. Free some space and download again." |
| Any other write error | "Couldn't write {path}: {system message}" |
| Wrong size or hash | "{path} did not pass its check (wrong size or SHA-256); it was deleted. Try again." |

Errors returned by the commands themselves:

| Command | Code | Message |
|---|---|---|
| `tagging_download`, `tagging_remove` | `no_such_model` | "No such model." |
| `tagging_download` | `download_busy` | "Another model is downloading. Wait for it, or cancel it." |
| `tagging_tagger_add`, `tagging_tagger_update` | `tagger_invalid` | The sentence of the check that failed, for example "A tagger needs a name." or "Choose a model that can do this." (`details.field` names the field; see Taggers) |
| `tagging_tagger_update`, `_remove`, `_move`, `_pause`, `_meaning` | `no_such_tagger` | "That tagger is not in the list." |
| `tagging_tagger_meaning` | `tagger_invalid` (field `meaning`) | "Search by meaning needs a Match words tagger whose model keeps vectors." |

## The runtime

### What runs the models

Models run in ONNX Runtime through the `ort` crate, on the processor only. No graphics card is used in version 1. Text is turned into tokens by the `tokenizers` crate, from each model's own `tokenizer.json`.

Owlbum drives `ort` directly (`owlbum_core::tagging::onnx`): CLIP is two sessions and a tokenizer, and Florence-2 is four sessions (vision encoder, token embedder, encoder, merged decoder) with a token loop written in Owlbum, which gives sampled captions, the deadline check between steps and the raw `<OD>` labels this document needs. The prototype (#52) chose this over `usls`: `usls` pins its own `ort` and fetches model files through its own hub client, and Owlbum needs neither. The code sits behind one trait, `TagBackend` (see Tests), and the rest of Owlbum does not know what runs the models.

The merged decoder is driven as `transformers.js` drives it: the first step has `use_cache_branch` false and empty caches; the encoder's cached keys and values from that step are kept for every later step. The model's own `generation_config.json` sets `no_repeat_ngram_size` 3, and Owlbum applies it to greedy and sampled captions alike (without it greedy captions repeat themselves); its `num_beams` 3 is not used. The prompts read from the pinned files are the ones this document expects, and CLIP base gives vectors of 512 numbers.

The runtime never touches the network. It is given a folder of local files and nothing else.

### Threads

| Work | Thread |
|---|---|
| The queue, model loading and unloading, every picture run, Regenerate | The one tagging thread, created the first time it is needed. |
| Turning search text into a vector | The blocking-pool thread of the `search_meaning` command, using the loaded text session. |
| Downloading and hashing model files | One download thread. |
| Writing results | The album's writer thread, by message. |

Search text is the one model run that does not happen on the tagging thread. A describe run takes many seconds, and a search must not wait behind it. ONNX Runtime allows several threads to run one session at once, so the search runs the CLIP text session directly. A lock around the loaded models stops the tagging thread unloading a model while a search is using it.

Loading is still the tagging thread's work. When the active keywords model is not loaded (tagging has not reached it yet, or it was unloaded after five idle minutes), `search_meaning` queues a load on the tagging thread, which runs it after the run in hand and before the next photo, as Regenerate is queued, paused or not. The 15 s limit for the search text counts the wait and the load; past it the search answers `unavailable`.

### Session options

| Option | Value |
|---|---|
| Intra-op threads | `max(1, floor(logical processors / 2))` |
| Inter-op threads | 1 |
| Execution mode | Sequential |
| Execution provider | CPU |
| Graph optimisation | The runtime's default level |

Every session uses these. A search that arrives during a describe run briefly uses the other half of the processors.

### Loading and unloading

Models are loaded by id, each at most once, whatever number of taggers use it.

```text
load(model):            // only when no loaded model has this id
  if the model's state is not ok: fail "{label} is incomplete ({paths}). Download it again."
  describe: open the vision encoder, the token embedder, the encoder and the merged decoder;
            read the tokenizer; read the image settings and task prompts from preprocessor_config.json
  keywords: open the vision and text sessions; read the tokenizer and preprocessor_config.json;
            embed the 564 vocabulary prompts (see Keywords); check every vector has length model.dim
  CLIP species model: open the image encoder and check its shapes (its lists are made ready
            before a tagger's first photo, see "Other lists" under Taggers)
  the whole load has 180 s; after that it fails
```

A failed load leaves the model unloaded, runs the verification above, and puts every tagger that uses it in the not-working set. A loaded model is unloaded when:

| Event |
|---|
| No active tagger uses it any more. |
| The model is removed, or found damaged. |
| A run on it timed out or panicked (the next run loads it again). |
| The tagging thread has had nothing to do for 5 minutes. |
| No album has been open for 5 minutes. |
| Owlbum closes. |

When an album opens and a keywords model is active, that model is loaded before the first photo is tagged, so the first search does not wait.

If the runtime itself cannot start (for example its library cannot be loaded), both parts join the not-working set and `problem` reads "The model runtime would not start: {reason}".

### Memory

A loaded model holds roughly its file size in memory, plus working memory during a run. The planning figures are: Florence-2 base about 0.5 GB, Florence-2 large about 1.5 GB, CLIP base about 0.3 GB, CLIP large about 0.7 GB. These are estimates until the prototype measures them. The rules that keep memory in check are: each model loaded once, one photo at a time, unload after 5 idle minutes, and pictures passed to a model at the model's own small input size.

### Timeouts

Every model run has a time limit.

| Run | Limit |
|---|---|
| Model load, including the vocabulary vectors | 180 s |
| Caption (tagging or Regenerate) | 120 s |
| Object detection | 120 s |
| Keywords and vector for one picture | 30 s |
| Species for one picture (a custom model) | 30 s |
| Search text to vector | 15 s |

A running thread cannot be killed, so a limit is enforced in three steps:

1. **Between steps.** Florence-2 writes one token per decoder run. The deadline is checked before each one, so a slow caption stops cleanly within one step.
2. **Inside a run.** A watchdog asks ONNX Runtime to end the run in progress when the deadline passes. `ort` exposes this through its run options; the prototype confirms it for the pinned version.
3. **Stuck.** If the run has not returned 30 s after it was asked to end, the tagging thread is written off. A new tagging thread is started with empty slots. The stuck thread is left to finish or not, and its result is ignored. A watchdog thread checks this: a stuck photo run counts as a timeout (a `failed` row "Tagging this photo took too long." and one loss), a stuck load puts the taggers of that model in the not-working set, and a stuck Regenerate answers `tagging_timeout`. When Owlbum closes, it waits at most these 30 s for the run in hand and then leaves the thread behind. (The prototype saw a run end within about half a second of its deadline through the run options.)

What a timeout does:

| Where | Result |
|---|---|
| Tagging a photo | A `failed` row for that photo and model with the error "Tagging this photo took too long." The model is unloaded. It counts as one **loss** for the tagger (see The broken-model rule). |
| Regenerate | The command fails with code `tagging_timeout`: "{label} took too long. Try again." The old sentence stays. The model is unloaded. |
| Search text | `search_meaning` returns no extra matches, and the timeout is logged. |
| Model load | The load fails, with everything a failed load does. |

## How results are derived

Where this section fixes a detail (how a caption is cleaned, how keywords are scored), the aim is that Owlbum produces what the old program produced from the same model files. The prototype compares the two on the fixture album.

### The picture given to a model

Every model is given the photo's **medium thumbnail**: the upright 1600 px JPEG. The tagging thread asks the thumbnail cache for it, and the cache makes it if it is missing, so pruning the cache never stops tagging. A video is tagged from the thumbnail of its poster frame; a video with no poster frame (no codec installed) has no thumbnail and gets the failed row below. A stored edit is ignored: the model sees the photo as it is in the file.

If the thumbnail cannot be made or decoded, each active model gets a `failed` row with the error "Couldn't read the photo."

Each model then resizes and normalises the picture as its own `preprocessor_config.json` says (size, resampling, mean, standard deviation). Florence-2 squashes the picture to its square input. CLIP resizes the shorter side and crops the centre.

### Description (Florence-2 caption)

```text
florence_task(image, task, max_new_tokens, sampling):
  prompt   = task_prompts_without_inputs[task]        // from preprocessor_config.json
  features = vision_encoder(preprocess(image))
  inputs   = concat(features, embed_tokens(tokenise(prompt)))
  memory   = encoder(inputs)
  ids      = generate(decoder, memory, max_new_tokens, sampling)   // deadline checked each step
  return decode(ids, keep special tokens)

caption(image, sampling):
  text = florence_task(image, "<MORE_DETAILED_CAPTION>", 100, sampling)
  remove "<s>", "</s>" and "<pad>"
  remove every remaining tag: each match of the pattern <[^>]*>
  trim white space
```

| Setting | Value |
|---|---|
| Task token | `<MORE_DETAILED_CAPTION>` |
| Token limit | 100 new tokens |
| Prompt text | Read from the model's files, never typed into Owlbum. For the pinned models it is expected to be "Describe with a paragraph what is shown in the image."; the prototype confirms it. A model whose file has no prompt for the task fails to load. |
| Tagging | **Greedy**: at each step the likeliest token is taken. The same picture always gives the same sentence. |
| Regenerate | **Sampled**: temperature 0.7, then one token drawn at random from the 50 likeliest (`top_k = 50`). Each run can give different words. |
| Stop | At the end-of-sentence token, or at the token limit. |

An empty caption during tagging is stored as a `done` row with a NULL description. An empty caption from Regenerate is an error (see Regenerate).

### Objects (Florence-2 object detection)

A second generation runs on the same picture, reusing the vision features: task `<OD>`, 256 new tokens, always greedy. The expected prompt is "Locate the objects with category name in the image."

```text
text = florence_task(image, "<OD>", 256, greedy), with "<s>", "</s>" and "<pad>" removed
labels = []
for each match of  ([^<]+)?<loc_N><loc_N><loc_N><loc_N>  in text:      // N is a number
  label = the captured text if there is one, else the previous match's label
  labels.push(label)

counts = empty map
for l in labels:
  label = lower_case(trim(l)); if label is not empty: counts[label] += 1
objects = the pairs {label, count}, sorted by count descending, then by label ascending (code-point order)
```

There is no threshold and no limit. Labels are always lower case. Where each object is, is kept too: see Boxes.

`describe` for one photo is the greedy caption followed by object detection. Both must succeed for the row to be `done`.

### Object detectors (D-FINE)

The Objects job offers `onnx-community/dfine_s_coco-ONNX` at revision `a3cf03147a9b86c78475139115c8ac142577352d` (#342). Its full ONNX file is 41,535,197 bytes, SHA-256 `cd8a49a945feda6d28c6304ae8ae85c2759ba1d78a5a83a22c5ce8db82ef7238`; config and preprocessor bring the download to 41,542,297 bytes. No quantized alternative is claimed tested. The converter links to `ustc-community/dfine-small-coco`, whose model card states Apache-2.0. For this exact checked repository/revision only, that is the licence fallback; the card explains its original-model source. Other models still need their own stated licence.

Supported Hub or local folders have `model_type=d_fine`, focal scores, contiguous named labels and the checked RT-DETR image preprocessing layout. RGB is stretched to the configured width/height (640×640 for this pin), bilinear, rescaled by 1/255, without padding, normalization or crop. The native runner requires one float image input, named float outputs `logits` and `pred_boxes`, and shapes matching the configured query/label counts. Unsupported layouts get a reason before use where metadata can establish it, or a load refusal when checking the ONNX graph.

Focal logits become sigmoid scores. As in the model's focal postprocessor, rank query/class pairs globally, with stable ties, retaining at most the query count and the configured object limit. There is no softmax or NMS in the model's own step; [The second look](#the-second-look) says what happens to two boxes on one thing. Default threshold is 0.5, default limit 100 objects (the form says Most objects to keep). Centre/size boxes become normalized left/top/width/height boxes, clipped to the picture; empty boxes are ignored. Damaged shapes or non-finite output refuse the run, preserving a previous result during explicit regeneration. Labels use Owlbum's common object terms (motorbike → motorcycle, aeroplane → airplane, sofa → couch, pottedplant → potted plant, diningtable → dining table, tvmonitor → tv).

A Detect row has no caption or keywords: its object counts use the normal object search, and its scored boxes use the shared regions table. It follows fast-job scheduling and the keywords time limit (30 seconds), cancellation, exact-copy propagation, information and full regeneration. Test on this photo works before Start tagging. Boxes appear in the preview and viewer (#345). The preview and viewer can also correct the boxes (#330). Actual-model contract checks use generated input; album speed/quality figures remain pending, with no invented bars.

### The second look

Owner's feedback on 0.2.25 (#359): a crocodile was found as a sheep. D-FINE knows 80 names and must give one of them, so whatever is not among them gets a wrong one: crocodile becomes elephant or sheep, whale becomes cow, coyote becomes bear. So a CLIP model looks at each box again, when one is on this computer (`tagging/second_look.rs`). It is the model of Tags, the smaller one first; nothing more is downloaded for it, and without one the detector works as before.

**One name for each thing.** With or without CLIP, boxes with the same name that share 0.7 of their joint area are one thing, as are boxes with different names that share 0.85; the surer one stays. A person is never one with a thing (a rider and a horse). The counts are made after this.

**The look.** The box's part of the picture is cut out as a square, 1.1 times the box's longer side, with grey where the picture ends. CLIP compares it with the 418 names of `tagging/objects.txt`: the detector's 80 first, then animals, plants, food, vehicles and things that it has no name for. The cosines times 100 go through a softmax, which gives each name a share.

| What CLIP says | What happens |
|---|---|
| Another name has a share of 0.5 or more; 0.7 when the detector was 0.9 sure | The box gets that name, with the share as its score |
| The detector was less than 0.7 sure, and 40 names or more fit better than its own | The box goes |
| Anything else | The box stays as it was |

Left alone are people, a box that would get the name person, pictures of a box under 64 pixels, names that are not among the 80 (a detector of the owner's own choice), and all boxes after the 40 surest. The list has no names that CLIP gives to almost anything small or patterned, such as ring, key, sock and flag.

**Taggers.** The hash of an Objects tagger's options ends in `-look1` while a CLIP model is there, so objects are found again once after this update and once after the first CLIP model is installed, when tagging is started. Which CLIP model it is does not count. A box a person checked, drew or renamed stays as it is. When the CLIP model cannot be loaded, the tagger counts as not working.

**Tried so far.** On 2026-12-14, on an album of real photos with `clip-base-q8`: of 1,146 boxes that were not people, 130 got another name, of which about 4 looked wrong, 157 went, nearly all of them wrong finds, and 132 were too small to judge. The names and the limits were chosen on that same album, so others may do a little worse. A photo takes 0.2 to 0.5 seconds longer on that computer.

### Faces

Owner's feedback on 0.2.22 (#354): find any human face, put a box around it, let the owner name it, then search by that name. It is the first part of #338. Feedback on 0.2.23 (#356) added the second: once somebody is named, Owlbum says which other faces look like them. It only suggests; a face gets a name when a person gives it one.

**Turning it on.** Faces is a job in Settings → Photo tagging, off until it is picked. While no tagger finds faces and a photo has none, the People section of the details says so, with a link that opens those settings.

**The model.** YuNet, `face_detection_yunet_2023mar.onnx` (232,589 bytes, SHA-256 `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4`) from `opencv/face_detection_yunet` @ `3cc26e7f1014a5ee5d74a42acee58bafc9d0a310`, MIT, finds the faces and five points on each. SFace, `face_recognition_sface_2021dec.onnx` (38,696,353 bytes, SHA-256 `0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79`) from `opencv/face_recognition_sface` @ `3d7082438a6e4551e840c9b2bb60b71e8da4b524`, Apache-2.0, makes 128 numbers of each face, and two faces of one person give numbers that are alike. Both were trained on pictures gathered for research; the card and Change model say so. The two are one model in the catalogue, `yunet-sface`, with a source for each file (`ModelChoice::source`), so one download gets both. A tagger made by 0.2.23 named the model `yunet-2023mar`; it is read as `yunet-sface`, waits until that is downloaded, and then looks at every photo again. The tagger always has the id `faces`.

**The run** (`tagging/yunet.rs`). The input is 640 × 640, blue first, 0 to 255. The model looks at the whole picture scaled to fit, then, when the picture is larger than that, at 640-pixel parts of it at full size that overlap by at least 160 pixels, so that small faces are found too. Last it looks at the whole picture scaled to 256 pixels, because it misses a face that fills its input, as in a portrait. A box's score is the square root of its class score times its object score; 0.7 is needed. Boxes that share more than 0.3 of their joint area are one face, as is a box with more than 0.7 of itself inside a surer one (half a face at a part's edge). The surest 100 are kept. SFace then looks at each one (`tagging/sface.rs`): the face is turned and scaled so that its five points lie where the model expects them in a 112 × 112 picture, and the 128 numbers are scaled to length 1.

**What is stored.** One region per face: kind `face`, origin `model`, state `found`, label `face` (the page gets no name). The tagger's `tags` row counts them as the object `face`, so `object:face` and `object:face>=2` search for them. Nobody is added to People. The numbers go into `face_vectors` beside the box, and are deleted with it. They stay in the album's `.owlbum` folder: they are never written into a photo, an `.xmp` file or a saved copy.

**Naming** (`regions::naming`, `photo_face`, and `photo_faces` for several faces at once, all of them or none; [the card](04-browsing.md#object-boxes)). Each is one album Undo step, which also puts People back.

- `name`: the region gets the name and becomes the person's (state `confirmed`). The name takes the album's spelling when the album has it in another case, and joins the photo's People in the same transaction, so the People filter, `person:` and the People written into copies follow. The name the face had before leaves People, unless another face on the photo has it.
- `unname`: the face stays, without a name. The name leaves People as above.
- `not_a_face`: the box goes and is not found again at that place, by any model. Its name leaves People as above, and it no longer counts as a `face`.
- `not_person`: this is not the person suggested. That name is not suggested for this face again (`face_refusals`); another may be.

A face a person named or refused is kept when the photo is tagged again, and the same face is not stored beside it. Taking a name out of People in the details leaves its face without one.

**Who it might be** (`regions/likeness.rs`, #356). A face is compared with the named faces of each person, at most the 60 newest, by the cosine of their numbers. How like a person it is, is the mean of the three closest. The percentage is `100 / (1 + exp(-14 × (cosine - 0.40)))`, kept within 1 and 99. It says how alike the faces are; it is not a measured chance, and the page says that it is a guess.

- A person at 50% or more is a suggestion, the likeliest one only. Somebody already named on another face of the same photo is not suggested, nor is a name refused for this face.
- Nothing is computed in advance and no suggestion is stored, so a name given to one face counts for all the others at once.
- Faces that look like nobody named are put together with faces like them: each joins the group whose mean it is closest to, when it is at least as alike as the Faces page's slider asks, on the same percentage as the suggestions (the cosine where the formula above gives that percentage). The slider goes from 50% to 99% and starts at 80%, a cosine of about 0.5 (#361). Nothing about the groups is stored: they are made again each time the page reads the faces. At most 5,000 faces are grouped.
- Only numbers of the same model are compared. A named face that another program marked, or that 0.2.23 found, has none until the tagger finds it again.

**The picker** (`photo_face_people`, `PersonPicker.tsx`) lists everybody in the album, the likeliest first with the percentage after the name, then those with no percentage, the most used first. Typing narrows it by the starts of words, as in People, and a name nobody has yet can be typed. Tab reaches the names, and Enter takes the one with the focus or saves what was typed.

**The Faces page** (`album_faces`, `features/faces`) opens from More > Faces and shows every face in the album as a cut-out. Hidden photos are left out.

| Section | Holds | What can be done |
|---|---|---|
| People | One stack per person named, with their largest face on top and the number of their photos; those with most photos first, 24 at first (#358) | Open it |
| Is this Ann? | One per person suggested, the surest faces first | "Yes, these 48 are Ann" names the faces shown, never those behind "Show more"; a check or an `x` on one face says yes or no to it |
| The same person? | Faces that look alike and like nobody named, as alike as the slider above them asks: "Group faces that look at least 80% alike", with the number of groups (#361) | Name them…; the slider |
| Not recognised | The rest | Name one, or Not a face |

**A person's photos.** An opened stack takes the place of the sections, until All faces or Escape. It shows every photo of that person, the newest first, with the face outlined; under each are This is somebody else… and an `x` that takes the name away. Photos that have the name under People but no face marked follow under a line that says so (`AlbumFaces.faceless`). A click opens the photo, and Show in the grid filters the grid by the person.

**Changing a person's name** (`album_person_rename`, `info/rename.rs`, #359). **Rename…** on a person's page gives them another name everywhere at once: under People on every photo that has it, hidden ones too, on every face with the name, and on the faces said not to be theirs. The dialog says on how many photos. A name that only changes its capitals is a new spelling. When the new name is somebody else in the album, the dialog says that the two become one person, and they do, in the spelling the album has. It is one Undo step, which takes the two apart again. A person in the grid's filter stays in it under the new name. Photo files are not changed: a name that a file itself holds comes in again when that file changes and is read again.

The first 30 people and groups are drawn, and more on request. Every face also has Show the photo. Clicking faces picks several, also from different sections, to name or refuse together; a line over the groups says so. A picked face has a thick ring in the selection colour, a tint over it and a tick in its corner; pointing at a face that can be picked shows the empty ring (#361). Picks stay when the slider groups the faces again. Each act is one Undo step.

**The slider** (`faces.alike`, #361) sorts the faces again 300 ms after it last moved, and keeps its place as a setting for every album.

**Delete face data…** on that page takes the Faces tagger away, then deletes every face a model found, named or not, with its numbers and refusals (`album_faces_delete`, with SQLite's `secure_delete`). People keep their names on the photos. It cannot be undone, and says that Owlbum's own backups of the album keep theirs until newer ones replace them.

**With the file's own faces.** A face the file names (see [Boxes](#boxes)) and a face found at the same place are shown once, as the file's. The file's cannot be changed here. Names given in Owlbum are written as People; face regions are not written to files.

**Tried so far.** On 2026-12-13, on drawn faces only: the three in one picture, 300, 90 and 40 pixels wide, scored 0.90 to 0.91, and a close-up was found with its face filling 30% to 83% of the width (0.92 down to 0.77). Without the look at 256 pixels a close-up was missed. 24 of Windows' own wallpapers gave no face. Photographs of people came later, below.

**Measured** (2026-12-13, one person's album of 541 photos with 544 faces, 42 of them named, in which one person is most of the faces; so this is a check, not a benchmark). Two faces of one person had a median cosine of 0.52 and two of different people 0.11. Of the 42 named faces, 41 came out closest to the right person. The best scores of the faces without a name fell into two heaps with the gap between 0.35 and 0.45, which is why 50% is at 0.40. The tagger took about 0.25 seconds a photo.

**Not built** (#338): other face models, writing face regions into files, and deleting face data from backups.

### Keywords and the vector (CLIP)

```text
LOGIT_SCALE  = 100
MAX_KEYWORDS = 12

at load:
  for each word w of the vocabulary, in order, in batches of 64 with padding and truncation:
    vocab[w] = unit(text_model(tokenise("a photo of " + w)))

for one picture:
  v       = unit(vision_model(preprocess(image)))          // length model.dim
  sims[i] = dot(v, vocab[i])                               // cosine: both are unit length
  top     = max(sims)
  p[i]    = exp(100 × (sims[i] − top)) / Σ_j exp(100 × (sims[j] − top))     // softmax over all 564
  keywords = the pairs {label: word[i], score: p[i]}
             with p[i] >= model.keyword_threshold
             sorted by score descending, then by vocabulary position
             cut to the first 12
  return { keywords, vector: v }

unit(x) = x / sqrt(Σ x²); a zero length is treated as 1
```

- The vocabulary is the fixed list of 564 words in the appendix. Every entry is lower case, so **keywords are always lower case**.
- `score` is the word's share of the softmax, between 0 and 1. With a threshold of 0.05 at most 20 words could pass; the cap is 12.
- A picture can have no keywords. It is still `done`, and it still has a vector.
- Before a vector is stored it is checked: its length equals `model.dim`, every number is finite, and its length is not zero. A vector that fails is a `failed` row with the error "The model returned an unusable vector."
- Changing the vocabulary affects only photos tagged afterwards. The vector does not depend on the vocabulary.

### Text for search by meaning

The search text is given to the CLIP text model as typed, with no "a photo of" in front, truncated to the model's token limit. The result is made unit length. The last 32 text vectors for each model are kept in memory, so repeating a search costs nothing.

### Boxes

Issue 330. The album's table `regions` ([Data](02-data.md#schema)) says where things are in a photo. One table serves every kind of box: what a model found, and later boxes read from a file, drawn by a person, and faces. Florence-2, D-FINE and Local programs write object regions, and Look closer writes part regions. Each displayed tagger section returns the boxes of its shown result, including the old result while another model is waiting. The preview and viewer draw them through the current edit, with an equivalent selection list in Details (#345).

- **Coordinates.** `x`, `y`, `w` and `h` are fractions (0 to 1) of the **upright picture before any edit**, from its top left corner. That is the picture the models are given, and the one `photos.width` and `height` describe.
- **Florence-2.** The four numbers after a label are left, top, right and bottom, from 0 to 999. Each is the middle of its step: `(N + 0.5) / 1000`. A box with no width or height is left out, though its object still counts. Florence-2 gives no score.
- **Look closer** (kind `part`). For each label the tagger keeps, when the part scored it better than the whole picture did, the part is stored as a box with that label and score. Labels decided by the same part have the same box; a label the whole picture scored as well has none, as the part did not decide it. A part says where the model looked, not where the thing ends: it is drawn, with a dotted line, only while its label is pointed at, is listed under "Where it looked closer", counts as no object, and cannot be moved, renamed or removed. Labels and scores are the same as before parts were kept. Photos already tagged with Look closer have no parts until they are tagged again; nothing is tagged again by itself.
- **Faces a model found** (kind `face`, origin `model` or `person`). See [Faces](#faces).
- **Named faces from the file** (kind `face`, origin `file`; `regions::faces`). An MWG Face region with a name in the photo's own XMP packet or its sidecar gives a box with that name, under the read-back rules of [Data](02-data.md#info-that-travels-with-the-files): the first packet fills in, a packet that changed later replaces the file's faces, and one with no faces changes nothing. The region's `Area` is the middle and size as fractions of the **stored** picture, as the MWG guidelines have it, so the EXIF orientation turns it upright. A box is left out, and its name still read, when `AppliedToDimensions` is missing or its shape is more than 1% off the stored picture's (the file was cropped or turned since, or its program measured another way), when the area is not in fractions, or when its middle is outside. A face is shown while its person is among the photo's People, so removing the name hides the box and Undo brings it back. Details lists them under People as "Faces". They count as no object, and cannot be moved, renamed or removed; nothing is written back to the file. The table's `person_id` is who the name was when it was read and is not kept up to date; the name is what counts. **Not caught:** a picture that was flipped, turned upside down, or cropped to the same shape while its regions stayed as they were gives boxes in the old places. Owlbum writes such files itself: Save and Save as… keep another program's regions unchanged. After Save the album's own boxes are right, as they moved with the pixels; a flipped copy read into an album shows them wrong. Only made-up files have been tested so far.
- **What a person says about a box** (`regions::corrections`, `photo_object_box`; [the card](04-browsing.md#object-boxes), #354). Each is one album Undo step.
  - `confirm`: the row becomes the person's (origin `person`, state `confirmed`) and keeps its tagger, model and score. It is no longer replaced when the photo is tagged again, and a detection by **any** tagger or model with the same label and at least half intersection over union is not stored beside it. `unconfirm` gives it back (origin `model`, state `found`).
  - `remove`: the row is kept, hidden (origin `person`, state `removed`), and the same tagger and model's detection with that label and place is skipped from then on.
  - `update` (rename or move): the old row is hidden as for `remove`, and a new person's row with no tagger takes its place. `draw` makes such a row.
- **Counts follow** (#354; until then a tagger's counts were kept apart from corrections). When a person confirmed or removed a box of a label, that label's count for the tagger is the number of its boxes left, and a label with none left is gone from the details and from search (`regions::counted`). A label nobody judged keeps the model's own count, which can be higher than its boxes. Boxes a person drew, renamed or moved count as that object in search, under the tagger id `person` in `photo_labels`. `tags.objects` keeps what the model said.
- **With the row.** The boxes a tagger and model found are replaced, copied to copies of the picture, and dropped with their `tags` row, in the same transaction.
- **Saving an edit into the file** makes the edited picture the photo. The transaction that stores the new file moves every box through the edit (flip, turn, straighten, crop) and cuts it to the new picture. A box that a straighten tilted becomes the upright box around it, so it grows a little. A box whose centre was cropped away is deleted. When the edit or the old size is not known, which only a damaged save record can cause, all the photo's boxes are deleted.
- **A save while the photo is being tagged.** When the file key is no longer the one the run began with, the results are stored without boxes.
- **Photos tagged before version 9** have no boxes until they are tagged again. Their counts were already stored, so `object:dog>=2` ([Organising](05-organising.md#query-words-in-the-search-box)) finds them.

### What is stored

For each photo and each active tagger, one row of `tags`, keyed by (photo, tagger id, model id), with the tagger's name of the moment in `tagger_name` and the hash of its options in `options_hash` (see Taggers):

| Column | Describe row | Match words or Classify row |
|---|---|---|
| `status` | `done` or `failed` | `done` or `failed` |
| `description` | the sentence, or NULL | NULL |
| `objects` | JSON `[{label, count}]`, NULL when empty | NULL |
| `keywords` | NULL | JSON `[{label, score}]`, NULL when empty |
| `error` | the message, on `failed` only | the message, on `failed` only |
| `made_at` | milliseconds since the epoch | the same |

A Detect row uses the Describe column for `objects` and the error/status columns, with NULL description and keywords; it stores scored boxes in `regions`. It never stores a search vector.

A `done` Match words row of a model with `dim` (CLIP) always has a row in `vectors` with the same photo id and model id, written in the same transaction: `dim` and `dim × 4` bytes of little-endian float32. Two taggers on one model share its vector row.

Rows for models and taggers that are no longer chosen are kept. Switching back to an earlier model costs no tagging.

**The search index and the label table.** The columns `tag_description`, `keywords` and `objects` of the `search` table, and the rows of `photo_labels` that the keyword and object filters read (one row per keyword or object, lower case), do not depend on this computer's settings, because the album can move. For each tagger id they use its **newest `done` row** (largest `made_at`) of any model, as [Data](02-data.md#schema) says; each `photo_labels` row names the tagger it came from (`colour` for the colour keyword). The writer thread updates both in the transaction that writes a `tags` row.

**When the picture changes.** When the scanner finds that a photo's bytes changed (a new `file_key`, because another program changed the file), the writer deletes that photo's `tags`, `vectors` and `photo_labels` rows and the boxes its models found, in the transaction that stores the new scan facts. Confirmed boxes drawn by a person stay if the dimensions keep the same shape. Hidden corrections tied to an earlier file are cleared. The ids arrive in `rekeyed` on `album_changed`. The photo is tagged again. A rename or a move keeps the `file_key`, so it keeps the rows. **Save into the file** keeps them too: it stores the new `file_key` itself, so the scan after it sees no change ([Editing](06-editing-and-file-actions.md)).

### Copies of the same picture

Two rows are **copies** when they have the same `file_key` and the same perceptual hash (`dHash`) in `analysis`. The second test is there because `file_key` reads only the first and last 16 KiB of a file, and two different uncompressed scans of the same size can share both.

| Situation | Rule |
|---|---|
| A result is written for a photo | The same `tags` row, the same boxes and the same vector are written for every copy in the album that has no current row for that tagger and model (a copy's row made with other options is replaced). `failed` rows are copied too: the same bytes fail the same way. |
| A new photo appears and a copy of it already has a row | The row is copied to the new photo at once, when it is current. No model runs. |
| Regenerate | The new sentence is written to every copy's row for that model. |
| Try failed photos again | Clearing one copy's failed row clears the others'. |
| Search by meaning | Copies appear once (see Search by meaning). |

## The tagging queue

There is one queue. It serves the open album, and it runs on the tagging thread.

### What needs work

A photo needs work when it is eligible and some active tagger has no current row for it in `tags` (see Taggers: a row made with the tagger's earlier options is not current). A current `failed` row is a row: a failed photo is not tried again until the user asks.

The queue does nothing when:

- no album is open, or the album is view-only;
- there is no active model;
- **Start tagging** has not been pressed since the album opened (owner's feedback on 0.2.4, #299). Tagging never starts by itself: the user asks for it on the tagging bar, so photos are not tagged all the time;
- tagging is paused;
- a full scan of the album is running. Tagging starts when the scan finishes, so the two do not fight over the processor.

When work starts, the active taggers are put into steps (see Ordering), and one query per tagger lists the ids that need it, in photo id order (the order the scanner found them). The lists are kept in memory and maintained as rows are written and photos arrive. They are rebuilt when the active taggers change, and when a word list becomes ready.

### Ordering

**Fast jobs go over the whole album first** (#329, agreed by the owner). The taggers are put into steps, and a step starts when the one before it has no photo left:

| Step | Taggers |
|---|---|
| Fast | Detect, Match words, and Classify without Look closer, when the model's estimate is under 1 second a photo. A model the user added has no measured speed, and counts as fast. |
| Slow | Describe, Look closer, models of 1 second a photo or more, and Local programs, whose time is not known. |
| Waiting for its list | A Match words tagger whose species list is not ready (no finished cache in the model's folder). When no other step has work, the list is made ready; then the tagger joins the fast step and its photos are tagged. |

So tags arrive in minutes, not at the pace of the descriptions, and the species list holds up no other job. A step with no tagger does not exist: one tagger, or several fast ones, make one step.

Within this:

1. **The selected photo first**, the first of the focus list: it gets every job of the fast and the slow step at once, so a description does not wait for the album's tags.
2. **Then the rest of the focus list**, in order, in each step. They do not get their slow jobs before the album's fast ones: a screen of 200 photos would hold those up for 20 minutes.
3. **Then scan order**: the next id in the step's list.

**The focus list.** The page sends `tagging_focus(ids)`: the selected photo, then the photos in the rows on screen, at most 200. The rows on screen are the rows the grid draws, including the two rows of overscan above and below the view, and only those whose rows have arrived. It sends it 500 ms after the selection, the scroll position or the query last changed, and only when the list differs from the last one sent. The queue keeps the first 1,000 ids it is given. A focus list sent during a scan, or before Start tagging, is kept for when tagging starts: the focus list orders the work, it never starts it.

One photo is tagged at a time. For that photo the step's taggers run one after the other, in list order.

**The species list is made ready in slices** of 20 seconds (`list_slice`), and never less than one batch of names, so a slow computer gets further each time. The progress is kept in the cache's `.part` file. Between slices the queue looks round for photos that need another job. Regenerate, search by meaning (which gives up after 15 seconds), a pause, new photos and a change of the taggers end the slice at its next batch, half a second on a fast computer and about 6 s on a slow one, so they do not wait for the list.

### Tagging one photo

```text
tag(photo):
  if the file is no longer there: skip it (the scanner will mark it missing)
  image = the medium thumbnail, or none
  for m in the step's models, in list order:
    if the photo has a current row for m: continue
    if a copy has a current row for m: copy it; continue
    if no image:                         row = failed, "Couldn't read the photo."
    else run m with its time limit:
      success                            → row = done, with the results
      the model refused this picture     → row = failed, with the model's message
      timeout                            → row = failed, "Tagging this photo took too long."; loss(tagger)
      panic, or the model was not loaded → no row; loss(tagger)        // the photo is tried again
    if the album closed or changed meanwhile: stop; write nothing
  send the rows to the writer thread in one transaction, with the copies' rows and the search index
  a tagger with a done or failed row from a real run that was not a loss: clear its loss count
```

### Failure states

| State | Cause | What the user sees | Cleared by |
|---|---|---|---|
| A photo failed | The thumbnail could not be read, the model returned an error for it, or it ran out of time. A `failed` row holds the reason. | "Couldn't look at this photo" in the details panel, and a count in the tagging bar. | **Try failed photos again**; switching the part to another model (which has no row yet); the picture's bytes changing. |
| A part is not working | Its model is damaged, would not load, or lost three photos in a row. | The not-working note in the details panel and the bar; "Not working · Download again" in Settings. | Choosing a model in Settings, a download finishing, removing a model, or **Try again**. |
| Tagging stopped | Something outside the models failed, for example the database could not be written. The reason is in `problem`. | "Tagging stopped: {problem}" with **Try again**. | **Try again**. |

**Try failed photos again** (`tagging_retry_failed`) deletes the `failed` rows of the active models for the eligible photos, and their copies' rows. Those photos need work again and the queue picks them up. It returns how many photos were cleared.

**Try again** (`tagging_restart`) clears `problem`, the not-working set and the loss counts, then starts the queue.

### The broken-model rule

A **loss** is a run that ended for a reason that is not the photo's fault: a panic inside the run (caught on the tagging thread), a model that turned out not to be loaded, or a timeout.

```text
MAX_LOSSES = 3

loss(tagger):  unload the tagger's model; losses[tagger] += 1
               if losses[tagger] >= 3: add the tagger to the not-working set
a photo that the tagger handled without a loss:  losses[tagger] = 0
```

After a loss the model is loaded again for the next photo. Three losses in a row mean the model, not the photos, is at fault, and the tagger stops. A failed load puts every tagger of that model in the not-working set at once, without counting. Because a timeout is a loss, a model that hangs marks at most three photos failed before it is stopped.

### Start tagging

Opening an album tags nothing (owner's feedback on 0.2.4, #299). `tagging_start()` sets a flag in memory, `started`, and clears the pause; from then on the queue tags the album as it does with no flag, until the album closes. It is never saved, and it is cleared when an album is opened or closed, so every album, every time it opens, waits for the user. While it is set, photos the watcher adds and taggers added or changed in Settings are tagged in the same run without asking again. **Try again** (`tagging_restart`) and **Try failed photos again** (`tagging_retry_failed`) count as asking, and set it too; so do Get, Set up recommended, Change model and Download in a job's row (Settings → Photo tagging, issue 329), which call `tagging_start`. Nothing else does (a finished download, a removed model or a changed tagger list never starts tagging by itself). Regenerate, search by meaning and Test on this photo work before it, as they do while paused.

### Pause and resume

`tagging_pause(true)` sets a flag in memory. The photo in hand finishes and its result is written; then the queue stops. `tagging_pause(false)` clears the flag and starts the queue.

The pause is never saved. It is cleared when an album is opened or closed, and when Owlbum starts. Regenerate and search by meaning work while tagging is paused.

### Status and the `tagging_progress` event

```text
tagging_progress {
  total:       number,       // eligible photos, when at least one model is active; else 0
  done:        number,       // of those, photos where every active tagger has a current done row
  failed:      number,       // of those, photos where some active tagger has a current failed row
  paused:      boolean,
  started:     boolean,      // Start tagging was pressed since the album opened (#299)
  running:     boolean,      // the queue is tagging, or loading a model in order to tag
  not_working: string[],     // parts, in the order describe, keywords, species
  problem:     string | null // why tagging stopped by itself
  runtime_missing: boolean // ONNX Runtime was not found ("Downloading the runtime"): with `problem` when every tagger needs a model; alone while Local programs keep tagging (#298)
  step: null | {              // the step at hand, when there is more than one, or while a species list is made ready (#329)
    number, of: number,       // 1 for the first
    taggers:   string[],      // the names of its taggers
    preparing: boolean,       // making a species list ready: done and total count its names, not photos
    done, total: number       // photos that need nothing more in this step, of the eligible ones
  }
}
```

`done` at the top counts photos with every job done, so it hardly moves before the last step. The bar shows the step's own count instead.

A photo with a failed row counts as failed, never as done. Photos are counted, not pictures: two copies count as two.

The counts come from one query when an album opens, when a scan finishes, and when the active models change. After that they are kept up to date in memory as rows are written. Reading the status changes nothing: parts join or leave the not-working set only through the events listed under Failure states.

The event is emitted on every change of `paused`, `started`, `running`, `not_working`, `problem` or the step, and otherwise at most 4 times a second while the counts move. `tagging_status()` returns the same payload, for when the page loads. The page never polls.

### Telling the page that tags changed

Results reach the page through `album_changed` with `reason: "tags"`. A keywords model can finish ten photos a second, and the page must not re-run a query over 100,000 photos that often. So:

| Rule |
|---|
| While tagging runs, `album_changed { reason: "tags" }` is emitted at most once every 5 s. |
| It is emitted at once when the photo just written is the first of the focus list (the selected photo), when the queue stops or finishes, and after Regenerate or Try failed photos again. |
| On this reason the page always re-reads the selected photo's detail. It re-runs its query only when the query has search text or a keyword or object filter. Nothing else in a result depends on tags. |

### Album open and close, new photos, view-only

| Event | Behaviour |
|---|---|
| An album opens | The pause and `started` are cleared. The counts are read. Nothing is tagged until **Start tagging**; after it, the queue starts when the scan finishes. Photos tagged in an earlier session, or on another computer, already have rows and are not looked at again. |
| An album opens scoped to a subfolder | Only photos under the scope are tagged and counted. Copies outside the scope still receive copied rows. |
| The album closes, or another opens | The queue stops. The run in hand is told to end at its next step and its result is thrown away. The focus list, the pause, `started` and `problem` are cleared. Models stay loaded for 5 minutes in case an album opens. |
| The watcher adds photos | Each new row first takes a copy's results if there are any. Otherwise it joins the end of the list and `total` goes up. Once Start tagging has been pressed, the queue picks it up by itself if it was idle; before, the photo waits with the others. |
| The watcher removes a photo | The id leaves the list. A photo in hand whose file has gone is skipped and nothing is written. |
| A file's bytes change | Its rows are deleted (see What is stored) and it needs work again. |
| Tagger list change | Every `tagging_tagger_*` command saves the list, clears the not-working set and the loss counts, unloads a model no active tagger uses, and rebuilds the queue and counts. The queue runs only once Start tagging has been pressed. |
| A view-only album | Nothing is tagged, `total` is 0 and no bar shows. Existing tags are shown. Regenerate and Try failed photos again are disabled; the tooltip is the first sentence of the view-only banner in force (see [Browsing](04-browsing.md#album-banners)). Search by meaning still works over the vectors already stored, because it only reads. |
| Owlbum closes | The queue stops as for an album close, the download is cancelled, and the models are unloaded. |

## Regenerate

The Regenerate button on a description's own line replaces only its sentence. Objects, keywords and the vector are untouched. The Regenerate button at the end of the labels and objects, or on the title's line of a tagger with no description, runs the whole tagger again, including its description and boxes when it produces them (owner's feedback, #335).

A plain second description run would return the same sentence, because tagging is greedy. The description-only button therefore samples (temperature 0.7, `top_k` 50), so each press can give different words. A whole-tagger run uses its normal settings and can give the same result.

`tagging_rerun(id, tagger)` queues a whole-tagger run for the selected photo, bypassing the stored-result shortcut. It can make the first result before Start tagging, and works while the queue is paused. It uses the tagger's current model and options; a paused tagger or unavailable model is refused. Success replaces only that tagger's result, including its already-current identical copies. Other taggers and other photos are untouched. Failure keeps the previous result. A changed photo file is refused rather than saving a result for old pixels. Loading and word-list preparation use the same watchdog reply as the picture run, so an abandoned worker answers the request with a timeout.

Settings gives each model job **Test on this photo**, using this same command. Its result is saved to the selected photo and identical copies, as the UI says; it never starts tagging the rest of the album. A species list may need several preparation slices; the error explains that another test or Start tagging can continue preparing it. The Local program test remains a preview without saving.

```text
tagging_regenerate(photo_id, tagger):
  if the album is view-only                          → view_only
  m = the model of that Describe tagger (null: the first active Describe tagger); none → no_describe_model
  row = the photo's tags row for m
  if there is none, or its status is not done        → not_described_yet
  on the tagging thread, after the photo in hand and before the next one:
    for attempt in 1..=2:
      load m if it is not loaded; if that fails      → model_load_failed
      text = caption(medium thumbnail, sampled), with the 120 s limit
        a timeout                                    → tagging_timeout
        a panic or a lost model, on attempt 1        → unload; try once more
        the same on attempt 2                        → tagging_lost
      if text is empty                               → empty_description     // nothing is saved
      update description and made_at of the row, and of every copy's row for m, where status is done
      update the search index; emit album_changed { reason: "tags" }
      return the photo's new tags (the PhotoTags shape under The page)
```

Regenerate works while tagging is paused, before Start tagging, and when the queue is idle. It loads the model if needed. The description-only command below retains the null-tagger fallback to the first Describe tagger. A named tagger with no current result gets a whole run first; a named non-Describe tagger also gets a whole run.

| Code | Message |
|---|---|
| `view_only` | The shared code. The message is the first sentence of the view-only banner in force. |
| `photo_not_found` | "That photo is not in the album any more." |
| `no_describe_model` | "There is no working descriptions model. Choose one in Settings." |
| `not_described_yet` | "{label} has not described this photo yet." |
| `model_load_failed` | "{label} would not load. See Settings." |
| `empty_description` | "{label} wrote an empty description. Try again." |
| `tagging_timeout` | "{label} took too long. Try again." |
| `tagging_lost` | "{label} stopped working. Try again." |
| `tagging_stopped` | "Tagging stopped." (Owlbum is closing, or the album closed.) |

On every error the old sentence stays.

## Search by meaning

Search by meaning finds photos whose picture is close to the typed words, even when no word matches. It adds to the text search; it never replaces it.

### Rules

| Rule | Value |
|---|---|
| Smallest query | 3 Unicode letters in the free text of the search box, after query words such as `star:yes` are taken out. `se` and `  a 1 2 b  ` do not search. |
| Model | The active keywords model. With none, there are no meaning matches. |
| Vectors compared | Rows of `vectors` with that `model_id` and with `dim` equal to the model's `dim`. Any other row is ignored. |
| Score | Cosine of the text vector and the picture vector. Both are unit length, so it is their dot product. |
| Threshold | The model's `meaning_threshold`: 0.27 for CLIP base, 0.24 for CLIP large. |
| Most results | 200 |
| Order | Score descending, then photo id ascending. |
| Copies | One result for each picture. |

Photos the chosen model has not yet looked at have no vector and cannot be found this way.

### Algorithm

```text
search_meaning(token):
  q = the free text of the query held under token, trimmed
  if letters(q) < 3: return { state: "too_short" }
  m = the active keywords model; none: return { state: "off" }
  t = text vector of q (15 s limit); on failure: log; return { state: "unavailable" }
  V = the vector cache for (album, m.id)
  hits = every photo in V with dot(t, V[photo]) >= m.meaning_threshold
  sort hits by score descending, then id ascending
  drop hits that are missing, outside the scope, or already among the text matches
  drop hits that fail the query's other filters (everything except the search text)
  drop hits that are a copy of a text match, or of an earlier hit
  keep the first 200
  append them to the list held under token, as its meaning segment
  return { state: "ok", count: the new length of the list, photos: the new X of "Showing X of Y",
           meaning_start: index of the first one, or null when none was added }
```

Among copies the best score wins. Copies have equal vectors, so in practice the smallest id is kept.

### How results appear

Search by meaning is part of the query model, so the page never holds a list of matches.

1. The page calls `query_run`. The text matches come back at once.
2. If the query has free text of 3 letters or more, the page waits 300 ms and calls `search_meaning(token)`. A newer `query_run` makes the older token's reply irrelevant.
3. Rust appends the meaning matches to the token's list and returns `meaning_start` with the new `count` and `photos`. The token model, and the rule that Rust keeps the last 4 tokens, are in [Organising](05-organising.md#the-query); a dropped token answers `query_expired`.
4. The grid shows the text matches, then a note row reading "Also matching by meaning", then the meaning matches starting on a fresh row. When no photo matches the words, the note row is the first row and reads "No photos match the words. Also matching by meaning:" (#262). The count of photos shown includes them.

Meaning matches keep score order whatever the sort setting is. They are never stacked. If the call fails or returns nothing, the grid shows the text matches alone and no note row.

Only the grid takes a meaning segment. The page does not call `search_meaning` in the timeline or the map, whose groups and markers are worked out by `query_run`; for a result of either, or one whose free text has fewer than 3 letters, Rust answers `too_short` and adds nothing. Calling `search_meaning` again for the same token replaces its segment rather than adding a second.

### Performance for 100,000 vectors

| Item | CLIP base (512) | CLIP large (768) |
|---|---|---|
| Size of the vectors in the database and in memory | 100,000 × 512 × 4 = 205 MB | 307 MB |
| Multiply-adds for one search | 51 million | 77 million |
| Expected time for one search, one thread | under 50 ms | under 80 ms |
| Text to vector | about 20 ms | about 50 ms |

A plain scan of every vector is fast enough. No index structure is needed at this size.

Reading 100,000 blobs from SQLite takes seconds, and longer on a network share, so it happens once. The **vector cache** holds, for the open album and one model, a single block of `count × dim` float32 values and a matching list of photo ids.

| Rule |
|---|
| The cache is filled by the first `search_meaning` for the album and model, on the blocking pool. |
| Rows whose `dim` is wrong or whose blob is not `dim × 4` bytes are skipped and counted in the log. |
| Every write that can touch a vector marks its photos stale in the cache once it is committed: the tagging queue's results and the rows it copies to copies, and every write through the album index's writer path (a rescan that finds new content deletes the vectors there). The next search reads only those photos' rows again before it scans, so the whole table is never re-read. A photo that left the album keeps its slot until then; the query's own checks drop it, because it is no longer in the album index. |
| It belongs to the open album and goes when it closes. A search for another model (the keywords model changed) fills it afresh in place of the old block. |

The benchmark (`meaning_search_speed_over_100000_vectors`, opt-in with `--ignored`, run on a release build) measures 100,000 random unit vectors against the 150 ms target for a whole search: the scan, the sort and the meaning segment's checks, with the cache filled. Measured on Windows on 2026-11-27: 38 ms for 512 numbers and 48 ms for 768; filling the cache from the database took 0.9 s and 1.4 s. The text vector is not part of it (no model runs in tests). If memory proves too tight, the cache can hold 16-bit floats at half the size with no visible change in results.

## The page

### A section for each tagger

Each tagger with something to show for the photo has a foldable section of its own in the details panel, titled with the tagger's name (issue 285; it replaced the one "What's in it" section). The sections come in the tagger list's order, then the taggers whose results the album holds but this computer does not have, under the name stored with those results. Their ids are `tagger:{id}`, and they take part in the drag order of [Browsing](04-browsing.md#sections): one the saved order does not hold yet goes at the end. The photo's colour keyword, which comes from the scan and not a tagger, is the Colour row of the Photo section ([Browsing](04-browsing.md#facts)). `photo_detail` carries the data:

```ts
interface PhotoTags {
  state: 'off' | 'waiting' | 'done' | 'failed'; // the photo as a whole
  colour: string | null;                        // the colour keyword from the scan, not a model (05, "Colour keyword"); also when off
  taggers: TaggerTags[];                        // one per section, in order
}

interface TaggerTags {
  id: string;                                   // the tagger's id; the section is `tagger:{id}`
  name: string;                                 // this computer's name, or the stored name for a tagger it does not have
  state: 'waiting' | 'done' | 'failed';
  description: string | null;
  written_by: string | null;                    // label of the model that made the shown result
  labels: string[];                             // keywords, species or classes: best first, lower case, each once
  objects: { label: string; count: number }[];
  error: string | null;                         // the failed row's message, when state is 'failed'
  can_regenerate: boolean;
  waiting_for: string | null;                   // label of the tagger's model, when state is 'waiting'
}
```

How Rust fills it:

| Field | Rule |
|---|---|
| Which taggers have a section | A tagger of this computer's list that runs (not paused, with a model): always, while it waits for its model's row or that row is failed; once its row is done, when the row has a description, labels or objects. Any other tagger of the list, and every tagger of the album this computer does not have: when its newest `done` row has something to show. |
| The row shown for a tagger | For one that runs, its chosen model's row when that row is done; otherwise, and for every other tagger, its newest `done` row of any model. So after switching a tagger from base to large, the base results stay visible, with state `waiting`, until the large model has looked. |
| `state` (a tagger's) | `waiting` when a tagger that runs has no row of its model yet; `failed` when that row is failed; else `done`. |
| `state` (the photo's) | `off` when no tagger runs **and** the photo has no `done` row. Else `waiting` when a section waits, `failed` when one failed, else `done`. With no tagger running but existing rows (an album tagged elsewhere), `done`. |
| `description`, `objects`, `labels` | From the shown row. `labels` are its `keywords`, best score first. |
| `written_by` | The model label from the shown stored row, for every kind of output. Never the label of a newly selected model that has not made this result yet. |
| `can_regenerate` | True when a done row is shown, its tagger is active with an available model or program, and the album is not view-only. It may rerun an old result with the tagger's current model. |
| `waiting_for` | When the tagger's state is `waiting`: the label of its model, for "Waiting for {label}". Else null. |

Vectors are never sent to the page.

```text
| ▾ Description                                       (↻) |   the tagger's name, tooltip "Generated … by Florence-2 base"
|   Not working: its model is damaged or would not load.   |   error note; only when this tagger is in not_working
|   See Settings.                                          |
|   A dog running along a sandy beach at sunset, with      |   the description
|   two people walking behind it.                          |
|   (dog) (person ×2) (↻)                                  |   chips: labels, then objects ("label ×count" above 1)
| ▾ Keywords                                          (↻) |
|   (beach) (dog) (sunset) (sand)                          |
```

| Condition | Shown in the tagger's section |
|---|---|
| The tagger is in `not_working` of the tagging status | The error note "Not working: its model is damaged or would not load. See Settings." above whatever else shows. |
| `state` is `waiting` with no description, labels or objects | "Not looked at yet" |
| `state` is `waiting` with results from another model | Those results, and under them the muted note "Waiting for {model label}". |
| `state` is `failed` | The error note "Couldn't look at this photo", with the reason (`error`) as its tooltip, and a **Try again** link that calls `tagging_retry_failed`. Results from an earlier model still show. |
| A description | The sentence. A small copy button after it, "Copy Description", copies the sentence (owner's feedback on 0.2.2, #263; see [Browsing](04-browsing.md#the-details-panel)). |
| Generated content | The section's title has a tooltip naming the model recorded with the result: "Generated on this computer by {written_by}.", or that the model is not recorded (owner's feedback on 0.2.22, #354; until then an **(i)** button opened a dialog). |
| `can_regenerate` | Enables the **Regenerate** controls on the title's line and after labels/objects. Unavailable controls remain visible with a Settings explanation. |
| Labels and objects | One row of chips: one for each label, then one for each object, "label" or "label ×count". |

With tagging off and no results, the photo has no tagger section; Settings → Photo tagging is where tagging is turned on. (The "Tagging is off." note of "What's in it" went with it.)

**Chips.** Each chip is a toggle button with `aria-pressed`. Pressing it adds a keyword filter (a label) or an object filter (an object) to the current query; pressing it again removes it. The filter matches the label from any tagger, as `tag:` and `object:` do; a `<tagger name>:value` tag is another filter and does not press the chip. The tooltip is "Show only photos with this" or "Stop filtering by this". A chip whose filter is on is drawn as the Active filter chip of [Visual design](09-visual-design.md#chips) (`--accent` fill). The filters themselves, and the `tag:word` and `<tagger name>:value` query words, are specified in [Organising](05-organising.md). A keyword filter matches a whole keyword exactly; both sides are lower case.

**Regenerate.**

| Aspect | Behaviour |
|---|---|
| Look | A small icon button (`rescan`, 24 px) on its label's line (#354). While it runs it is a spinner, disabled, with `aria-busy`. |
| Tooltip and name | "Regenerate the description" or "Regenerate the labels and objects"; "Generating again…" while it runs. |
| Press | The sentence calls `tagging_regenerate(id, tagger)`; labels/objects call `tagging_rerun(id, tagger)`. The reply replaces the photo's tags in the panel. |
| Busy state | Kept in the store as a set of (photo, tagger) pairs. It lasts while the section is folded, another photo is shown or the panel is closed, and a second request for the same photo and tagger is not sent. |
| Failure | A toast shows the error's message. The old sentence stays. If another album was opened meanwhile, the reply is dropped and no toast shows. |
| View-only | The button is disabled; the tooltip is the first sentence of the view-only banner in force. `can_regenerate` is false in a view-only album, so the page shows the disabled button whenever the section has a description. |
| Model refused the picture | A `Photo` error from the model fails the command with code `tagging_lost` and the model's message. |

### The tagging bar

One line under the top bar, shown only with an album open. It is driven by `tagging_progress` alone. Numbers use the locale's grouping (2,140).

```text
| [==========------------------]  Tagging 1,204 of 2,140 (estimate: 15 min) · 3 failed  [Pause] |
```

The first row that matches wins:

| Condition | Shown |
|---|---|
| `total` is 0 | Nothing. |
| The bar was dismissed for this folder in this run of Owlbum | Nothing. |
| `problem` is set, `runtime_missing`, and not `running` | The offer to download ONNX Runtime, with **Download** and **Try again**; while it downloads, its progress and **Cancel** (see "Downloading the runtime"). |
| `problem` is not set and `runtime_missing` (model taggers and Local programs in the list; the Local programs keep tagging, #298) | The same offer, reading "The model taggers need ONNX Runtime, Microsoft's library for running the models, and it is not on this computer; Local programs keep tagging. Download it (…)?", with **Download**, **Try again** and the dismiss (x) button, and the download's progress and **Cancel**. |
| `problem` is set and not `running` | "Tagging stopped: {problem}" in `--error`, and **Try again** (`tagging_restart`). |
| `not_working` is not empty and not `running` | "Tagging is not working: a chosen model is damaged or would not load." in `--error`, with **Settings** and **Try again** (`tagging_restart`). |
| Not `started`, not `running`, not `paused`, and `done + failed < total` | "{n} photos are not tagged yet." ("1 photo is not tagged yet."; n is `total - done - failed`), with **Start tagging** (`tagging_start`) and a dismiss (x) button (owner's feedback on 0.2.4, #299). |
| `running`, or `started` with `done + failed < total` | A bar filled to `(done + failed) / total`, "Tagging {done + failed} of {total}", then " (estimate: {time})" once the tooltip's time left is known ("15 min", "1 h 40 min", "under 1 min"; owner's feedback on 0.1.7, #228), then " · {failed} failed" when `failed` is above 0, **Pause**, and the dismiss (x) button. Started while the folder is still being read, the bar shows at once and waits for the scan. |
| The same, with a `step` (#329) | The bar and the numbers are the step's: "Tagging 340 of 2,140 · step 1 of 2 (estimate: 3 min) · 3 failed". The estimate is for the step, from the pace since it started. While a species list is made ready: "Reading the species list: 4,100 of 31,344 names · step 3 of 3 (estimate: 35 min)". With one step only, "step 1 of 1" is left out. |
| `paused` and `done + failed < total`, or with a `step` | The same bar and text with " · paused" at the end, **Resume**, and the dismiss (x) button. |
| `done + failed == total` and `failed` is above 0 | "{failed} photos could not be tagged." ("1 photo could not be tagged."), with **Try failed photos again** (`tagging_retry_failed`) and a close button that hides the line until the counts next change. |
| Otherwise (finished, nothing failed) | Nothing. |

**What it is and what it is doing** (owner's feedback on 0.1.4, #198). Pointing at the bar shows a tooltip, and the same words are its accessible description (`aria-description` on the progress bar while it moves, on the line otherwise):

| Row | Tooltip |
|---|---|
| Running | "Photo tagging: describing photos with Florence-2 base and finding keywords with CLIP base, 120 of 2,000 done, 3 failed, about 15 minutes left". Each chosen part is named with its model (read with `tagging_models` when a run starts; "tagging photos on this computer" until it answers). The failed part shows only when above 0. The time left is the page's own: the photos still to tag at the pace since the run started, shown once 3 photos and 10 seconds have gone by ("less than a minute", "about N minutes", above 90 minutes "about N hours"). |
| Running, with a `step` (#329) | "Photo tagging, step 1 of 2: Tags and Water, 340 of 2,140 photos done, 3 failed, about 3 minutes left in this step", with the step's taggers by name; or "Photo tagging, step 3 of 3: reading the species list for Birds and animals, 4,100 of 31,344 names. This is done once, after the other jobs". |
| Not started | "Photo tagging has not started: 1,880 photos are not tagged yet. Start tagging to tag them." |
| Started, waiting for the scan | "Photo tagging will start when the folder has been read: 120 of 2,000 done." |
| Paused | "Photo tagging is paused: 120 of 2,000 done. Resume to go on." |
| Stopped | "Photo tagging stopped by itself: {problem}" |
| Not working | "Photo tagging is not working: a chosen model is damaged or would not load. Settings has the models." |
| Finished with failures | "Photo tagging has finished. 3 photos could not be tagged." |

**Dismiss** (owner's feedback on 0.2.4, #299). The x, labelled "Hide the tagging bar until Owlbum starts again", hides the whole bar for the opened folder until Owlbum is started again; another folder shows its own bar. The page keeps the list of dismissed folders in memory only. Dismissing while tagging is started and not paused also pauses it (`tagging_pause(true)`), so nothing runs out of sight; Regenerate and Test on this photo still work.

The bar is a `role=progressbar` with the label "Tagging photos". **Pause** and **Resume** call `tagging_pause`. The page does not guess the new state; it waits for the next event, which arrives at once. An error from any of these buttons raises a toast.

### Settings → Photo tagging

The Photo tagging tab of the Settings dialog (the dialog and its tabs are in [Desktop, release and tests](08-desktop-and-release.md#settings-dialog)). The tagging notes' **Settings** link and the first-album line (below) open Settings at this tab.

Issue 329 turned the tab from a list of taggers and their options into a list of **jobs**: things a user may want to know about their photos. A job is a name on the page only. What it makes is an ordinary tagger, so taggers, their ids, names, options and results are as they were, and a tagger made before is shown with the rest. The form with the method, threshold and word list is under **Advanced**. The mockups are in `docs/assets/mockups/model-picker/`.

```text
| What would you like to know about your photos?                   |
| Pick a job. Owlbum gets the model it needs from Hugging Face,    |
| then tags the open album. Everything runs on this computer; ...  |
| +--------------------------------------------------------------+ |
| | Not sure? Start with the two recommended jobs.               | |
| | Tags and Descriptions for your photos. 433 MB to download.   | |
| | Tags: CLIP base · 156 MB · estimate: 4 min for this album's  | |
| | 2,140 photos · MIT licence                                   | |
| | Descriptions: Florence-2 base · ...     [Set up recommended] | |
| +--------------------------------------------------------------+ |
| Jobs                                                             |
| +--------------------------------------------------------------+ |
| | Tags  (Recommended)                                          | |
| | Short words for what is in each photo. Also lets you search  | |
| | by describing a photo.                                       | |
| | For example (beach) (sunset) (dog)                           | |
| | CLIP base · 156 MB · estimate: ... · MIT licence ·           | |
| | Change model                                           [Get] | |
| +--------------------------------------------------------------+ |
| ... Descriptions, Birds and animals ...                          |
| > Advanced: your own words, models and programs, ...             |
```

**The jobs** (`ui/src/features/app/jobs.ts`):

| Job | Recommended model | The tagger it makes | Other models under Change model |
|---|---|---|---|
| Tags | CLIP base | Match words, Owlbum's 564 keywords | CLIP large |
| Objects | D-FINE small (`onnx-community/dfine_s_coco-ONNX`) | Detect objects | Supported D-FINE detectors added from Hugging Face or this computer |
| Descriptions (also counts objects) | Florence-2 base | Describe | Florence-2 large |
| Birds and animals | BioCLIP (`jsteinshouer/trail-bingo-bioclip-onnx`) | Match words, the species list | `chriamue/bird-species-classifier` (Classify), and every classifier or species model the user added |
| Faces | YuNet (`opencv/face_detection_yunet`) with SFace (`opencv/face_recognition_sface`) | Find faces | none |

- Objects is its own job (#342), independent of Descriptions. Descriptions still keeps its Florence-2 object results. Set up recommended remains Tags and Descriptions; Objects is offered separately.
- Birds and animals is not one of the two recommended jobs. Its card says that the first start is slow, and that BioCLIP names birds and insects only, because the species list has no other animals. With another model chosen, the card shows that model's own line instead of the examples.
- The Hugging Face models are offered at the commit they were tried at ("Verified model"); Get adds them with `tagging_custom_add`, as the search does, so they need the network at that moment and go through every check of Custom models.
- The tagger has the job's name ("Tags 2" when it is taken) and the defaults of its method. For Birds and animals only, a model from this computer looks closer and keeps 3 labels, as the Birds template does. A local detector keeps its detector defaults.

**What a card shows.** The model's size (", already downloaded" when it is), a time, and its licence. There are no scores and no bars for accuracy or speed: nobody has measured the models side by side. The time is `seconds_per_photo` times the photos of the open album, labelled as an estimate ("estimate: 4 min for this album's 2,140 photos"), or the speed for one photo when no album is open. `seconds_per_photo` of a model that was added is a placeholder, so it says "time per photo not measured" instead.

**Licences** (the owner's decision on issue 329). A model's licence is shown wherever the model is downloaded and wherever it is chosen, downloaded already or not: on the cards, in Set up recommended, in Change model, in a job's row, in the confirm strips, under the model field of Add tagger…, and in Models on this computer. It is the licence's name as a link ("MIT licence") that opens its text in the browser; a non-commercial licence has ", not for commercial use" after it in bold; a model of two parts shows one link for each; a model that states none shows "Licence not stated". The page passes the licence and the repository to `tagging_licence_open`, and Rust makes the address: the text at spdx.org or creativecommons.org for a licence it knows, else the model's page on Hugging Face (`tagging/licence.rs`).

**Get** (**Start** when the model is here already) does it all from one press: it adds the tagger, downloads the model, clears the pause and calls `tagging_start()`. The flag stays set while the album is open, so tagging begins as soon as the model is ready. The tagging bar is shown again if it was hidden for this folder. With no album open, or a view-only one, only the model is downloaded, and the page says so. A status line then says what was added and what happens next, and the heading **Your jobs** has the focus.

**Set up recommended** is shown while neither Tags nor Descriptions is set up. It adds both, with their recommended models, and gives the size still to download. Owlbum downloads one model at a time, so the page keeps the others (`modelQueue.ts`) and asks for the next when one ends, fails or is cancelled; the waiting job shows "Waits for the other download" and **Cancel**. The queue goes on after Settings closes, and ends with Owlbum: the job then waits, with Download in its row.

**Your jobs** lists every tagger, above the jobs that can be added (then headed "Add another"). Under the heading is how far the album is, in the words of the tagging bar's description (which the dialog covers), with **Start tagging** when it has not started; Owlbum counts photos for the album, not for each tagger. A job is offered again only when no tagger does it: a Match words tagger for own words does not count as Tags, and a classifier found on Hugging Face does not count as Birds and animals, since it may name anything.

**Change model** (on a card, and **Change model…** in a job's menu, except a Local program's) takes the tab's place. It shows only the models that can do that job, as a radio group with the recommended one marked, each with its size, time and licence. On a card, **Use {model}** only changes the card; Get then downloads it. On a job that is set up it saves the tagger with the new model, keeping its id, name and options (the threshold is cleared when the method changes, since its scale differs), downloads the model if needed and starts tagging, which tags the photos again; the old results stay until the new ones are ready. **Cancel** and Esc go back without closing Settings, and the focus returns to the button that opened it. Under Birds and animals it also tells how to make the EVA02 model ("A model from this computer"), with its licence, **Open the manual** and **Add from this computer…**.

**Advanced** opens a separate dialog over Settings. It holds Add Model, Set up a local program, Search by meaning uses and Models on this computer. Change model and Add tagger also open titled dialogs over their parent; Escape closes only the top dialog and returns focus to its opener. The parent keeps its state.

**The first-album line** (`ui/src/features/album/TaggingHint.tsx`) is an info banner under the tagging bar: "Owlbum can tag your photos, describe them and name birds and insects, so you can search for what is in them. It all runs on this computer, and nothing is downloaded until you choose." It shows while an album with photos is open and not view-only, there is no tagger, and the setting `tagging.notice_seen` is false. **See photo tagging** opens this tab; that and the x ("Don't show this again") set `tagging.notice_seen`, so it never shows again. It downloads nothing.

**Loading.** The section calls `tagging_models()` when it opens and shows "Loading photo tagging…" until the reply arrives. A failure shows the error's message in its place.

**A tagger's row**, in the list's order (the list named "Your jobs"; each item is named by the tagger's name):

| Piece | Rule |
|---|---|
| Name | In bold, then " · Paused" and " · Not working" when they apply (not working: its id is in `not_working`). |
| Second line | The model's label. A Local program shows "Local program · {program and arguments, or the address}" and has no third line, no install state and no waiting line; under the row is its own **Test on this photo** (named "Test on this photo: {name}"). A model missing from `models` shows its id and the line "Its model is not on this computer. Remove this tagger, or add its model again." |
| Third line | "{bytes} · {speed} · {licence}" of its model; the speed is "time per photo not measured" for an added model. |
| Waiting | "Waits until its model is downloaded." while the model is not `ok` and not downloading; "Waits for the other download" while it is in the page's queue. |
| Install state | At the right, as the model-actions table below, without Remove (Remove is in Models on this computer, so a row never deletes files by surprise). |
| Pause | A switch (`role=switch`) named "Pause {name}"; on means paused. It calls `tagging_tagger_pause`. |
| Menu | A button named "More for {name}" with **Rename**, **Change model…**, **Edit…**, **Move up**, **Move down** and **Remove**. Move up is disabled on the first row ("It is already first.") and Move down on the last. |

- **Rename** puts a text field (60 characters at most) in place of the name, focused with its text selected, with **Save** and **Cancel**. Enter saves through `tagging_tagger_update` (the same tagger with the new name); Esc cancels without closing Settings. A refusal (a name in use, a search word such as "tag", a colon or quotation mark) shows under the field, which stays open. When renaming ends, the row's menu button has the focus.
- **Edit…** (issue 294) opens a separate dialog over Settings titled "Edit {name}", filled with the tagger's name, method, model, word list, own words (joined with ", "), threshold, most labels and program; an option the tagger leaves to its default is empty. There is no Back. **Save** makes the same page checks as Add tagger (the name may be the tagger's own) and calls `tagging_tagger_update`, so the tagger keeps its id and its pause; a refusal shows under its field as for Add tagger. **Cancel** closes it. Either way the row's menu button has the focus afterwards. Saved options that differ tag the tagger's photos again (Taggers, "Options changed").
- **Move up / Move down** call `tagging_tagger_move` with the index above or below.
- **Remove** opens a strip "Remove {name}? The results it already wrote stay in your albums." with **Cancel** (focused) and **Remove**, which calls `tagging_tagger_remove`. The heading Your jobs then has the focus, or the first job's button when none is left; after Cancel the row's menu button has it.
- Every change takes the reply (the whole `TaggerList`) as the truth, and reads `tagging_models()` again, since a change clears the not-working set. An error shows in the error line.

**Add Model** opens a dialog over Advanced. First choose a suggested model, paste a Hugging Face link (or `owner/model`) and press **Check model**, or choose a model folder on this computer. Supported Hub links may include `/tree/<revision>` or `/blob/<revision>/…`; other sites, datasets and Spaces are refused before any request. Inspection reads metadata/settings and hashes local files; it does not register a model, copy its weights or start a download.

Then name the output. The method is inferred from the checked model and shown with a plain explanation. Match words offers its word list and own words; classifiers offer Look closer. Threshold and most labels take defaults when empty. The licence is visible before confirmation. **Add Model and download {size}**, **Add Model and copy {size}**, or **Add Model** for an existing installed model states what will happen. Cancel and Back before confirmation create nothing. A Hub model is pinned to the inspected commit; a local folder is checked against the hashes of all inspected files before registration, including the copied bytes. Download progress, cancellation and retry are shown in Advanced. Adding a custom output does not start an album run: use **Start tagging**. Existing job Get/Set up recommended behavior is unchanged.

**Set up a local program** is a separate action in Advanced, opening its own dialog directly at the command/address form. There is no Start from step. **Edit…** retains the existing tagger's fields and id. The editable fields:

| Field | Rule |
|---|---|
| Name | A text field, focused. |
| Method | Describe, Match words, Detect objects, Classify or Local program, with a line saying what it does. Changing it picks that method's first model. |
| Model | The method's models, installed first, then smaller first: "{label} ({size})", with " · not downloaded yet" when its state is not `ok`. Such a model may be chosen: the tagger waits for it, and its row offers Download. |
| Find a model on Hugging Face | For Match words, Detect objects and Classify: shows the search of Custom models. A model added there is downloaded and becomes the chosen model (its method too). |
| Word list | Match words on a CLIP model: Owlbum's 564 keywords, or your own words. A species model has only the species list, so there is no choice. |
| Your words | With own words: a text area; words are split at commas and new lines. |
| Threshold | Match words, Detect objects and Classify: a number above 0 and at most 1; empty is the model's default. |
| Most labels to keep | Match words, Classify and Local program: a whole number from 1 to 100; empty is the default. |
| Most objects to keep | Detect: a whole number from 1 to 100; empty keeps at most 100 detections. |
| Runs | Local program, in place of Model and the search: **A program** or **An address on this computer**. |
| Program, Arguments | A program: the executable (refused when empty) and a text area of arguments, one per line (empty lines dropped), with a line on `{path}` and `{image}`. |
| Address, Request body | An address: the URL (placeholder `localhost:11434/api/generate`, with the line "Only localhost, 127.0.0.1 and [::1] are allowed…") and an optional JSON body template. |
| Time limit | Local program: whole seconds from 1 to 600; empty is 60. A line gives the reply format. |
| Test on this photo | Local program: a button that calls `tagging_program_test` with the form as it is and the grid's current photo, and shows the reply's text, labels ("label (0.50)" below a score of 1) and number of boxes when present, or the error, in a status line. With no current photo it says "Select a photo first, then test." The program's fields are checked first, as for Add tagger. |

**Adding or saving an output** checks its name and numeric options before asking Rust, which checks every Taggers rule again. A refused save keeps the form and explains the problem. A successful new output is last in the list; closing its dialog returns focus to its opener. Edit uses `tagging_tagger_update`; Add Model uses `tagging_tagger_add` after the model has been confirmed.

**Search by meaning uses** is a drop-down of the taggers that can serve it (Match words on a model with `makes_vectors`), after "The first tagger that can" (with "(now {name})" when that is the one in use). Choosing calls `tagging_tagger_meaning` (null for the first). With no such tagger, a line reads "Search by meaning needs the Tags job, or another Match words tagger with a CLIP model."

**Models on this computer** lists every model whose state is not `absent`, and the model downloading (so a download no tagger uses yet, such as one started from the Hugging Face search, can be followed and cancelled): the label in bold, "{bytes} · {licence} · Used by {names}" or "Not used by any tagger", and the model actions with **Remove** (named "Remove the model {label}"). Remove opens a strip "Remove {label}? Its files are deleted, and the taggers that use it ({names}) are removed. Results already in albums stay." (without the taggers part when none uses it) with **Cancel** focused, then calls `tagging_remove`; after Cancel the model's Remove has the focus again.

| Piece | Rule |
|---|---|
| `{bytes}` | The model's total. At 1,000,000,000 bytes or more: "X.X GB". Otherwise megabytes of 1,000,000 bytes: a whole number at 10 MB or more ("277 MB"), one decimal below that. |
| `{speed}` | `seconds_per_photo` below 1: "less than a second a photo". Otherwise "about {N} s a photo", N rounded to a whole number. |
| `{licence}` | "MIT licence", "Apache-2.0 licence" and so on, as a link ("Licences" above); a custom model's as its repository states it. |

The model actions:

| State | Shown |
|---|---|
| `absent` | **Download**. Disabled while any download runs. |
| `partial`, not downloading | **Continue download**. Disabled while any download runs. Remove in Models on this computer. |
| This model is downloading | A progress bar (`role=progressbar`, `received / total`), the percentage, and **Cancel**. |
| `unverified` or `checking` | "Checking…" |
| `ok`, no tagger of it in the not-working set | Nothing in a tagger's row; **Remove** in Models on this computer. |
| `ok`, a tagger of it in the not-working set | **Not working · Download again**, and Remove in Models on this computer. |
| `damaged` | **Not working · Download again**, and Remove in Models on this computer. |

- **Confirming.** Download, Continue download and Download again open a confirm strip: "Download {label}, {size}, from Hugging Face?" and the licence, with **Cancel** and **Download**. Download has the focus. `{size}` is the model's full size. Confirming calls `tagging_download(id)`, and in a job's row it starts tagging too, as Get does.
- **Download again.** For a `damaged` model only the missing files are fetched. For an `ok` model that would not load, every file is hashed first, and whatever fails is fetched.
- **Progress.** The bar follows `download_progress`. When a download ends, the section calls `tagging_models()` again.
- **Errors.** An error from an action, or the last download error, shows in `--error` with `role=alert`.

`tagging_models()` returns:

```ts
interface ModelsState {
  models: {
    id: string; method: 'describe' | 'match_words' | 'classify' | 'local_program';
    words: 'keywords' | 'species' | 'own' | null;   // a Match words model's own list
    makes_vectors: boolean;     // its taggers can serve search by meaning
    size: 'smaller' | 'larger'; label: string;
    bytes: number; licence: string; seconds_per_photo: number;
    state: 'absent' | 'partial' | 'unverified' | 'checking' | 'ok' | 'damaged';
    bytes_present: number;
    repo: string;               // the Hugging Face repository
  }[];
  taggers: TaggerList;        // as tagging_taggers returns it
  not_working: string[];      // tagger ids
  downloading: { model: string; received: number; total: number } | null;
  error: string | null;       // the last download failure
}
```

File lists and hashes are not sent to the page.

## Custom models

The owner's feedback on 0.2.0 (#236, #239): add a model from Hugging Face through a search inside Settings, shown only when Owlbum can run it, to name the species of birds or insects in photos, and to take up better models than the built-in ones as they appear. The design was posted on #239 before it was built.

### What is supported

A custom model is run by a tagger: an image classifier by a Classify tagger, a CLIP-family species model by a Match words tagger with the species list (or, since issue 290, the keyword list or own words). In Settings it is inspected through Advanced → Add Model and then given an output name; the first such tagger takes the id `species`. A CLIP-family model keeps vectors and can serve search by meaning (Taggers, "Search by meaning"); a classifier cannot. Any number can be added.

Two layouts are supported: (a) an **ONNX image classifier**, one picture in and one score for each label out; (b) a **CLIP-family model** such as BioCLIP, an image encoder and a text encoder, run against the species list compiled into Owlbum (#246, below). A classifier can also come from (c) **a folder on this computer** (issue 310, below).

#### (a) ONNX image classifier

| Piece | Rule |
|---|---|
| Labels | `config.json`: `id2label` with ids 0 to n-1 and no gaps (transformers), or `label_names` (timm). At least 2, at most 100,000. |
| Picture settings | `preprocessor_config.json` (transformers): `size` as `{height, width}`, `{shortest_edge}` or a number; `crop_size` with `do_center_crop`; ConvNeXt's `crop_pct` (below 384 it resizes to `shortest_edge / crop_pct` and crops `shortest_edge`); `image_mean`, `image_std`, `rescale_factor`, `do_normalize`, `do_rescale`, `resample` (PIL numbers). Or, with no preprocessor file, timm's `pretrained_cfg`: `input_size`, `mean`, `std`, `crop_pct` (0.875 when missing), `interpolation`. A shortest-edge resize with no crop takes the centre square. |
| Scores | `problem_type: multi_label_classification` uses a sigmoid on each score; otherwise the softmax over all labels. |
| The ONNX file | The first of `onnx/model.onnx`, `model.onnx`, `onnx/model_quantized.onnx`, `onnx/model_int8.onnx`, `model_quantized.onnx` the repository has. Since issue 310 its weights may sit in an external data file beside it, named `{onnx}.data` or `{onnx}_data`; that file is downloaded too, pinned by its own SHA-256. |
| Shapes, checked at load | One float input `[batch, 3, height, width]` (a dimension may be free) and an output `[batch, labels]`. A fixed input size the JSON files do not give wins: the picture is squashed to it. A model with another shape fails to load: "This model is not an image classifier Owlbum can run: {reason}." in the log, and the part joins the not-working set. |

Object detectors, segmenters and models that need code from their repository are not supported.

Verified model (2026-11-28): [`chriamue/bird-species-classifier`](https://huggingface.co/chriamue/bird-species-classifier) @ `c8b211833491b1032250462c2b7e53e02f4de336`, MIT, EfficientNet-B2, 525 bird species, `onnx/model.onnx` 33,741,738 bytes, input `pixel_values [batch, 3, 260, 260]`, output `logits [batch, 525]`, opset 9. With ONNX Runtime 1.31.1 it ran in 60 to 100 ms a photo on the development machine and named a Northern Flicker photo "gilded flicker" 0.63 and "northern flicker" 0.34 (Python); through Owlbum's own runner (the opt-in test `a_custom_classifier_when_one_is_given`, with `OWLBUM_TEST_CLASSIFIER`, `OWLBUM_TEST_CLASSIFIER_PHOTO` and `OWLBUM_ORT_DYLIB`) the same photo gave 0.55 and 0.39 in 123 ms on a debug build. It knows only its 525 species (a Blue Jay is not among them). Hugging Face had no insect classifier in this layout on that date; the search shows one when it appears.

#### (b) CLIP-family model (BioCLIP)

Designed and verified on #246. A CLIP model gives a vector for a picture and one for a text; Owlbum compares the picture's vector with the vectors of every name in its species list ("zero-shot").

| Piece | Rule |
|---|---|
| Recognised as | Pipeline `zero-shot-image-classification`, or `image-classification` with no classifier ONNX file but an image and a text encoder. |
| Encoders | An image encoder: an ONNX file whose name has `image`, `vision` or `visual` (and not `text`); a text encoder: an ONNX file whose name has `text`. When several fit, the smallest of each. Neither may have its weights in a separate file. |
| Tokenizer | `tokenizer.json`, read by the `tokenizers` library at Add (refused when it cannot be read or has no `<|endoftext|>`: "its tokenizer.json can't be read"). |
| Picture | The shorter side to the image encoder's input size (224 when free), the centre square, OpenAI CLIP's mean and spread (`0.48145466, 0.4578275, 0.40821073` / `0.26862954, 0.26130258, 0.27577711`), bicubic. A `preprocessor_config.json` is not read. |
| Shapes, checked at load | Image encoder: one float32 input `[batch, 3, H, W]`, a float32 output `[batch, D]` with D fixed. Text encoder: one int64 input `[batch, L]` (77 when L is free; a fixed batch means one name at a time), a float32 output `[batch, D]`, the same D. Exports that take or give float16 are refused at load. |
| Species list | Compiled into Owlbum (`owlbum-core/src/tagging/species.txt`): every bird species (class Aves, 11,045) and every insect species with a common name (class Insecta, 20,299), 31,344 names, from `imageomics/TreeOfLife-200M` `embeddings/txt_emb_bioclip-2.json` (CC0-1.0, revision `5f2dc493`), the list BioCLIP 2 was trained against, with common names from the GBIF Backbone Taxonomy (CC-BY 4.0; `notices/species-list.txt`). Lines are `> kingdom phylum class order family` headers, then `genus species<TAB>common name`. |
| Prompt | BioCLIP's "taxonomic and common name" text: `a photo of Animalia Chordata Aves Passeriformes Corvidae Cyanocitta cristata with common name Blue Jay.` (without ` with common name ...` when there is none). Token ids are cut to L (keeping the end token) or padded with the end token. |
| Label | The common name in lower case, spaces collapsed; `genus species` in lower case when there is no common name. |

**The list's vectors are made once and cached.** When no other job has work left (#329), and before the first photo of a tagger with the species list, the 31,344 prompts run through the text encoder in batches of 64, as unit vectors, into `<model folder>/species-<first 16 hex of the list's SHA-256>.f32` (the 8 bytes `OWLSPV1` and a zero byte, D and N as little-endian u32, then N x D float32; 64 MB for BioCLIP). Every 8 batches the progress is written to `species-<hash>.part`, so a load that is stopped resumes where it stopped. Later loads read the file (about a second). A changed list has another hash and is embedded again. The first load is slow (about 80 to 100 ms a name on the busy 4-thread development machine, so 40 to 50 minutes; less on a faster machine): it has its own limit, `species_list` = 2 hours, instead of the 180 s load limit, and closing the album or Owlbum stops it without marking the part not working. Removing the model deletes its folder with the cache. While it runs the tagging bar says how many names are read ("The tagging bar"), and so does the log.

Verified model (2026-11-28): [`jsteinshouer/trail-bingo-bioclip-onnx`](https://huggingface.co/jsteinshouer/trail-bingo-bioclip-onnx) @ `25d50dd481d6a748ce78c8bc513a420bf7d3d279`, MIT, BioCLIP (ViT-B/16) exported by open_clip and `torch.onnx`: `image_encoder_fp16.onnx` 172,899,543 bytes (`pixel_values [batch, 3, 224, 224]` to `embeddings [batch, 512]`), `text_encoder_fp16.onnx` 127,573,460 bytes (`input_ids [batch, 77]` to `embeddings [batch, 512]`), weights stored as float16 and computed as float32, `tokenizer.json`; 302 MB in all. Results on Wikipedia photos are on #246; the opt-in test `a_clip_species_model_when_one_is_given` (`OWLBUM_TEST_CLIP`, `OWLBUM_TEST_CLIP_PHOTOS`) runs it through Owlbum's runner. BioCLIP 2 (ViT-L/14) is better, notably on insects, but its exports with both encoders were 858 MB and float16-only (half a second a name, 4 s a photo on the processor) on that date; one fits once a float32-math or int8 export appears (the limit was then 600 MB; it is 2 GB since issue 310). Exports with only an image encoder (most BioCLIP 2 ones) cannot embed the list and are refused ("it has no image and text encoder ONNX files").

#### (c) A model from this computer

Issue 310: the most accurate classifiers for wildlife (EVA02-Large fine-tuned on iNaturalist 2021 by timm, 92.05% top-1 over 10,000 species) have no ONNX copy on Hugging Face, and Owlbum downloads only from there. The owner chose not to host a converted copy (2026-12-04), so a classifier can also be added from a folder on this computer: **Add from this computer…** beside **Find a model on Hugging Face** in a Classify tagger's form (`tagging_custom_add_folder`, which opens the native folder picker and answers the model, or null when cancelled).

| Piece | Rule |
|---|---|
| The folder | Exactly one ONNX file (any name ending in `.onnx`; none: "That folder has no ONNX file (.onnx).", more: "That folder has more than one ONNX file. Keep only the model's, then try again."), its external data file if it has one (`{onnx}.data` or `{onnx}_data`), `config.json` ("That folder has no config.json, which names the model's labels.") and, if present, `preprocessor_config.json`, read as layout (a). Other files are ignored. |
| Licence | The `license:` line of the front matter of a `README.md` in the folder, as Hugging Face model cards write it; "Not stated" when there is none. |
| Size | At most 4 GB, all files together. |
| Copy | The files are copied into `<models>/local-incoming-<random>/` and hashed while they are copied, then the folder is renamed to the model's id, so the original folder can be deleted. A copy that fails is removed ("The model's files could not be copied: {reason}"). The files are vouched for in `verified.json` at once, so the model is ready to use. |
| Entry | In `custom.json` with `source: "local"`: `repo` is the folder's name (1 to 100 characters), `revision` the first 40 hex characters of the ONNX file's SHA-256, `id` `local-` + the name in lower case with other characters as `-` (at most 40) + `-` + the revision's first 8 characters. Adding the same files again answers the model already added. |
| Download | Never: `tagging_download` refuses it ("This model was added from this computer. Remove it, then add its folder again."). In Settings a local model whose files are missing or changed shows "Its files are missing or changed. Remove it, then add its folder again." and Remove. |

For a converted EVA02 model, use Advanced → Add Model → choose a model folder. Name its output and enable Look closer if wanted. The folder is inspected before it is copied, and the licence is shown before confirmation.

**The conversion script**, `scripts/models/inat21-to-onnx.py` (Python, PyTorch for the processor, timm, onnx, onnxruntime), downloads `timm/eva02_large_patch14_clip_336.merged2b_ft_inat21` at commit `e3840d8ba7d93092d9c23dfb02b5df5d30917f79` (CC-BY-NC-4.0), exports it with `torch.onnx.export` (opset 17, the TorchScript exporter, timm's fused attention off because it does not trace) to one float32 `model.onnx` with a free batch dimension, checks the ONNX file's top 5 against PyTorch's on three random pictures, and writes `config.json` (the model's own: `label_names` and `pretrained_cfg`) and a `README.md` with the licence and credits. Verified 2026-12-04: `model.onnx` 1,270,333,015 bytes, input `pixel_values [batch, 3, 336, 336]`, output `logits [batch, 10000]`, largest score difference 0.00004; labels are `Genus species`. Through Owlbum's runner (the opt-in test `a_custom_classifier_when_one_is_given` with `OWLBUM_TEST_CLASSIFIER_ONNX=model.onnx`) on a debug build, on the medium thumbnail: a gray hairstreak on milkweed 0.94 (0.98 with Look closer), a grizzly bear "ursus arctos" 0.91, a katydid "oak bush-cricket" 0.95 (0.98), each in about 2.3 s (35 to 50 s with Look closer).

### Results

```text
species(picture):
  x      = picture resized, cropped and normalised as the spec says   // classify::tensor
  scores = softmax(model(x))          (sigmoid for a multi-label model)
  keep the labels with score >= 0.25, best first (ties: label order),
       one entry for each label, at most 3
```

With Look closer (above), `scores` is each label's better score of the whole picture and the surest part.

For a CLIP model:

```text
species(picture):
  v      = unit(image_encoder(picture prepared as above))
  sims_i = dot(v, list_vector_i)                       // cosine
  p_i    = softmax over the list of 100 * sims_i
  keep the names with p_i >= 0.25 and sims_i >= 0.30, best first (ties: list order),
       one entry for each label, at most 3
```

The share alone is not enough for CLIP: a softmax over the list always has a winner, and on photos with no bird or insect (a dog, a fox, a pizza, a rose, a tower) BioCLIP gave its winner up to 0.56 of the softmax over the full list (0.84 over a 430-name subset), but at a cosine of at most 0.283, against 0.33 to 0.36 for real matches; the floor of 0.30 sits between. Both numbers are stored in the model's entry (`threshold`, `min_cosine`).

A classifier's labels are made fit to be keywords: `_` is a space, a leading WordNet id (`n01440764`) and anything after the first comma are dropped, spaces are collapsed, lower case, at most 100 characters. A label that is a `genus species` name in the species list compiled into Owlbum (layout (b)) becomes that species' common name in lower case, such as "ardea herodias" to "great blue heron" (issue 310); other scientific names stay as they are. A model whose labels are mostly numbers or `LABEL_n` is refused at Add ("its labels are numbers, not names").

**Look closer** (issue 310) is a Classify tagger's option (`options.look_closer`, off by default; part of the options hash only when on). The model looks at the whole picture, then at square parts of it: squares the picture's shorter side long, then half of it, each overlapping its neighbours by half and reaching every edge, leaving out any size smaller than the model's input. The part whose highest score is the highest of all is kept, and each label takes the better of its score on the whole picture and on that part; the threshold and the most labels then apply as usual. The part is kept as a box for the labels it decided ([Boxes](#boxes)). Only the one part counts: when each label took its best score over every part, parts of fur, bark or water gave confident wrong species (on a bear: "sus scrofa" 0.80 and "weka" 0.49 beside "ursus arctos" 0.91). On the 1,600 px medium thumbnail of a 3:2 photo with a 336 px model that is 26 parts besides the whole, so a photo takes about 27 runs (about 45 s with EVA02-Large on the development machine, against 2.3 s); the time limit of a run is 40 times the classifier's 30 s.

The result is a `tags` row of the tagger (`tagger = 'species'` for the Species tagger) with the species in its `keywords` column (`[{label, score}]`). The newest done species row adds its labels to `photo_labels` as keywords, so search and the keyword filter find them. The details panel shows them as chips in the tagger's own section (`TaggerTags.labels`). A photo with none is `done` with no species.

### The "works with Owlbum" filter

Each search result is judged, and a result Owlbum cannot run says why ("Can't be used: {reason}"):

| Check | Reason |
|---|---|
| Not gated and not private | "it needs a Hugging Face account (gated)" |
| `pipeline_tag` is `image-classification` | "it is not an image classifier" |
| One of the ONNX files above | "it has no ONNX file" |
| A `config.json` | "it has no config.json" |
| No other file named after the ONNX file than its external data file (`{onnx}.data`, `{onnx}_data`) | "its weights are in a separate file" |
| A licence tag | "its licence is not stated" |
| At most 2 GB, all files together (when sizes are known; 600 MB before issue 310) | "it is too large ({size}; the limit is 2.0 GB)" |
| The ONNX file's SHA-256 is listed (LFS), and its external data file's | "Hugging Face gives no checksum for its ONNX file" |

A CLIP model (layout (b)) is judged by the same rows, except that the classifier rows (pipeline, ONNX file, `config.json`) are replaced by: an image and a text encoder ("it has no image and text encoder ONNX files") and a `tokenizer.json` ("it has no tokenizer.json"); both encoders need their SHA-256 listed and neither may have separate weights.

Add checks again at the pinned commit, then reads `config.json` and `preprocessor_config.json` and refuses a model whose labels or picture settings cannot be read (the reasons of the Labels and Picture settings rows above).

### Search

`tagging_hf_search(query)`: the text is trimmed and cut to 100 characters; fewer than 2 characters is refused ("Type at least 2 letters to search."). One request:

`GET https://huggingface.co/api/models?search={query}&pipeline_tag=image-classification&filter=onnx&sort=downloads&direction=-1&limit=30&full=true`

then the same with `pipeline_tag=zero-shot-image-classification` for CLIP-family models (a failure of this second request leaves only the first list; a repository in both is listed once). Then, at the same time, for each of the first 8 results that pass the filter so far: `GET https://huggingface.co/api/models/{repo}/revision/{sha}?blobs=true`, for sizes and the LFS hashes. A lookup that fails leaves that result without a size. Usable models come first, then the rest, each group by downloads. Each result has `repo`, `revision` (the commit seen), `downloads`, `likes`, `licence`, `bytes`, `why_not` and `added`.

### Add, pinning and safety

`tagging_custom_add(repo, revision)`, after the user confirms "Add {repo} ({size}, licence {licence}) and download it from Hugging Face?":

1. Checks the names: `owner/name` of letters, digits, `-`, `_` and `.` (at most 96 each, no `..`); the revision is 40 hex characters. The page names a repository, never a URL.
2. Reads the repository at that commit (`…/revision/{revision}?blobs=true`) and runs the filter with sizes.
3. Fetches `config.json` and `preprocessor_config.json` at that commit (at most 16 MB each), checks each is the size the API lists, hashes it, and reads labels and picture settings.
4. Pins every file: the two JSON files with the SHA-256 Owlbum computed, the ONNX file with the SHA-256 Hugging Face lists for it. A CLIP model pins `tokenizer.json` (fetched, read and hashed by Owlbum), the image encoder and the text encoder, in that order; its `labels` is the species list's length, with `kind: "clip"`, `text_onnx` and `min_cosine` in its entry (entries without `kind` are classifiers).
5. Saves the entry in `<app data>/models/custom.json` (through a temporary file and a rename) and adds it to the catalogue. The page then calls `tagging_download`, and the download is the one in Model download: every file at the pinned commit, every hop checked, every file's size and SHA-256 checked before it is used.

The id is `hf-`, the repository in lower case with every other character as `-`, and the commit's first 8 characters (`hf-chriamue-bird-species-classifier-c8b21183`). Adding the same repository and commit again changes nothing. A newer commit of the same repository is a different model.

What is never done: running any code from a repository (no Python, no `trust_remote_code`, no tokenizer or processor code), fetching any file the entry does not pin, sending an account, token or cookie. Only JSON is read and only the ONNX file is run, by ONNX Runtime, on the processor.

`custom.json` is read at start. An entry that Add could not have made is ignored and logged: its id must be the one its repository and commit give, its files' paths must stay inside the model's folder, every file needs a size and a SHA-256, `config.json` (a CLIP model: `tokenizer.json`, and a text encoder other than its image encoder) and the ONNX file must be among them, a CLIP model needs `min_cosine` between -1 and 1, and the total must be at most 2 GB. An entry with `source: "local"` (issue 310) instead needs the `local-` id its folder name and ONNX hash give, must be a classifier, and may total 4 GB.

Remove (`tagging_remove`) deletes the files and the entry, and removes the taggers that use the model. Results in albums stay.

### Settings

Advanced → Add Model offers suggested models and a checked Hub link. An existing tagger’s Edit dialog also retains Find a model on Hugging Face for Match words and Classify as a compatibility route.

```text
| [ (search) bird, insect, butterfly…          ] [Search]          |
| Image classifiers with an ONNX file work, and CLIP models such as |
| BioCLIP with an image and a text ONNX file; a CLIP model names    |
| birds and insects from Owlbum's list of 31,000 species, and its   |
| first start, which reads the whole list, can take half an hour.   |
| Each model is pinned to the version you add and checked before it |
| runs; nothing in it is run but the model itself.                  |
| chriamue/bird-species-classifier                          Added  |
|     216,360 downloads · mit · 34 MB                              |
| dennisjooo/Birds-Classifier-EfficientNetB2                 [Add] |
|     339 downloads · apache-2.0 · 34 MB                           |
| dima806/bird_species_image_detection                             |
|     1,200 downloads · apache-2.0                                 |
|     Can't be used: it has no ONNX file                           |
```

- An added model is the model of the tagger being made (its method too), and is listed in Models on this computer with its repository as its label, "{size} · {licence}" and the model actions.
- The search runs on Enter or **Search**. While it runs: "Searching Hugging Face…". No match: `No image classifiers or CLIP models on Hugging Face match "{query}".` A failure shows its message with `role=alert`.
- **Add** opens the strip "Add {repo} ({size}, licence {licence}) and download it from Hugging Face?" with **Cancel** and **Add and download** (focused). Confirming adds the model, starts its download and chooses it for the tagger; the result then reads "Added". A refusal shows its message ("{repo} can't be used: {reason}") and downloads nothing.
- The licence is shown as the repository states it. Unlike the built-in catalogue (MIT, Apache-2.0 or BSD-3-Clause only), a custom model's licence is the user's choice; a non-commercial licence such as `cc-by-nc-4.0` is shown, not refused.

### Network and limits

The search and Add are requests the user makes in Settings, by Rust, to `huggingface.co` only, through the same client and allowed-hosts rule as model downloads (30 s to connect, 60 s for an answer, at most 16 MB read). Offline, both fail with "Couldn't reach Hugging Face. Check the internet connection and try again."; added and installed models keep working.

| Limit | Value |
|---|---|
| Species models running | One (the chosen one), one photo at a time |
| A custom model's files | 2 GB in all from Hugging Face; 4 GB from this computer |
| One picture | 30 s |
| A CLIP model's first load (embedding the species list) | 2 hours, can be stopped, resumes |
| Species kept for a photo | 3, each with a score of at least 0.25 (CLIP: and a cosine of at least 0.30) |

### Errors

| Command | Code | Message |
|---|---|---|
| `tagging_hf_search` | `hf_search_failed` | "Type at least 2 letters to search.", "Couldn't reach Hugging Face. Check the internet connection and try again.", "Hugging Face answered {status}. Try again later.", "Hugging Face sent an answer Owlbum did not expect." |
| `tagging_model_inspect` | `source` (Hub link or repository) | `ModelPreview` | read-only compatibility, licence, size and method; pinned revision |
| `tagging_model_folder_inspect` | — | `ModelPreview?` | folder picker and read-only inspection; null when cancelled |
| `tagging_model_folder_add` | `folder`, `revision` (inspection stamp) | `ModelInfo` | verify, copy and register the inspected local model |
| `tagging_custom_add` | `model_not_usable` | "That is not a Hugging Face model name (owner/name).", "Hugging Face has no model {repo}.", "{repo} can't be used: {reason}", or one of the search's messages. |

## Local program

Issue 286. A **Local program** tagger hands each photo to a program on this computer and keeps what it answers: text, labels, or both. It is the way to wire in a model Owlbum cannot run itself, such as a vision model in Ollama or a script of your own. Owlbum talks only to a program it starts or to an address on this computer, so nothing about a photo leaves the computer. It needs no model download and no ONNX Runtime: a list of only Local programs runs without it, and when the runtime will not start, the model taggers stop and the Local programs carry on.

A Local program tagger has no model (`model_id` is null); its rows in `tags` have the model id `local-program`. Its options are `program` (below), `time_limit` (seconds, 1 to 600; null is 60), `threshold` (null keeps every label) and `max_labels` (null is 20).

```rust
#[serde(tag = "form", rename_all = "snake_case")]
pub enum Program {
    Command { program: String, args: Vec<String> },  // an executable and its arguments
    Endpoint { url: String, body: Option<String> },  // an http:// address on this computer
}
```

### The command form

- **What runs.** `program` is the executable's full path, or a name found on the PATH; surrounding quotes are dropped. It runs once per photo with `args`, at most 50 of at most 4,096 characters each. **Nothing goes through a shell**: each argument is one argument of the new process, whatever it holds, and no text from a photo is ever parsed as a command line.
- **Placeholders**, filled in inside each argument (`--file={path}` stays one argument):

| Placeholder | Becomes |
|---|---|
| `{path}` | The photo's file, as it is on disk. A photo whose file cannot be found fails the run. |
| `{image}` | A JPEG (quality 85) of the photo's medium thumbnail, the picture the models get, written to the temporary folder as `owlbum-photo-<random>.jpg` for this run and deleted when it ends. Use it for a RAW file or a video, which a program may not read. |
| `{title}` | The photo's typed title (issue 316), as typed; empty when it has none or the album's Title field is off. See "Telling a describer the title" below. |

- **Reading the answer.** The reply is read from stdout (at most 1 MB). Stdin is empty. Stderr is kept (at most 64 KB) for the error: a program that ends with a code other than 0 fails the run with "The program ended with code {n}: {the end of stderr}". On Windows no console window opens.
- **The time limit.** A program still running at its limit is killed, together with every program it started, and the run fails with "The program took longer than its time limit." A program that ends but leaves a child holding its output fails with "The program ended, but its output did not." Each command runs in a group of its own (a Job Object on Windows, a process group on Linux), and when the run ends, however it ends, whatever the program left running in that group is stopped, so a wrapper (a `.cmd` file, a shell script, `python script.py`) leaves nothing behind. A server the program needs between photos is started before tagging, not by the program.

### The address form

- **Where it may go.** `url` must be `http://` with the host `localhost`, `127.0.0.1` or `[::1]`, an optional port and any path; anything else is refused when the tagger is saved and again before each request ("{host} is not this computer. Only localhost, 127.0.0.1 and [::1] are allowed, so the photo never leaves the computer."). A name such as `localhost.example.com` is not `localhost`. Text without `http://` gets it (`localhost:11434/api/generate`). Before each request the host is resolved, and every address it resolves to must be a loopback address. No user name, no `https`.
- **No redirects, no proxy.** A redirect is never followed: any 3xx answer fails the run ("The address answered with a redirect…"). The request never uses a proxy, whatever the environment says, since a proxy would carry the photo off the computer.
- **What is sent.** One `POST` with `Content-Type: application/json` and the `User-Agent` `Owlbum/{version}`. With no body template, the body is `{"image": "<base64 JPEG of the medium thumbnail>", "name": "<file name>", "path": "<the photo's file>", "title": "<its title, or empty>"}`. A **body template** (JSON, at most 64 KB) replaces it: in every string of the template, `{image}` becomes the base64 JPEG, `{path}` the file, `{name}` the file name and `{title}` the title, all in one pass, so a title that holds a placeholder's text (`{image}`) goes in as typed. This is how the request is shaped for a server such as Ollama.
- **What is read.** A 2xx answer's body, at most 1 MB. Any other status fails the run with "The address answered {status}: {the start of its body}". The time limit covers the whole request.

### The reply

```json
{ "text": "A great blue heron standing in shallow water.",
  "labels": ["bird", { "label": "great blue heron", "score": 0.92 }] }
```

- `text`: a string or null. Trimmed; at most 2,000 characters are kept.
- `labels`: a list of strings (score 1) or objects with `label` and an optional `score` from 0 to 1. Labels are made lower case with spaces collapsed, cut to 100 characters, and a repeated label keeps its best score. Those under the tagger's threshold are dropped, then the best `max_labels` are kept, best first. At most 1,000 labels.
- A label object may also give `"box": {"x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4}`. The values are fractions of the upright photo (left, top, width and height). Owlbum clips rectangles to the photo and ignores invalid or empty rectangles while keeping their labels. Each rectangle for a retained label and above the score threshold is kept, including multiple finds with that label. The rectangles appear in Boxes and count as objects.
- At least one of the two must be there. Other fields are ignored.
- **A server's wrapping.** When the object has neither `text` nor `labels` but has a string `response` (Ollama's `/api/generate`) or `message.content` (Ollama's `/api/chat`), that string is read as the reply when it is a JSON object, and as the text otherwise.
- **Errors** say what is wrong: "The reply is not JSON. Expected {"text": "…", "labels": ["…"]}.", "In the reply, "labels" must be a list.", "Label 2 of the reply must be a string or {"label": "…", "score": 0.9} with a score from 0 to 1.", "The reply has no text and no labels.", "The reply is larger than 1 MB."

**Stored** like any tagger's results: the text in the row's `description`, the labels in its `keywords` with their scores, and the rectangles and object counts through the usual object storage, under the model id `local-program`. The photo info panel shows them in the tagger's own section (written by "Local program"), and they are in the text search, `tag:` and `<tagger name>:value`.

### Telling a describer the title

(Issue 316, from #314.) A model asked in words can describe a photo better when it is told what the photo is: told "a bald eagle", it has less reason to guess at a pink beak. This has not yet been tried against a real model. A body template or an argument can hold `{title}` for this, as in `"prompt": "This photo is titled \"{title}\". Describe what you see in one sentence."`. It is the owner's choice, not a default, for three reasons:

- A model told the answer may repeat it without looking. Compare a few photos with and without the title (a large bird, a small one, a landscape) before tagging a whole album this way.
- A photo with no title gets an empty one, so the prompt should still read sensibly without it (`titled ""`, or `Title: {title}`).
- The title is read when the photo is tagged. A title typed afterwards changes nothing until the tagger runs on the photo again. Regenerate can rerun that Local program on one photo using its current title; changing the tagger's options instead queues all its photos again.

The built-in Describe models take no prompt, so this is only for a Local program.

**Which sentence a copy gets.** A saved copy's alt text (`Iptc4xmpCore:AltTextAccessibility`, [Editing](06-editing-and-file-actions.md)) is the newest `done` sentence of any tagger for the photo. A Local program that runs after the built-in Describe tagger therefore wins, but a later Regenerate of the built-in one takes it back. To be sure the copies carry the program's sentences, pause or remove the built-in Describe tagger.

### An Ollama example

With [Ollama](https://ollama.com) running a vision model (`ollama pull llava`), a Local program tagger with the address `http://localhost:11434/api/generate` and this body template:

```json
{
  "model": "llava",
  "prompt": "Describe this photo in one sentence and give up to five one-word labels. Answer only with JSON: {\"text\": \"...\", \"labels\": [\"...\"]}",
  "images": ["{image}"],
  "stream": false,
  "format": "json"
}
```

Ollama answers `{"model": "llava", "response": "{\"text\": \"…\", \"labels\": […]}", "done": true, …}`; Owlbum reads the reply inside `response`. A model on CPU can take a minute or more a photo, so give a time limit to match.

### A command example

A script that answers the reply format, run as program `python` with the arguments `C:\Tools\tag.py` and `{image}` (one per line):

```python
import json, sys
path = sys.argv[1]
print(json.dumps({"text": None, "labels": ["example"]}))
```

### Failures

Every failed run (a program that will not start or ends with an error, a time limit passed, an address that refuses, an answer that is not the reply format) writes a failed row with the sentence above, and counts as a **loss**: three in a row stop the tagger and put it in the not-working set, as for a model ("The broken-model rule"). A run that works clears the count. Try again (`tagging_restart`), Retry failed, or any change to the list starts it again. Closing the album ends the run in hand at once (a command is killed) and writes nothing.

### Test on this photo

`tagging_program_test(id, tagger)` runs a Local program draft, as given and not yet saved, on the photo `id` of the open album, by the same rules, and answers the checked text and labels, plus regions when supplied. It writes nothing. Errors: `tagger_invalid` with `details.field` `program` or `time_limit`; `photo_not_found` (no album open, or no such photo); `program_failed` with the sentence a failed row would hold.

## Network rules

- **Local programs stay on this computer.** A Local program tagger's address must be `localhost`, `127.0.0.1` or `[::1]` over `http://`, checked when it is saved and before each request, with every address the host resolves to a loopback address; redirects are never followed and no proxy is used (see Local program). A command runs on this computer; what it does is the user's own program's business.
- **Models never use the network.** A model is a folder of local files given to the runtime. Neither `ort` nor any wrapper around it is allowed to fetch anything at run time. Owlbum drives `ort` directly and does not use `usls` (#52).
- **Downloads happen only on request.** Files are fetched only after the user confirms Download in Settings (models) or on the tagging bar (ONNX Runtime itself, see "Downloading the runtime"). Nothing is fetched in the background. There is no check for newer models: the built-in catalogue is fixed in each version of Owlbum, and newer models come in through the user's own search (Custom models).
- **Search and Add happen only on request.** The search for custom models and Add ask the Hugging Face API, by Rust, only when the user presses Search or confirms Add (see Custom models).
- **Who makes the request.** Rust, never the webview. The page has no way to name a URL: `tagging_download` takes a model id, and the URL is built from the catalogue; `tagging_hf_search` takes search text, and `tagging_custom_add` a repository name and a commit, both checked before any URL is built from them. `tagging_licence_open` takes a licence's name and a repository, and opens an address Rust makes from them in the browser.
- **Where it may go.** Only to URLs that pass the allowed-hosts rule, on every redirect hop, over HTTPS.
- **What is trusted.** Not the host. Every file is pinned to a commit and checked against the SHA-256 compiled into Owlbum (or, for a custom model, pinned at Add) before it is used.
- **What is sent.** The request path (repository, commit, file name), a `Range` header when resuming, and a `User-Agent` of `Owlbum/{version}`. No account, no token, no cookie, and nothing about the user's photos.
- **Offline.** A download fails with "Couldn't reach Hugging Face…" and keeps its `.part` files. Installed models, tagging, Regenerate and search by meaning all work with no network.

## Downloading the runtime

The owner's feedback on 0.1.7 (#227). An installed Owlbum has ONNX Runtime among its resources (see "Packaging"); a bare exe (a test build) or a damaged install may not. When the library is not found, the tagging bar offers to download it instead of only saying "The model runtime would not start".

- **Where tagging looks.** The library the installer put among the resources; else the file named by `OWLBUM_ORT_DYLIB`; else `onnxruntime.dll` next to the program; else `<app data>/runtime/onnxruntime.dll`, where the download puts it. A library that was not found is looked for again at the next start, so Try again (or the end of the download) finds a new one without restarting Owlbum.
- **Asking first.** `tagging_progress` has `runtime_missing` set when the library is missing. With only model taggers in the list `problem` is set too and the queue stops; with Local programs in the list as well, `problem` stays empty, the model taggers go in the not-working set and the Local programs keep tagging, and the bar makes the same offer in its own words (#298). `runtime_missing` without `problem` is reported only while a model tagger is listed, and is cleared when the runtime starts. The bar then reads "Tagging needs ONNX Runtime, Microsoft's library for running the models, and it is not on this computer. Download it (about 6.4 MB on Windows or 11 MB on Linux, from Microsoft's NuGet package)?" with **Download** and **Try again**. Nothing is fetched until Download is chosen (principle 1).
- **What is fetched.** The same package, version and checks as `scripts/fetch-ort.mjs`, which the installer build uses: `Microsoft.ML.OnnxRuntime` 1.31.1 from `https://www.nuget.org/api/v2/package/…` (which redirects to `globalcdn.nuget.org`). Every hop must be HTTPS to `nuget.org` or a `*.nuget.org` host. The package is about 160 MB, so only its parts are fetched with byte ranges: the zip's end and directory, then `runtimes/win-x64/native/onnxruntime.dll` and the two licence texts (about 6.4 MB in all). A server that will not send ranges fails the download rather than sending the whole package.
- **The check.** The library must be exactly 17,253,728 bytes with the SHA-256 compiled in (the script's `LIBRARY_SHA256`; a test checks the two agree). The package's own hash cannot be checked from its parts, so the library's is the check. A library that fails is not kept.
- **Where it goes.** `<app data>/runtime/onnxruntime.dll`, with `onnxruntime-LICENSE.txt` and `onnxruntime-ThirdPartyNotices.txt` beside it; written to `onnxruntime.dll.part` and renamed.
- **Progress.** `tagging_runtime_download` starts it; `runtime_download_progress` (`received`, `total`, `error`, `finished`) moves the bar's progress line ("Downloading ONNX Runtime: 3.2 MB of 6.4 MB", with Cancel, `tagging_runtime_download_cancel`). No byte for 60 seconds fails it.
- **The end.** When the library is in place, tagging starts again (as Try again). A failure says why on the bar ("Couldn't download the model runtime: Couldn't reach NuGet. Check the internet connection and try again.") and offers Download again.
- **Linux.** As built (#181): the same offer, for `runtimes/linux-x64/native/libonnxruntime.so` from the same package (29,345,384 bytes, about 11 MB to fetch, SHA-256 `a96f132e5eb5ca04e23a7d2fc1078fb95aa591e8d71d0f237702ece3a1e0f4ea`), saved as `<app data>/runtime/libonnxruntime.so`. `ort_fetch::PIN` is `WINDOWS_PIN` or `LINUX_PIN` by platform; the test checks both against the script. The bar's question gives both sizes.

## Licences

| Component | Licence | Notes |
|---|---|---|
| Florence-2 base and large (Microsoft; ONNX export by `onnx-community`) | MIT | Downloaded by the user, not shipped with Owlbum. |
| YuNet and SFace (OpenCV) | MIT and Apache-2.0 | Downloaded by the user, not shipped. |
| CLIP ViT-B/32 and ViT-L/14 (OpenAI; ONNX export by `Xenova`) | MIT | Downloaded by the user, not shipped. |
| ONNX Runtime (Microsoft) | MIT | Shipped inside Owlbum. |
| `ort` | MIT or Apache-2.0 | |
| `tokenizers` | Apache-2.0 | |
| Species list (TreeOfLife-200M, Imageomics; GBIF common names) | CC0-1.0; names CC-BY 4.0 | Shipped inside Owlbum (`notices/species-list.txt`). |
| `usls` | Not used (#52) | Nothing was copied from it. |

Everything shipped is listed in the third-party notices. The model licences are shown in Settings beside each model, and in the notices with a line saying the models are downloaded on request. A model may be added to the catalogue only if its licence is MIT, Apache-2.0 or BSD-3-Clause.

## Packaging

ONNX Runtime is a native library. There are two ways to ship it with `ort`.

| | A. `download-binaries` | B. `load-dynamic` |
|---|---|---|
| How | At build time `ort` fetches a prebuilt ONNX Runtime and links it into the Owlbum program. | Owlbum ships `onnxruntime.dll` (Windows) or `libonnxruntime.so` (Linux) as a separate file and loads it at run time from a path it is given. |
| Shipped files | None extra. | One library per platform, as a Tauri resource, from Microsoft's official release. |
| Build | The build machine needs the network. The version is fixed by the `ort` version in `Cargo.lock`. | The release workflow downloads the pinned library and checks its SHA-256. |
| Risks | The prebuilt library may need a newer C library than the oldest Linux Owlbum supports, or may not link cleanly with Tauri's Windows build. | Windows has its own older `onnxruntime.dll` in the system folder; loading by name could pick it up. A missing or blocked file breaks tagging at run time. |
| Installer size | About 15 to 20 MB more. | About the same. |

**Chosen: B** (#52). The prebuilt library of choice A stopped the program with an illegal instruction on a processor without AVX2 (an Intel i5-3550), before any model was loaded, which would take the whole of Owlbum down on such a computer. Microsoft's own library has no such requirement.

Owlbum ships Microsoft's `onnxruntime.dll` (Windows) or `libonnxruntime.so` (Linux) from the NuGet package `Microsoft.ML.OnnxRuntime` 1.31.1 (`runtimes/win-x64/native/onnxruntime.dll`, 17,253,728 bytes, SHA-256 `cb2fa518b18356617f6f9f460c012501da2819ec7e5c1d80bd8f5de20492db0c`; `runtimes/linux-x64/native/libonnxruntime.so`, 29,345,384 bytes, SHA-256 `a96f132e5eb5ca04e23a7d2fc1078fb95aa591e8d71d0f237702ece3a1e0f4ea`) and loads it with `ort`'s load-from-path call, always by a full path, never by name: the path set by the shell, else `OWLBUM_ORT_DYLIB` (development and the real-model tests), else the file next to the program. A missing library makes tagging report "The model runtime would not start: …"; the rest of Owlbum is unaffected. The installers carry the library as a resource, fetched and checked by `scripts/fetch-ort.mjs`, and the shell hands its path to tagging at start (#171; see [Desktop and release](08-desktop-and-release.md), "ONNX Runtime"). A development build has no resources, so it needs `OWLBUM_ORT_DYLIB` or the file beside the program (`scripts/build-test.sh` puts it beside `owlbum-test.exe`).

Other notes:

- No model file is ever put in an installer.
- The release build prints the ONNX Runtime version in the log at the first model load ("ONNX Runtime 1.31.1 loaded from <path>"), and About lists it ("ONNX Runtime 1.31.1", under the credits). The version is read from the library's build info (its `rel-<version>` branch). Before the first model load About says "ONNX Runtime: loads with the first photo-tagging model": opening About does not load the library (#202).
- The prebuilt ONNX Runtime uses the processor's vector instructions when they exist and works without them. No per-processor build is made.

## Commands and events

Photos are named by id. Every error is an `AppError` with a stable code.

| Command | Arguments | Reply | Errors |
|---|---|---|---|
| `tagging_models` | | `ModelsState` | |
| `tagging_download` | `model` | nothing; the download runs in the background | `no_such_model`, `download_busy` |
| `tagging_download_cancel` | | nothing; returns when the download has stopped | |
| `tagging_remove` | `model` | nothing | `no_such_model` |
| `tagging_taggers` | | `TaggerList` (`{ taggers, meaning, meaning_choice }`) | |
| `tagging_tagger_add` | `tagger` (a `TaggerDraft`: name, method, model_id, options) | `TaggerList` | `tagger_invalid` |
| `tagging_tagger_update` | `id`, `tagger` | `TaggerList` | `tagger_invalid`, `no_such_tagger` |
| `tagging_tagger_remove` | `id` | `TaggerList` | `no_such_tagger` |
| `tagging_tagger_move` | `id`, `to` (0 is first) | `TaggerList` | `no_such_tagger` |
| `tagging_tagger_pause` | `id`, `paused` | `TaggerList` | `no_such_tagger` |
| `tagging_tagger_meaning` | `id` (null: the first that can) | `TaggerList` | `no_such_tagger`, `tagger_invalid` |
| `tagging_program_test` | `id`, `tagger` (a Local program `TaggerDraft`) | `ProgramReply` (text, labels, and optional regions); writes nothing | `tagger_invalid`, `photo_not_found`, `program_failed` |
| `tagging_hf_search` | `query` | `{ models: HfModel[] }` (Custom models, "Search") | `hf_search_failed` |
| `tagging_custom_add` | `repo`, `revision` | the added model's `ModelInfo`, not yet downloaded | `model_not_usable` |
| `tagging_licence_open` | `licence`, `repo` | nothing; opens the licence's text in the browser ("Licences") | `model_not_usable` |
| `tagging_status` | | the `tagging_progress` payload | |
| `tagging_pause` | `paused` | nothing | `view_only` |
| `tagging_start` | | nothing; Start tagging (#299) | `view_only` |
| `tagging_restart` | | nothing | `view_only` |
| `tagging_retry_failed` | | `{ cleared }` | `view_only` |
| `tagging_focus` | `ids` | nothing; unknown ids are ignored | |
| `tagging_regenerate` | `id`, `tagger` (a Describe tagger's id, or null for the first) | `PhotoTags` | see Regenerate |
| `tagging_rerun` | `id`, `tagger` | `PhotoTags` | Force a whole-tagger run on this photo and identical copies; see Regenerate. |
| `tagging_runtime_download` | | nothing; the runtime download runs in the background | `download_busy` |
| `tagging_runtime_download_cancel` | | nothing; returns when it has stopped | |
| `search_meaning` | `token` | `{ state, count?, photos?, meaning_start }`; `state` is `ok`, `too_short`, `off` or `unavailable`; `count` and `photos` only with `ok`; `meaning_start` is null when nothing was added | `query_expired` |

| Event | Payload | Defined in |
|---|---|---|
| `tagging_progress` | `{ total, done, failed, paused, started, running, not_working, problem, runtime_missing, step }` | Status |
| `runtime_download_progress` | `{ received, total, error, finished }` | Downloading the runtime |
| `download_progress` | `{ model, received, total, error, finished }` | Model download |
| `album_changed` | `{ revision, reason: "tags" }` | Telling the page that tags changed |

New error codes: `no_such_model`, `download_busy`, `download_failed`, `model_not_ready`, `no_describe_model`, `not_described_yet`, `model_load_failed`, `empty_description`, `tagging_timeout`, `tagging_lost`, `tagging_stopped`, `hf_search_failed`, `model_not_usable`, `tagger_invalid`, `no_such_tagger`, `program_failed`. `view_only`, `photo_not_found` and `query_expired` are the shared codes in [Architecture](01-architecture.md#commands).

## Tests

All tests run locally on Windows and Linux. None needs the network, and none needs a model, except the one opt-in group below.

### The backend trait

Everything that runs a model sits behind a trait in `owlbum-core`, so the queue, the commands and search are tested without one.

```rust
pub struct TagImage<'a> { pub rgb: &'a RgbImage, pub name: &'a str }   // name is for logs and for the fake

pub enum BackendError {
    Load(String),      // the model would not load
    Photo(String),     // this picture could not be handled; becomes a failed row
    Lost(String),      // the model is not loaded, or the run panicked
    Timeout,
}

pub trait TagBackend: Send {
    fn load(&mut self, model: &'static ModelChoice, dir: &Path, threads: usize, deadline: &Deadline) -> Result<(), BackendError>;
    fn unload(&mut self, model: &str);
    fn loaded(&self) -> Vec<&'static str>;                               // the loaded models' ids
    fn describe(&mut self, model: &str, image: &TagImage, deadline: &Deadline) -> Result<Described, BackendError>;   // greedy caption + objects
    fn caption(&mut self, model: &str, image: &TagImage, deadline: &Deadline) -> Result<String, BackendError>;       // sampled caption only
    fn match_words(&mut self, model: &str, words: &Words, scoring: &Scoring, image: &TagImage, deadline: &Deadline) -> Result<Keyworded, BackendError>;   // words + vector
    fn classify(&mut self, model: &str, scoring: &Scoring, image: &TagImage, deadline: &Deadline) -> Result<Vec<KeywordScore>, BackendError>;
    fn text_embedder(&self, model: &str) -> Option<Arc<dyn TextEmbedder>>;   // safe to call from another thread
}
```

Downloads sit behind a second small trait, `Fetch`, with one method that performs a GET and returns the status, headers and a body stream.

### The fake backend

`FakeBackend` is deterministic and instant (with an optional delay).

| Call | Fake result |
|---|---|
| `describe` | "A picture of {words}." where the words come from the file name; objects: the first word, count 2. |
| `caption` | "Another look at {words} ({n})." with a counter, so each Regenerate differs. |
| `keywords` | The file name's words that are in the vocabulary, each with score 1 / count; an 8-number unit vector built from those words. |
| Text vector | Built the same way from the query's words, with a small table of synonyms (`seaside` is near `harbour`), so a matching word gives a high cosine. |
| Scripted faults | By file name: `fail-…` returns `Photo`, `lost-…` returns `Lost` a set number of times, `slow-…` returns `Timeout`; a switch makes the next load fail. |

A fake catalogue has four tiny models (dim 8, keyword threshold 0.2, meaning threshold 0.5). A fake `Fetch` serves their files from memory, supports ranges, makes one redirect hop to a second allowed host, and can be told to ignore a range, cut a body short, corrupt a byte, stall, or redirect to a host that is not allowed.

### Rust tests

| Area | What is checked |
|---|---|
| Catalogue | The rules table; each model's file sizes sum to the stated total; the vocabulary has 564 entries, all unique, all lower case. |
| Allowed hosts | The table of nine URLs. |
| Download | A clean download; resume from a `.part`; a server that ignores the range; a wrong hash deletes the part; a file already present is hashed, and a wrong one is fetched again; cancel leaves no error; one download at a time; every row of the wording table. |
| Install state | Each of the six states; a file changed in place at the same size is caught by verification after a failed load; a tagger whose model is not `ok` waits and does not run. |
| Results | Caption cleaning strips tags; object counting and order; the softmax, threshold, order and cap of 12 on hand-made vectors; a vector of the wrong length is refused. |
| Queue | Focus before scan order; `describe` before `keywords`; nothing runs during a scan, when paused, or in a view-only album; a photo added by the watcher is tagged; a copy takes its twin's rows with no run; a changed file is tagged again; an album closed mid-run writes nothing. |
| Failures | A `Photo` error stores a failed row and is not retried; `tagging_retry_failed` clears and re-runs it; two losses then a success reset the count; three losses stop the part; a timeout stores a failed row and counts as a loss; a failed load stops the part at once; `tagging_restart` clears it. |
| Status | Counts for done, failed and copies; reading the status changes nothing; counts are right while paused and in an album tagged in an earlier session. |
| Regenerate | New text replaces old; objects, keywords and the vector are kept; copies get the new text; it works while paused; one retry after a loss; every row of the error table. |
| Search | `seaside` finds the harbour photos, best first; fewer than 3 letters finds nothing; describe-only finds nothing; a vector with another `dim` is ignored; copies appear once; text matches are not repeated; the other filters apply; at most 200; a vector written after the cache was filled is found. |
| Search speed | A benchmark over 100,000 random vectors of 512 and of 768 numbers. |
| Events | `tagging_progress` on each state change; `album_changed` for tags is held to one in 5 s, with the listed exceptions. |
| Custom models | On recorded Hugging Face answers (`tagging/hf_fixtures/`, no network): the filter's every reason; the search looks up sizes for usable results only and puts them first; failures are sentences; Add pins the commit and every file's SHA-256, refuses numeric labels and a file of another size than listed; `custom.json` round-trips and ignores entries Add could not have made; the bird classifier's labels and picture settings; ConvNeXt and timm settings; label cleaning; the picture tensor; the shape check; the species softmax, sigmoid, threshold, order and cap; a fake custom model fills the Species part, its species become keywords and Remove forgets it. The real classifier runner needs ONNX Runtime and is checked by hand (see "What is supported"). |

### Real-model tests

These run only when `OWLBUM_TEST_MODELS_DIR` names a folder holding downloaded models (`<folder>/<model id>/…`). Without it they are skipped. They never download.

| Check |
|---|
| Each installed model loads from the pinned files and passes its hashes. |
| A description of the lake fixture is longer than 20 characters and contains no `<` or `>`. |
| The same photo described twice greedily gives the same text; three sampled captions are not all the same. |
| The lake fixture has between 1 and 12 keywords and `lake` is one of them. |
| Vectors have the catalogue's `dim` and unit length to 4 decimal places. |
| The text "seaside" scores the harbour fixture above the others, and above the model's meaning threshold. |
| A search text is answered while a describe run is in progress. |
| The measured seconds per photo and peak memory are printed. |

Two more by-hand checks of other lists (issue 290) print the scores thresholds are chosen from. `the_species_list_on_a_builtin_clip_when_asked` runs when `OWLBUM_TEST_CLIP_SPECIES` names a built-in CLIP model's folder (named after its id) and `OWLBUM_TEST_SPECIES_PHOTOS` a `;`-separated list of pictures: it makes the species list ready (printing how long the first time took) and prints each photo's best three species with share and cosine, and the cosines of a few search texts. `a_clip_species_model_when_one_is_given` (`OWLBUM_TEST_CLIP`, `OWLBUM_TEST_CLIP_PHOTOS`) does the same for a CLIP species model with its species list, the keyword list and own words.

### Page tests

Run with Vitest against the faked API module.

| Area | What is checked |
|---|---|
| A tagger's section | Each row of the conditions table; the section of a tagger with no entry is empty; chips toggle a filter across taggers and show `aria-pressed`; "label ×count"; Regenerate calls the section's tagger, its busy text, its lasting busy state, the toast on failure, and the dropped reply after another album opens. The panel adds the photo's tagger sections at the end, titled with their names, and saves them in the order when one is moved. |
| Tagging bar | Each row of the bar table, including "1 photo could not be tagged."; Pause, Resume, Try again and Try failed photos again call the right command. |
| Settings | Tagger rows, install/download states and errors, pause, ordering, rename/remove, licences, meaning choice and model removal. Add Model: choose first, infer method, name output, required word list and custom words/settings, cancel without side effects, checked/pinned links, actionable refusal, local-folder preview then import, explicit download without starting the album. Nested dialog focus and inert parents. Existing Edit and Local program command/test behavior remains covered. |
| Search by meaning | The note row and the fresh row; the 300 ms wait; fewer than 3 letters makes no call; an older reply is ignored. |
| No polling | No timer in the page asks for tagging status or model state. |

## Prototype plan

Done (#52). Its findings are written into The runtime and Packaging above; the plan is kept as a record.

The first spike answers one question: can Rust run the pinned files and get the old program's results? It is done before any other tagging work, on Windows and on Linux.

1. Download the nine `florence2-base-q8` files and the six `clip-base-q8` files by hand, and check their hashes against this document.
2. Make a small command-line program in the workspace that depends on `ort` with `download-binaries`, and on `usls`.
3. With `usls`, load the pinned Florence-2 base files from the local folder with the network unplugged. Record what happened: loaded, wrong file names, wrong inputs, or tried to fetch.
4. Caption the lake fixture greedily with `<MORE_DETAILED_CAPTION>`, and run `<OD>`. Compare both with what the old program stored for the same fixture.
5. Produce three sampled captions (temperature 0.7, `top_k` 50) and check they vary.
6. Load CLIP base. Embed the fixture, the 564 vocabulary prompts and the text "seaside". Compute the keywords as this document says and compare with the old program's. Note the vector length.
7. Measure, for each model, on both platforms: load time, seconds per photo over the fixture album, and peak memory. Do the same for the two large models if time allows.
8. Check that a deadline can stop a run: between decoder steps, and by ending a run through `ort`.
9. Build a release Tauri program that includes the runtime. Start it on a clean Windows 10 machine and on the oldest supported Linux, and tag one photo.
10. Write the findings on the tagging issue, and update the catalogue, the memory figures and this document.

Fallback decisions:

| If | Then |
|---|---|
| `usls` loads the files and gives matching results, but offers no sampling or no deadline | Use `usls` for CLIP. Port its Florence-2 module and add sampling and the deadline check. |
| `usls` cannot load the pinned files, or cannot be kept off the network | Port Florence-2 and write CLIP directly on `ort` and `tokenizers`. CLIP is two session runs and a tokenizer, so this is small. |
| The merged, quantised decoder cannot be driven from Rust in reasonable time | Pin a different export of the same weights (for example separate decoder files), with new catalogue entries. |
| The quantised files give clearly different or worse results under the Rust runtime | Try the half-precision or full-precision files of the same commits, and weigh size against quality on the issue. |
| Captions differ from the old program's only in small ways | Accept, and record examples. An exact match is a goal, not a requirement. |
| Seconds per photo is more than twice the old figure | Try the runtime's other thread settings and graph optimisation levels before accepting. Update the Settings text to the measured figure. |
| `download-binaries` fails on either platform | Switch to `load-dynamic` with a shipped library (Packaging, choice B). |
| A run cannot be ended from outside | Keep the between-steps check and the "stuck" rule. Raise the single-run limits so only a true hang trips them. |

## Open questions

1. **Do the pinned ONNX files load in the Rust runtime as they are?** Answered (#52): yes. Owlbum drives the merged decoder itself (see What runs the models), and the catalogue's file lists are unchanged.
2. **Greedy or beam search for tagging?** Answered (#52): greedy, with the model's `no_repeat_ngram_size` of 3; its `num_beams` is not used (see What runs the models).
3. **The exact prompt strings and vector lengths.** Answered (#52) for the base models: the prompts are read from the pinned files and CLIP base gives 512 numbers. CLIP large's 768 is checked when it loads (a vector of another length fails the load).
4. **Can `ort` end a run in progress on both platforms?** Answered on Windows (#52): a run ended within about half a second of its deadline through the run options. Linux is paused.
5. **Memory.** The figures in this document are estimates. If Florence-2 large needs much more than 1.5 GB, Settings should say so beside the model.
6. **The licence of `usls`.** No longer a question: `usls` is not used and nothing was copied from it (#52).
7. **Database size.** 100,000 vectors add 205 MB (CLIP base) or 307 MB (CLIP large) to the album database. The daily backup leaves the `vectors` table out (see [Data](02-data.md#backups-and-damage)), so a restored backup has its keywords model run again. Whether Tidy should offer to delete rows of models no longer chosen is undecided.
8. **Proxies and certificates.** Whether model downloads should follow the system's proxy settings and certificate store by default, as the updater does, has not been checked on Linux. As built, downloads use `ureq` with `rustls` and its bundled web PKI roots, so they use neither Windows' certificate store nor its system proxy setting; a network that needs either cannot download models.

## Appendix: the keyword vocabulary

The vocabulary is one ordered list of 564 lower-case entries, compiled into `owlbum-core`. It is the ten groups below joined in this order, with any entry that already appeared earlier left out (`drawing` appears twice; the first place counts). The order matters only for ties.

**People and occasions:** person, people, man, woman, child, baby, toddler, boy, girl, teenager, family, couple, friends, crowd, group photo, portrait, selfie, grandparent, bride, groom, wedding, birthday, birthday cake, party, graduation, christmas, christmas tree, halloween, easter, new year, fireworks, concert, festival, parade, ceremony, picnic, barbecue, camping, hiking, holiday, vacation, road trip, reunion, dinner party, baby shower, funeral, school, classroom, sports day, dancing, singing, playing, laughing, smiling, hugging, sleeping, eating, cooking, reading, swimming, running, cycling, skiing, snowboarding, surfing, sailing, fishing, climbing, skating, gardening, painting, drawing, shopping, working, studying, gaming

**Animals:** dog, puppy, cat, kitten, bird, parrot, duck, goose, swan, chicken, horse, pony, cow, sheep, goat, pig, rabbit, hamster, fish, goldfish, turtle, frog, snake, lizard, butterfly, bee, spider, insect, squirrel, deer, fox, bear, wolf, lion, tiger, elephant, giraffe, zebra, monkey, gorilla, kangaroo, koala, panda, penguin, seal, dolphin, whale, shark, crab, jellyfish, owl, eagle, pigeon, seagull, flamingo, peacock, camel, donkey, zoo, aquarium, farm animals, pet

**Nature and landscape:** landscape, nature, mountain, hill, valley, cliff, canyon, volcano, glacier, cave, rock, desert, sand dune, forest, jungle, woods, tree, palm tree, pine tree, autumn leaves, leaf, flower, rose, tulip, sunflower, daisy, cherry blossom, lavender, garden, lawn, grass, meadow, field, wheat field, vineyard, orchard, farm, countryside, river, stream, waterfall, lake, pond, sea, ocean, beach, coast, bay, island, wave, harbour, pier, lighthouse, sand, shell, coral reef, underwater, sky, cloud, blue sky, sunset, sunrise, dusk, night sky, stars, moon, rainbow, storm, lightning, fog, mist, rain, snow, ice, frost, winter, spring, summer, autumn, park, national park, trail, path, mountain view, scenery

**Places and buildings:** city, town, village, street, alley, road, highway, bridge, tunnel, skyline, skyscraper, building, house, cottage, cabin, apartment, castle, palace, tower, church, cathedral, mosque, temple, shrine, monument, statue, fountain, ruins, museum, art gallery, library, market, shop, supermarket, mall, restaurant, cafe, bar, pub, bakery, hotel, hotel room, pool, swimming pool, gym, stadium, playground, amusement park, roller coaster, ferris wheel, theatre, cinema, airport, train station, bus stop, port, marina, parking lot, gas station, hospital, office, factory, warehouse, construction site, square, plaza, old town, harbour town, graffiti, mural, neon sign, street sign, shop window, balcony, rooftop, courtyard, staircase, doorway, window, fence, wall, gate, garden path, backyard, patio, porch, driveway

**Indoors and home:** room, living room, kitchen, bedroom, bathroom, dining room, hallway, garage, attic, basement, sofa, chair, table, bed, desk, shelf, bookshelf, fireplace, lamp, candle, mirror, clock, carpet, curtain, pillow, blanket, plant, houseplant, vase, painting on wall, photo frame, television, computer, laptop, phone, camera, headphones, keyboard, piano, guitar, violin, drum, book, magazine, newspaper, letter, map, toy, teddy bear, doll, lego, board game, puzzle, balloon, gift, present, wrapping paper, decoration, christmas lights, umbrella, bag, backpack, suitcase, luggage, hat, sunglasses, glasses, shoes, boots, dress, suit, jacket, coat, scarf, costume, uniform, jewellery, watch, ring, flowers in vase, bouquet

**Food and drink:** food, meal, breakfast, lunch, dinner, dessert, snack, cake, cupcake, cookie, bread, sandwich, burger, pizza, pasta, noodles, rice, sushi, salad, soup, steak, chicken dish, seafood, fish dish, fruit, apple, banana, orange, strawberry, grapes, watermelon, lemon, vegetables, tomato, carrot, potato, cheese, eggs, chocolate, ice cream, candy, pie, pancakes, coffee, tea, cup, mug, wine, beer, cocktail, juice, water bottle, glass, plate, bowl, cutlery, picnic blanket, street food, food market, buffet, kitchen table

**Vehicles and transport:** car, vintage car, truck, van, bus, train, tram, subway, motorcycle, scooter, bicycle, boat, sailboat, ship, cruise ship, ferry, canoe, kayak, yacht, airplane, helicopter, hot air balloon, tractor, taxi, police car, fire truck, ambulance, skateboard, stroller, wheelchair, horse and cart

**Sport and play:** football, soccer, basketball, tennis, golf, baseball, cricket, rugby, hockey, volleyball, boxing, yoga, martial arts, horse riding, race, marathon, swimming race, trophy, medal, ball, kite, swing, slide, sandcastle, snowman, sledding, water park, trampoline

**Photo kinds and look:** close-up, macro, aerial view, panorama, black and white photo, old photo, scanned photo, blurry photo, dark photo, bright photo, silhouette, reflection, shadow, long exposure, bokeh, night photo, indoor photo, outdoor photo, screenshot, document, receipt, text, sign, poster, drawing, illustration, cartoon, abstract pattern, texture, colourful, pastel colours, gradient, minimalist, symmetry, crowded, empty, quiet, cozy, romantic, happy, funny

**Colours:** red, orange colour, yellow, green, blue, purple, pink, brown, black, white, grey, gold, silver
