// Checks the static website in site/ (docs/08-desktop-and-release.md,
// "The marketing site"): on every .html page, every local link and file it
// names exists, every #anchor names an id on its page (on this page, or on
// the other page a link names), it has no script, and it loads nothing from
// another host. Links to other sites are allowed only for anchors, and only
// to the project on GitHub. The changelog page must match what
// scripts/site-changelog.mjs makes from CHANGELOG.md. No network is used.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, normalize, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { changelogPath, pagePath, render } from "./site-changelog.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "site");
const problems = [];
const fail = (msg) => problems.push(msg);

const pages = readdirSync(root).filter((f) => f.endsWith(".html"));
const html = new Map(pages.map((p) => [p, readFileSync(join(root, p), "utf8")]));
const ids = new Map(
  pages.map((p) => {
    const found = [...html.get(p).matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]);
    const seen = new Set();
    for (const id of found) {
      if (seen.has(id)) fail(`${p}: the id "${id}" is used twice.`);
      seen.add(id);
    }
    return [p, seen];
  }),
);
const css = readFileSync(join(root, "style.css"), "utf8");
const allowedHost = "https://github.com/funvill/Owlbum";

function checkLocal(ref, where) {
  const [pathPart, anchor] = ref.split("?")[0].split("#");
  if (pathPart === "") return;
  const full = normalize(join(root, decodeURI(pathPart)));
  if (!full.startsWith(normalize(root))) {
    fail(`${where}: ${ref} points outside site/.`);
    return;
  }
  if (!existsSync(full)) {
    fail(`${where}: ${ref} does not exist.`);
    return;
  }
  if (anchor !== undefined && anchor !== "") {
    const page = relative(root, full).replace(/\\/g, "/");
    const known = ids.get(page);
    if (known === undefined) fail(`${where}: ${ref} names an anchor on a file that is not a page.`);
    else if (!known.has(anchor)) fail(`${where}: ${page} has no element with id "${anchor}".`);
  }
}

for (const [page, text] of html) {
  if (/<script\b/i.test(text)) fail(`${page} has a <script>; the site has no script.`);
  if (/<(iframe|object|embed)\b/i.test(text)) fail(`${page} embeds another page or object.`);
  if (/\son[a-z]+\s*=/i.test(text)) fail(`${page} has an inline event handler.`);
  if (/\sstyle\s*=/i.test(text)) fail(`${page} has an inline style.`);

  // Every tag with src= or href=.
  for (const m of text.matchAll(/<([a-z]+)\b[^>]*?\s(src|href)="([^"]*)"[^>]*>/gi)) {
    const [tag, attr, ref] = [m[1].toLowerCase(), m[2].toLowerCase(), m[3]];
    const where = `${page} <${tag} ${attr}>`;
    if (ref === "") fail(`${where} is empty.`);
    else if (ref.startsWith("#")) {
      if (ref.length > 1 && !ids.get(page).has(ref.slice(1))) fail(`${where}: no element has id "${ref.slice(1)}".`);
    } else if (/^[a-z]+:|^\/\//i.test(ref)) {
      if (tag !== "a") fail(`${where}: ${ref} would load something from another host.`);
      else if (ref !== allowedHost && !ref.startsWith(allowedHost + "/"))
        fail(`${where}: ${ref} is not a link to the project on GitHub.`);
    } else checkLocal(ref, where);
  }
}

for (const m of css.matchAll(/url\(\s*["']?([^"')]+)["']?\s*\)/g)) {
  const ref = m[1];
  if (/^[a-z]+:|^\/\//i.test(ref)) fail(`style.css: url(${ref}) would load something from another host.`);
  else checkLocal(ref, "style.css url()");
}
if (/@import\b/i.test(css)) fail("style.css uses @import.");

// The changelog page is made from CHANGELOG.md, never edited by hand.
const want = render(readFileSync(changelogPath, "utf8"));
const have = existsSync(pagePath) ? readFileSync(pagePath, "utf8").replace(/\r\n?/g, "\n") : null;
if (have !== want)
  fail("changelog.html is out of date with CHANGELOG.md. Run `node scripts/site-changelog.mjs` and commit site/changelog.html.");

if (problems.length > 0) {
  console.error(`The website has problems:\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log(`site ok (${pages.length} pages)`);
