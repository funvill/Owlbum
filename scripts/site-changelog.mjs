// Writes site/changelog.html from CHANGELOG.md (docs/08-desktop-and-release.md,
// "The marketing site"). The page is plain HTML with no script, so it is
// generated here and committed; scripts/check-site.mjs fails when the
// committed page differs from what this script would write.
//
// Only released versions are shown: the Unreleased section changes with
// almost every merge, and the page describes what can be downloaded.
//
// Run: node scripts/site-changelog.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..");
export const changelogPath = join(repo, "CHANGELOG.md");
export const pagePath = join(repo, "site", "changelog.html");

const escape = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Inline markdown as used in CHANGELOG.md: `code`, **bold** and *emphasis*. */
function inline(text) {
  return text
    .split(/(`[^`]*`)/)
    .map((part) =>
      part.startsWith("`") && part.endsWith("`") && part.length > 1
        ? `<code>${escape(part.slice(1, -1))}</code>`
        : escape(part)
            .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
            .replace(/(^|[^*\w])\*([^*\s][^*]*)\*(?!\w)/g, "$1<em>$2</em>"),
    )
    .join("");
}

/** The id of a version's heading: 0.2.2 becomes v0-2-2. */
const versionId = (v) => `v${v.replace(/[^0-9a-z]+/gi, "-")}`;

/** The page for the text of CHANGELOG.md. */
export function render(markdown) {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  // Reference links at the end: [0.2.2]: https://...
  const refs = new Map();
  for (const l of lines) {
    const m = /^\[([^\]]+)\]:\s*(\S+)\s*$/.exec(l);
    if (m) refs.set(m[1], m[2]);
  }

  const versions = [];
  let version = null;
  let block = null; // { kind: "p" | "li", text }
  let list = null; // the open list, an array of items
  const flush = () => {
    if (block === null || version === null) {
      block = null;
      return;
    }
    if (block.kind === "li") list.push(block.text);
    else version.body.push(`<p>${inline(block.text)}</p>`);
    block = null;
  };
  const closeList = () => {
    flush();
    if (list !== null && version !== null && list.length > 0)
      version.body.push(`<ul class="plain">\n${list.map((t) => `  <li>${inline(t)}</li>`).join("\n")}\n</ul>`);
    list = null;
  };

  for (const line of lines) {
    const h2 = /^## \[([^\]]+)\](?:\s*-\s*(.+))?\s*$/.exec(line);
    if (h2) {
      closeList();
      version = h2[1] === "Unreleased" ? null : { name: h2[1], date: h2[2]?.trim() ?? "", body: [] };
      if (version !== null) versions.push(version);
      continue;
    }
    if (version === null) continue;
    const h3 = /^### (.+)$/.exec(line);
    if (h3) {
      closeList();
      version.body.push(`<h3>${inline(h3[1].trim())}</h3>`);
      continue;
    }
    if (/^\[([^\]]+)\]:/.test(line)) continue;
    if (line.trim() === "") {
      if (block?.kind === "p") flush();
      else if (block?.kind === "li") flush();
      continue;
    }
    const item = /^[-*] (.*)$/.exec(line);
    if (item) {
      flush();
      if (list === null) list = [];
      block = { kind: "li", text: item[1].trim() };
      continue;
    }
    if (block !== null && (block.kind === "p" || /^\s/.test(line))) {
      block.text += ` ${line.trim()}`;
      continue;
    }
    closeList();
    block = { kind: "p", text: line.trim() };
  }
  closeList();

  const sections = versions.map((v) => {
    const id = versionId(v.name);
    const ref = refs.get(v.name);
    const title = ref?.startsWith("https://github.com/funvill/Owlbum/") ? `<a href="${escape(ref)}">${escape(v.name)}</a>` : escape(v.name);
    const date = v.date === "" ? "" : ` <span class="muted">${escape(v.date)}</span>`;
    return `<section id="${id}" class="band" aria-labelledby="${id}-heading">
  <div class="wrap narrow">
    <h2 id="${id}-heading">${title}${date}</h2>
${v.body.map((b) => b.replace(/^/gm, "    ")).join("\n")}
  </div>
</section>`;
  });

  const toc = versions.map((v) => `      <li><a href="#${versionId(v.name)}">${escape(v.name)}</a>${v.date === "" ? "" : ` <span class="muted">${escape(v.date)}</span>`}</li>`);

  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Changelog: Owlbum</title>
<meta name="description" content="What changed in each version of Owlbum, the photo browser for the folders you already have.">
<meta name="referrer" content="no-referrer">
<link rel="icon" type="image/png" sizes="32x32" href="img/favicon-32.png">
<link rel="stylesheet" href="style.css">
</head>
<body>
<!-- Generated from CHANGELOG.md by scripts/site-changelog.mjs. Do not edit by hand. -->
<header class="top">
  <div class="wrap top__inner">
    <a class="brand" href="index.html" aria-label="Owlbum, the main page">
      <img src="img/owlbum-icon-128.png" width="36" height="36" alt="">
      <span class="brand__word">Owlbum</span>
    </a>
    <nav aria-label="Pages">
      <a href="index.html">Home</a>
      <a href="manual.html">Manual</a>
      <a href="search.html">Search help</a>
      <a href="changelog.html" aria-current="page">Changelog</a>
      <a href="index.html#download">Download</a>
    </nav>
  </div>
</header>

<main id="top">
  <section class="page-head" aria-labelledby="page-heading">
    <div class="wrap narrow">
      <h1 id="page-heading">Changelog</h1>
      <p class="lead">What changed in each version of Owlbum, newest first. Versions below 1.0.0 are test builds.</p>
      <ul class="plain toc">
${toc.join("\n")}
      </ul>
    </div>
  </section>

${sections.join("\n\n")}
</main>

<footer class="foot">
  <div class="wrap foot__inner">
    <span class="links-row"><a href="index.html">Home</a> <a href="manual.html">Manual</a> <a href="search.html">Search help</a> <a href="changelog.html">Changelog</a> <a href="https://github.com/funvill/Owlbum">Owlbum on GitHub</a></span>
    <span>Copyright © 2026 Owlbum contributors</span>
  </div>
</footer>
</body>
</html>
`;
}

if (process.argv[1] && resolve(fileURLToPath(import.meta.url)) === resolve(process.argv[1])) {
  writeFileSync(pagePath, render(readFileSync(changelogPath, "utf8")));
  console.log(`wrote ${pagePath}`);
}
