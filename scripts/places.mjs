// Builds crates/owlbum-core/data/places.bin, the bundled states, provinces
// and cities behind the details panel's Location row (docs/04-browsing.md,
// "Place rows"; docs/01-architecture.md, "Dependencies chosen").
//
//   node scripts/places.mjs                      download the sources, write the data
//   node scripts/places.mjs --regions F.geojson --cities cities15000.txt
//   node scripts/places.mjs --tolerance 0.02 --out other.bin
//
// Sources, both downloaded to the system temp folder, never into the
// repository:
// - States and provinces: Natural Earth's 1:10m Admin 1 (public domain),
//   pinned to a release and checked by SHA-256. Rings are simplified and
//   stored the way scripts/countries.mjs stores country outlines.
// - Cities: GeoNames cities15000 (CC BY 4.0), every place of 15,000 people
//   or more. GeoNames publishes it daily with no versions, so it cannot be
//   pinned; the script prints the file's date and SHA-256 for the record.
//
// The countries come from the same Natural Earth admin-0 file as
// countries.bin (scripts/countries.mjs), so every region and city carries
// the very name country_at answers, and the lookup can keep a region or
// city to the country the place is in.
//
// Which admin-1 name a region gets: Natural Earth's English name, else its
// own; but for France, Italy and Spain, whose admin-1 units are departments
// and provinces, the region they belong to, and for the United Kingdom the
// nation (England, Scotland, Wales, Northern Ireland). Features with the same
// country and name are one region.
//
// Which cities: GeoNames' populated places, without sections of a city
// (PPLX), historical, abandoned or destroyed places (PPLH, PPLQ, PPLW), and
// without a place that has a city of at least a million people and five times
// its own population within 15 km (the wards and arrondissements of a large
// city, such as "Paris 16 Passy" or "Shinjuku"): a photo there is in the
// large city.
//
// File format, little-endian:
//   "OWLPLAC1"
//   u16 country count, then per country: u8 name length, the name in UTF-8
//   u16 region count, then per region:
//     u8 name length, the name in UTF-8
//     u16 country index
//     varint ring count, then per ring: varint point count, then the points
//     as zigzag varint deltas (longitude then latitude, units of 0.0001
//     degree) from the previous point, the first from 0,0
//   u32 city count, then per city, in order of latitude then longitude:
//     u8 name length, the name in UTF-8
//     u16 country index, u16 region index (0xFFFF: not known)
//     zigzag varint deltas of longitude then latitude from the previous
//     city, the first from 0,0
// Rings are not closed; a point is in a region when it is inside an odd
// number of its rings.

import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

import { countryName, insideAny, readSource, simplify, varint, zigzag } from "./countries.mjs";

const RELEASE = "v5.1.2";
const ADMIN1_SHA = "22d0e3ad85eb3e27f17cabf8ba2d50e554fbc27a87796ff891d958185da62fb5";
const ADMIN1_URL = `https://raw.githubusercontent.com/nvkelso/natural-earth-vector/${RELEASE}/geojson/ne_10m_admin_1_states_provinces.geojson`;
const CITIES_URL = "https://download.geonames.org/export/dump/cities15000.zip";
// Region borders need less detail than coastlines: chosen by size (#267).
const DEFAULT_TOLERANCE = 0.02;
const UNIT = 10000; // per degree
const NONE = 0xffff;
const DROPPED_CODES = new Set(["PPLX", "PPLH", "PPLQ", "PPLW"]);
const LARGE_CITY = 1_000_000;
const LARGE_CITY_KM = 15;
const LARGE_RATIO = 5;

/** The region a feature is part of, or null for one without a name. */
function regionName(p) {
  if (["FRA", "ITA", "ESP"].includes(p.adm0_a3) && p.region) return p.region;
  if (p.adm0_a3 === "GBR" && p.geonunit) return p.geonunit;
  return p.name_en || p.name || null;
}

async function download(url, name) {
  const cache = join(tmpdir(), name);
  if (existsSync(cache)) return readFileSync(cache);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Download failed: ${response.status} ${url}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  writeFileSync(cache, bytes);
  return bytes;
}

/** The one file in a zip archive with no data descriptors, such as GeoNames' dumps. */
function unzipOne(zip) {
  if (zip.readUInt32LE(0) !== 0x04034b50) throw new Error("Not a zip file");
  const method = zip.readUInt16LE(8);
  const size = zip.readUInt32LE(18);
  const start = 30 + zip.readUInt16LE(26) + zip.readUInt16LE(28);
  const data = zip.subarray(start, start + size);
  if (method === 0) return data;
  if (method === 8) return inflateRawSync(data);
  throw new Error(`Unsupported zip method ${method}`);
}

async function readRegions(input) {
  const bytes = input !== undefined ? readFileSync(input) : await download(ADMIN1_URL, `owlbum-ne-${RELEASE}-admin1.geojson`);
  const sha = createHash("sha256").update(bytes).digest("hex");
  if (sha !== ADMIN1_SHA) throw new Error(`The admin-1 source does not match the pinned SHA-256 (got ${sha}).`);
  return JSON.parse(bytes.toString("utf8"));
}

async function readCities(input) {
  let text;
  if (input !== undefined) {
    const bytes = readFileSync(input);
    text = (input.endsWith(".zip") ? unzipOne(bytes) : bytes).toString("utf8");
  } else {
    text = unzipOne(await download(CITIES_URL, "owlbum-geonames-cities15000.zip")).toString("utf8");
  }
  const sha = createHash("sha256").update(text).digest("hex");
  return { sha, rows: text.split("\n").filter((l) => l.length > 0).map((l) => l.split("\t")) };
}

/** A feature's rings, simplified, in whole units. */
function rings(geometry, tolerance) {
  const polygons = geometry.type === "Polygon" ? [geometry.coordinates] : geometry.coordinates;
  const out = [];
  for (const polygon of polygons) {
    for (const raw of polygon) {
      const ring = [];
      for (const [x, y] of simplify(raw.slice(0, raw.length - 1), tolerance)) {
        const q = [Math.round(x * UNIT), Math.round(y * UNIT)];
        const last = ring[ring.length - 1];
        if (last === undefined || last[0] !== q[0] || last[1] !== q[1]) ring.push(q);
      }
      while (ring.length > 1 && ring[0][0] === ring[ring.length - 1][0] && ring[0][1] === ring[ring.length - 1][1]) ring.pop();
      if (ring.length >= 3) out.push(ring);
    }
  }
  return out;
}

function box(rs) {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const r of rs) for (const [x, y] of r) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
  return [x0, y0, x1, y1];
}

const inBox = (b, [x, y]) => x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];

/** Kilometres between two [lon, lat] points in degrees, on a local flat map. */
function km([x1, y1], [x2, y2]) {
  const dx = (x2 - x1) * Math.cos((((y1 + y2) / 2) * Math.PI) / 180) * 111.32;
  return Math.hypot(dx, (y2 - y1) * 111.32);
}

/** The regions: `{ name, country, rings }`, the country an index into `countries`. */
export function buildRegions(admin1, countryOf, tolerance) {
  const byKey = new Map();
  for (const feature of admin1.features) {
    const p = feature.properties;
    const country = countryOf.get(p.adm0_a3);
    if (country === undefined) throw new Error(`No country ${p.adm0_a3} for ${p.name}`);
    const name = regionName(p);
    // An unnamed feature still keeps its outline, so a place there has no
    // region rather than the neighbouring one.
    const key = `${country}\u0000${name ?? `\u0000${p.ne_id}`}`;
    if (!byKey.has(key)) byKey.set(key, { name: name ?? "", country, rings: [] });
    byKey.get(key).rings.push(...rings(feature.geometry, tolerance));
  }
  const regions = [...byKey.values()].filter((r) => r.rings.length > 0);
  regions.sort((a, b) => a.country - b.country || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  for (const r of regions) r.box = box(r.rings);
  return regions;
}

/**
 * The cities: `{ name, lon, lat, country, region }`, in whole units. A city
 * takes the country whose outline holds it (`countryShapes`, smallest
 * first), else the one its GeoNames country code names, and the region of
 * that country whose outline holds it.
 */
export function buildCities(rows, countryShapes, isoCountry, regions) {
  let places = rows
    .filter((r) => !DROPPED_CODES.has(r[7]))
    .map((r) => ({ name: r[1], lat: Number(r[4]), lon: Number(r[5]), cc: r[8], pop: Number(r[14]) }));
  const large = places.filter((p) => p.pop >= LARGE_CITY);
  places = places.filter(
    (p) => !large.some((l) => l !== p && l.pop >= LARGE_RATIO * p.pop && km([p.lon, p.lat], [l.lon, l.lat]) <= LARGE_CITY_KM),
  );
  const cities = [];
  for (const p of places) {
    const at = [Math.round(p.lon * UNIT), Math.round(p.lat * UNIT)];
    const shape = countryShapes.find((c) => inBox(c.box, at) && insideAny(c.rings, at));
    const country = shape?.country ?? isoCountry.get(p.cc) ?? NONE;
    let region = NONE;
    if (country !== NONE) {
      const i = regions.findIndex((r) => r.country === country && inBox(r.box, at) && insideAny(r.rings, at));
      if (i >= 0) region = i;
    }
    const name = p.name.trim();
    if (name.length === 0 || Buffer.byteLength(name) > 255) continue;
    cities.push({ name, lon: at[0], lat: at[1], country, region });
  }
  cities.sort((a, b) => a.lat - b.lat || a.lon - b.lon || (a.name < b.name ? -1 : 1));
  return cities;
}

function name(out, text) {
  const bytes = Buffer.from(text, "utf8");
  if (bytes.length > 255) throw new Error(`Name too long: ${text}`);
  out.push(bytes.length, ...bytes);
}

const u16 = (out, n) => out.push(n & 0xff, n >> 8);

export function encode(countries, regions, cities) {
  const out = [...Buffer.from("OWLPLAC1", "ascii")];
  u16(out, countries.length);
  for (const c of countries) name(out, c);
  u16(out, regions.length);
  for (const r of regions) {
    name(out, r.name);
    u16(out, r.country);
    varint(out, r.rings.length);
    for (const ring of r.rings) {
      varint(out, ring.length);
      let [px, py] = [0, 0];
      for (const [x, y] of ring) {
        varint(out, zigzag(x - px));
        varint(out, zigzag(y - py));
        [px, py] = [x, y];
      }
    }
  }
  const count = Buffer.alloc(4);
  count.writeUInt32LE(cities.length);
  out.push(...count);
  let [px, py] = [0, 0];
  for (const c of cities) {
    name(out, c.name);
    u16(out, c.country);
    u16(out, c.region);
    varint(out, zigzag(c.lon - px));
    varint(out, zigzag(c.lat - py));
    [px, py] = [c.lon, c.lat];
  }
  return Buffer.from(out);
}

function parseArgs(argv) {
  const args = { tolerance: DEFAULT_TOLERANCE, countries: undefined, regions: undefined, cities: undefined, out: undefined };
  for (let i = 0; i < argv.length; i += 2) {
    const [flag, value] = [argv[i], argv[i + 1]];
    if (flag === "--tolerance") args.tolerance = Number(value);
    else if (flag === "--countries") args.countries = value;
    else if (flag === "--regions") args.regions = value;
    else if (flag === "--cities") args.cities = value;
    else if (flag === "--out") args.out = value;
    else throw new Error(`Unknown option ${flag}`);
  }
  return args;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const out = args.out ?? join(root, "crates/owlbum-core/data/places.bin");

  // The countries exactly as countries.bin has them (scripts/countries.mjs).
  const admin0 = await readSource("10m", args.countries);
  const countries = [...new Set(admin0.features.map((f) => countryName(f.properties)))].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const index = new Map(countries.map((c, i) => [c, i]));
  const countryOf = new Map(admin0.features.map((f) => [f.properties.ADM0_A3, index.get(countryName(f.properties))]));
  const isoCountry = new Map();
  for (const f of admin0.features) {
    const iso = f.properties.ISO_A2_EH;
    // The first, larger feature keeps a code two features share.
    if (iso && iso !== "-99" && !isoCountry.has(iso)) isoCountry.set(iso, index.get(countryName(f.properties)));
  }
  isoCountry.set("FR", index.get("France"));
  // The outlines as countries.bin simplifies them, smallest first, so an
  // enclave wins over the country around it as in country_at.
  const countryShapes = admin0.features
    .map((f) => {
      const rs = rings(f.geometry, 0.01);
      const b = box(rs);
      return { rings: rs, box: b, area: (b[2] - b[0]) * (b[3] - b[1]), country: index.get(countryName(f.properties)) };
    })
    .sort((a, b) => a.area - b.area);

  const regions = buildRegions(await readRegions(args.regions), countryOf, args.tolerance);
  const { sha, rows } = await readCities(args.cities);
  const cities = buildCities(rows, countryShapes, isoCountry, regions);

  const bytes = encode(countries, regions, cities);
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, bytes);
  const points = regions.reduce((n, r) => n + r.rings.reduce((m, x) => m + x.length, 0), 0);
  console.log(
    `${out}: ${countries.length} countries, ${regions.length} regions (${points} points), ${cities.length} cities, ${bytes.length} bytes ` +
      `(Natural Earth ${RELEASE} admin 1, tolerance ${args.tolerance} degree; GeoNames cities15000 SHA-256 ${sha}` +
      (args.cities !== undefined ? `, ${statSync(args.cities).mtime.toISOString().slice(0, 10)}` : "") +
      ")",
  );
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
