//! CLIP-family species models such as BioCLIP (docs/07-tagging.md, "Custom
//! models", layout (b)): the species list compiled into Owlbum, the prompt
//! for each species, the cache of the list's text vectors, and turning a
//! picture's vector into species. Pure functions and plain files; the ONNX
//! runner in [`super::onnx`] uses them.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use image::imageops::FilterType;
use sha2::{Digest, Sha256};

use super::catalogue::Family;
use super::classify::{MAX_SPECIES, Resize, Spec};
use super::results::{self, KeywordScore};

/// The species list: every bird species and every insect species with a
/// common name, from TreeOfLife-200M (CC0-1.0) with GBIF common names.
const LIST: &str = include_str!("species.txt");
/// The smallest softmax share a species needs.
pub const SHARE_THRESHOLD: f32 = 0.25;
/// The smallest cosine between the picture and a species (BioCLIP: matches
/// 0.32–0.36, pictures with no bird or insect at most 0.28).
pub const COSINE_FLOOR: f32 = 0.30;
/// Names embedded in one run of the text encoder.
pub const BATCH: usize = 64;
/// Progress is written to the `.part` file after this many batches.
const SAVE_EVERY: usize = 8;
/// The text length when the text encoder's is free.
pub const TEXT_LEN: usize = 77;
const MAGIC: &[u8; 8] = b"OWLSPV1\0";

/// One species of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Species {
    /// The keyword: the common name in lower case, or `genus species`.
    pub label: String,
    /// BioCLIP's "taxonomic + common name" text.
    pub prompt: String,
    /// "bird" for class Aves, "insect" for class Insecta, else "animal".
    pub kind: &'static str,
}

impl Species {
    /// The text a general CLIP model (not trained on taxonomy) is given:
    /// the name with its kind, as CLIP's authors prompted bird datasets
    /// ("a photo of a blue jay, a type of bird.").
    pub fn clip_prompt(&self) -> String {
        format!("a photo of a {}, a type of {}.", self.label, self.kind)
    }
}

/// Reads the list format: `#` comments, `> kingdom phylum class order
/// family` headers, then `genus species<TAB>common name` lines.
pub fn parse(text: &str) -> Vec<Species> {
    let mut out = Vec::new();
    let mut head = "";
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(h) = line.strip_prefix("> ") {
            head = h.trim();
            continue;
        }
        let (sci, common) = line.split_once('\t').unwrap_or((line, ""));
        let (sci, common) = (sci.trim(), common.trim());
        if sci.is_empty() || head.is_empty() {
            continue;
        }
        let prompt = if common.is_empty() {
            format!("a photo of {head} {sci}.")
        } else {
            format!("a photo of {head} {sci} with common name {common}.")
        };
        let label = if common.is_empty() { sci } else { common };
        let kind = match head.split_whitespace().nth(2) {
            Some("Aves") => "bird",
            Some("Insecta") => "insect",
            _ => "animal",
        };
        out.push(Species {
            kind,
            label: label
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
            prompt,
        });
    }
    out
}

/// The compiled-in list, read once.
pub fn list() -> &'static [Species] {
    static LIST_PARSED: OnceLock<Vec<Species>> = OnceLock::new();
    LIST_PARSED.get_or_init(|| parse(LIST))
}

/// The labels of the compiled-in list, in its order.
pub fn labels() -> &'static [&'static str] {
    static LABELS: OnceLock<Vec<&'static str>> = OnceLock::new();
    LABELS.get_or_init(|| list().iter().map(|s| s.label.as_str()).collect())
}

/// The keyword the list gives a `genus species` name (any case): its
/// common name in lower case, when it has one (issue 310). A classifier
/// whose labels are scientific names shows these instead.
pub fn common_name(scientific: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    static NAMES: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut map = HashMap::new();
        for line in LIST.lines() {
            if line.starts_with(['#', '>']) {
                continue;
            }
            if let Some((sci, common)) = line.split_once('\t')
                && !common.trim().is_empty()
            {
                map.entry(sci.trim().to_lowercase())
                    .or_insert_with(|| common.trim());
            }
        }
        map
    });
    let key = scientific.split_whitespace().collect::<Vec<_>>().join(" ");
    names.get(&key.to_lowercase()).copied()
}

/// The first 16 hex characters of the list's SHA-256: names the cache, so
/// a changed list is embedded again.
pub fn list_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| hash_of(LIST))
}

fn hash_of(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// How a CLIP image encoder wants its picture: the shorter side to `size`,
/// the centre square, OpenAI CLIP's mean and spread.
pub fn picture_spec(size: u32) -> Spec {
    Spec {
        labels: Vec::new(),
        resize: Resize::ShortestEdge(size),
        crop: Some((size, size)),
        rescale: 1.0 / 255.0,
        mean: [0.481_454_66, 0.457_827_5, 0.408_210_73],
        std: [0.268_629_54, 0.261_302_6, 0.275_777_1],
        filter: FilterType::CatmullRom,
        multi_label: false,
    }
}

/// The species of a picture whose unit vector is `v`, against the unit
/// vectors of the list (`vocab[i]` for `labels[i]`): softmax shares with
/// CLIP's logit scale of at least `share`, whose cosine is at least
/// `cosine`, best first (ties by list order), one entry for each label, at
/// most [`MAX_SPECIES`].
pub fn species(
    v: &[f32],
    vocab: &[Vec<f32>],
    labels: &[&str],
    share: f32,
    cosine: f32,
) -> Vec<KeywordScore> {
    results::matches(
        v,
        vocab,
        labels,
        &results::Scoring {
            threshold: share,
            floor: Some(cosine),
            max: MAX_SPECIES,
            closer: false,
        },
    )
}

/// One text's token ids made exactly `len` long: cut (keeping the end
/// token last) or padded with the end token. CLIP's text model reads the
/// place of the first end token, which padding keeps.
pub fn fit_ids(mut ids: Vec<i64>, len: usize, eos: i64) -> Vec<i64> {
    if ids.len() > len {
        ids.truncate(len.saturating_sub(1));
        ids.push(eos);
    }
    ids.resize(len, eos);
    ids
}

/// The name of the cache of the species list as a CLIP species model
/// embeds it (BioCLIP's prompts), inside the model's folder.
pub fn species_stem() -> String {
    format!("species-{}", list_hash())
}

/// The name of the cache of any other list of prompts (issue 290): the
/// keyword list or the species list as another model embeds them. The
/// hash is over the prompts themselves, so a changed list or prompt is
/// embedded again; the cache sits in the model's folder, so it is per
/// model, and goes when the model is removed.
pub fn prompts_stem(prompts: &[&str]) -> String {
    format!("words-{}", hash_of(&prompts.join("\n")))
}

/// The finished cache named `stem` inside a model's folder.
pub fn cache_path(dir: &Path, stem: &str) -> PathBuf {
    dir.join(format!("{stem}.f32"))
}

fn part_path(dir: &Path, stem: &str) -> PathBuf {
    dir.join(format!("{stem}.part"))
}

fn header(dim: usize, count: usize) -> Vec<u8> {
    let mut h = MAGIC.to_vec();
    h.extend_from_slice(&(dim as u32).to_le_bytes());
    h.extend_from_slice(&(count as u32).to_le_bytes());
    h
}

/// Reads vectors written by [`write_rows`]: the header's `dim`, and as many
/// whole rows as the file holds (at most `max`). None when the file is
/// missing or not one of these.
fn read_rows(path: &Path, max: usize) -> Option<(usize, Vec<Vec<f32>>)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = [0u8; 16];
    f.read_exact(&mut h).ok()?;
    if &h[..8] != MAGIC {
        return None;
    }
    let dim = u32::from_le_bytes(h[8..12].try_into().ok()?) as usize;
    if dim == 0 || dim > 8192 {
        return None;
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let rows = (bytes.len() / (dim * 4)).min(max);
    let out = (0..rows)
        .map(|r| {
            bytes[r * dim * 4..(r + 1) * dim * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c))
                .collect()
        })
        .collect();
    Some((dim, out))
}

fn write_rows(path: &Path, rows: &[Vec<f32>], dim: usize, count: usize) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        f.write_all(&header(dim, count))?;
        for r in rows {
            for x in r {
                f.write_all(&x.to_le_bytes())?;
            }
        }
        f.flush()?;
    }
    std::fs::rename(&tmp, path)
}

/// Whether the finished cache named `stem` is there with `count` vectors,
/// by its header and size: nothing else is read.
pub fn cached(dir: &Path, stem: &str, count: usize) -> bool {
    let path = cache_path(dir, stem);
    let mut h = [0u8; 16];
    let Ok(mut f) = std::fs::File::open(&path) else {
        return false;
    };
    if f.read_exact(&mut h).is_err() || &h[..8] != MAGIC {
        return false;
    }
    let dim = u64::from(u32::from_le_bytes([h[8], h[9], h[10], h[11]]));
    f.metadata()
        .is_ok_and(|m| dim > 0 && m.len() == 16 + dim * 4 * count as u64)
}

/// The name of the species list's cache for a model that is given the plain
/// prompts ([`Species::clip_prompt`]).
pub fn plain_species_stem() -> &'static str {
    static STEM: LazyLock<String> = LazyLock::new(|| {
        let prompts: Vec<String> = list().iter().map(Species::clip_prompt).collect();
        let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
        prompts_stem(&prompts)
    });
    &STEM
}

/// Whether the species list is ready on disk for a model in `dir`: the
/// cache [`super::onnx`] writes for each kind of model.
pub fn species_ready(family: Family, dir: &Path) -> bool {
    let stem = match family {
        Family::ClipSpecies => species_stem(),
        Family::Clip => plain_species_stem().to_owned(),
        _ => return false,
    };
    cached(dir, &stem, list().len())
}

/// Embeds a batch of prompts into unit vectors.
pub type Embed<'a, E> = dyn FnMut(&[&str]) -> Result<Vec<Vec<f32>>, E> + 'a;

/// The finished cache named `stem` when it holds `count` vectors of `dim`.
pub fn read_cache(dir: &Path, stem: &str, count: usize, dim: usize) -> Option<Vec<Vec<f32>>> {
    let (d, rows) = read_rows(&cache_path(dir, stem), count)?;
    (d == dim && rows.len() == count).then_some(rows)
}

/// The list's vectors for a model whose folder is `dir`: from the finished
/// cache, or embedded with `embed` (a batch of prompts to unit vectors of
/// `dim`) starting after what a stopped earlier load left in the `.part`
/// file. `go_on` is asked between batches, with how many are done; when it
/// says no, or a batch fails, the progress is saved and the error returned.
pub fn vectors<E>(
    dir: &Path,
    stem: &str,
    prompts: &[&str],
    dim: usize,
    embed: &mut Embed<'_, E>,
    go_on: &dyn Fn(usize) -> Result<(), E>,
) -> Result<Vec<Vec<f32>>, E> {
    let count = prompts.len();
    if let Some(rows) = read_cache(dir, stem, count, dim) {
        return Ok(rows);
    }
    let mut rows = match read_rows(&part_path(dir, stem), count) {
        Some((d, rows)) if d == dim => rows,
        _ => Vec::new(),
    };
    let save = |rows: &[Vec<f32>]| {
        if let Err(e) = write_rows(&part_path(dir, stem), rows, dim, count) {
            tracing::warn!(target: "tagging", "saving the progress of {stem}: {e}");
        }
    };
    let mut batches = 0;
    while rows.len() < count {
        if let Err(e) = go_on(rows.len()) {
            save(&rows);
            return Err(e);
        }
        let end = (rows.len() + BATCH).min(count);
        match embed(&prompts[rows.len()..end]) {
            Ok(more) => rows.extend(more),
            Err(e) => {
                save(&rows);
                return Err(e);
            }
        }
        batches += 1;
        if batches % SAVE_EVERY == 0 {
            save(&rows);
            tracing::info!(target: "tagging", "{stem}: {} of {count} names", rows.len());
        }
    }
    match write_rows(&cache_path(dir, stem), &rows, dim, count) {
        Ok(()) => {
            let _ = std::fs::remove_file(part_path(dir, stem));
        }
        Err(e) => tracing::warn!(target: "tagging", "saving {stem}: {e}"),
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# a comment\n\
        > Animalia Chordata Aves Passeriformes Corvidae\n\
        Cyanocitta cristata\tBlue Jay\n\
        Cyanocitta stelleri\tSteller's  Jay\n\
        > Animalia Chordata Aves Accipitriformes Accipitridae\n\
        Accipiter griseiceps\t\n";

    #[test]
    fn the_list_is_read_into_labels_and_prompts() {
        let s = parse(SAMPLE);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].label, "blue jay");
        assert_eq!(
            s[0].prompt,
            "a photo of Animalia Chordata Aves Passeriformes Corvidae Cyanocitta cristata with common name Blue Jay."
        );
        assert_eq!(s[1].label, "steller's jay");
        assert_eq!(s[2].label, "accipiter griseiceps");
        assert_eq!(
            s[2].prompt,
            "a photo of Animalia Chordata Aves Accipitriformes Accipitridae Accipiter griseiceps."
        );
    }

    #[test]
    fn the_compiled_in_list_holds_birds_and_insects() {
        let all = list();
        assert!(all.len() > 30_000, "{}", all.len());
        let has = |label: &str, class: &str| {
            all.iter()
                .any(|s| s.label == label && s.prompt.contains(class))
        };
        assert!(has("blue jay", " Aves "));
        assert!(has("american robin", " Aves "));
        assert!(has("honey bee", " Insecta "));
        assert!(has("common green darner", " Insecta "));
        assert!(
            all.iter()
                .all(|s| !s.label.is_empty() && s.label.len() <= 100)
        );
        assert_eq!(list_hash().len(), 16);
        assert_ne!(hash_of(SAMPLE), list_hash());
    }

    fn unit(v: &[f32]) -> Vec<f32> {
        super::super::results::unit(v.to_vec())
    }

    #[test]
    fn species_need_both_the_share_and_the_cosine() {
        let vocab = vec![unit(&[1.0, 0.0]), unit(&[0.0, 1.0]), unit(&[0.9, 0.1])];
        let labels = ["a", "b", "c"];
        // Close to "a": its share is large and its cosine high.
        let v = unit(&[1.0, 0.05]);
        let got = species(&v, &vocab, &labels, 0.25, 0.28);
        assert_eq!(got[0].label, "a");
        assert!(got.iter().all(|k| k.score >= 0.25));
        // A picture far from every species gets nothing, whatever the
        // shares say.
        let v = unit(&[-1.0, 0.2]);
        assert!(species(&v, &vocab, &labels, 0.25, 0.28).is_empty());
        assert_eq!(species(&v, &vocab, &labels, 0.25, -1.0)[0].label, "b");
        // At most 3, one for each label.
        let vocab = vec![unit(&[1.0, 0.0]); 5];
        let labels = ["x", "x", "y", "z", "w"];
        let got = species(&unit(&[1.0, 0.0]), &vocab, &labels, 0.0, 0.0);
        let names: Vec<&str> = got.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(names, ["x", "y", "z"]);
    }

    #[test]
    fn token_ids_are_fitted_to_the_length() {
        assert_eq!(fit_ids(vec![1, 5, 9], 5, 9), [1, 5, 9, 9, 9]);
        assert_eq!(fit_ids(vec![1, 2, 3, 4, 5, 9], 4, 9), [1, 2, 3, 9]);
    }

    #[test]
    fn the_vectors_are_cached_and_a_stopped_run_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let prompts: Vec<String> = (0..150).map(|i| format!("p{i}")).collect();
        let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
        let calls = std::cell::Cell::new(0usize);
        let mut embed = |b: &[&str]| -> Result<Vec<Vec<f32>>, String> {
            calls.set(calls.get() + b.len());
            Ok(b.iter()
                .map(|p| vec![p[1..].parse::<f32>().unwrap(), 1.0])
                .collect())
        };
        // Stopped after the first batch: nothing finished, progress kept.
        let asked = std::cell::Cell::new(0);
        let stop_after_one = |_: usize| {
            asked.set(asked.get() + 1);
            if asked.get() > 1 {
                Err("stopped".to_owned())
            } else {
                Ok(())
            }
        };
        assert_eq!(
            vectors(dir.path(), "t", &prompts, 2, &mut embed, &stop_after_one).unwrap_err(),
            "stopped"
        );
        assert_eq!(calls.get(), BATCH);
        assert!(read_cache(dir.path(), "t", 150, 2).is_none());
        assert!(!cached(dir.path(), "t", 150));
        // A batch that fails keeps what came before it.
        let failed = vectors(
            dir.path(),
            "t",
            &prompts,
            2,
            &mut |_| Err("broke".to_owned()),
            &|_| Ok(()),
        );
        assert_eq!(failed.unwrap_err(), "broke");
        assert_eq!(
            read_rows(&part_path(dir.path(), "t"), 150).unwrap().1.len(),
            BATCH
        );
        // The next load goes on from there and finishes.
        let rows = vectors(dir.path(), "t", &prompts, 2, &mut embed, &|_| Ok(())).unwrap();
        assert_eq!(calls.get(), 150);
        assert_eq!(rows.len(), 150);
        assert_eq!(rows[149], [149.0, 1.0]);
        assert!(!part_path(dir.path(), "t").exists());
        assert!(cached(dir.path(), "t", 150));
        assert!(!cached(dir.path(), "t", 151));
        // Then it is read, not embedded.
        let again = vectors(dir.path(), "t", &prompts, 2, &mut embed, &|_| Ok(())).unwrap();
        assert_eq!(calls.get(), 150);
        assert_eq!(again, rows);
        // A cache of another size or dimension is not used.
        assert!(read_cache(dir.path(), "t", 151, 2).is_none());
        assert!(read_cache(dir.path(), "t", 150, 3).is_none());
        // Another list in the same folder has a cache of its own.
        assert!(read_cache(dir.path(), "u", 150, 2).is_none());
    }

    #[test]
    fn a_species_list_is_known_to_be_ready_from_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let n = list().len();
        assert!(!species_ready(Family::ClipSpecies, dir.path()));
        // A list half made is not ready.
        let rows = vec![vec![0.5f32, 0.5]; n];
        write_rows(
            &part_path(dir.path(), &species_stem()),
            &rows[..n / 2],
            2,
            n,
        )
        .unwrap();
        assert!(!species_ready(Family::ClipSpecies, dir.path()));
        write_rows(&cache_path(dir.path(), &species_stem()), &rows, 2, n).unwrap();
        assert!(species_ready(Family::ClipSpecies, dir.path()));
        // A general CLIP model is given other prompts.
        assert!(!species_ready(Family::Clip, dir.path()));
        write_rows(&cache_path(dir.path(), plain_species_stem()), &rows, 2, n).unwrap();
        assert!(species_ready(Family::Clip, dir.path()));
    }

    #[test]
    fn each_list_of_prompts_has_its_own_cache() {
        let a = prompts_stem(&["a photo of cat", "a photo of dog"]);
        assert!(a.starts_with("words-") && a.len() == 6 + 16, "{a}");
        assert_eq!(a, prompts_stem(&["a photo of cat", "a photo of dog"]));
        assert_ne!(a, prompts_stem(&["a photo of cat"]));
        assert_ne!(a, prompts_stem(&["a photo of cat", "a photo of dogs"]));
        // BioCLIP's cache keeps the name earlier versions gave it, so an
        // embedded list is not embedded again.
        assert_eq!(species_stem(), format!("species-{}", list_hash()));
    }

    #[test]
    fn a_general_clip_model_is_given_the_name_and_its_kind() {
        let s = parse(SAMPLE);
        assert_eq!(s[0].kind, "bird");
        assert_eq!(s[0].clip_prompt(), "a photo of a blue jay, a type of bird.");
        let bee = list().iter().find(|s| s.label == "honey bee").unwrap();
        assert_eq!(
            bee.clip_prompt(),
            "a photo of a honey bee, a type of insect."
        );
    }
}
