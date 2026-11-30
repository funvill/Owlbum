// The photo menu's Filter submenu (owner's feedback on 0.2.1, issue 251): ways
// to narrow the result to photos like the one right-clicked. Every row is
// a filter the filter panel or a query word could set already (docs/05,
// "The list of filters"); choosing one adds it to the current filter, so
// the photo stays in the result and the rest of the filter is kept.

import type { Filter } from "../../api/bindings/Filter";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import type { MenuEntry, MenuItem } from "../../controls";
import { filesText } from "../../text/files";

const t = filesText.menu.filter;

/** At most this many rows under one tagger; the rest are left out. */
const MOST_LABELS = 12;

const DAY = /^\d{4}-\d{2}-\d{2}/;

/** The last day of `month` (1 to 12) of `year`, as two digits. */
function lastDay(year: number, month: number): string {
  return String(new Date(Date.UTC(year, month, 0)).getUTCDate()).padStart(2, "0");
}

/** The later of two days; an absent one loses. */
const later = (a: string | undefined, b: string) => (a !== undefined && a > b ? a : b);
/** The earlier of two days; an absent one loses. */
const earlier = (a: string | undefined, b: string) => (a !== undefined && a < b ? a : b);

/** The photo's kind as the `kinds` filter names it. */
function kindOf(detail: PhotoDetail): "still" | "animated" | "raw" | "video" {
  if (detail.kind === "video") return "video";
  if (detail.kind === "raw") return "raw";
  return detail.duration_ms !== null ? "animated" : "still";
}

/** Whether two filters set the same things (list order matters, as it does for chips). */
function same(a: Filter, b: Filter): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/**
 * The Filter submenu's rows for `detail`, given the `filter` in use.
 * `apply` runs a new filter. `formatLabel` names a format registry id.
 * A row that would change nothing is shown disabled.
 */
export function filterEntries(
  detail: PhotoDetail,
  filter: Filter,
  apply: (next: Filter) => void,
  formatLabel: (id: string) => string,
): MenuEntry[] {
  const row = (id: string, label: string, next: Filter, icon?: MenuItem["icon"]): MenuItem => ({
    id,
    label,
    icon,
    disabledReason: same(next, filter) ? t.already : undefined,
    onSelect: () => apply(next),
  });
  const groups: MenuItem[][] = [];

  // When.
  const day = detail.date.effective?.match(DAY)?.[0];
  if (day !== undefined) {
    const [y, m] = [Number(day.slice(0, 4)), Number(day.slice(5, 7))];
    const first = `${day.slice(0, 7)}-01`;
    const last = `${day.slice(0, 7)}-${lastDay(y, m)}`;
    groups.push([
      row("filter-day", t.sameDay(day), { ...filter, from: day, to: day }, "calendar"),
      row("filter-month", t.sameMonth(y, m), {
        ...filter,
        from: later(filter.from, first),
        to: earlier(filter.to, last),
      }),
    ]);
  }

  // Where.
  const where: MenuItem[] = [row("filter-folder", t.sameFolder(detail.rel_dir), { ...filter, folder: detail.rel_dir }, "folder")];
  if (detail.place.lat !== null && detail.place.lon !== null) {
    where.push(row("filter-located", t.hasLocation, { ...filter, has_location: true }, "map-pin"));
  }
  groups.push(where);

  // What the file is.
  const kind = kindOf(detail);
  const what: MenuItem[] = [
    row("filter-kind", t.kind[kind], { ...filter, kinds: [kind] }, "image"),
    row("filter-format", t.format(formatLabel(detail.format)), { ...filter, formats: [detail.format] }),
  ];
  if (detail.width > 0 && detail.height > 0 && detail.width !== detail.height) {
    const shape = detail.height > detail.width ? "portrait" : "landscape";
    what.push(row("filter-shape", t.shape[shape], { ...filter, shape }));
  }
  what.push(row("filter-star", detail.star ? t.starred : t.notStarred, { ...filter, star: detail.star ? "yes" : "no" }, "star"));
  groups.push(what);

  // Who and what is in it.
  const content: MenuItem[] = [];
  const people = filter.people ?? [];
  const sub = (id: string, label: string, items: MenuItem[], icon?: MenuItem["icon"]): MenuItem | null =>
    items.length === 0 ? null : { id, label, icon, submenu: items };
  const personRows = detail.people.map((name, i) =>
    row(`filter-person-${i}`, name, { ...filter, people: people.includes(name) ? people : [...people, name] }),
  );
  const tags = filter.tags ?? [];
  const tagRow = (id: string, kind: "keyword" | "object", value: string) => {
    const has = tags.some(
      (tag) => tag.tagger === undefined && tag.kind === kind && tag.value.toLowerCase() === value.toLowerCase(),
    );
    return row(id, value, { ...filter, tags: has ? tags : [...tags, { kind, value }] });
  };
  // Each tagger's labels under its name (issue 285); a row filters by the
  // label across every tagger, as the chips in its section do.
  const taggerMenus = (detail.tags?.taggers ?? []).map((tagger, i) =>
    sub(
      `filter-tagger-${i}`,
      tagger.name,
      [
        ...tagger.labels.map((value) => ({ kind: "keyword" as const, value })),
        ...tagger.objects.map((o) => ({ kind: "object" as const, value: o.label })),
      ]
        .slice(0, MOST_LABELS)
        .map((l, j) => tagRow(`filter-tagger-${i}-${j}`, l.kind, l.value)),
      "sparkle",
    ),
  );
  for (const item of [sub("filter-people", t.people, personRows, "person"), ...taggerMenus]) {
    if (item !== null) content.push(item);
  }
  if (content.length > 0) groups.push(content);

  return groups.flatMap((g, i) => (i === 0 ? g : ["separator" as const, ...g]));
}
