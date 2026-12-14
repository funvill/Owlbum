//! Where a model's licence can be read (docs/07-tagging.md, "Licences";
//! issue 329). The page names a licence and a repository; the address is
//! made here, so the page never passes one.

use super::hf;

/// The licences whose own text has a fixed address, by the name a
/// repository or the catalogue gives, in lower case.
const TEXTS: &[(&str, &str)] = &[
    ("mit", "https://spdx.org/licenses/MIT.html"),
    ("apache-2.0", "https://spdx.org/licenses/Apache-2.0.html"),
    (
        "bsd-2-clause",
        "https://spdx.org/licenses/BSD-2-Clause.html",
    ),
    (
        "bsd-3-clause",
        "https://spdx.org/licenses/BSD-3-Clause.html",
    ),
    ("isc", "https://spdx.org/licenses/ISC.html"),
    ("mpl-2.0", "https://spdx.org/licenses/MPL-2.0.html"),
    ("unlicense", "https://spdx.org/licenses/Unlicense.html"),
    ("gpl-3.0", "https://spdx.org/licenses/GPL-3.0-only.html"),
    ("lgpl-3.0", "https://spdx.org/licenses/LGPL-3.0-only.html"),
    ("agpl-3.0", "https://spdx.org/licenses/AGPL-3.0-only.html"),
    (
        "cc0-1.0",
        "https://creativecommons.org/publicdomain/zero/1.0/",
    ),
    ("cc-by-4.0", "https://creativecommons.org/licenses/by/4.0/"),
    (
        "cc-by-sa-4.0",
        "https://creativecommons.org/licenses/by-sa/4.0/",
    ),
    (
        "cc-by-nc-4.0",
        "https://creativecommons.org/licenses/by-nc/4.0/",
    ),
    (
        "cc-by-nc-sa-4.0",
        "https://creativecommons.org/licenses/by-nc-sa/4.0/",
    ),
    (
        "cc-by-nc-nd-4.0",
        "https://creativecommons.org/licenses/by-nc-nd/4.0/",
    ),
];

/// The address of a licence's text, or, for a licence Owlbum does not
/// know by name, of the model's own page on Hugging Face, which has it.
/// None when neither is known (a model added from this computer).
pub fn address(licence: &str, repo: &str) -> Option<String> {
    let name = licence.trim().to_ascii_lowercase();
    if let Some((_, url)) = TEXTS.iter().find(|(n, _)| *n == name) {
        return Some((*url).to_owned());
    }
    hf::valid_repo(repo).then(|| format!("https://huggingface.co/{repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_licence_opens_its_text_whatever_the_case() {
        for name in ["MIT", "mit"] {
            assert_eq!(
                address(name, "Xenova/clip-vit-base-patch32").as_deref(),
                Some("https://spdx.org/licenses/MIT.html")
            );
        }
        assert_eq!(
            address("cc-by-nc-4.0", "a folder").as_deref(),
            Some("https://creativecommons.org/licenses/by-nc/4.0/")
        );
        for model in crate::tagging::catalogue::MODELS {
            // The page makes one link of each part of "MIT AND Apache-2.0".
            for part in model.licence.as_str().split(" AND ") {
                let url = address(part, "").expect("a catalogue licence has a text");
                assert!(!url.contains("huggingface.co"));
            }
        }
    }

    #[test]
    fn another_licence_opens_the_models_page_and_nothing_else() {
        assert_eq!(
            address("openrail", "owner/name").as_deref(),
            Some("https://huggingface.co/owner/name")
        );
        for repo in [
            "my folder",
            "",
            "../x",
            "owner/name/../..",
            "evil.example/a?b",
        ] {
            assert_eq!(address("Not stated", repo), None, "{repo}");
        }
    }
}
