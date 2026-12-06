# Owlbum's visual language

This document describes how Owlbum looks and feels, written so that another program can share that look. The first is **Tidings**, a photo book tool and Owlbum's companion. Someone building a sister program should be able to read this page, copy a few files, and end up with a window that clearly belongs to the same family.

It is a summary. The full specification, with every token, state and contrast measurement, is [Visual design](09-visual-design.md). Where the two disagree, `ui/src/styles/tokens.css` is right, then [Visual design](09-visual-design.md), then this page.

## What to copy

| File in this repository | What it is | Take it as |
|---|---|---|
| [`ui/src/styles/tokens.css`](../ui/src/styles/tokens.css) | Every colour, type size, space, size, radius, duration and layer, for the dark and light themes. | Copy it whole. Remove the tokens your program has no use for (the histogram, score, crop and edit-marker groups) and add your own in the same style. |
| [`ui/src/styles/base.css`](../ui/src/styles/base.css) | The body, the focus ring, and the helper classes for selectable text, tabular numbers, capital labels and example words. | Copy it, changing the `ow-` prefix if you like. |
| [`ui/src/controls/`](../ui/src/controls/) | Button, icon button, checkbox, radio group, chip, pill, dialog, menu, segmented control, slider, tabs, text field, select, search box, tooltip, toast, banner, progress bar, empty state, middle ellipsis. React and plain CSS. | Copy these as the starting set of controls. Their styles read only tokens. They also need [`ui/src/text/controls.ts`](../ui/src/text/controls.ts) (their few words, such as "Close"), the icons below, and `zustand` for the toast queue. Their tests use `ui/src/test/axe.ts`. |
| [`ui/src/icons/`](../ui/src/icons/) and `ui/scripts/icons.cjs` | The icon set: Lucide drawings joined into one path each, drawn as inline SVG. | Copy the component, then add the icons you need with the same script. Keep `notices/lucide.txt` with it. |
| `@fontsource-variable/inter` (npm) | The one typeface. | Bundle the same package. |

Owlbum is Tauri 2 with React and TypeScript. A program built the same way can use these files as they are. A program built another way still uses the same token values and the same rules below.

## Character

- **A quiet, dark workspace where the photos are the brightest thing.** The chrome is warm near-black greys. Colour is spent on the photos, the one amber accent and the gold star.
- **A desktop program, not a web page.** Dense but calm: 13 px body text, 30 px controls, 8 px between controls. The pointer is the normal arrow on buttons and tiles; the hand is only for links that open something outside the program. Interface text cannot be selected, but values a person might copy (file names, paths, notes, errors) can.
- **One accent.** Amber, `--accent`, marks the primary action, things that are on (a checked box, an active filter, a slider's fill) and progress. Blue, `--select`, means only "selected". Green, yellow and red mean only success, warning and error.
- **Flat, with a little depth.** Surfaces are told apart by three steps of grey, not by shadows. Only things that float above the window (popovers, menus, dialogs, toasts) get a shadow.
- **Calm motion.** Things fade in over 100 to 240 ms, and menus and toasts travel 4 px as they appear. Nothing bounces, nothing shimmers, and nothing in a long grid animates when rows load.
- **Words do the explaining.** Every state has words or an icon as well as a colour. Buttons are named with verbs ("Move to Recycle Bin", "Keep"), never "OK". Messages are plain sentences: "Couldn't copy the photo: <reason>".

## Colour

Every colour comes from a named token, and no style outside `tokens.css` writes a colour. Owlbum has a test that fails when one does ([`ui/src/styles/literals.test.ts`](../ui/src/styles/literals.test.ts)). Copy that test too.

There are two themes, chosen by `data-theme="dark"` or `"light"` on the root element, plus a setting **Same as Windows** that follows `prefers-color-scheme`. The light theme uses the same token names with different values.

### The core palette

| Token | Dark | Light | Use |
|---|---|---|---|
| `--bg` | `#161618` | `#f4f3f0` | Window background. |
| `--stage` | `#111113` | `#e9e8e4` | Behind a grid of photos. |
| `--panel` | `#1d1d20` | `#ffffff` | Bars, side panels, popovers, dialogs, menus. |
| `--panel-2` | `#242428` | `#f3f2ee` | Inputs, default buttons, tile placeholders. |
| `--panel-3` | `#2d2d32` | `#e6e4df` | Hover, chips, toasts, the chosen segment or tab. |
| `--line` | `#333338` | `#d2d0ca` | Borders of panels, bars, buttons, dialogs. Decoration only. |
| `--line-soft` | `#2a2a2f` | `#e2e0da` | Dividers between sections; splitters. |
| `--line-strong` | `#72727a` | `#86847e` | Borders of inputs, checkboxes and radio buttons (3:1). |
| `--text` | `#ecebe7` | `#1d1c1a` | Body text, values, headings. |
| `--muted` | `#9b988f` | `#605d56` | Labels, hints, counts, placeholders. |
| `--disabled` | `#6f6d67` | `#a09d96` | Disabled controls only. |
| `--accent` | `#e7a65f` | `#9a560a` | Primary button, things that are on, progress. |
| `--accent-strong` | `#f2b871` | `#824707` | Primary button on hover. |
| `--accent-ink` | `#1b1309` | `#ffffff` | Text and icons on the accent. |
| `--focus` | `#f2b871` | `#824707` | The keyboard focus ring. |
| `--select` | `#6aa7ff` | `#1b66d6` | Selection outline; the info tone. |
| `--ok` / `--warn` / `--error` | `#6fc28d` / `#e9c45f` / `#ef6e5e` | `#1f7a43` / `#855f00` / `#bf3526` | Success, warning and error icons, edges and text. |
| `--ok-soft` / `--warn-soft` / `--error-soft` / `--info-soft` | `#2a3731` / `#3e382a` / `#3f2a2a` / `#293344` | `#e4efe8` / `#f0ece0` / `#f7e7e5` / `#e4edfa` | Banner backgrounds. |
| `--star` | `#ffc83d` | `#ffc83d` | The filled star, gold in both themes. |
| `--badge-bg` / `--badge-text` | `rgba(0,0,0,0.65)` / `#ffffff` | same | Pills and buttons drawn on top of a photo. |
| `--viewer-bg` | `#000000` | `#000000` | Full-screen photo view, black in both themes. |

The greys lean slightly warm in the light theme and slightly cool in the dark. The amber is the program's signature. Shared surfaces around a photo (the viewer, badges, the crop frame) stay dark in both themes so they never wash a photo out.

### Contrast rules

The target is WCAG 2.2 AA: 4.5:1 for text, 3:1 for icons, control edges and focus rings. Owlbum checks every pair from the token values in a test ([`ui/src/styles/tokens.test.ts`](../ui/src/styles/tokens.test.ts)). The rules that follow from the numbers:

- Banner and toast text is `--text`, never `--muted`.
- `--line` is never the only thing marking a control. Inputs and checkboxes use `--line-strong`; buttons are marked by their fill.
- Colour is never the only signal. Starred, hidden, selected, edited and error states each have an icon, a shape or words as well.
- Under Windows contrast themes (`forced-colors: active`), lines, the accent and the focus ring take system colours. This is done once, in `tokens.css`.

## Type

One typeface: **Inter**, bundled as a variable font (`'Inter Variable', system-ui, sans-serif`). Nothing is fetched. No monospace or second typeface is used, and italic is not used. Each type token is a `font` shorthand, used as `font: var(--text-md)`.

| Token | Size / line | Weight | Use |
|---|---|---|---|
| `--text-xs` | 11 / 16 px | 600 | Badges on photos; capital group labels (letter-spacing 0.06em, `--muted`). |
| `--text-sm` | 12 / 16 px | 400 | Small buttons, hints, tooltips, labels in side panels. |
| `--text-md` | 13 / 19 px | 400 | Body text; the default for everything. |
| `--text-lg` | 15 / 20 px | 600 | Dialog titles. |
| `--text-xl` | 20 / 26 px | 600 | Start screen and empty-state headings. |
| `--text-num` | 22 / 26 px | 700 | One large number (Owlbum's photo score). |

- Weights: 400 text, 500 button labels and values, 600 headings and file names, 700 the big number.
- Headings have letter-spacing −0.01em.
- Counts, sizes and version numbers use tabular figures.
- A file name or path that does not fit is cut in the middle, so its extension stays readable, with the full text in a tooltip.

## Space, size and shape

**Spacing** is eight steps; a gap that is not on the scale is a defect.

| `--space-1` | `--space-2` | `--space-3` | `--space-4` | `--space-5` | `--space-6` | `--space-7` | `--space-8` |
|---|---|---|---|---|---|---|---|
| 2 px | 4 px | 8 px | 12 px | 16 px | 24 px | 32 px | 48 px |

Typical uses: 4 px between an icon and its label, 8 px between controls in a bar and between tiles, 12 px padding at a bar's sides and in side panels, 16 px dialog padding, 24 px between dialog sections.

**Sizes.** Controls are 30 px high (`--size-control`), small buttons and segments 26 px, icon buttons 28 × 28 px with a 16 px icon, checkboxes 16 px, chips 22 px, menu rows 30 px. Nothing that can be clicked is under 24 × 24 px. Dialogs are 440 px wide, 620 px wide, or 860 px for one with tabs.

**Radii.** 4 px for small things (checkboxes, menu rows, segments), 6 px for buttons and inputs, 8 px for tiles, cards, toasts, menus and tooltips, 12 px for dialogs and popovers, and fully round for chips, badges and slider thumbs.

**Borders** are always 1 CSS pixel, even at 200% display scaling.

## Layout

Owlbum's window is a top bar, a filter bar, then **columns side by side**: the thumbnail grid on the left, the large preview in the middle, the details panel on the right. 6 px splitters between them can be dragged; each column has a minimum, and when the window narrows the middle one gives up room first. Side columns can be hidden, and their room goes to the middle.

- **Bars** never wrap and never scroll sideways. As the window narrows, labelled buttons become icon buttons with tooltips, in a fixed order.
- **The grid** is square tiles on `--stage`, 8 px apart, with badges on the photo: the star bottom right, counts top right, small state icons top left. Selection is a 2 px blue `--select` outline inside the tile.
- **Side panels** are `--panel`, padded 12 px, with sections that open and close under a 13 px weight-600 heading, parted by `--line-soft` rules.
- **Banners** are full-width strips between the bars and the content: a 20 px icon, one sentence in `--text`, optional small buttons at the right, on a soft tone fill.
- **Toasts** appear at the bottom centre, at most three, newest at the bottom.
- **Empty states** are a centred block: a heading in `--text-xl`, one sentence in `--muted`, at most one button. No pictures, no shimmering placeholders; a photo not yet loaded is a plain `--panel-2` square of the right shape.
- **The window** is at least 960 × 600 and must look right at 100%, 125%, 150% and 200% scaling.

## Controls

Each control is built once and used everywhere. "Hover" changes colour over 100 ms; "pressed" moves a button down 1 px.

| Control | Look |
|---|---|
| Primary button | `--accent` fill, `--accent-ink` label at weight 600, no border; `--accent-strong` on hover. At most one per view; in a dialog, the last button on the right. |
| Default button | `--panel-2` fill, 1 px `--line` border, `--text` label at 500; `--panel-3` on hover. |
| Destructive button | A default button with an `--error` label. Never primary, never the Enter default. |
| Icon button | No fill, `--muted` icon; `--panel-3` fill and `--text` icon on hover. A toggle that is on has a `--panel-3` fill and an `--accent` icon. Every icon button has a tooltip with its name and shortcut: "Hide (H)". |
| Text field, select | `--panel-2` fill, 1 px `--line-strong` border, 30 px high. Focus turns the border `--accent`. Invalid: `--error` border and a sentence below with an `alert` icon. |
| Checkbox, radio | 16 px, `--line-strong` border; on is an `--accent` fill with an `--accent-ink` tick or dot. The label is part of the target. |
| Segmented control | A `--seg-bg` track with a 1 px border; the chosen segment is `--panel-3` with a `--text` label at weight 600, the others `--muted`. |
| Tabs | A list down the left of a wide dialog; the chosen tab looks like the chosen segment. |
| Slider | A 4 px `--panel-3` track filled with `--accent`, a 14 px `--accent` thumb, the value as a number beside it. |
| Chip | `--panel-3` fill, `--text-sm`, 22 px, fully round. An active filter chip is `--accent` with a small `x`. |
| Menu | `--panel`, 1 px `--line` border, 8 px radius, shadow, 4 px padding. A row is a 16 px icon, a label and its shortcut in `--muted`; `--panel-3` on hover. Groups are parted by `--line-soft` rules. |
| Dialog | `--panel`, 1 px `--line` border, 12 px radius, shadow, over a dim `--backdrop`. Title in `--text-lg`, an `x` at the top right, buttons bottom right. Escape closes it. |
| Toast | `--panel-3`, 8 px radius, shadow, `--text` text, and a 1 px border **on every side** in the tone's colour with a matching icon (info `--select`, success `--ok`, error `--error`). Info and success go after 4 s, or 8 s with an action such as Undo; errors stay until dismissed. |
| Tooltip | `--panel-3`, 1 px `--line` border, `--text-sm`, at most 280 px wide, after 500 ms of hover or at once on keyboard focus. |
| Progress bar | A 6 px `--panel-3` track with an `--accent` fill and round ends, followed by a `--muted` label: "Reading 1,240 of 5,000". |

**Never put a coloured bar down one side** of a toast, banner, card, list row or anything else. It is a well-known sign of a generated interface. Show tone with an even border on every side or a tinted fill, plus an icon and words.

## Focus and keyboard

- Keyboard focus is a **2 px `--focus` ring, 2 px outside the control**, with the gap filled by `--focus-gap` so the ring shows on an amber button and over a photo. It shows on keyboard focus only (`:focus-visible`), never on a click. Nothing removes it.
- Focus (amber, outside) and selection (blue, inside) are different things, and a tile can show both.
- Everything the mouse can do, the keyboard can do. Escape closes the topmost thing. Closing a dialog or menu returns focus to what opened it. F6 moves between the window's regions.

## Icons

- One set, from [Lucide](https://lucide.dev) (ISC licence), as inline SVG. No icon font, nothing fetched.
- A 24 × 24 viewBox; stroke only, `currentColor`, width 1.7, round caps and joins, no fill. Only the "on" star and play are filled.
- Shown at 16 px, 14 px in small buttons and badges, 20 px in banners and empty states.
- An icon takes the colour of its text. The one exception is the filled star, which is `--star` gold.

## Motion

| Token | Value | Use |
|---|---|---|
| `--motion-fast` | 100 ms | Hover and pressed colours, the focus ring, anything closing. |
| `--motion-base` | 160 ms | Menus, popovers, tooltips and toasts appearing. |
| `--motion-slow` | 240 ms | Dialogs and the full-screen view appearing. |
| `--ease` | `cubic-bezier(0.2, 0, 0, 1)` | Everything. |

With `prefers-reduced-motion: reduce`, every duration becomes 0 ms and nothing travels or scales. This is done once, by overriding the tokens; components never test for the setting.

## Layers

A named scale, lowest first: `--z-base` 0 (columns, maps), `--z-raised` 10 (badges, sticky headings), `--z-bar` 100, `--z-popover` 200, `--z-viewer` 300, `--z-dialog` 400, `--z-menu` 500, `--z-toast` 600, `--z-tooltip` 700. No component writes a number. Popovers, dialogs, menus, toasts and tooltips are drawn in one layer root at the end of the page, so no parent can clip them. A map library's own layers are sealed inside its container with `isolation: isolate`.

## Logo and app icon

Owlbum's icon is a **gold owl, face on, on a dark square tile with rounded corners and a gold rim** ([`docs/assets/owlbum-icon.png`](assets/owlbum-icon.png)). Beside it, the name is set in Inter at weight 700 with letter-spacing −0.02em. A sister program's icon belongs to the same family when it is its own bird drawn the same way: gold on the same dark rounded tile with the same gold rim. For Tidings, that is a magpie.

## Words

- Plain English, short sentences, the person's own words: "photo", "folder", "star", not "asset", "directory", "favourite flag".
- Buttons are verbs: "Open folder", "Move to Recycle Bin", "Keep". Never "OK" or "Yes".
- Errors say what failed and why: "Couldn't drag the photos: the files are not there any more."
- Counts use the number and the noun: "Copied 12 photos", "Showing 40 of 2,140".
- A disabled control has a tooltip saying why.

## Receiving photos from Owlbum

A sister program should accept photos the ways Owlbum gives them out. Owlbum's side is specified in [Editing and file actions](06-editing-and-file-actions.md#copy-image-one-photo) and [Dragging photos out](06-editing-and-file-actions.md#dragging-photos-out); in short:

| What the person does in Owlbum | What arrives | What the receiving program should do |
|---|---|---|
| **Drags** one or more tiles (Windows; Linux is not on yet, #240) | The **original files** as a file drop (on Windows, `CF_HDROP`), offered as copy only, at most 500. Edits kept in the album are not in them. | Accept a file drop anywhere it makes sense (onto the library, a page or a frame) and import the files by path, in place. |
| **Ctrl+C** with **one** photo selected | A **picture** on the clipboard (a bitmap), drawn upright **with its edit applied**, at most 50 megapixels. There is no file path and no metadata. | On paste, save the picture as a PNG inside the program's own data and import that file. |
| **Ctrl+C** with **several** photos selected | The **original files** on the clipboard: a file drop list on Windows; `x-special/gnome-copied-files` and `text/uri-list` on Linux. | On paste, import the files by path. |
| **Copy path** | Absolute paths as text, one per line. | On paste, treat lines that are paths to existing pictures as files to import. |
| **Save as…** with Info from the album ticked | New files with the album's info written into them as XMP. | Read the file's own XMP. |

**Info that travels with the photos.** When an album has **Keep a .xmp file beside each photo** turned on, every photo with info has a sidecar named after the whole file name (`IMG_1234.jpg.xmp`). Copies made by Save as… carry the same info inside the file. A receiving program can read, from either place:

| Owlbum value | XMP property |
|---|---|
| Title | `dc:title` |
| Notes | `dc:description` |
| Star | `xmp:Rating` = `5` |
| Keywords and species | `dc:subject` |
| People | `Iptc4xmpExt:PersonInImage` |
| Place name | `Iptc4xmpCore:Location` |
| Position | `exif:GPSLatitude`, `exif:GPSLongitude` |
| Description (from photo tagging) | `Iptc4xmpCore:AltTextAccessibility` |

The full table, and the rules for who owns which property, is in [Data](02-data.md#info-that-travels-with-the-files).
