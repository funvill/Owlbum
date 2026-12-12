# Editing and file actions

This part covers the edit model, edit mode, how an edited photo is drawn and saved, the photo menu, and the actions that touch files: Recycle Bin or Trash, show in folder, copy, and dragging photos out.

It builds on [Architecture](01-architecture.md) and [Data](02-data.md). Selection, the preview and the viewer belong to [Browsing](04-browsing.md). Undo, star and hide belong to [Organising](05-organising.md). The format registry belongs to [Media and scanning](03-media-and-scanning.md). Colours and sizes are named by token and defined in [Visual design](09-visual-design.md).

## Rules that shape this part

| Rule | What it means here |
|---|---|
| Photo files are only read | Edit mode, rotate and flip change one database field, `photos.edit`. A photo file is written only by **Save** in `file` mode and by **Save as…**, both asked for by the user. A `.xmp` file beside a photo is not a photo file: Owlbum writes those only while the album's setting **Keep a .xmp file beside each photo** is on ([Data](02-data.md#info-that-travels-with-the-files), #312). |
| Deleting is only the Recycle Bin or Trash | The same holds for the original that a save replaces, and for a file that Save as… replaces. Nothing in this part erases a file. (The one file Owlbum does erase is a `.xmp` file of the album's that holds nothing any more; see [Data](02-data.md#info-that-travels-with-the-files).) |
| The page names photos by id | Every command here takes photo ids. Rust resolves them to paths, opens the Save dialog, writes the clipboard and starts the drag. The page never passes a path. |
| One implementation of the edit | Every number that turns an edit into pixels is computed in `owlbum-core`. The page draws with numbers Rust gave it. |
| View-only albums | Everything that changes the album or its files is disabled. Each disabled control's tooltip is the first sentence of the view-only banner in force (for example "View only: this folder can't be written to."), as [Data](02-data.md#opening-locking-and-view-only) sets and [Browsing](04-browsing.md#album-banners) words. The table in [View-only](#view-only) lists what still works. |

## The edit model

### `PhotoEdit`

An edit is six things, applied in a fixed order to the **upright** photo (the photo after its EXIF orientation has been applied; `photos.width` and `photos.height` describe it).

| Step | Field | Type and range | Meaning |
|---|---|---|---|
| 1 | `flip` | boolean | Mirror left to right. |
| 2 | `rotate` | 0, 90, 180 or 270 | Turn clockwise by quarter turns, in degrees. |
| 3 | `straighten` | number, −45 to 45 | Turn clockwise by this many more degrees about the centre, then keep the **frame**: the largest centred rectangle with the step 2 aspect ratio that lies wholly inside the turned picture. |
| 4 | `crop` | `{ x, y, w, h }`, fractions 0 to 1 | Cut this rectangle out of the frame. |
| 5 | `tone` | `{ exposure, highlights, shadows, whites, blacks }`, each −100 to 100; `levels { black, white, gamma }`; `curve` | Change light: one curve, the same for R, G and B. See [Tone](#tone). 0, levels `{0, 1, 1}` and an empty curve change nothing. |
| 6 | `colour` | `{ brightness, contrast, saturation, warmth, tint }`, each −100 to 100; `mono` `off`, `bw` or `sepia` | Change light and colour: one matrix. See [Colour](#colour). 0 and `off` change nothing. |

A vertical flip is a horizontal flip plus a 180° turn, so the model has no separate field for it.

```rust
pub struct PhotoEdit {
    pub rotate: u16,          // 0 | 90 | 180 | 270
    pub flip: bool,
    pub straighten: f64,      // degrees clockwise, -45..=45
    pub crop: CropRect,       // fractions of the frame
    pub colour: Colour,
    pub tone: Tone,
}
pub struct CropRect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
pub struct Colour {           // each -100..=100, 0 changes nothing
    pub brightness: f64, pub contrast: f64, pub saturation: f64, pub warmth: f64,
    pub tint: f64,            // + magenta, - green
    pub mono: Mono,
}
pub enum Mono { Off, Bw, Sepia }   // stored as "off" | "bw" | "sepia"
pub struct Tone {
    pub exposure: f64,        // -100..=100: two stops either way
    pub highlights: f64, pub shadows: f64, pub whites: f64, pub blacks: f64,   // -100..=100
    pub levels: Levels,
    pub curve: Vec<[f64; 2]>, // points in 0..1, x strictly increasing; empty = identity
}
pub struct Levels { pub black: f64, pub white: f64, pub gamma: f64 }   // input black and white 0..1, gamma 0.1..=10

pub const IDENTITY: PhotoEdit = /* rotate 0, flip false, straighten 0, crop {0, 0, 1, 1}, colour all 0 and mono off,
                                   tone all 0, levels {0, 1, 1}, empty curve */;
```

Tone, tint and mono came with issue 252 (the owner's request after the editor review in 0.2.1).

### Stored form

`photos.edit` holds the edit as JSON, or NULL for none. Owlbum always writes every field, with numbers rounded to four decimal places:

```json
{"rotate":90,"flip":false,"straighten":-2.5,"crop":{"x":0.1,"y":0.05,"w":0.8,"h":0.9},
 "colour":{"brightness":10,"contrast":0,"saturation":-20,"warmth":5,"tint":0,"mono":"off"},
 "tone":{"exposure":0,"highlights":0,"shadows":0,"whites":0,"blacks":0,"levels":{"black":0,"white":1,"gamma":1},"curve":[]}}
```

(One line in the database; broken here to fit.) An edit stored before issue 252 has no `tint`, `mono` or `tone`; it reads with those at their defaults and keeps its key.

**Compatibility with 0.2.1 (decided: accepted).** 0.2.1 drops fields it does not know. An album edited by a later build and opened in 0.2.1 shows its edits without tone, tint or mono, and Save in 0.2.1 writes them that way. The album version is not bumped for this, since that would open every such album view-only in 0.2.1, and the owner is the only user of these test builds.

### Parsing, validation and clamping

`parse_edit(json) -> Option<PhotoEdit>` is the only way an edit enters the program, whether it comes from the database or from the page.

| Field | Rule |
|---|---|
| The value | Not a JSON object: invalid. |
| `rotate` | Required. Anything other than 0, 90, 180 or 270: invalid. |
| `flip` | Optional, default false. Present and not a boolean: invalid. |
| `straighten` | Optional, default 0. Present and not a finite number: invalid. Otherwise clamped to [−45, 45]. |
| `crop` | Optional, default the full frame. Present and not an object with finite `x`, `y`, `w`, `h`: invalid. Otherwise `w` and `h` are clamped to [0.01, 1], then `x` to [0, 1 − w] and `y` to [0, 1 − h]. |
| `colour` | Optional, default all 0 and mono off. Not an object: the default. Each of the five numbers: a finite number is clamped to [−100, 100]; anything else is 0. `mono` other than `"bw"` or `"sepia"` is `off`. |
| `tone` | Optional, default identity. Not an object: identity. Never makes the edit invalid. Each of the five numbers as in `colour`. `levels` not an object: `{0, 1, 1}`; otherwise `black` is clamped to [0, 0.98], `white` to [black + 0.02, 1] and `gamma` to [0.1, 10], a missing or non-finite one taking its default. `curve`: the first 16 points are kept; if any is not a pair of finite numbers in [0, 1], or the x values do not strictly increase, the curve is empty. A curve of just the two corners `[[0,0],[1,1]]` is stored empty, so identity has one form. |
| Other fields | Dropped. |

An invalid edit read from the database is treated as NULL and logged once per photo. An invalid edit sent by the page answers `edit_invalid`.

### Identity and equality

- `is_identity(e)` is true when `rotate` is 0, `flip` is false, `straighten` is 0, the colour and tone change nothing (every number 0, mono off, levels `{0, 1, 1}`, an empty curve), and the crop is within 1e-4 of `{0, 0, 1, 1}`.
- `same_edit(a, b)` is true when `rotate`, `flip`, `mono` and the number of curve points are equal and every number is within 1e-4. No edit counts as identity.
- An identity edit is never stored. Writing one stores NULL (see [Data](02-data.md)).
- `edit_key(e)` is the 32-bit FNV-1a hash, in base 36, of the text `rotate,flip,straighten,x,y,w,h,brightness,contrast,saturation,warmth`, with `flip` as 0 or 1 and each other number written as `round(v × 10000)`. When tint, mono or tone change anything, the text goes on with `;tint,mono,exposure,highlights,shadows,whites,blacks,black,white,gamma,n` and then `,x,y` for each of the curve's `n` points, with mono as 0, 1 or 2. So an edit with those at their defaults keeps the key it had before they existed, and no thumbnail is made again. Equal edits share a key. The page uses it to share colour filters and to key drawn images.

### Geometry

```text
turned_size(w, h, rotate) = (h, w) when rotate is 90 or 270, else (w, h)

straighten_scale(w, h, deg):
    a = |deg| in radians
    k = min( w / (w·cos a + h·sin a),  h / (w·sin a + h·cos a) )
    return min(1, k)
```

`straighten_scale` is how much the turned picture's size shrinks to give the frame. It is 1 when `deg` is 0.

`edit_plan(w, h, e)` gives the steps in whole pixels for an upright photo of `w × h`:

```text
t      = turned_size(w, h, e.rotate)
k      = straighten_scale(t.w, t.h, e.straighten)
fw     = max(1, round(t.w × k))
fh     = max(1, round(t.h × k))
left   = clamp(round(e.crop.x × fw), 0, fw − 1)
top    = clamp(round(e.crop.y × fh), 0, fh − 1)
width  = clamp(round(e.crop.w × fw), 1, fw − left)
height = clamp(round(e.crop.h × fh), 1, fh − top)

plan = {
    key:    edit_key(e),
    pic:    { w, h },
    flip:   e.flip,
    angle:  e.rotate + e.straighten,          // degrees clockwise
    frame:  { w: fw, h: fh },
    crop:   { left, top, width, height },     // inside the frame
    out:    { w: width, h: height },
    colour: None when all four values are 0, else colour_matrix(e.colour)
}
```

The frame is centred on the turned picture's centre. `round` rounds half away from zero.

### Turning and flipping an edit

These keep the same part of the picture cropped.

```text
rotate_left(e):   rotate = (rotate + 270) mod 360
                  crop   = { x: y,          y: 1 − x − w,  w: h,  h: w }

rotate_right(e):  rotate = (rotate + 90) mod 360
                  crop   = { x: 1 − y − h,  y: x,          w: h,  h: w }

flip(e):          flip       = not flip
                  rotate     = (360 − rotate) mod 360      // 90 and 270 swap
                  straighten = −straighten
                  crop       = { x: 1 − x − w,  y,  w,  h }
```

`flip` mirrors what is on screen. Because the stored `flip` step comes before the turn, mirroring the result also reverses the turn and the straighten angle. `straighten` and `colour` are unchanged by a quarter turn. `rotate_left` four times, `rotate_right` four times and `flip` twice each give back the starting edit.

### Aspect presets

| Preset | Ratio (width ÷ height) | Swap allowed |
|---|---|---|
| Free | none | no |
| Original | the turned photo's own shape | yes, unless the photo is square |
| Square | 1 | no |
| 4:5 | 0.8 | yes |
| 3:2 | 1.5 | yes |
| 16:9 | 16 ÷ 9 | yes |

Swapping uses the inverse ratio. Choosing a preset refits the crop with `fit_crop_to_aspect`: the largest rectangle of that ratio, centred on the old crop's centre and moved to stay inside the frame.

```text
fit_crop_to_aspect(crop, ratio, frame):
    rf = ratio × frame.h / frame.w            // the ratio in fractions of the frame
    h  = min(1, 1 / rf)
    w  = h × rf
    cx = crop.x + crop.w / 2;  cy = crop.y + crop.h / 2
    return { x: clamp(cx − w/2, 0, 1 − w),  y: clamp(cy − h/2, 0, 1 − h),  w,  h }
```

### Minimum crop sizes

| Limit | Value | Where |
|---|---|---|
| Smallest crop `parse_edit` accepts | 0.01 of the frame, each way | Rust |
| Smallest crop the handles can make | 0.05 of the frame, each way | Page |
| Smallest width with a fixed ratio | `max(0.05, 0.05 × rf)` | Page |
| Smallest output | 1 pixel each way | `edit_plan` |
| Tolerance for "the same" | 1e-4 | Rust |

### Tone

Light and colour are **two steps, always in this order**, on sRGB-encoded values from 0 to 1: first the tone step, then the colour step ([Colour](#colour)). Exposure is in the tone step, so highlights, whites and the curve act on the exposed values.

The tone step is **one lookup table**, the same for R, G and B. `tone_value(tone, v)` folds exposure, levels, whites and blacks, shadows and highlights, and the curve into one function `t(v)`:

```text
t(v):
    v = v × 2^(exposure / 50)                              // ±100 is ±2 stops
    v = clamp((v − black) / (white − black), 0, 1) ^ (1 / gamma)   // levels
    lo = 0.25 × blacks / 100,  hi = 1 + 0.25 × whites / 100
    v = clamp(lo + v × (hi − lo), 0, 1)                    // whites and blacks: a straight stretch
    v = v + (shadows / 100) × v × (1 − v)²                 // shadows: weighted to the dark end
    v = v + (highlights / 100) × v² × (1 − v)              // highlights: weighted to the light end
    v = curve(v)                                           // when the curve is not empty
    return clamp(v, 0, 1)
```

Shadows and highlights keep 0 and 1 fixed and never reverse the order of two values at any setting from −100 to 100 (their slope stays at or above 0). The curve is a monotone cubic (Fritsch–Carlson) through its points; when the first point is right of 0 the corner (0, 0) is added, and when the last is left of 1 the corner (1, 1), so a curve of one point bends the line through the corners.

`tone_table(tone)` is None when the tone changes nothing. Otherwise it is **65 values**, `t(i / 64)` for `i = 0..=64`, each clamped to [0, 1] and rounded to six decimal places. A value goes through the table by the SVG `feComponentTransfer` type `table` rule exactly: with `n = 64`, `k = min(floor(v × n), n − 1)`, `out = T[k] + (v × n − k) × (T[k + 1] − T[k])`.

| Check | Result |
|---|---|
| Everything at its default | No table. |
| Exposure +50 | A gain of 2: 0.25 becomes 0.5, 0.75 clips to 1. Exposure −50 halves. |
| Levels black 0.1 | 0.1 becomes 0, 0.55 becomes 0.5. |
| Levels white 0.9 | 0.9 becomes 1. |
| Levels gamma 2 | 0.25 becomes 0.5. |
| Whites +100 / −100 | 0.8 becomes 1 / 1 becomes 0.75. |
| Blacks +100 / −100 | 0 becomes 0.25 / 0.2 becomes 0. |
| Shadows +100 | 1/3 rises by 4/27 (to about 0.48); 0 and 1 stay. |
| Highlights −100 | 2/3 falls by 4/27 (to about 0.52); 0 and 1 stay. |
| Curve `[[0.25, 0.4], [0.75, 0.9]]` | Passes through both points and the corners. |

### Colour

The colour sliders become **one 3×3 matrix plus an offset**, computed by one pure function. It works on sRGB-encoded values from 0 to 1, after the tone step. The order is brightness, contrast, saturation, warmth, tint, mono.

```text
colour_matrix(c):
    b = (c.brightness / 100) × 0.4            // brightness +100 adds 0.4 to every channel
    k = max(0, 1 + c.contrast / 100)          // contrast scales about 0.5
    s = 1 + c.saturation / 100                // 0 is grey, 2 is double
    w = c.warmth / 100
    t = c.tint / 100
    scale = [ 1 + 0.15·w,  1 − 0.15·t,  1 − 0.15·w ]   // red up and blue down when warm; green down for magenta
    L    = [ 0.2126, 0.7152, 0.0722 ]         // Rec. 709 luma

    for row r in 0..3, column j in 0..3:
        m[r][j] = scale[r] × k × ( (1 − s) × L[j] + (s when r = j, else 0) )

    o = k × b + 0.5 × (1 − k)
    offset[r] = scale[r] × o

    mono bw or sepia:                         // every row becomes the luma of the rows before it
        g[j] = Σr L[r] × m[r][j],  go = Σr L[r] × offset[r]
        tone = [1, 1, 1] for bw, SEPIA = [1, 0.89, 0.72] for sepia
        m[r][j] = tone[r] × g[j],  offset[r] = tone[r] × go

    values closer to 0 than 1e-12 are written as 0
    return { m (9 numbers, row-major), offset (3 numbers) }

apply:  out = clamp(m · in + offset, 0, 1)        per pixel, alpha untouched
8-bit:  out8 = clamp(round(out × 255), 0, 255)
```

This is the same as doing the steps one after another: `v + b`, then `k × (v − 0.5) + 0.5`, then the saturation mix (whose rows add up to 1, so a grey stays grey), then the per-channel warmth and tint scale, then the grey (and sepia's tint). With tint 0 and mono off the matrix is exactly the one Owlbum made before issue 252.

**Both steps together.** `apply_light(plan, rgb)` puts each channel through the tone table, then the matrix, in f64 with **no rounding to 8 bits between them**, and clamps to [0, 1]. The renderer, `preview_reference` and the colour exactness test all call this one function. In Chromium (WebView2 is the same engine) the table follows the rule above within 1 level, and table-then-matrix matches this unrounded maths within 1 level (measured for issue 252: 191 of 256 levels exact, against 186 with rounding between the steps).

| Check | Result |
|---|---|
| All 0, mono off | The identity matrix and a zero offset. |
| Brightness +50 | Offset `[0.2, 0.2, 0.2]`, identity matrix. |
| Contrast −100 | A zero matrix and offset `[0.5, 0.5, 0.5]`: flat mid-grey. |
| Saturation −100 | Every row is `[0.2126, 0.7152, 0.0722]`. |
| Warmth +100 | Red row × 1.15, blue row × 0.85. |
| Tint +100 | Green row × 0.85. |
| B&W | Every row is `[0.2126, 0.7152, 0.0722]`; with warmth as well, the result is still grey. |
| Sepia | White becomes `[1, 0.89, 0.72]`. |

The plan also carries the matrix as the 20 numbers of an SVG `feColorMatrix` of type `matrix`, each rounded to six decimal places:

```text
m0 m1 m2 0 o0   m3 m4 m5 0 o1   m6 m7 m8 0 o2   0 0 0 1 0
```

### Auto

`auto_light(stats)` sets the light and colour from the photo's own statistics (issue 254). It returns `AutoLight { colour, tone }`: exposure, the levels gamma, whites, blacks, warmth and tint, with everything else (brightness, contrast, saturation, shadows, highlights, levels black and white) at its default. Edit mode takes **every field except mono and the curve**, which it keeps, together with the geometry. So pressing Auto twice gives the same draft, and Auto replaces earlier slider moves rather than adding to them.

**The statistics** (`AutoStats`) are measured in **one pass** over the photo's medium thumbnail (sRGB, the whole upright photo, with no edit applied; made first when missing). The whole photo is used, not the crop, so Auto gives the same answer before and after cropping. The pass fills a 256-bin histogram of luminance (`0.2126 R + 0.7152 G + 0.0722 B`) that also sums R, G and B in each bin. From it, all from 0 to 1:

- `low`, `median`, `high`: the 0.5 %, 50 % and 99.5 % points of luminance.
- `mid`: the mean R, G and B of the **middle tones**, the pixels from the 5 % point to the 95 % point, so a sky or a black frame does not decide the white balance.

```text
auto_light({ low, median, high, mid: [r, g, b] }):
    a value that is not finite counts as 0; every value is clamped to [0, 1]
    every slider value is limited to ±60; exposure, whites and blacks are
    rounded towards 0 (so they never stretch past the exact value)

    when high − low ≥ 0.02 (otherwise the photo is flat: the tone stays at its default)
        // Exposure: only brightens, the median towards 0.46, never the 99.5 % point past 1
        gain     = clamp(0.46 / max(median, 0.01), 1, 1 / high)
        exposure = 50 × log2(gain)                       → g = 2^(exposure / 50)

        with_gamma(γ):                                  // the tone for a levels gamma γ
            L = min(g × low, 1)^(1/γ),  H = min(g × high, 1)^(1/γ)
            // Whites and blacks: v' = lo + s·v stretches the ends towards 0 and 1
            s  = max(1, min( 1 / max(H − L, 0.02),  1.3,  1.15 / (1 − L),  1.15 / H ))
            lo = the middle of [−s·L, 1 − s·H], clamped to
                 [max(−s·L, −0.15, 0.85 − s), min(1 − s·H, 0.15, 1.15 − s)]
            blacks = 400 × lo,   whites = 400 × (lo + s − 1),   levels gamma = γ

        // Gamma: only when the median is still more than 0.05 from 0.46
        γ = 1, unless |tone_value(with_gamma(1), median) − 0.46| > 0.05:
            then the γ in [0.5, 2] that puts tone_value(with_gamma(γ), median) at 0.46
            (30 halvings of the range; the median rises with γ), rounded to 0.01
        tone = with_gamma(γ)

    // Warmth, then tint: grey world on the middle tones as the tone step leaves them
    [R, G, B] = mid, each through tone_value(tone, ·)
    warmth = 0 when R + B < 0.01, else 100 × (B − R) / (0.15 × (R + B))
    target = (R × (1 + 0.15·w) + B × (1 − 0.15·w)) / 2      // w = warmth / 100
    tint   = 0 when G < 0.01,     else 100 × (1 − target / G) / 0.15
```

Why these rules:

- **Whites and Blacks, not Levels**, for the ends. Their sliders are on the toolbar, so the owner sees and can change what Auto did. At ±60 they move each end by at most 0.15 of the range, so the stretch is at most 1.3×. A foggy or flat photo is not blown up into noise.
- **Exposure only brightens.** Exposure and the whites and blacks stretch are both straight lines. A darkening exposure would simply be stretched back out, so a bright photo is darkened by the gamma instead. Brightening stops when the 99.5 % point reaches 1, so no more than the brightest 0.5 % can clip.
- **The levels gamma moves the median** when it is still clearly off, more than 0.05 from middle grey after the exposure and the stretch. It keeps 0 and 1 where they are, and it is strong enough for a dark photo with a lamp or a patch of sky in it. There, exposure cannot rise without clipping the highlights, and Shadows at +60 would lift the middle tones by less than 0.09. It shows on the Levels control (issue 253), where it can be changed.
- **White balance comes last.** It is measured on the middle tones as the chosen tone leaves them, so a neutral grey stays grey whatever the tone did.

| Check | Result |
|---|---|
| A dark ramp, luminance 5 to 110 | Exposure +52, whites +53, blacks −19, gamma 1. The median goes from 0.22 to 0.49; the ends go from 0.02 and 0.43 to 0.01 and 0.99. |
| The same with 2 % white (a lamp) | Exposure 0 (the lamp is at 1), blacks −60, gamma 2. The median goes from 0.24 to 0.41; the lamp stays at 1. |
| A bright ramp, 150 to 255 | Exposure 0, blacks −60, gamma 0.5. The median and the black end both move down towards their targets. |
| A low-contrast ramp, 80 to 170 | Whites +60 and blacks −60, the most Auto stretches (1.3×). The ends go from 0.31 and 0.67 to 0.26 and 0.72. |
| A blue cast, channels × [0.92, 1, 1.1] | Warmth +60, tint −2. The middle tones' red, green and blue go from 0.43, 0.47 and 0.52 to 0.48, 0.49 and 0.50. |
| A full ramp, 0 to 255 | Whites +1 and blacks −1; everything else 0. |
| All black, all white, one flat grey | Everything at its default. |
| An empty picture, or not-finite statistics | Finite values within the limits. |
| Every result | Brightness, contrast, saturation, shadows and highlights 0; levels black 0 and white 1, gamma from 0.5 to 2; mono off; no curve. |

## One implementation, two consumers

The edit model lives in `owlbum-core`. It has two consumers:

- the **renderer** in Rust, which writes edited files and copies edited pictures;
- the **page**, which shows edited photos in tiles, the preview, the viewer and edit mode.

The page does not contain the model. It asks Rust for an **edit plan** and applies it with a CSS transform and an SVG colour filter. It never asks Rust for rendered pixels to show an edit, so an edit appears at once and costs nothing in the cache.

### What Rust owns and what the page owns

| Owned by Rust | Owned by the page |
|---|---|
| Parsing, clamping, identity and equality | The draft edit while edit mode is open |
| `straighten_scale`, `edit_plan`, `tone_table`, `colour_matrix`, `auto_light` | Pointer geometry for the crop box: `resize_crop` and `fit_crop_to_aspect` |
| `rotate_left`, `rotate_right`, `flip` | Multiplying plan numbers by a fit factor |
| Rendering | Slider positions and the aspect choice |

The page's crop geometry only produces a candidate crop in fractions. It cannot break the match between preview and file, because the crop it produces goes through `parse_edit` and `edit_plan` in Rust before anything is drawn from it or saved.

### How the page gets a plan

| Where | How |
|---|---|
| Tiles, preview, viewer | A `Row` (defined in [Organising](05-organising.md#query_run)) and the detail record carry `edit_plan`, the plan for the stored edit, or null. No extra call is made per photo. |
| Edit mode | `edit_plan(photo_id, edit, whole)` returns the plan for a draft. With `whole` set, the crop is ignored, so the plan shows the whole frame. |

The plan's `colour` is the matrix (or null) and its `tone` is `{ values }`, the 65 numbers of the tone table (or null). Both ride on every `Row`; 65 numbers at six decimals is the most a plan adds.

In edit mode the page calls `edit_plan` when the draft's turn, flip, straighten, tone or colour changes. At most one call is in flight; if the draft changes again meanwhile, only the newest draft is asked for next. Dragging the crop box makes no call, because the stage shows the whole frame and the box is placed in fractions of it. A plan is arithmetic only and answers in well under a millisecond.

### How the page draws a plan

One component, `EditedImage`, draws every edited photo. It is given a plan and a box of `box_w × box_h` CSS pixels.

```text
contain:  f = min(box_w / out.w, box_h / out.h)       // preview, viewer, edit stage
cover:    f = max(box_w / out.w, box_h / out.h)       // tiles, map thumbnails; centred, the box cuts the overflow

outer element:  width out.w × f, height out.h × f, overflow hidden, position relative
<img>:          position absolute, left 0, top 0, transform-origin 0 0
                width  = pic.w × f
                height = pic.h × f
                transform =
                    translate( (frame.w / 2 − crop.left) × f px,  (frame.h / 2 − crop.top) × f px )
                    rotate( angle deg )
                    scaleX(−1)                                   // only when flip
                    translate( −width / 2 px,  −height / 2 px )
                filter = url(#owlbum-colour-<key>)               // only when colour or tone is not null
```

All numbers are rounded to four decimal places, with no `-0`. The image source is a thumbnail or the full-size upright picture; both are upright and have the photo's shape, so the same plan fits either.

The filter is an SVG filter with, in this order, an `feComponentTransfer` holding an `feFuncR`, `feFuncG` and `feFuncB` of type `table` whose `tableValues` are the plan's 65 tone numbers (only when `tone` is not null), then one `feColorMatrix` of type `matrix` whose `values` are the plan's 20 colour numbers (only when `colour` is not null). A colour-only edit's filter is exactly what it was before issue 252. The filter must carry `color-interpolation-filters="sRGB"`. Without it the browser applies the matrix in linear light and the preview no longer matches the file. Filters live in one hidden SVG at the page root, one per distinct key in use. CSS filter functions such as `brightness()` and `contrast()` are never used, because their maths is different.

### The test that pins agreement

Three tests together pin "what you see is what gets saved".

1. **Shared plan fixtures.** A Rust test (`owlbum-core`, `edit::fixtures`; run it with `OWLBUM_UPDATE_FIXTURES=1` to write the file again after a deliberate change) writes `fixtures/edit-plans.json`: a list of edits, photo sizes and boxes, each with its plan, the expected `<img>` width, height and transform text, and the expected matrix values (`filter`) and tone table values (`tone`). Its edits include tone (exposure, a curve, levels, the light sliders), tint, B&W and sepia; the entries from before issue 252 keep their keys, plans and filter strings (they only gain the new fields at their defaults), and a Rust test pins those keys and strings. The file is committed. The Rust test fails when the model's output differs from the file. A page test reads the same file and asserts that `EditedImage` produces exactly those strings.
2. **Reference preview.** `owlbum-core` has `preview_reference(plan, thumbnail, box)`, a small Rust interpreter of the drawing rules above: the same affine transform with bilinear sampling, then `apply_light` (the tone table, then the matrix) on 8-bit sRGB values. A Rust test renders each fixture edit twice, once with the renderer at full size scaled down to the box, and once with `preview_reference` on the medium thumbnail. They must agree within a mean absolute difference of 2 levels per channel, with at most 1% of pixels differing by more than 12 levels.
3. **Colour exactness.** For a flat-colour fixture and each fixture edit with a tone or colour change, the renderer's output pixel must be within 1 level per channel of `apply_light` on the input colour for PNG, and within 3 levels for JPEG.

As built (#150), tests 2 and 3 are in `owlbum_core::edit::reference`. Test 2 renders a smooth generated scene (a blurred `scene` fixture) at a quarter of each fixture's photo size, with a thumbnail that keeps the medium thumbnail's share of the photo (1600 of 3000), so it runs in seconds; `preview_reference` draws the contained box only.

## Where edits are shown

| Place | How the edit shows |
|---|---|
| Grid and timeline tiles | `EditedImage`, cover, on the small thumbnail. A marker shows the photo is edited. |
| Map thumbnails | `EditedImage`'s drawing, cover, written as HTML for the marker (`editedHtml`); each point of `query_map` carries its `edit_plan`. |
| Preview | `EditedImage`, contain, zoomable; the full-size picture is swapped in for zooming with the same plan, and the zoom's mini map draws the small thumbnail through the same plan. A badge names the state. |
| Full-screen viewer | `EditedImage`, contain, with the same zoom as the preview. The viewer always shows the edit. |
| Edit mode | The whole-frame plan, with the crop box over it. |
| Before/after | The plain upright picture, with no plan at all. |

Thumbnails are always made from the unedited file, so an edit never invalidates one. The histogram in the details panel describes the file, not the edit.

### Markers

`photos.edit` means "an edit that is drawn on screen and is not in the file's pixels". What the marker says depends on the `edit_target` setting.

| `edit_target` | Tile marker | Preview and viewer badge | Tooltip |
|---|---|---|---|
| `album` | A dot at the tile's top left, after the Hidden badge, token `--marker-edited` | "Edited" | "Edited. The edit is kept in the album; the file is unchanged." |
| `file` | The same dot, token `--marker-unsaved` | "Edited · not saved" | "Edited, not saved into the file yet" |

Both tokens, the dot's size and place, and the badge's look are defined in [Visual design](09-visual-design.md#badges-on-tiles): `--marker-edited` is a quiet form of the accent and `--marker-unsaved` is the stronger amber. A photo has an edit for the page when its `Row` carries an `edit_plan`. With `edit_target = album` Done is the save, so nothing is ever "not saved"; the words "not saved" appear only with `edit_target = file`.

## Edit mode

Edit mode edits one photo. The photo stays in the preview pane, which it fills, and the edit controls take the thumbnail panel's place, so the photo stays large (owner's feedback on 0.2.2, #264). It opens with the E key, the **Edit** button in the preview's caption, or **Edit** in the photo menu.

| Rule | Detail |
|---|---|
| What can be edited | Still images and RAW files. Not video, not an animated picture. A file that could not be read (a row with `scan_error`) is in no result, so it can never be chosen. See [Formats](#formats). |
| Starting point | The stored edit, or identity, read from the detail record's `edit` (`photo_detail`) when edit mode opens. The aspect starts at Free, not swapped. |
| One at a time | Opening edit mode on another photo first ends the current one as Done. |
| While a save runs | Edit mode cannot open on a photo that is being saved to its file: E does nothing and the menu's Edit and the caption's Edit are disabled with "This photo is being saved". The page counts a photo as being saved while a Save it started covers the photo's id, or, while Save all runs (or Rust counts a save this page did not start), when the photo has an edit. |
| The viewer | The viewer cannot open over edit mode. |
| The thumbnail panel | While editing, the edit panel covers it: the view switch and the grid, the timeline or the map stay in the page out of sight, so the current photo, the selection and the rows the preview needs keep working. Done or Cancel gives the thumbnails back. See [Layout](#layout). |
| Undo | Ctrl+Z does nothing while edit mode is open. Outside it, each stored change is one undo step in the list [Organising](05-organising.md#undo-ctrlz) keeps. |

### Layout

The edit stage fills the preview pane, over the caption. The edit panel (the toolbar, "Edit tools") sits where the thumbnail panel sits ([Browsing](04-browsing.md#hiding-and-moving-the-panels)):

- **Sections:** the controls are in five named sections, **Presets**, **Crop and turn**, **Light**, **Levels and curve** and **Colour**, in that order, then the action row (Auto to Done), which is not a section (owner's feedback on 0.2.3, #278). Each section has a header like the details panel's: a button with a chevron, the section's name and `aria-expanded`, inside an `h3`. Clicking it folds or opens the section; a folded section's controls are not mounted (a folded Presets section asks for no swatch plans, a folded Levels and curve asks for no histogram). Whether each is open is kept in the `sections` setting under `edit.presets`, `edit.crop`, `edit.light`, `edit.levels_curve` and `edit.colour` ([Data](02-data.md)); a missing entry means open, except `edit.levels_curve`, which is folded until opened.
- **Sliders:** one to a line, in three columns, label, track and value. Every slider list in the panel uses the same column widths (the label column at least 6rem, the value column at least 3.5rem, each wider only when a label or value needs it), so labels and tracks line up across the sections. Each slider takes its list's columns through CSS subgrid; the shared `Slider` control is unchanged elsewhere.
- **Thumbnails at the left:** a column that scrolls down, as wide as the thumbnail column but at least 360 px so the aspect control and the sliders fit (never past the column's maximum, so the preview keeps its 300). The sections run down it in the order above; the action row (Auto to Done) stays in sight at the bottom.
- **Thumbnails along the bottom:** a strip, with the sections side by side scrolling across; a section taller than the strip scrolls down on its own, and a folded one is only as wide as its header. Presets is two swatches wide; Levels and curve shows a 180 px chart with its two reset buttons beside it. While editing the strip is 300 px tall (less when the preview would be left under 200 px); the stored `panel.strip_height` is not changed, so the strip returns to its own height after. The action row (Auto to Done) stays in sight at the right end.
- **Thumbnails hidden:** the panel shows for editing, at the place the thumbnails would take, and hides again when editing ends. No setting is written.
- The panel has no splitter, and the "Show thumbnails" edge button is not shown while editing.
- The thumbnails' three-mode button stays at the preview's top left (owner's feedback on 0.2.3, #278). While editing its name is "Leave edit mode and show the thumbnails" and it leaves edit mode as Esc does: at once with no changes, after "Discard your changes to this photo?" with changes (see [Ending edit mode](#ending-edit-mode)). Once edit mode has ended, shown thumbnails come back where they were, and hidden ones take the button's next mode, Left.

```text
+---------------------------+--+-----------------------------------------------+--+-----------+
| EDIT PANEL (in the        |  | EDIT STAGE (fills the pane; 24 px kept round  |  | DETAILS   |
|  thumbnail column's place;|  |   the frame so handles can be grabbed)        |  |           |
|  scrolls down)            |  |  +-----------------------------------------+  |  |           |
| v Presets                 |  |  | whole frame: flipped, turned,            |  |  |           |
| [swatch] [swatch] ...     |  |  |   straightened, colour applied           |  |  |           |
| name     name    (wrap)   |  |  |   ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     |  |  |           |
| [+ Save as preset…]       |  |  |   ░░  ■--------■--------■  ░░ outside   |  |  |           |
| v Crop and turn           |  |  |   ░░  |    :   |   :    |  ░░ the box  |  |  |           |
| [Free|Original|Square|... |  |  |   ░░  ■--------+--------■  ░░ is dimmed |  |  |           |
| [⇄] [↺] [↻] [⇋]           |  |  |   ░░  |    :   |   :    |  ░░ 8 handles|  |  |           |
| Straighten [====o==] +2.5°|  |  |   ░░  ■--------■--------■  ░░ drag     |  |  |           |
| v Light                   |  |  |                                inside =  |  |  |           |
| Exposure   [====o==]   +10|  |  |                                move      |  |  |           |
| Contrast   [====o==]     0|  |  +-----------------------------------------+  |  |           |
| ... one slider a line     |  |                                               |  |           |
| > Levels and curve        |  |                                               |  |           |
| v Colour                  |  |                                               |  |           |
| Warmth     [====o==]     0|  |                                               |  |           |
| ... [Colour|B&W|Sepia]    |  +-----------------------------------------------+  |           |
|---------------------------|  | caption: file name and badges only (no action |  |           |
| [Auto] [Show original]    |  |   buttons while editing)                      |  |           |
| [Before] [Reset]          |  |                                               |  |           |
|        [Cancel] [Done]    |  |                                               |  |           |
+---------------------------+--+-----------------------------------------------+--+-----------+

Thumbnails along the bottom: the stage and the details over the strip.
+--------------------------------------------------------------------------------------------+
| EDIT PANEL (300 px tall while editing; scrolls across)                                      |
| v Presets  | v Crop and            | v Light       | > Levels and | v Colour       | [Auto]   |
| swatches,  | turn                  | one slider    | curve        | sliders        | [Show    |
| 2 across,  | [Aspect]              | a line        | (folded)     | [Colour|B&W|   | original]|
| [+ Save as | [⇄][↺][↻][⇋]          | (scrolls      |              | Sepia]         | [Before] |
| preset…]   | Straighten            | down)         |              |                | [Reset]  |
|            |                       |               |              |                | [Cancel] |
|            |                       |               |              |                | [Done]   |
+--------------------------------------------------------------------------------------------+
```

### The stage and the crop box

- **Picture.** The medium thumbnail, drawn with the whole-frame plan, fitted into the stage less 24 px on each side, and centred. It is hidden until its size is known.
- **Crop box.** Placed in percentages of the frame. It has a thin light border. Everything outside it is dimmed. Rule-of-thirds lines sit at 33.333% and 66.667%.
- **Handles.** Eight: the four corners and the four sides. Each has an 18 px hit area and an 8 px visible square, the matching resize cursor, and a label such as "Resize from the top left". The box itself has a move cursor. Right-click on the stage does nothing.
- **Dragging.** The pointer is captured. Each move calls `resize_crop(start_crop, handle, dx, dy, ratio, frame)`, with `dx` and `dy` as fractions of the frame.

`resize_crop` rules:

| Case | Rule |
|---|---|
| Always | The box stays inside the frame and is never smaller than 0.05 each way. |
| Move | `x` is clamped to [0, 1 − w] and `y` to [0, 1 − h]; the size is kept. |
| Free, any handle | Each dragged edge is clamped on its own: no closer than 0.05 to the opposite edge, no further than the frame. |
| Fixed ratio, corner | The opposite corner stays put. The new width is the smaller of the dragged width and the dragged height × `rf`, at least `max(0.05, 0.05 × rf)`, and at most what fits between the fixed corner and the frame both ways. The height follows as width ÷ `rf`. |
| Fixed ratio, left or right side | The opposite side stays put. The height follows and stays centred on the old centre. The width is also limited to `2 × min(cy, 1 − cy) × rf`, so the height cannot leave the frame. |
| Fixed ratio, top or bottom side | The same, with width and height exchanged. |

`rf = ratio × frame.h / frame.w`, as in `fit_crop_to_aspect`.

### Toolbar

| Control | Behaviour |
|---|---|
| **Presets** (the first section) | Swatches tiled in rows that wrap, built-in ones first, then the owner's, and **Save as preset…** on its own line under them. See [Presets](#presets). |
| **Aspect** (segmented group, label "Aspect ratio"; in **Crop and turn** with Swap, the turns, Flip and Straighten) | Free, Original, Square, 4:5, 3:2, 16:9. Disabled until the picture's size is known. Choosing one refits the crop. Pressing the active one again changes nothing. |
| **Swap** (icon button, "Swap portrait and landscape") | Enabled for 4:5, 3:2, 16:9, and for Original on a photo that is not square. Flips the ratio and refits. |
| **Rotate left**, **Rotate right** (tooltips "Rotate left ([)" and "Rotate right (])") | `rotate_left` or `rotate_right` on the draft. For 4:5, 3:2 and 16:9 the swap state flips too, so the box turns with the photo. |
| **Flip** (tooltip "Flip horizontally") | `flip` on the draft. |
| **Straighten** | A slider from −45 to 45 in steps of 0.5, followed by the value as "+2.5°", "-3°" or "0°". The crop stays in fractions of the frame. |
| **Light** section | Sliders **Exposure**, **Contrast**, **Highlights**, **Shadows**, **Whites**, **Blacks**, **Brightness**, in that order. Exposure, Highlights, Shadows, Whites and Blacks set the tone step; Contrast and Brightness the colour step. |
| **Colour** section (the last) | Sliders **Warmth**, **Tint**, **Saturation**, then a segmented control **Colour / B&W / Sepia** (label "Colour, black and white or sepia") for mono. |
| Light and colour sliders | From −100 to 100 in steps of 1, each followed by its value as "+10", "-20" or "0". |
| **Levels and curve** (a section below the Light section) | Folded by default; its state is kept in the `sections` setting under `edit.levels_curve` (missing means folded). While it is open it asks for the photo's histogram (`photo_histogram`) and shows one chart (owner's feedback on 0.2.3, #278): the **Curve** editor over the photo's luminance histogram, with the **Levels** handles on a track directly under it on the same x axis, then the three values and **Reset levels** and **Reset curve**. The chart fills the panel's width up to 400 px, with 9 px at each side so the end handles and points can be grabbed; along the bottom strip it is 180 px wide with the reset buttons beside it. Folded, it asks nothing. Each change goes into the draft and asks for a plan as the sliders do (at most one call in flight, the newest draft next). |
| **Levels** | Three handles on a track under the curve (no histogram of its own: the curve's is the one shown), each a slider in the accessibility tree: **Black point** (a black square) and **White point** (a white square, the same in both themes) (valued 0 to 255; arrow keys step 1 whole level, with Shift 10) and **Midtones** (valued 0 to 100 as its place between black and white, its text the gamma such as "1.00"; arrow keys step 1, with Shift 10). Black and white cannot cross: black stays at least 0.02 below white, and white 0.02 above black. The midtones handle sits at `black + (white − black) × 0.5^gamma`, the input that becomes mid grey, so dragging it sets `gamma = log(p) / log(0.5)` for its place `p`, within 0.1 to 10. **Reset levels** puts back `{0, 1, 1}`. Values are rounded to four decimals (gamma to three). |
| **Curve** | A square as wide as the chart over the luminance histogram, drawn as the details panel draws luminance (`--hist-luma` at `--hist-fill`, with an outline) and scaled to the tallest bin other than the two ends, so a clipped black or white spike runs off the top instead of flattening the rest. It has a dashed diagonal and quarter grid lines in `--line` and the curve in `--accent`. The line is drawn with the same monotone cubic as Rust's `curve_value`, for display only. The editor always holds both ends, (0, y) and (1, y); the straight line is stored as an empty curve. A press anywhere that is not a point adds a point on the line at that x (at most 16 points, ends included, and not within 0.01 of a neighbour in x) and picks it up to drag. A dragged point stays at least 0.01 from its neighbours in x and within 0 to 1 in y; the ends move only up and down. A double-click on a point removes it (never an end); the point is the one the last press hit, since the box captures the pointer. **Reset curve** puts back the straight line. The points are sent as they are; Rust clamps and smooths. |
| Curve from the keyboard | The points are sliders with one tab stop (roving `tabIndex`; the selected point has it). Left and Right pick the previous or next point; Shift+Left and Shift+Right move it by 0.01 in x; Up and Down (with or without Shift) move it by 0.01 in y; Insert adds a point on the line halfway to the next point (from the white end, halfway to the one before) and picks it; Delete or Backspace removes it (not the ends), and the point before it is picked. Each point's `aria-valuetext` is "input 50, output 70" (0 to 100), and a hidden text with `aria-live` off names the selected point and its values. These keys do not reach edit mode's own keys. |
| Any slider | A double-click resets it to 0. Its tooltip is "Double-click to reset". Arrow keys move it by one step while it has focus. |
| **Auto** (tooltip "Set light and colour from the photo") | Calls `edit_auto` and sets every light and colour field it returns ([Auto](#auto)). Mono, the curve and the geometry of the draft are kept. A failure shows "Couldn't work out Auto for this photo." and changes nothing. |
| **Show original** (a toggle, pressed while on; tooltip "Show the original beside the edited photo") | Shows the original beside the edited photo on the stage (#265). See [Before and after](#before-and-after). |
| **Before** | Press and hold to see the original. See [Before and after](#before-and-after). |
| **Reset** | Returns the draft to identity, Free, not swapped. This clears tone and colour too. |
| **Cancel** (tooltip "Esc") | Leaves edit mode, asking first when the draft has changes (see [Ending edit mode](#ending-edit-mode)). The stored edit is as it was before editing began. |
| **Done** (primary, tooltip "Enter") | Leaves edit mode and stores the draft. |

A mouse click on a toolbar button does not leave focus on it, so Enter afterwards means Done and does not press the button again.

### Presets

A preset is a named light-and-colour setting: a `Colour` and a `Tone`, never geometry (#255). Applying one replaces the colour and tone and keeps the turn, flip, straighten and crop.

**Built-in presets.** Defined once in Rust (`owlbum_core::edit::preset::builtin`) and sent to the page by `edit_presets`; the page names them from its own strings by `id`. A test runs each through `apply_light` on a set of ordinary colours (sky, skin, grass, a red, a grey ramp) and checks it looks like its name.

| Id | Name | Colour | Tone |
|---|---|---|---|
| `warm` | Warm | warmth +40, saturation +10 | |
| `cool` | Cool | warmth −40, saturation +5 | |
| `punchy` | Punchy | contrast +20, saturation +30 | curve (0.25, 0.22), (0.75, 0.78) |
| `soft` | Soft | contrast −20 | highlights −30, shadows +30 |
| `vivid` | Vivid | contrast +10, saturation +50 | |
| `matte` | Matte | contrast −10, saturation −10 | curve (0, 0.1), (0.5, 0.52), (1, 0.96) |
| `bw` | B&W | contrast +15, mono B&W | |
| `bw_high` | B&W high contrast | contrast +10, mono B&W | curve (0.25, 0.15), (0.75, 0.85) |
| `sepia` | Sepia | mono sepia | |

**The owner's presets** live in the `edit.presets` setting ([Data](02-data.md)), so they work in every album on this computer and are not in the album database. Each is `{ name, colour, tone }`. A name is 1 to 60 characters after trimming, and unique ignoring case; there are at most 100. Writing a list that breaks a rule answers `setting_out_of_range`. Reading drops a stored preset that cannot be used (no name, no colour object, a repeated name) and keeps the rest, clamped as an edit is.

**In edit mode** the Presets section is the first of the edit panel. The swatches tile in rows that wrap, with no sideways scroll; each is as wide as the grid's thumbnails (the thumbnail size, at most 300 px so one fits the 360 px column) and three quarters as tall, with its name under it, cut with an ellipsis at the swatch's width (owner's feedback on 0.2.3, #278). Each swatch is the photo's small thumbnail, or the medium one when the swatch is wider than 160 px, drawn through that preset's whole-frame plan; one `edit_preset_plans(photo_id, looks)` call answers the plans of every swatch, in order. Its accessible name is "Apply <name>". Clicking one sets the draft's colour and tone; the sliders follow, and Cancel undoes it as it does any other change. **Save as preset…**, on its own line under the swatches, opens a dialog asking for a name (Enter saves it; it never reaches Done) and saves the draft's colour and tone. A name in use asks "A preset called <name> already exists. Replace it?"; **Replace** puts the new one in the old one's place. Each of the owner's swatches has a small menu ("More for <name>") with **Rename…** (the same dialog; renaming onto another preset's name asks the same question) and **Delete** (a toast says "Deleted the preset <name>").

**In the photo menu**, **Apply preset ▸** opens a submenu of the same list, built-in ones, a separator, then the owner's. A choice calls `edit_apply_preset(photo_ids, look)` for all targets, see [The photo menu](#the-photo-menu).

### Keys in edit mode

Keys are ignored with Ctrl, Alt or Meta held, and while typing in a text field. A slider is not a text field, so it keeps its arrow keys.

| Key | Action |
|---|---|
| Esc | Cancel: with changes, asks "Discard your changes to this photo?" first (see [Ending edit mode](#ending-edit-mode)). |
| Enter | Done, unless a button has keyboard focus (that button is pressed). Auto-repeat is ignored. |
| `[` | Rotate left. Auto-repeat is ignored. |
| `]` | Rotate right. Auto-repeat is ignored. |
| `\` (hold) | Before |
| `?` | The shortcut overlay (see [Desktop, release and tests](08-desktop-and-release.md)) |

All other review keys do nothing in edit mode.

### Ending edit mode

**Cancel** (the button or Esc) and the thumbnails' three-mode button leave edit mode without storing the draft (owner's feedback on 0.2.3, #278). The page keeps the edit as it was when edit mode opened, and the draft has changes when it is not `same_edit` as that edit (the page has its own copy of [Identity and equality](#identity-and-equality)'s rule, with the same 1e-4 tolerance; a change put back by hand counts as none). With no changes edit mode ends at once. With changes a small dialog asks first:

| Part | Text |
|---|---|
| Title | "Discard your changes to this photo?" |
| Text | "The photo stays as it was when you started editing." |
| **Keep editing** | Primary, and has focus. Closes the dialog; edit mode and the draft stay as they were. Esc, the x and a click on the backdrop do the same. |
| **Discard** | Ends edit mode as Cancel: nothing is written. Then the thumbnails' button, if that is what asked, does its part. |

While the dialog is open, edit mode's own keys do nothing. The other ways out below never ask, since they keep the draft.

**Done** calls `edit_set(photo_id, draft)`. If the draft is the same as the stored edit, nothing is written. Otherwise the draft becomes the stored edit (NULL when it is identity), and one undo step labelled "edit" is recorded, holding the edit as it was.

These end edit mode **as Done would**, using the current draft:

- selecting another photo (the thumbnails are covered while editing, but the current photo can still change, for example when the result changes);
- the edited photo leaving the result (filtered out, or its file removed);
- opening another album, or closing this one;
- closing the window or quitting.

If `edit_set` fails, a toast says "Couldn't keep the edit: <reason>". After Done (the button or Enter) edit mode stays open. When it was ending because the photo is no longer shown (another photo selected, the photo left the result, the album left) it closes anyway, since the stage could no longer show that photo.

While edit mode is open, the review screen's own key rows (`browse` in the key table) match nothing, so every other review key, Ctrl+Z, Delete and Ctrl+C included, does nothing; edit mode listens with place `edit`. Closing the window runs the close handshake (`app_closing`, [Desktop, release and tests](08-desktop-and-release.md#closing-and-quitting)): the page ends edit mode as Done before it answers `app_close_ready`, so a draft open when the window closes is kept.

### Before and after

Holding `\`, or pressing and holding the **Before** button, shows the photo with no edit at all, captioned "Original". Releasing shows the edit again. Nothing is changed.

| Rule | Detail |
|---|---|
| Where | The preview, the viewer and edit mode. In edit mode the crop box is hidden while the original shows. |
| The button | At the right end of the preview's caption (before Edit) while the photo has an edit, and in the edit toolbar. It works with the pointer (down to show, up or leave to hide) and with the keyboard (Space or Enter held). |
| Losing focus | If the window loses focus while the key or button is held, the edit shows again. |
| Not while | Typing, or with a dialog or menu open. |

**Show original** (owner's feedback on 0.2.2, #265) is a toggle in the edit panel, next to Before. While it is on, the stage shows two pictures: the original (the plain upright picture with no edit, captioned "Original"), and the edited photo with its crop box, which works as usual. They sit side by side when the stage is wider than tall, and one above the other (the original on top) when it is taller, each fitted into its half with 24 px between and around them. It stays on while editing goes on, until it is pressed again or edit mode ends (the next edit starts with it off). Holding Before while it is on shows the original alone, as it does without the toggle. Like the toolbar's other buttons, a mouse click on it gives focus back to the stage.

## Rotate and flip outside edit mode

Phones often get the orientation wrong, so turning does not need edit mode.

| Trigger | Action |
|---|---|
| `[` | Rotate left (anticlockwise) |
| `]` | Rotate right (clockwise) |
| Photo menu: **Rotate left**, **Rotate right**, **Flip horizontally** | The same, and flip |

- They act on **every selected photo that is shown**, or on the current photo when nothing else is selected. They work in the grid, the timeline, the map, the preview and the viewer. In the viewer they act on the shown photo only, as star, hide and the nudges do there.
- Each press calls `edit_turn(photo_ids, op)`. Rust applies `rotate_left`, `rotate_right` or `flip` to each photo's stored edit (or to identity) in **one transaction**. An existing crop, straighten and colour are kept; the crop turns with the photo. A result that is identity is stored as NULL.
- One press is **one undo step** for all the photos, labelled "rotate left", "rotate right" or "flip".
- Photos that cannot be edited are skipped. If any were skipped, an info toast says "Skipped N that cannot be edited". If none could be turned, nothing is recorded.
- The keys take no modifiers and ignore auto-repeat. They are not Ctrl+R, which a development build uses to reload the page.
- The result is an ordinary stored edit: it shows the marker and can be saved or reverted like any other.

## Saving

### What Save means

Every edit is kept in the album database the moment it is made. It survives closing the album and quitting. The setting `edit_target` decides what happens next. In Settings it is the group "When I edit a photo" with two radio buttons: "Keep the edit in the album" (`album`) and "Save edits into the photo file" (`file`); the dialog is in [Desktop, release and tests](08-desktop-and-release.md#settings-dialog).

| | `album` (the default) | `file` |
|---|---|---|
| Meaning | Keep the edit in the album. The file is never changed. | Edits are meant to be written into the photo files. |
| After Done | Finished: Done is the save. The photo is "Edited". There is nothing more to save. | The photo is "Edited · not saved" until **Save**. |
| **Save** | Not offered. | Writes the edit into the file. The original goes to the Recycle Bin or Trash. |
| **Save all (N)** | In the top bar while any photo has an edit (#209): writes every edit into its file, after the question. | Saves every photo in the album that has an edit, after the question. |
| **Save as…** | Offered: saves copies, edits drawn when asked (see [Save copies](#save-copies)). | Offered. |
| **Revert to original** | Offered: removes the edit. | Offered: removes the edit that is not saved yet. |
| Other programs see | The unedited file. | The unedited file until Save, then the edited one. |

Changing the setting takes effect at once and changes no photo. A failure to store it shows "Couldn't keep the setting: <reason>".

**The count.** `edit_status()` gives `{ edited, copy_only, waiting, saving }`: the number of photos with a stored edit, how many of those can only be saved as a copy (their format cannot be written in place, such as RAW), the number waiting to be saved (`edited - copy_only` in `file` mode, 0 in `album` mode), and the number being saved now. Rust counts from the database; the page does not report a count.

### Formats

The format registry in [Media and scanning](03-media-and-scanning.md#formats-in-version-1) gives each format its capabilities (`edit_in_place`, `save_as`, `animated`), and the page reads them with `app_formats`. This table repeats the values this part needs; the registry wins if they ever differ.

| Format | Edit mode, rotate, flip | Save into the file | Save as… writes |
|---|---|---|---|
| JPEG | yes | yes, JPEG | JPEG |
| PNG | yes | yes, PNG | PNG |
| WebP (still) | yes | no, copy only | WebP (lossless) |
| TIFF | yes | no, copy only | PNG |
| BMP | yes | no, copy only | PNG |
| GIF (still) | yes | no, copy only | PNG |
| JPEG XL | yes | no, copy only | JPEG |
| Camera RAW | yes | no, copy only | JPEG |
| Animated GIF or WebP | no | no | nothing |
| Video | no | no | nothing |

- A copy-only photo in `file` mode keeps its **Save** item, disabled, with the tooltip "<Label> photos can only be saved as a copy", for example "RAW photos can only be saved as a copy".
- **Edit** on a photo that cannot be edited is disabled with the tooltip "Videos cannot be edited" or "Animated pictures cannot be edited".

### Output

| Setting | Value |
|---|---|
| JPEG | Quality 95, 4:4:4 chroma. Transparent parts are flattened onto white. |
| WebP | Lossless, the only mode the encoder has (see Media and scanning). Transparency kept. This is why a WebP is saved as a copy only. |
| PNG | Lossless. Bit depth and transparency kept. |
| Metadata | The original's EXIF block is kept, with three changes: Orientation is set to 1, the pixel-size tags are set to the new size, and the embedded thumbnail is removed (it would show the old picture). XMP is kept as it is. RAW files give their EXIF to the JPEG copy. The EXIF values typed in the album (#280) and a typed date taken are written over the file's. As built (#150), see [Metadata as built](#metadata-as-built). |
| Colour profile | See [Rendering](#rendering). |
| File dates | The new file gets the current modified time. The date shown in Owlbum comes from EXIF and does not change. |

### Save into the file: the sequence

`edit_save_to_file(photo_ids)` saves the photos one after another. For each photo:

| Step | What happens | If it fails |
|---|---|---|
| 1. Check | The album is writable; the photo exists, is not missing, has an edit, its format can be saved in place, and it is not already being saved. | `view_only`; "That photo is not in the album any more."; "<name> has no edit to save."; "<Label> photos can only be saved as a copy."; "That photo is already being saved." Nothing is changed. |
| 2. Claim | The photo is marked busy in memory. The scanner and the folder watcher skip its path until the claim is released. | |
| 3. Render | The edit is rendered to `<app data>/renders/<uuid>.<ext>` (see [Rendering](#rendering)). | "Couldn't make the edited photo: <reason>". Nothing is changed. |
| 4. Record | One transaction writes a save record to the album database (below). | "Couldn't save <name>: the album could not be written." The render is deleted. Nothing is changed. |
| 5. Move the original | The original file goes to the Recycle Bin or Trash. | "Couldn't move the original to the <bin>, so nothing was changed: <reason>". The render and the record are deleted. |
| 6. Move the render into place | The render is moved to the original's path (see the move rules below). | "The original of <name> is in the <bin>, but the edited photo could not be put in its place: <reason>. Restore the original from the <bin> and try again." The render stays in `renders/` and the record stays, so the next open can finish the job. |
| 7. Finish | The new file is read like a scan of one file. Then **one transaction** sets `photos.edit` to NULL, updates the row's size, modified time, file key and scan facts, and deletes the save record. As built (#47): the transaction sets the size, modified time, file key and thumbnail key from the new file and the width and height from the render, and clears `analysis`; the scan asked for at step 8 runs the pixels pass, which makes the analysis and the new thumbnails. The camera facts (date, place, camera) are kept from the original, since the file is the same photo; tags are kept too. | "The photo was saved, but Owlbum could not read it again: <reason>". The file is saved; recovery on the next open finishes the row. |
| 8. Release | The claim is released, `album_changed` is emitted with reason `saved` (with the saved photos in `rekeyed`), undo steps that hold this photo's edits are removed (`UndoList::drop_edits_of`), and a scan is asked for. | |

`<bin>` is "Recycle Bin" on Windows and "Trash" on Linux, everywhere in this document.

The row keeps its id, its path and all its typed info and tags through the save. The photo's boxes move with the pixels in the transaction of step 7, so the two change together or not at all ([Tagging](07-tagging.md#boxes), issue 330). Its thumbnail key changes because the file changed, so new thumbnails are made.

If the photo's edit was changed while its save was running (rotate, undo), the save still clears only the edit it saved: step 7 leaves `photos.edit` alone when it no longer equals the saved edit, and a toast says "A later change to <name> was not saved".

**Move rules** (step 6, and Save as…):

| Rule | Value |
|---|---|
| Normal case | An atomic rename. |
| Busy file | Up to 3 attempts, 200 ms apart, retried only when the system reports the file as busy, in use or access denied (a sync tool, antivirus or a viewer is holding it). |
| Another drive | A rename across drives is not possible. The render is copied to `<target>.<pid>-<ms>.part` beside the target, flushed to disk, renamed onto the target, and the source is deleted. A failure removes the `.part` file. |
| Left-over renders | Files in `renders/` older than one hour are deleted at start, except a render named by a save record of the album being opened. |

**The save record and recovery.** Without a guard, a crash between steps 6 and 7 would leave an edited file with its edit still stored, and the edit would be drawn a second time. The save record prevents that. It is a row in the album database's `meta` table:

```text
key:   save:<photo id>
value: { "edit": <the edit>, "file_key": "<the original's file key>", "render": "<file name in renders/>", "started_at": <ms> }
```

While a photo has a save record, its stored edit is **not drawn**: its `Row` carries no plan. So a file that was replaced is never shown with the edit applied a second time, even when step 7 failed and the program kept running. The scanner settles a record by the table below whenever it meets that photo's path. As built (#47, #160): while a save holds a path the scanner and the folder watcher skip that path (its row and its file), and the save itself finishes or keeps its record. At the start of every scan, before the rows are read, each record whose photo no save holds and whose file is at its path is settled by the first two rows of the table (`save::settle_found`), for example after step 7 failed while Owlbum kept running; its render is left for the start-up clean-up. A record with no file at the path is left for the next open, which can put the render in place.

On every writable open, each save record is settled before the scan starts:

| What is found at the photo's path | Meaning | Action |
|---|---|---|
| A file with the recorded `file_key` | The save never replaced the file. | Delete the record. The edit stays. |
| A file with another `file_key` | The save replaced the file. | Finish step 7: clear the edit if it still equals the recorded one, refresh the row, delete the record. |
| No file, and the render is still in `renders/` on this computer | The original is in the bin and the move failed. | Do step 6 and step 7. |
| No file and no render | The original is in the bin and the render is gone. | Delete the record, keep the edit, and show: "<name> was being saved when Owlbum stopped. Its original is in the <bin>; restore it to get the photo back." As built (#160) the message is logged and also answered in `album_open`'s reply (`notices`, left out when empty); the page shows each as an error toast. |

### Save all

`edit_save_all()` saves every photo with an edit, in album order (by path, as built), one after another. Owner's feedback, #209: it works in either `edit_target` mode (it used to answer `not_supported` in `album` mode), and the top bar shows **Save all (N)** whenever any photo has an edit (N is `edited - copy_only` from `edit_status`: the photos Save all can write; owner's feedback on 0.2.0, #236, where one RAW photo's edit kept "Save all (1)" up after every Save all), in either mode; the photo menu keeps its Save all in `file` mode. While a save runs that button shows "Saving 2 of 5…" (or "Saving…") and is disabled.

**The question.** Clicking Save all (top bar or photo menu) first asks, in a small dialog titled "Save N edits into their photo files?" ("Save the edit into its photo file?" for one): "The photo files will be overwritten with the edits. The originals go to the <bin>.", a checkbox **Don't ask again, always overwrite**, and **Cancel** and **Yes** (the default). Cancel does nothing. Yes saves; with the box ticked it first sets `save_all.ask` to false, and from then on Save all saves without asking. Settings > Editing > "Ask before Save all overwrites the photo files" turns the question back on.

- Copy-only photos are skipped, and not counted in Save all (N): their edits stay in the album, and Save as… writes them. Photos already being saved are left to that save.
- `edit_save_progress { done, total, current }` is emitted as each photo starts and once at the end: `done` photos are finished out of `total`, and `current` is the file name of the photo being saved, or null at the end. Failures are in the command's reply, not in the event. The page shows the count in the place of the Save all button.
- It stops after the current photo if the album is closed or the program quits.
- One toast reports the result:

| Outcome | Toast |
|---|---|
| All saved | "Saved N photos" ("Saved 1 photo") |
| Some failed | "Saved N, M failed: a, b, c…" (error; up to three names, then "…") |
| Some skipped | The text above, then ". 1 photo can't be saved over its file; use Save as… for it" ("K photos can't be saved over their files; use Save as… for them") |

While any save runs, every Save, Save all and Save as… control is disabled.

### Save as…

The photo menu's Save as… opens the [Save copies](#save-copies) dialog, for one photo or many; an edited copy is "Changed copies" with **Apply my edits** ticked (owner's feedback, #238). The earlier one-photo command `edit_save_as` (a native Save dialog that also copied the typed info to a copy inside the album) had no control left calling it and was removed (#245), with its error codes `save_as_same_file` and `save_as_exists`.

### Save copies

Owner's feedback, #238: "Save as" in the right-click menu, with options for the original, a resized copy (the owner uploads to iNaturalist, whose limit is 20 MB, and the camera makes 32 MB files) and stripping EXIF. The photo menu's **Save as…** opens this dialog for every target (one photo or many, edited or not); it is the only save-as item in the menu, so the owner never has to guess which one shrinks files. It is offered in a view-only album too, since it changes nothing in the album.

**The dialog.** Titled "Save a copy of <name>" for one photo, "Save copies of N photos" for several. It is the extra-wide dialog (`--size-dialog-xl`) with a **Preset** row first (#313, [Export presets](#export-presets)) and under it six sections in two columns (one column under 760 px), each a `fieldset` with a heading and a line under it (owner's feedback on 0.2.3, #279; the sixth, Info from the album, came with #312). The parts that do not apply to **Original files, unchanged** (the Size and Metadata from the file sections, Apply my edits and Convert to sRGB) are greyed out with the line "Original files are copied exactly. Choose Changed copies to change them." ("Only for changed copies." under Convert to sRGB); a disabled `fieldset` also takes their controls out of the Tab order. Once a choice changes, a click on the backdrop no longer closes the dialog (`dirty`); Cancel, Escape and the x still do.

| Section | Rule |
|---|---|
| **Where** | The folder shown in a box (or "No folder chosen"; a long path wraps), and **Choose…**, a native folder picker titled "Choose the folder for the copies" that starts in the folder shown. Save is disabled, with the tooltip "Choose a folder for the copies", until one is chosen. A folder that is not there is made. Then **File names** (#313), a list: **The photo's name** (chosen at first), with the line "A name already in the folder gets (2).", or **From the title**, with the line "Lower case, words joined by hyphens: great-blue-heron-at-dusk. A photo with no title uses its file name. A name already in the folder gets -2." The list is never greyed out: exact copies are named by it too. How a name is made is in the rules below. |
| **What to save** | (•) **Original files, unchanged**: exact copies, byte for byte, videos included. ( ) **Changed copies**: made by the choices below; videos and animated pictures are skipped. Then **Apply my edits**: draws each photo's stored edit (crop, turn, colour). On by default. |
| **Size** | Its line says the size chosen ("longest side 2,048 px, under 20 MB", or "Full size, no file size limit"). **Make them smaller**: the longest side, in pixels (16 to 100,000; 2048 at first). A picture that is already smaller is never enlarged. **Keep each file under a size**: in MB of a million bytes (1 to 10,000; 20 at first). The quality of a JPEG, and of a lossy WebP (#313), is lowered in steps of 10, to 70 at the least; after that (or for PNG, lossless WebP and TIFF) the picture is made smaller, by the square root of how far over it is with 5% to spare, until it fits. A photo that cannot fit at 64 px fails. The line under the checkbox follows the format: "Lowers the JPEG quality, then makes the picture smaller, until it fits." (JPEG), "Makes the picture smaller until it fits." (PNG, TIFF), "A lossy WebP loses quality first; the picture is then made smaller, until it fits." (WebP, whether Lossless is ticked or not), or "A JPEG copy loses quality first; any copy is then made smaller, until it fits." (Same as the photo). |
| **Format and quality** | **Format**: **Same as the photo** (JPEG, PNG and WebP stay as they are; the other formats take their Save as format from [Formats](#formats): RAW and JPEG XL to JPEG; TIFF, BMP and GIF to PNG), **JPEG**, **PNG** (16 bits when the photo has 16 and is not made smaller, since Make them smaller and a size limit work in 8 bits), **WebP** (the choice read "WebP (lossless)" before #313), or **TIFF (16-bit)** (#309; see [16-bit TIFF](#16-bit-tiff)). The section's line describes the choice. Picking any of these formats while Original files is chosen switches to Changed copies, since a new format is a changed file; under Original files the line says "Choosing a format saves changed copies." Choosing Original files sets Format back to Same as the photo, and a remembered value that holds both (possible before #279) opens with Same as the photo. With **WebP** in changed copies the check box **Lossless** (#313) shows, ticked at first, with the line "Every pixel exactly. Untick for much smaller files at the quality below.": ticked, the file is written as an edit saved into a WebP file is; unticked, it is a lossy WebP at the Quality number (see Lossy WebP in the rules below). The box belongs to the WebP choice: a WebP photo saved with Same as the photo is always lossless, whatever was last ticked. **Quality** (named "JPEG quality" before #313; 50 to 100; 90 at first), with the line "50 to 100. Used for the copies saved as JPEG or as lossy WebP.", shows only when a JPEG can result (JPEG, or Same as the photo in changed copies) or WebP is chosen with Lossless unticked, and only then is it checked. Last, the check box **Convert to sRGB** (#313), not ticked at first, with the line "What web browsers expect. Unticked, a copy keeps the photo's own colour profile."; under Original files it is disabled and shown unticked, with "Only for changed copies." (its remembered value is kept). |
| **Metadata from the file** | What the copy keeps of the file's own metadata. **Keep all**: as an edited file keeps it ([Output](#output)). **Remove location only**: the EXIF block is rebuilt compact without its GPS IFD (so the maker note goes too, and no GPS bytes are left behind), and the file's XMP packet loses the properties that name a place (every `exif:GPS…` property, Photoshop City, State and Country, IPTC Core Location and CountryCode, IPTC Extension LocationCreated, LocationShown and Sublocation) while the rest of the packet stays (#312; before it the whole packet was left out). A packet that still names a place afterwards (one that cannot be read, or whose remaining text still holds one of those names, `GPS` among them) is left out whole. **Remove all (EXIF, XMP, IPTC)**: no EXIF and none of the file's XMP. IPTC (a JPEG's APP13) is never carried into a changed copy. Under the three, the check box **Remove private camera details** (#313), not ticked at first, with the line "Leaves out the camera and lens serial numbers, the owner's name and the maker's notes." (see Private camera details in the rules below); with Remove all it is disabled and shown unticked, since nothing is left to take out (its remembered value is kept). None of these choices drops the colour profile (the section's line reads "The colour profile is always kept."); only Convert to sRGB, in the section above, puts another in its place. |
| **Info from the album** | What the album knows about each photo, written into the copy as XMP (#312; the properties are in [Data](02-data.md#info-that-travels-with-the-files)). Six check boxes, all ticked at first: **Title, notes and your fields**; **Star, as a rating of 5** (its own box since #313, so that a preset can keep the rating out; before, the first box read "Title, notes, star and your fields" and held it); **Place**; **People**; **Keywords and species**; **Description text**. Then **Also write a .xmp file beside each copy**, not ticked at first, with the line "Named after the copy, such as IMG_1234.jpg.xmp. Only for photos that have info." The section's line reads "Written into each copy as XMP, which other photo programs read." This section and Metadata from the file are independent: Remove all with the boxes ticked gives a copy with no camera data and a title. **An unticked box takes that kind of info out of a changed copy** (#314; `AlbumInfo::left_out`): the XMP properties of the part are removed from the file's own packet too, so a rating, keyword, person, description text or title another program wrote does not stay in a copy that was asked to leave it out. Title, notes and your fields removes `dc:title`, `dc:description`, `photoshop:Headline` and `owlbum:Fields`; Star removes `xmp:Rating`; People removes `Iptc4xmpExt:PersonInImage`; Keywords and species removes `dc:subject` unless a field of the owner's writes keywords, which are then the only ones; Description text removes `Iptc4xmpCore:AltTextAccessibility`. A ticked box with nothing in the album for the photo leaves the file's own value. Place is the exception: unticked, it only keeps the album's place from being written, and what the file says about where it was taken follows Metadata from the file. The creator and copyright are the file's own and stay. EXIF values are not touched by these boxes. A packet that cannot be read is left out of the copy when a box is unticked. Two rules join them. With **Remove location only**, Place is shown unticked and disabled, with "Left out: the location is removed." (its remembered value is kept for the next time). With **Original files, unchanged**, the copy is byte for byte and cannot hold the info: the section's line reads "An exact copy cannot hold it. A file beside each copy can.", and the six boxes are disabled until the `.xmp` box is ticked, which is how an exact copy, a RAW file or a video takes its info along. |
| Buttons | Before them, a line of what Save will write, which also describes Save: "12 exact copies, videos included", or "12 photos → JPEG, quality 90, longest side 2,048 px, under 20 MB, location removed, with album info". The format is said as "JPEG, quality 90", "WebP, lossy, quality 85" (#313), "PNG", "WebP" (lossless), "TIFF (16-bit)" or "their own format" (Same as the photo). After it come, when they apply and in this order: "without edits"; the longest side; the size limit; "location removed" or "metadata removed"; "private camera details removed" (not with Remove all); "sRGB"; "named from the title" (these three since #313). The Website gallery preset reads "12 photos → WebP, lossy, quality 85, longest side 2,560 px, under 3 MB, private camera details removed, sRGB, named from the title, with album info". The line for exact copies does not say how they are named. Changed copies always end with "with album info" or "without album info" (the second when no box is ticked, or only Place under Remove location only), and both kinds add ".xmp files beside them" when the `.xmp` box is ticked and any info is chosen. Then **Cancel** and **Save** (primary). A number out of its range shows "A whole number from <lo> to <hi>" under its field and disables Save, whose tooltip names the field ("Longest side in pixels: a whole number from 16 to 100,000"). |

Every choice, the folder included, is remembered in the setting `save_copies` (see [Data](02-data.md)) when Save is pressed, and the dialog opens with it next time. Its `preset` field is the name of the preset that was picked when no choice was changed after picking it, else null (#313); the folder is then also remembered under that preset's name ([Export presets](#export-presets)). When `preset` names a preset that is still in the list, the dialog opens on that preset's choices as they are now, not the ones remembered with its name, in the folder remembered; nothing counts as changed. A built-in preset can change between versions: a Website gallery remembered by 0.2.12 kept the keywords that 0.2.13 leaves out, and had no list of the copies and no check (found trying 0.2.15).

**Rules.**

- **Never overwrites.** Owner's decision (#313): a file of the same name is never replaced; Save keeps both. With **The photo's name** a copy is named after its original, and a name that is taken gets " (2)", " (3)" and so on before the extension. With **From the title** it gets "-2", "-3" and so on, since a name made from a title holds no spaces. The file is created only if no file has the name, and 10,000 names are tried for one copy. So saving a photo again into the folder it was saved to before leaves `great-blue-heron-at-dusk.webp` as it is and writes `great-blue-heron-at-dusk-2.webp` beside it; a copy that must keep a name already in use (a published file's address) needs the old file deleted first.
- **Written whole.** A copy is written as `<its name>.part` and takes its name only once every byte is on the disk (#314; `copies::PART`), so a program that reads the folder while Save runs never sees a half-written copy under its real name. The name is given with a hard link, which is refused when the name was taken meanwhile (the copy then takes the next number); on a drive without hard links, the name is looked for and the file moved. A `.part` file that is already there holds its name, so the copy takes the next number and that file is not touched. A copy that fails or is cancelled leaves no `.part` file. The `.xmp` file beside a copy is written after the copy has its name.
- **File names from the title (#313).** `copies::slug` makes a name that is also a web address from the photo's title (`photos.title`, read when the job starts by `info::travel::title_of`), or from the file name without its extension when the photo has no title, the Title field is turned off, or the album is older than titles. The text is put in lower case; the accents of Latin letters are folded away (é to e, ñ to n, ø to o, ł to l, æ to ae, œ to oe, ß to ss; the list is in `slug`); every other letter and digit is kept as it is, in any script; an apostrophe (`'`, `’` or `‘`) and an accent written as its own mark (U+0300 to U+036F) are dropped and join what is on their two sides; each run of anything else (spaces, punctuation, symbols) becomes one hyphen, with none at the start or the end. The name is cut to 80 characters (`SLUG_MAX`) and to 200 bytes (`SLUG_MAX_BYTES`, so a long name in a script of three or four bytes a letter still fits a file name once the number, the extension and `.xmp` are added), and is `photo` when nothing is left. A mark that joins a letter in other scripts (Thai, Hindi) is not a letter to `slug` and becomes a hyphen. A name Windows keeps for a device (`con`, `prn`, `aux`, `nul`, and `com` or `lpt` with one digit, `¹`, `²` or `³`) gets `-photo` after it. "Great blue heron at dusk" gives `great-blue-heron-at-dusk`, and "Anna's hummingbird" gives `annas-hummingbird`. The extension of a copy that is drawn and encoded is the written format's own in lower case (`.webp`, `.jpg`, `.png`, `.tif`); a copy that is not drawn (an exact copy, and a changed copy copied byte for byte or with only its EXIF block and XMP packet replaced) keeps the photo's own extension as it is written (`.JPG`). A `.xmp` file beside the copy is named after the copy as always (`great-blue-heron-at-dusk.webp.xmp`). These are the only two ways to name a copy: there are no patterns with dates, counters or fields.
- **Only what changes is re-encoded.** In "Changed copies", a still with nothing to change (no edit drawn, no Make them smaller, already under the size limit, written in its own format, metadata kept, Convert to sRGB and Remove private camera details both off, and no album info to write for this photo) is copied byte for byte. When the only change is typed EXIF values (#280) or the album's info (#312), a JPEG, PNG or WebP is still not re-encoded: the copy is the original's bytes with its EXIF block replaced (the in-place rewrite with the typed values and the album's place, Orientation, size tags and embedded thumbnail left as they are) and its XMP packet put in or replaced (`metadata::replace_xmp`: a JPEG's APP1 XMP segment, placed after the EXIF segment, else after the JFIF header, when the file had none; a PNG's `iTXt` chunk, placed after `IHDR`; a WebP's `XMP ` chunk, placed last, with the flag set in `VP8X`). A file whose block or packet cannot be replaced that way (a WebP without the extended `VP8X` header above all), or that would then be over the size limit, is drawn and encoded as below. Everything else is decoded at full size through the [renderer](#rendering), drawn with the edit (or the identity edit), made smaller with Lanczos3 (in 8 bits; in 16 for a TIFF), and encoded. A changed copy named after the photo keeps the photo's own extension when it keeps the photo's format (PNG chosen for a `.PNG` stays `.PNG`, copied byte for byte when nothing else changes), else it takes the written format's default extension (`.jpg`, `.png`, `.webp`, `.tif`). A copy named from its title follows the rule above.
- **Lossy WebP (#313).** With Lossless unticked, `render::webp_lossy` gives the picture's 8-bit pixels (RGB, or RGBA when the picture has transparency) to libwebp's encoder (through the `webp` crate, at the Quality number) and takes from what comes back only the picture's own chunks (`VP8 `, with `ALPH` when there is transparency). Owlbum writes the file around them itself (`metadata::webp_extended`): the extended header `VP8X` with the picture's size and a flag for each part that follows, then `ICCP` (the colour profile), the picture, `EXIF` and `XMP `, in the order the format asks for. That is the same metadata a lossless WebP gets, by the same rules. A WebP is at most 16,383 px on a side (`WEBP_MAX_SIDE`): a larger picture fails with "a WebP cannot be larger than 16,383 pixels on a side", so it has to be made smaller or saved in another format. With a size limit the quality goes down in steps of 10 to 70 and then the picture is made smaller, as for a JPEG. Lossless is one remembered value: under **Same as the photo**, where the box is not shown, a WebP photo that has to be drawn again is written by it too. An edit saved into a WebP file is always lossless.
- **Convert to sRGB (#313).** It does to the profile what a colour change does ([Colour profiles](#rendering)): the pixels are converted from the photo's profile to sRGB with `moxcms`, the sRGB profile is embedded, and the EXIF ColorSpace tag says sRGB in a copy that keeps an EXIF block. A photo with no profile is taken to be sRGB already: its pixels stay as they are and the profile is added. Ticked, every copy is drawn and encoded, also one with nothing else to change (so a JPEG saved as JPEG is compressed again). Unticked, the copy keeps the photo's own profile unless an edit changes its colours.
- **Private camera details (#313).** `Kept::without_private` takes out what names the camera's owner or one piece of equipment. The EXIF block is read into the compact form of [Metadata as built](#metadata-as-built), GPS IFD included, and written afresh, so the maker note goes and no byte of the old block stays behind unlinked. Three tags of the Exif IFD are left out of it: CameraOwnerName (0xA430), BodySerialNumber (0xA431) and LensSerialNumber (0xA435). IFD 0 keeps only the compact form's descriptive tags, so a serial number kept there (a DNG's CameraSerialNumber) goes as well. A block that cannot be read that way is left out whole. The file's XMP packet loses `aux:SerialNumber`, `aux:LensSerialNumber`, `aux:OwnerName` and `exifEX:BodySerialNumber`, `exifEX:LensSerialNumber`, `exifEX:CameraOwnerName` (the namespaces `http://ns.adobe.com/exif/1.0/aux/` and `http://cipa.jp/exif/1.0/`), and the rest of the packet stays; a packet whose text still holds `SerialNumber` or `OwnerName` afterwards (one that cannot be read, or that names them in another namespace) is left out whole, and the copy then carries the album's values alone. What stays: the camera's make and model, the lens's make and model, the date, the exposure values and the GPS position, and also Artist and Copyright in IFD 0 and `dc:creator` and `dc:rights` in the packet, so a name written there is still in the copy. Ticked, every copy is drawn and encoded, also one with nothing else to change. With Remove all there is nothing to take out. It reaches neither an exact copy nor a `.xmp` file beside a copy, which holds Owlbum's values alone. EXIF tags are not chosen one by one anywhere in the dialog.
- **The album's info (#312).** Read from the album when the job starts (`info::travel::info_of`), for the boxes ticked. In a changed copy the properties the photo has a value for replace the file's own, and every other property of the file's packet stays ([Data](02-data.md#info-that-travels-with-the-files)); a photo with no info leaves the packet as it is. A copy in a format whose own metadata is not kept (see [Metadata as built](#metadata-as-built)), or saved with Remove all, gets a packet with the album's values alone. An older album opened view-only has no title or fields of the owner's; the copy carries what the album has.
- **The place.** With Place ticked the packet says where the photo was taken: the place set in the album, else the camera's. With Keep all, a place set in the album is also written over the EXIF block's GPS position (latitude, longitude and their references; the GPS IFD's other tags stay, and one is added to a block that has none), so the two agree. That reaches only a copy whose file has an EXIF block; a copy without one carries the place in XMP alone. With Remove location only neither is written. Place covers the Place name, the coordinates, the owner's fields shown in the Place section, and a field shown in Notes that is written as City, State or province, Country or Location. Owner's decision (#313): there is no location privacy for single photos, no exact, approximate or hidden choice and no keyword that asks for one. A copy carries the position or it does not, by the choices above, and when it does the position is exactly the photo's.
- **A packet too large for a JPEG.** A JPEG segment holds a packet of at most 65,504 bytes, and Owlbum does not write extended XMP. When the file's packet with the album's values in it is larger, the copy carries the album's values alone, without the file's own packet, rather than no packet. (A copy patched in place takes that smaller packet up to 60,000 bytes; past that it is drawn and encoded.)
- **The check before saving** (#315, from #314; `copies::check`, `file_copies_check`). The dialog's last section, **Check before saving** ("Lists the photos you may want to fix before any copy is written. You can still save."), holds two choices, both for changed copies only and both kept in a preset: **Each photo needs one of these keywords**, a line of keywords separated by commas ("Separate them with commas, such as birds, plants, sky. Leave it empty for no check."; `need_keywords`, at most 50 of at most 60 characters, repeats dropped), and **Check for photos with no date or smaller than the size** (`check`, not ticked at first). When either asks for it, Save first asks `file_copies_check`, which writes nothing. With nothing found the copies are saved as always. Otherwise the dialog shows **Before you save** with a list for each kind that has photos, the first 20 file names of each and then "and N more": "None of your keywords: N photos" (the copy would carry none of the keywords, compared without case, counting the keywords the album's info gives the copy by the boxes ticked); "No date: N photos" (no date in the file and none typed); "Smaller than 2,560 px: N photos", each with its size as "name (1,616 × 1,080)" (only with Make them smaller on; the photo's own size, so a crop in its edit is not counted; it is saved at its size, never enlarged); and "Unfinished copies in the folder: N files" (`.part` files a save left behind, which hold their names; with the date and size check). The footer reads "Nothing has been saved yet." with **Back**, which shows the choices again as they were, and **Save anyway**, which saves every photo. Videos and animated pictures, which a changed copy leaves out, are not checked. The built-in Website gallery preset ticks the date and size check and leaves the keywords empty, because the categories are a site's own: the owner types theirs and keeps them with Save as preset….
- **The list of the copies.** With **Write a list of the copies when they are all saved** ticked (the Where section, under File names; not ticked at first; `CopyOptions::manifest`, #314), the job writes `export-manifest.json` (`copies::MANIFEST`) into the folder after the last copy has its name: `{ made_by: "Owlbum <version>", preset: <the preset's name or null>, count, skipped, failed, files: [{ name, bytes }] }`, the files in the order written, with the names they got. A program that reads the folder takes the file being there to mean the copies are complete. The file is Owlbum's own, so it is the one file Save replaces: a job with the box ticked deletes the list of an earlier job as it starts and writes its own at the end, which lists only that job's copies. A job that is cancelled writes none. A job in which some photos failed writes it, with their count. `.xmp` files are not listed. A list that cannot be written is reported with the photos that failed. The check box's line reads "A file named export-manifest.json, written last, so a program that reads the folder knows the copies are complete."
- **What only a copy carries** (`travel::copy_info_of`, #314). With Title, notes and your fields: a date the owner typed is also written as `photoshop:DateCreated` (`YYYY-MM-DDTHH:MM:SS`), because the EXIF value (#280) only reaches a file that has an EXIF block and a photo without one would say nowhere when it was taken. A date read from the file is not written again, and the day a photo was added to the album is never used as its date. With Place, when the photo has a position: `photoshop:City`, `photoshop:State` and `photoshop:Country` are filled from the bundled place data the details panel's Location row uses ([Browsing](04-browsing.md), "Place rows"), each only when no field of the owner's gave it and the file's own XMP packet does not already name it (`Info::soft`). The city is the nearest one of 15,000 people or more within 25 km, which can be a district of a large city. A sidecar of the album takes neither.
- **A .xmp file beside each copy.** When its box is ticked, each copy of a photo that has info gets `<the copy's file name>.xmp` beside it (`IMG_1234 (2).jpg.xmp` for a numbered copy), holding the same info as the boxes chose (without the place under Remove location only), as a packet of Owlbum's values alone. A file of that name that is already there is never replaced, and a sidecar that cannot be written does not fail the copy and is not reported. With Original files it is written for every kind of file, videos included.
- **Dates.** Every copy takes its original's modified time.
- **The album.** Nothing in the album changes. A copy saved inside the album's folder is found by the watch like any new file.
- **Missing files.** Photos whose files are gone are left out.

**The job.** `file_save_copies(photo_ids, options)` runs off the main thread, one photo after another, in the order of the targets. `file_copies_progress { done, total, current }` is sent as each photo starts and once at the end. While it runs a line under the top bar (the tagging bar's look) shows "Saving copies: 3 of 12" with a progress bar and **Cancel** (`file_copies_cancel`), which stops the job after the photo being copied; the menu item is disabled meanwhile ("Saving copies"). A second job is refused with "Copies are already being saved." One toast reports the end:

| Outcome | Toast |
|---|---|
| All saved | "Saved N copies" ("Saved 1 copy"), with **Show in folder** |
| Skipped | then ". Skipped K videos or animated pictures" |
| Some failed | then ". M failed: a, b, c…" (error; up to three names); one failure alone shows its message ("Couldn't save the copy: <reason>") |
| Cancelled | then ". Cancelled" |

**Show in folder** (`file_copies_reveal`) opens the file manager with the first copy of the last job selected.

### Export presets

Owner's request (#313): export a folder in the form the owner's website gallery asks for, in a way others can use for a site of their own. A **preset** is a named set of every choice in the [Save copies](#save-copies) dialog except the folder (`owlbum_core::files::presets::CopyPreset`: `{ name, options }`, where `options` has the `save_copies` setting's shape with `folder` and `preset` null). Picking one fills the dialog; Save then works as it always does. Owlbum ships one, **Website gallery**; the owner saves their own, and writes one to a file or reads one from a file to share it. Every choice a preset holds is an ordinary control of the dialog, usable without a preset. Owlbum writes files into a folder; it uploads and publishes nothing.

**The Preset row** is the first thing in the dialog, above the sections.

| Part | Rule |
|---|---|
| **Preset** (a list) | The built-in presets first (`file_copy_presets`), each shown as "Website gallery (built in)", then the owner's own in the order saved. While no preset is picked the list also holds, and shows, **Your own choices**. Picking a preset sets every choice and number of the dialog to the preset's, and the folder to the one last used with that preset on this computer when there is one (else the folder stays). |
| "Changed from {name}" | Changing a choice afterwards, other than the folder, sets the list back to Your own choices and shows this line under the row. Typing in a number field counts as a change. Setting the choice back does not pick the preset again. A remembered preset that is no longer in the list (it was deleted or renamed, and the dialog then closed without Save) opens as Your own choices, with its choices as they were. |
| **Save as preset…** | Opens a form under the row: **Preset name** (60 characters at most), **Save preset** and **Cancel**. The name is trimmed and its runs of spaces made one. It is refused in the form with "Give the preset a name." when empty, or "A preset already has that name." when any preset has it, built in or the owner's, ignoring case. The dialog's choices as they stand are saved, the new preset is picked and a toast says "Saved the preset {name}". Nothing saves over a preset: Save as preset… under a new name is how a built-in preset becomes one of the owner's, and a preset of the owner's is changed by saving a new one and deleting the old. The button is disabled at 100 presets of the owner's ("There is room for 100 presets of your own.") and while a number is out of its range ("A number above is out of range."). |
| **More for presets** (the `more` icon button, a menu) | **Rename…**: the same form with the name filled in and **Rename**; the preset keeps its choices and the folder it was used with. **Delete** (a danger item): removes the picked preset at once, with no question, and the folder remembered for it; the dialog keeps its choices, as Your own choices. Both are for a picked preset of the owner's and are disabled with "Only a preset of your own" otherwise. Then a separator, **Write to a file…** (disabled with "Choose a preset first" while none is picked; a built-in preset can be written) and **Read from a file…** (disabled at 100 presets). Both are described under the preset file below. |

**Website gallery**, the built-in preset (`presets::built_in`). It cannot be changed, renamed or deleted.

| Choice | Value |
|---|---|
| What to save | Changed copies, with Apply my edits |
| Size | Make them smaller: 2,560 px on the longest side (never enlarged). Keep each file under 3 MB. |
| Format and quality | WebP, Lossless unticked, Quality 85, Convert to sRGB |
| File names | From the title. Write a list of the copies when they are all saved. |
| Check before saving | Check for photos with no date or smaller than the size. No keywords asked for. |
| Metadata from the file | Keep all, with Remove private camera details. So the date, the camera and lens, the focal length, aperture, shutter time and ISO, and the GPS position stay. |
| Info from the album | Title, notes and your fields; Place; Description text. Not People, not Star and not Keywords and species. No `.xmp` files. |

Owner's decisions (#313): the preset leaves out people's names and the star, and it writes the describe text, which is in `Iptc4xmpCore:AltTextAccessibility` and public in a published file. It leaves out the taggers' keywords and species (#314, which reverses #313's first answer: in the first 357-photo export most of them were wrong), so `dc:subject` holds only the owner's own keyword fields, such as categories. Categories and place names need no feature of their own: they are fields of the owner's ([Data](02-data.md#photo-info-fields)) written as Keywords, and as City, State or province and Country (#312). A turn the camera recorded is drawn into the pixels, as in every changed copy.

Checked by hand with ExifTool 13.56 (#313): a Website gallery export of a 4000 × 3000 JPEG turned by EXIF orientation 6 reads as an Extended WebP, lossy (VP8), 1920 × 2560, 2.9 MB, with the sRGB profile embedded and Orientation normal; with Make, Model, LensModel, DateTimeOriginal, ExposureTime, FNumber, ISO, FocalLength and GPS; with the XMP title, description, subject and place; `-validate` finds nothing wrong; and the file holds no bytes of the fixture's serial number or owner name.

**Keeping presets.** The owner's own are the setting `save_copies.presets` ([Data](02-data.md)), a list in the order saved, which the page writes whole through `app_settings_set`. Rust checks the list when it is written (`presets::valid_list`): at most 100 presets (`OWN_MAX`); each name 1 to 60 characters (`NAME_MAX`) once trimmed; no name twice, ignoring case; no name that is a built-in preset's; and each preset's numbers within the ranges of `save_copies`. A list that breaks a rule is refused with `setting_out_of_range`. Reading (`presets::clean_list`) drops a stored preset that cannot be used, or whose name was already seen, and keeps the rest, as the edit presets do.

**The folder** is not part of a preset. The setting `save_copies.folders` maps a preset's name to the folder last used with it on this computer: Save writes the entry when a preset is still picked and a folder is chosen. Renaming a preset moves its entry to the new name, and deleting a preset removes its entry. Rust takes a map of at most 1,000 entries whose values are all text (`presets::valid_folders`).

**The preset file.** Write to a file… calls `file_copy_preset_write(preset)`: a native Save dialog titled "Write the preset to a file", which offers the name `<slug>.owlbum-preset.json` (the preset's name through `copies::slug`, so "My site" gives `my-site.owlbum-preset.json`) and shows "Owlbum export preset" files (`*.json`). A toast then says "Wrote the preset to {path}". The file is JSON in UTF-8:

```json
{
  "name": "My site",
  "options": {
    "album": {
      "description": true,
      "keywords": true,
      "people": false,
      "place": true,
      "star": false,
      "typed": true
    },
    "edits": true,
    "folder": null,
    "format": "webp",
    "limit": true,
    "long_edge": 2560,
    "lossless": false,
    "max_mb": 3,
    "metadata": "keep",
    "mode": "changed",
    "names": "title",
    "preset": null,
    "private": true,
    "quality": 85,
    "resize": true,
    "sidecar": false,
    "srgb": true
  },
  "owlbum_export_preset": 1
}
```

`owlbum_export_preset` is the file's version, 1 (`presets::FILE_VERSION`). `options` has the shape of the `save_copies` setting; `folder` and `preset` are always null, so the file says nothing about the computer it came from. The order of the keys means nothing (they are written in alphabetical order).

Read from a file… calls `file_copy_preset_read()`: a native Open dialog titled "Read a preset from a file" with the same kind of file. Rust reads the file (`presets::from_file`) and answers the preset; the page then adds it to `save_copies.presets`, picks it and says "Added the preset {name}".

- A field this version does not know is ignored, at the top and inside `options`. A field of `options` that is missing takes its default.
- The name is trimmed as a typed one is, and every number must be in its range. A folder in the file is never used.
- A name that is already taken, ignoring case, gets " (2)", " (3)" and so on, shortened where needed to stay within 60 characters.
- A file over 64 KiB is not read: a preset is a few hundred bytes. A byte order mark at the start is allowed.

A file that cannot be used is refused with `setting_out_of_range` and one of three sentences, shown as an error toast:

| Sentence | When |
|---|---|
| "That file is not an Owlbum export preset." | The file is not JSON, has no whole number `owlbum_export_preset`, is over 64 KiB, or cannot be read as UTF-8 text. |
| "That preset was made by a newer Owlbum. Update Owlbum to use it." | The version is above 1. |
| "That preset has a choice this Owlbum cannot use." | There is no usable name or no `options`, a number is out of its range, or a choice has a value this version does not know (a format, for example). |

### 16-bit TIFF

Owner's feedback on 0.2.7 (#309): a copy as 16-bit TIFF, above all from RAW. Only Save as… writes it; no edit is saved into a TIFF in place.

- **Bits.** Always 16 bits a channel, RGB, or RGBA for a source with transparency. 8-bit sources are widened (0 to 0, 255 to 65,535), which adds no detail; the dialog says so. A TIFF photo is written again too, so an 8-bit one becomes 16-bit.
- **RAW.** Decoded through the handler's `source_deep`, which always develops the sensor data: the camera's embedded picture, which the other formats use when it is nearly full size, has only 8 bits. Colours can therefore differ from the preview; the dialog says so.
- **Pixels.** Deflate (compression 8) with horizontal differences (predictor 2), in strips of 64 rows. Files over 4 GB fail with "the picture is too large for a TIFF".
- **Colour.** The profile a copy would keep, else an embedded sRGB one.
- **Metadata.** The EXIF block starts the file, so its offsets stay right (the maker note's too); the picture's directory takes the block's IFD 0 entries and its own tags. XMP goes in tag 700.

### Revert to original

`edit_revert(photo_ids)` sets `photos.edit` to NULL for the photos given, in one transaction and as one undo step labelled "revert to original". Its tooltip is "Remove the edit and show the photo as it is in the file". It cannot bring back a file that Save replaced; that original is in the Recycle Bin or Trash.

### Closing and quitting

Closing loses nothing, because every edit is already in the album. So there is no "unsaved edits" question when opening another album or closing this one.

| Situation | What happens |
|---|---|
| Edit mode is open | It ends as Done first. |
| A save is running | The close waits for the current photo's sequence to finish, at most 120 seconds. Save all stops after that photo. The window shows "Finishing saving…" meanwhile (as built, #160: in the place of the Save all button, from `app_closing` until the save ends). |
| `album` mode | The window closes. |
| `file` mode with photos waiting | One native question, below. It is asked for closing the window, More > Quit, and before installing an update. |

The question is a native warning box:

| Part | Text |
|---|---|
| Message, one photo | "1 photo has an edit that is not saved into its file." |
| Message, several | "<n> photos have edits that are not saved into their files." |
| Detail | "The edits are kept in the album and will be here next time. Until they are saved, other programs see these photos without them." |
| Buttons | "Close anyway" and "Go back". The default button and Esc are "Go back". |

The question is asked only when `edit_target` is `file`. The shell asks Rust for the count itself (`waiting` from `edit_status`). An update install that already asked does not ask a second time.

**The close handshake.** The draft of an open edit mode lives in the page, so the shell must give the page a chance to store it. When a close or quit is asked for, the shell holds it and emits `app_closing`. The page ends edit mode as Done (waiting for `edit_set`) and then calls `app_close_ready`. If the page has not answered within 3 seconds and no save is running, the shell carries on, so a page that hangs cannot stop the program closing. The handshake itself belongs to [Desktop, release and tests](08-desktop-and-release.md); this part needs only that it exists.

## Rendering

`render_edit(source, edit, target_format, out_path)` in `owlbum-core` makes an edited file. It runs on the blocking pool. The page never calls it directly.

| Step | What it does |
|---|---|
| 1. Decode | Decode the photo at full size through the format registry (RAW through the RAW decoder). Keep 16-bit samples when the source has them. |
| 2. Upright | Apply the EXIF orientation. |
| 3. Plan | `edit_plan(upright.w, upright.h, edit)`. |
| 4. Flip and rotate | Mirror left to right when `plan.flip`, then turn by the quarter turn. Both are exact pixel moves. |
| 5. Straighten | When `straighten` is not 0: each pixel of the frame is sampled from the turned picture, rotated about its centre, with bicubic (Catmull-Rom) sampling. The frame lies wholly inside the picture, so no empty corner is ever sampled. When `straighten` is 0 this step copies pixels unchanged. |
| 6. Crop | Cut `plan.crop` out of the frame. Steps 5 and 6 are done together: only the cropped pixels are computed. |
| 7. Colour | When `plan.colour` is not null: convert the pixels to sRGB, then apply `out = clamp(m · in + offset, 0, 1)` to the sRGB-encoded values. Alpha is untouched. A greyscale picture becomes three channels first. |
| 8. Encode | Encode in the target format with the settings in [Output](#output), with the metadata rules there. |
| 9. Write | Write to `<out_path>.<uuid>.tmp`, flush to disk, and rename onto `out_path`. The temp file is removed on any failure. Returns the written width and height. |

**As built (#43, #47, #150).** `render_edit` decodes through the handler's `source` call, which keeps the file's own bit depth and its ICC profile, and renders in 8 or 16 bits. A 16-bit source saved as PNG stays 16-bit; JPEG and WebP are 8-bit, so a 16-bit source is rounded to 8 bits for them. Grey pictures become RGB. It writes JPEG (quality 95, 4:4:4, transparency on white), PNG or lossless WebP through a temporary file, with the profile by the table below and the metadata by [Output](#output).

#### Metadata as built

`owlbum_core::edit::metadata` is a small pure-Rust EXIF rewriter (no `little_exif`: it could not drop the embedded thumbnail). It reads the original's EXIF and XMP and rewrites the EXIF block in one of two ways:

| Source | EXIF written |
|---|---|
| JPEG (APP1), PNG (`eXIf`), WebP (`EXIF`) | **In place.** The original block's bytes stay where they are, so values stored at an offset, the maker note above all, still read correctly. A new IFD 0 (Orientation 1; ImageWidth and ImageLength set when present) and a new Exif IFD (PixelXDimension and PixelYDimension set, ColorSpace 1 after a colour change) are appended, the header points at the new IFD 0, IFD 1 is unlinked and the thumbnail's bytes are cut off or cleared. |
| TIFF, DNG and the TIFF-based RAW formats | **Compact.** The file is the EXIF structure, so only IFD 0's descriptive tags (description, make, model, resolution, software, date, artist, copyright), the Exif IFD without the maker note (its offsets cannot be moved) and the GPS IFD are copied into a fresh block, with the same three changes. A TIFF's XMP (tag 700) is kept. |
| An in-place block over a JPEG segment's 65,527 bytes | Compact, as above, so the maker note is dropped. |
| RAW formats that are not TIFF-based (CR3, RAF and similar), GIF, BMP, JPEG XL | No EXIF and no XMP. |

**Typed EXIF values (#280).** The values typed in the details panel's EXIF section ([Browsing](04-browsing.md#editing-an-exif-value)) are written over the original's in both ways: a value that fits in 4 bytes goes in its entry, a longer one is appended to the block and the entry points at it, and a tag the block lacks is added in its place in the sorted IFD. Text is ASCII ending in NUL (UTF-8 as it is when it is not ASCII); UserComment is UNDEFINED with the `ASCII` character code, or `UNICODE` and UTF-16 in the block's byte order; numbers are one SHORT, RATIONAL or SRATIONAL. A typed date taken (`date_override`) is written as DateTimeOriginal, `YYYY:MM:DD HH:MM:SS`; DateTime and DateTimeDigitized are left as they are. The values are read from the album when the save or copy starts (`exif_edit::file_overrides`). They are written when an edit is saved into the file and into Save as copies whose Metadata is Keep all or Remove location only (no GPS tag can be typed, so removing the location never drops a typed value); Remove all writes none. A file with no EXIF block gets none of them. The album keeps its typed values after a save; the file then agrees with them, so the panel no longer marks them changed.

XMP is written as it was read: a JPEG APP1 XMP segment (a packet over one segment, extended XMP, is left out), a PNG uncompressed `iTXt` chunk `XML:com.adobe.xmp`, a WebP `XMP ` chunk. Only an uncompressed PNG XMP packet is read. An edit saved into its file keeps the packet unchanged. A Save as copy has the album's info merged into it, or gets a new packet when the file had none (#312, [Save copies](#save-copies)).

**Colour profiles.**

| Case | Rule |
|---|---|
| No colour change | Pixels are not converted. The source's ICC profile is embedded in the output unchanged, so a wide-gamut photo stays wide-gamut after a crop or a turn. |
| Colour change | Pixels are converted from the source profile to sRGB before step 7 with `moxcms`, the library the media handlers use (its 16-bit transform for a 16-bit source), the output is tagged sRGB, and the EXIF ColorSpace tag is set to sRGB. This matches the preview, which draws sRGB thumbnails through an sRGB filter. |
| No profile | The source is treated as sRGB. |
| Convert to sRGB, in Save as… (#313) | As a colour change, whatever the edit: the pixels are converted and the output is tagged sRGB. A source with no profile gets the sRGB profile and its pixels stay ([Save copies](#save-copies)). |

**Size limit.** A render needs the whole decoded picture in memory. The limit is the one the media handlers already apply, 300,000,000 pixels (see [Media and scanning](03-media-and-scanning.md#media-handlers)): a larger file is never in a result, so it can never be chosen for editing. If a decode still reports a larger picture, the render answers `edit_render_failed` with "This photo is too large to edit."

## Save frame as photo

The frame strip's button over a playing video (04, "Video frames"; #226). `file_save_frame(photo_id, at_ms)` writes the frame of the video showing at `at_ms`, at the video's displayed size and upright, as a new JPEG (quality 92) in the video's folder. Writing a new file is an explicit user action, like Save as… (principle 2).

- **Name.** `<video name>_HH-MM-SS.jpg`, from the time rounded down to whole seconds; when that name is taken, ` (2)`, ` (3)` and so on before `.jpg`. The file is created only if no file has the name, so nothing is ever replaced.
- **Date.** The new file takes the video's modified time, so it sorts beside the video. No EXIF is written.
- **The album.** The command does not add a row: the watch (or the next scan) finds the new file like any other.
- **Errors.** `view_only` in a view-only album; `not_supported` for a photo that is not a video, or a frame the system cannot decode ("Couldn't save the frame: …"); `internal` when the file cannot be written.
- **Linux.** Frames need GStreamer, which waits for Linux work (#156); until then the command answers `not_supported`.

## The photo menu

A right-click on a tile, on the preview, in the viewer or on a photo's marker on the map opens the menu at the pointer. If the photo is not in the selection, it becomes the selection first; otherwise the selection is kept, so the multi-photo items act on all of it. The webview's own context menu is suppressed. The menu has the role `menu` and the label "Photo".

**Targets.** Items marked "all" act on the selected photos that are shown, in the order of the result, when the clicked photo is one of them. Items marked "one" act on the clicked photo only.

```text
+----------------------------------------+
| [crop]     Edit                      E |
| [rotate-l] Rotate left               [ |
| [rotate-r] Rotate right              ] |
| [flip]     Flip horizontally           |
| [sliders]  Apply preset              > |   a submenu (#255)
|----------------------------------------|
| [check]    Save                        |   file mode, and the photo has an edit
| [download] Save as…                    |   always: saves copies (#238)
| [check]    Save all (3)                |   file mode, and any photo has an edit
| [undo]     Revert to original          |   a target has an edit
|----------------------------------------|
| [image]    Copy                 Ctrl+C |   "Copy 12 photos" with several
| [copy]     Copy path                   |   "Copy 12 paths" with several
| [folder]   Show in folder              |
|----------------------------------------|
| [filter]   Filter                    > |   a submenu (#251)
|----------------------------------------|
| [star]     Star | Unstar             F |
| [eye-off]  Hide | Unhide             H |
|----------------------------------------|
| [trash]    Move to Recycle Bin     Del |   "Move to Trash" on Linux; danger style
+----------------------------------------+
```

The key hints come from the one shortcut table (see [Desktop, release and tests](08-desktop-and-release.md#every-key)). Star shows F; S does the same thing everywhere. The four save items are hidden while edit mode is open. The menu stays 8 px inside the window.

| Item | Acts on | Disabled when (tooltip) |
|---|---|---|
| **Edit** | one | The photo cannot be edited (the reason from [Formats](#formats)); it is being saved ("This photo is being saved"); view-only. |
| **Rotate left**, **Rotate right**, **Flip horizontally** | all | No target can be edited (the reason from Formats); view-only. |
| **Apply preset** | all: opens a submenu of the [presets](#presets); a choice gives every target that can be edited its colour and tone, keeping its geometry, in one transaction and one undo step labelled "apply preset". Videos and animated pictures are skipped with the same toast as Rotate. A target whose edit would not change is left alone. | As Rotate; also while the built-in list is loading ("Loading the presets…"). |
| **Save** | all targets that have an edit; the label is "Save (N)" when that is more than one | Every such target is copy-only ("<Label> photos can only be saved as a copy"); a save is running ("Saving…"); view-only. Tooltip when enabled: "Save the edit into the photo file (the original goes to the <bin>)". |
| **Save as…** | all: opens the [Save copies](#save-copies) dialog for them (#238) | Copies are being saved ("Saving copies"). |
| **Save all (N)** | every photo in the album with an edit | A save is running; view-only. Tooltip when enabled: "Save every edit into its photo file". |
| **Revert to original** | all targets that have an edit | A save is running; view-only. |
| **Copy** | one: the picture. Several: the files. | Copying files is not supported on this platform and several are selected: the item stays enabled and copies paths (see [Copy several](#copy-several-photos)). |
| **Copy path** | all | Never. |
| **Show in folder** | one | Never. |
| **Filter** | one: opens a submenu of filters made from the photo (#251) | Its details are still being read ("Reading the photo's details…"). |
| **Star / Unstar**, **Hide / Unhide** | all (rules in [Organising](05-organising.md)) | View-only. |
| **Move to Recycle Bin / Trash** | all | View-only. |

Every view-only tooltip is the first sentence of the view-only banner in force (see [Browsing](04-browsing.md#album-banners)).

**The Filter submenu** (owner's feedback on 0.2.1, #251: "a menu of ways that this photo could be filtered from the list"). Its rows come from the clicked photo's `photo_detail`, and each sets a filter that the filter panel or a query word could set ([Organising](05-organising.md#the-list-of-filters)). Choosing one **adds** it to the filter in use, so the photo stays in the result and the rest of the filter is kept; it can be taken off with its chip like any other. A row that would change nothing is disabled ("Already filtered this way"). A row the photo has nothing for is left out.

| Row | Sets |
|---|---|
| Same day: 14 June 2024 | `from` and `to` to the photo's day |
| Same month: June 2024 | `from` and `to` to the month, narrowed to a range already set, never widened |
| Same folder: Trips/Lake (or "top folder") | `folder` |
| Has a location | `has_location`, when the photo has a place |
| Only stills / animated / RAW / videos | `kinds` to the photo's kind |
| Only JPEG files | `formats` to the photo's format, named by the registry's label |
| Only portrait / landscape | `shape`, unless the photo is square or its size is not known |
| Only starred / Only not starred | `star`, as the photo is |
| Person ▸, then one submenu per tagger, named with the tagger's name ▸ | Nested submenus: one row per person on the photo; under each tagger that has a section for the photo, its labels then its objects (at most 12 a tagger; issue 285). A row adds that person, or that keyword or object tag across every tagger, as a chip in the tagger's section does |

Camera and lens are not filters, so they are not offered. A submenu row shows a chevron; it opens beside its row on hover (without taking focus), on a click, or with Right, Enter or Space (taking focus); Left or Esc goes back to its row, and a choice closes every menu ([Visual design](09-visual-design.md#menus)).

**Closing the menu.** Any of these closes it: choosing an item (the menu closes first, then the action runs); a pointer-down outside it; Esc; a review key (the key then acts as usual); a scroll more than 200 ms after it opened; the window losing focus or being resized. A new right-click opens a new menu.

## File actions

### Move to the Recycle Bin or Trash

The Delete key and the menu item call `file_trash_ask(photo_ids)`, show its question, and on yes call `file_trash(ticket)`. It is the only way Owlbum removes a photo, and it never erases.

| Rule | Detail |
|---|---|
| Delete key | In the grid, the timeline, the map and the preview. Not while typing, in a dialog, in a menu, in the viewer or in edit mode. No modifiers; auto-repeat ignored. |
| The viewer | The Delete key is left out of the viewer on purpose, so a stray press while looking through photos full-screen removes nothing. The menu item is still offered there, because choosing it is deliberate. |
| Targets | The selected photos that are shown, else the current photo. Photos hidden by a filter or folded inside a stack are not included. |
| Check | Rust keeps the ids whose files exist. If none is left, nothing happens. |
| Confirm | Rust writes the question and hands out a ticket for exactly the photos it names; the page shows it in an alert dialog. `file_trash` takes only the latest unused ticket, so nothing moves unless that question was answered yes. A stale ticket answers `cancelled` and changes nothing. |
| Moving | Files are moved one at a time. A file that cannot be moved stays where it is and is reported. It is never retried another way. |
| A drive with no bin | Some network and removable drives have no Recycle Bin or Trash. The move must fail there; it must never become a permanent delete. On Windows Rust sends a file to the bin only when it is on a local fixed drive; any other file (a network share, a mapped network drive, a removable drive) fails with "This drive has no Recycle Bin." without calling the system. On Linux the `trash` library refuses a mount with no trash folder. |
| The row | Each moved photo's row is marked `missing = 1` in one transaction. It keeps its typed info, its edit and its tags, and it leaves every result. If the file is restored from the bin, the next scan finds it and the row is used again. **Tidy** removes missing rows for good (see [Organising](05-organising.md)). |
| The `.xmp` file | A moved photo's sidecar (`<file name>.xmp`, #312), when there is one, is moved to the bin after it, whether or not the album keeps sidecars, so restoring both brings the info back with the photo. One the bin refuses stays where it is and is not reported; the photo has already gone. |
| Undo | Not undoable in Owlbum. The bin is the undo. |
| Selection afterwards | Settled like any other change to the result: the page re-runs its query with `keep`, and the tile now in the current photo's place is selected, or the last tile when that place is past the end, or nothing when the result is empty (see [Browsing](04-browsing.md#when-the-result-changes)). Photos that failed to move are still in the result and stay selected. |
| Events | `album_changed` with reason `trashed`. |

The confirm:

| Part | Windows | Linux |
|---|---|---|
| Message, one photo | `Move "<file name>" to the Recycle Bin?` | `Move "<file name>" to the Trash?` |
| Message, several | `Move <n> photos to the Recycle Bin?` | `Move <n> photos to the Trash?` |
| Detail, one photo | "You can restore it from the Recycle Bin." | "You can restore it from the Trash." |
| Detail, several | "You can restore them from the Recycle Bin." | "You can restore them from the Trash." |
| Buttons | "Move to Recycle Bin", "Cancel" | "Move to Trash", "Cancel" |
| Default button and Esc | Cancel | Cancel |

The question is the page's alert dialog (title: the message; body: the detail, then a checkbox **Don't ask me again**), with focus starting on Cancel, so Enter and Esc both keep the photos. Choosing "Move to …" with the box ticked sets `trash.ask` to false (owner's feedback on 0.2.0, #236); from then on the page takes Rust's ticket without showing the question and moves the photos at once. Cancel leaves the setting alone. Settings > Editing > "Ask before moving photos to the <bin>" turns the question back on. "Move to …" is a Default button in the danger style. It was a native message box until #188: `tauri-plugin-dialog` cannot choose a message box's default button, and a native task dialog with a Cancel default needs common controls version 6 loaded at run time, which the shell's test programs lack.

Results:

| Outcome | What the user sees |
|---|---|
| Cancelled | Nothing changes. |
| All moved | The tiles go; no toast. |
| Some or all failed | Error toast "Couldn't move <name> to the <bin>: <first reason>" for one failure, or "Couldn't move N photos to the <bin>: <first reason>" for several. The ones that moved are still removed. |
| The command itself failed | "Couldn't delete: <reason>" |

### Show in folder

`file_reveal(photo_id)` opens the system file manager with the photo's file selected. It acts on the clicked photo only. If the file is gone: "That photo's file is not there any more." Any other failure: "Couldn't show the photo: <reason>".

### Copy path

`file_copy_paths(photo_ids)` puts the absolute paths of the target photos on the clipboard as text, one per line, in the order of the result. Rust writes the clipboard; the paths do not pass through the page.

| Rule | Detail |
|---|---|
| Limit | The first 500 photos. |
| Toast | "Copied" for one; "Copied N paths" for several; "Copied the first 500 paths" when more were selected. |
| Failure | "Couldn't copy the path: <reason>" |

### Copy image (one photo)

Ctrl+C with one photo selected, or **Copy** in the menu, calls `file_copy_image(photo_id)`. It puts the **picture** on the clipboard, so it pastes into a chat, a document or an image editor.

| Rule | Detail |
|---|---|
| What is copied | The photo as Owlbum shows it: upright, **with its stored edit applied**, drawn by the edit renderer from the full-size working picture (`render_pixels`), then scaled to the size limit. |
| Size limit | At most 50 megapixels. A larger picture is scaled down to fit, keeping its shape. |
| Video | The file is copied instead, as in "Copy several". |
| Windows | Owlbum writes the clipboard itself (issue 322), not through arboard: the picture is made as a PNG (fast compression) and a `CF_DIBV5` bitmap before the clipboard is opened, the main window is its owner (a clipboard opened with no owner may refuse the write, os error 1418), opening waits up to a second while another program such as clipboard history reads the last picture, and a failed write is tried again, three times in all. PNG is put first, as most programs take the first format they know. Linux keeps arboard. |
| Toast | "Copied"; "Copied, made smaller to fit the clipboard" when it was scaled. |
| Failures | "That photo is not in the album any more."; "Couldn't read that photo."; "Couldn't copy the photo: <reason>" |
| Where the key works | The grid, the timeline, the map, the preview and the viewer. In a text field Ctrl+C stays the field's own. |

### Copy several photos

Ctrl+C with several photos selected calls `file_copy_files(photo_ids)`. It puts the **files** on the clipboard, so they paste into a file manager or into a chat program that takes files.

| Rule | Detail |
|---|---|
| What is copied | The original files, as they are on disk. A stored edit is not in them. |
| Limit | The first 500 photos whose files exist, in the order of the result, each once. |
| Windows | A file drop list, which Explorer and chat programs paste as files. |
| Linux | The `x-special/gnome-copied-files` (`copy`, then one URI per line) and `text/uri-list` (one URI per line, CRLF) clipboard formats, which GNOME Files, Nemo, Caja and Dolphin paste as files. Every byte of a path but the RFC 3986 unreserved characters and `/` is percent-encoded (`owlbum_core::files::file_uri`). As built (#147): the shell offers both formats on the CLIPBOARD selection through the window's own GTK (`gtk::Clipboard::set_with_data`, on the main thread), which works the same on X11 and Wayland. GTK serves the list while Owlbum runs, so it survives the window losing focus; after Owlbum quits it stays only where a clipboard manager took a copy. Checked in WSLg (Weston) on both backends with `xclip` and `wl-paste`, and in the running app on X11; pasting into a real GNOME Files, Dolphin and a chat program is left to the owner's Linux desktop. |
| Fallback | A platform that cannot put files on the clipboard copies the paths as text instead, and the reply says so (`as: "paths"`). The toast then never claims files were copied. No platform uses it since #147. |
| Toast, files | "Copied N photos"; "Copied the first 500 photos" when more were selected. |
| Toast, paths (the fallback) | "Copied N paths. Copying files is not supported on this system." |
| Edits left out | When any copied photo has a stored edit, the toast adds " (without their edits)". |
| Failures | "Those photos are not in the album any more."; "Couldn't copy the photos: <reason>" |

## Dragging photos out

Tiles, and the preview while it is not zoomed in, can be dragged into other programs: a file manager, a mail message, a layout program.

| Rule | Detail |
|---|---|
| What is dragged | The **original files**, never copies. The receiving program copies them: Owlbum offers copy only, never move (the `drag` library offers one effect, and link is left out). A stored edit is not in the files. |
| Which photos | If the dragged photo is selected, the selected photos that are shown, in the order of the result. Otherwise only the dragged photo. |
| Limit | The first 500 whose files exist. |
| Icon | The first photo's small thumbnail scaled to 128 px on its longest side, never enlarged, drawn without its edit. A plain 48 px square in token `--drag-placeholder` when there is no thumbnail. |
| View-only albums | Dragging works. |
| Edit mode | Nothing can be dragged while edit mode is open. |

**Starting the drag.** The operating system starts a drag from where the pointer is at that moment, with the button still down. A drag that first waits for work can miss a quick flick. So the work is done early:

1. On pointer-down (primary button) on a tile or the preview, the page calls `file_prepare_drag(photo_ids)`. Rust resolves the ids, checks the files exist, loads the icon, and keeps the result for that exact list of ids, in that order, for 10 seconds.
2. When the pointer has moved 5 px with the button down, the page calls `file_start_drag(photo_ids)`. The page does not use the webview's own drag, so an image is never dragged as a web picture.
3. Rust uses the prepared result when it is for the same list and at most 10 seconds old. Otherwise it prepares now (it does not wait for a preparation still in flight).
4. Just before the drag starts, the files are checked for existence once more. If none is left, nothing happens.

Rust starts the drag from the shell crate. `tauri-plugin-drag` offers the page a command that takes file paths, which the id rule forbids, so the plugin is not used. As built, the shell calls the `drag` crate (the library under the plugin) on the main thread with the paths and the icon, offering copy only.

| Failure | Message |
|---|---|
| The files are gone | "Couldn't drag the photos: the files are not there any more." |
| The system refused the drag | "Couldn't drag the photos: <reason>" |

After a drag or a file copy that included photos with a stored edit, an info toast says, once per session: "Photos are dragged as they are on disk, without edits kept in the album. Use Save as… for an edited copy."

**Linux.** A prototype checks drag-out on Linux before the feature is built: X11 and Wayland, into GNOME Files, Dolphin, a browser upload field and one chat program, with 1, 20 and 500 files. If it cannot be made reliable, drag-out ships on Windows only. On Linux no drag starts, the shortcut overlay lists dragging as "Windows only for now", and an issue stays open. The page learns this from `app_capabilities() → { drag_out, copy_files }`, which the shell answers, not from the user agent.

As built (#147): drag-out ships on Windows only for now. `Capabilities::current` answers `drag_out: false` on Linux, the page starts no drag, and the shortcut overlay adds the note "Dragging photos out to other programs: Windows only for now." The shell's Linux path is written (`drag`'s GTK path on `window.gtk_window()`, given percent-encoded paths because that path writes `file://` and the path unescaped) but not reached: in WSLg a drag from the running app into a GTK drop target did not land, and WSLg cannot stand in for GNOME or KDE here. Turning it on is one line once it is shown to work on a real desktop (#240).

## View-only

| Works in a view-only album | Disabled |
|---|---|
| Seeing stored edits everywhere; before/after | Edit mode |
| Save as… | Rotate, flip |
| Copy image, copy files, copy path | Save, Save all, Revert to original |
| Show in folder | Move to the Recycle Bin or Trash |
| Dragging photos out | |

Moving to the bin is disabled because a view-only album is either a folder that cannot be written or an album another computer is using.

## Commands and events

Every command takes photo ids. An unknown id answers `photo_not_found`. A command that changes the album answers `view_only` in a view-only album.

| Command | Arguments | Reply | Notes |
|---|---|---|---|
| `edit_plan` | `photo_id, edit, whole` | `EditPlan` | Pure. `edit_invalid` for a bad edit. |
| `edit_transform` | `edit, op` | `PhotoEdit` | `op` is `rotate_left`, `rotate_right` or `flip`. Pure; used by edit mode's buttons. |
| `edit_auto` | `photo_id` | `AutoLight` | Reads the medium thumbnail. |
| `edit_set` | `photo_id, edit or null` | `{ changed, plan, revision }` | Done. Identity stores NULL. Records an undo step. `plan` is the plan of the stored edit now (null for none); the grid's re-run on `album_changed` brings the new `Row`. |
| `edit_turn` | `photo_ids, op` | `{ changed, skipped, revision }` | One transaction, one undo step. |
| `edit_presets` | | `[{ id, colour, tone }]` | The built-in presets, in order. |
| `edit_preset_plans` | `photo_id, looks` | `[EditPlan]` | Pure. The whole-frame plan of the photo with each `{ colour, tone }`, no geometry: edit mode's swatches. `edit_invalid` for a bad look. |
| `edit_apply_preset` | `photo_ids, look` | `{ changed, skipped, revision }` | One transaction, one undo step labelled "apply preset". Keeps each photo's geometry. `edit_invalid` when `look` has no `colour` object. |
| `edit_revert` | `photo_ids` | `{ changed, revision }` | One transaction, one undo step. |
| `edit_status` | | `{ edited, copy_only, waiting, saving }` | |
| `edit_save_to_file` | `photo_ids` | `{ saved: [id], failed: [{ id, name, message }], skipped, warnings, revision }` | The sequence above, one photo after another. `warnings` holds "A later change to <name> was not saved". |
| `edit_save_all` | | the same | `file` mode only (`not_supported` in `album` mode). |
| `file_trash_ask` | `photo_ids` | `{ ticket, count, message, detail, button }` or null when no file is left | Rust writes the question; the page shows it. |
| `file_trash` | `ticket` | `{ trashed: [id], failed: [{ id, name, message }], cancelled, revision }` | Only the latest unused ticket moves anything. |
| `file_reveal` | `photo_id` | nothing | |
| `file_save_copies` | `photo_ids`, `options` | `{ saved, skipped, failed: [{ id, name, message }], cancelled }` | See [Save copies](#save-copies). `options` is the `save_copies` setting's shape. Errors: `not_a_folder`, `setting_out_of_range`, `internal` while a job runs. |
| `file_copies_cancel` | | nothing | Stops the running Save copies job after its current photo. |
| `file_copies_pick_folder` | `start` | the chosen folder, or null | The native folder picker of the Save as… dialog. |
| `file_copies_reveal` | | nothing | Show in folder for the first copy of the last job. `file_missing` when there is none. |
| `file_copies_check` | `{ photo_ids, options }` | `{ no_keyword: [name], no_date: [name], small: [{ name, width, height }], parts: [name] }` | What to fix before the copies are saved ([Save copies](#save-copies), "The check before saving", #315). Empty lists when `options` asks for no check. Writes nothing. Errors: `photo_not_found`, `setting_out_of_range`. |
| `file_copy_presets` | | `[{ name, options }]` | The export presets Owlbum ships, in the order the dialog lists them ([Export presets](#export-presets), #313). The owner's own are the setting `save_copies.presets`. |
| `file_copy_preset_write` | `preset` | the file's path, or null when the dialog was cancelled | Writes `preset` to a file chosen in a native Save dialog. The folder is never part of the file. Errors: `setting_out_of_range` for a preset that cannot be used, `internal` when the file cannot be written. |
| `file_copy_preset_read` | | `{ name, options }`, or null when the dialog was cancelled | Reads a preset from a file chosen in a native Open dialog. It changes no setting: the page adds the preset to `save_copies.presets`. Errors: `setting_out_of_range` with one of the three sentences of [Export presets](#export-presets). |
| `file_save_frame` | `photo_id`, `at_ms` | `{ name }` | See "Save frame as photo". |
| `file_copy_image` | `photo_id` | `{ scaled, file }` | `file` when a video's file was copied instead. The picture has the stored edit drawn. |
| `file_copy_files` | `photo_ids` | `{ copied, dropped, as, with_edits }` | `as` is `files` or `paths`. |
| `file_copy_paths` | `photo_ids` | `{ copied, dropped }` | |
| `file_copy_text` | `content` | nothing | Puts plain text on the clipboard: a value's copy button in the details panel ([Browsing](04-browsing.md#the-details-panel)). At most 1 MiB. Errors: `internal` for more, `clipboard_failed`. |
| `file_prepare_drag` | `photo_ids` | nothing | Never fails; a failure shows at start. |
| `file_start_drag` | `photo_ids` | `{ dragged, with_edits }` | |
| `app_capabilities` | | `{ drag_out, copy_files }` | What this platform offers. `copy_files` is `files` or `paths`. |
| `app_close_ready` | | nothing | The page's answer to `app_closing`. Defined in [Desktop, release and tests](08-desktop-and-release.md#commands-and-events-this-part-adds). |

| Event | Payload | When |
|---|---|---|
| `edit_save_progress` | `{ done, total, current }` | While a save of more than one photo runs: as each photo starts, and once at the end. |
| `file_copies_progress` | `{ done, total, current }` | While Save copies runs: as each photo starts, and once at the end. |
| `album_changed` | reason `edit`, `saved` or `trashed` | An edit was stored or removed; a file was saved; photos were moved to the bin. |
| `app_closing` | `{}` | The window is about to close or the program to quit. Defined in Architecture and Desktop; this part answers it with `app_close_ready`. |

Error codes this part adds to `AppError`:

| Code | Meaning |
|---|---|
| `edit_invalid` | The edit sent by the page did not parse. |
| `edit_not_editable` | Video or an animated picture. |
| `edit_copy_only` | The format cannot be saved in place. |
| `edit_none` | The photo has no edit to save. |
| `edit_busy` | The photo is already being saved. |
| `edit_render_failed` | The edited photo could not be made. |
| `edit_original_not_moved` | The original could not go to the bin; nothing was changed. |
| `edit_not_placed` | The original is in the bin and the render could not be moved into place. |
| `edit_saved_not_read` | The file was saved and could not be read again. |
| `file_missing` | The photo's file is not there. |
| `trash_failed` | The command could not run at all. Per-file failures are in the reply. |
| `clipboard_failed` | The clipboard could not be written. |
| `drag_failed` | The drag could not start. |
| `not_supported` | The platform does not offer this action. |

## Defects of the old program that this design fixes

| Old behaviour | Owlbum |
|---|---|
| The full-screen viewer drew the unedited picture. | Every surface draws through `EditedImage`; the viewer shows edits. |
| Unsaved edits lived in the page's memory and were lost on close, behind a warning. | Every edit is in the album database at once. Closing loses nothing. |
| The page told the shell how many edits were unsaved. | Rust counts from the database. |
| A crash between writing the file and clearing the edit drew the edit twice. | The save record and its recovery on open. |
| Save as… could overwrite an existing file. | Save copies never overwrites: a taken name gets a number (see [Save copies](#save-copies)). |
| The embedded EXIF thumbnail kept showing the picture before the edit. | It is removed on save. |
| The confirm for one photo said "restore them". | "restore it" for one photo. |
| Copying several files worked on Windows only and said nothing elsewhere. | Files on the clipboard on Windows and Linux, a stated fallback, and a toast that says which happened. |
| Dragging and copying gave unedited files with no notice. | A toast says so, and points to Save as…. |
| Any photo ever catalogued could be dragged. | Only photos of the open album can be named, because commands take ids. |

## Tests

### Rust tests (`owlbum-core`)

| Area | Tests |
|---|---|
| Parsing | Each row of the parsing table; `{"rotate":0}` gives identity; `flip: "yes"` is invalid; brightness 500 becomes 100; a crop of width 0 becomes 0.01; unknown fields are dropped; the stored form round-trips. |
| Identity and keys | `is_identity` is false for each single non-zero field; `edit_key` differs for flip on and off and for each colour value; equal edits share a key. |
| Geometry | `straighten_scale` is 1 at 0° and matches hand-worked values at 10° and 45° for 3:2 and 1:1; `edit_plan` for a 3000 × 2000 photo at each quarter turn; the crop clamps at the frame edge; the output is never 0 wide. |
| Turning | `rotate_left` four times, `rotate_right` four times and `flip` twice are the identity operation; `rotate_right(rotate_left(e)) = e`; a crop in the top-left stays on the same part of the picture after each operation (checked by rendering). |
| Colour | The five rows of the check table; `colour_matrix` of all zeros is exactly identity; the SVG values have 20 numbers with the alpha row `0 0 0 1 0`. |
| Auto | `AutoStats` from one pass: the 0.5 %, 50 % and 99.5 % points and the middle tones' means, which ignore the darkest and lightest 5 %. A dark, a bright, a low-contrast and a blue-cast picture each come out closer to the targets, measured through `edit_plan`'s tone table and colour matrix. A neutral full-range picture barely changes. Black, white and flat pictures give the default. An empty picture and not-finite statistics give finite values within ±60. A dark picture with a lamp is lifted by the gamma. Brightness, contrast, saturation, shadows, highlights, levels black and white, mono and the curve are never set. |
| Agreement | The three tests in [The test that pins agreement](#the-test-that-pins-agreement). |

**Pixel-level render tests** run on generated fixtures, never on personal photos:

| Fixture and edit | Assertion |
|---|---|
| 4 × 2 PNG, left half red; flip | Red is on the right. |
| 4 × 2 PNG with one marked corner; each quarter turn | The marked corner lands where the turn puts it, and the size is swapped for 90 and 270. |
| 400 × 200 PNG of quadrant colours; crop `{0.5, 0, 0.5, 0.5}` | Output is 200 × 100 and one colour. |
| The EXIF-rotated trip photo; identity edit plus a crop | The output is upright, its Orientation tag is 1, its pixel-size tags match, and it has no embedded thumbnail. |
| A photo with camera EXIF; any edit | Camera, lens, date and GPS tags are equal before and after. |
| 8 × 8 mid-grey JPEG; brightness +50 | The mean rises by 51 levels, within 3. |
| A red PNG; saturation −100 | R, G and B are equal, within 1. |
| A wide-gamut PNG with an ICC profile; crop only | The profile bytes are unchanged. The same with a colour edit: the output is tagged sRGB. |
| A PNG with transparency; saved as JPEG | Transparent parts are white. |
| A 16-bit PNG; crop | The output is 16-bit. |
| A straighten of 10° on a photo with a solid border | No pixel of the output is outside the source picture (no black corner). |
| The small DNG; Save as | A JPEG is written; the DNG is byte-for-byte unchanged. |

**Save and file tests** use a temp album and a stand-in bin:

| Test | Assertion |
|---|---|
| Save into the file | The original is in the bin, the path holds the render, `photos.edit` is NULL, the row id and typed info are the same, and the file key changed. |
| Each failing step | The message in the sequence table, and the state it promises (for example nothing changed when the bin refuses). |
| Busy target | A target that fails twice as busy and then succeeds is saved; one that fails three times reports the step 6 message. |
| Another drive | The copy-and-rename path leaves no `.part` file on success or failure. |
| Recovery | Each of the four rows of the recovery table, by building the state by hand and opening the album. The edit is never applied twice. |
| Scanner during a save | A scan started between steps 5 and 6 does not mark the row missing and does not make a second row. |
| Copy-only and not editable | Each row of the formats table gives the stated result. |
| Trash | Rows become missing and keep their typed info; a file that fails stays and is reported; restoring the file and rescanning brings the row back; a cancelled confirm changes nothing. |
| Limits | 600 ids give 500 and `dropped: 100` for copy files, copy path and drag; duplicates count once; missing files are left out. |
| Drag preparation | A prepared list is used for the same ids in the same order within 10 seconds, and not for another order or after 10 seconds. |
| View-only | Every changing command answers `view_only` and changes nothing. |
| Turn many | `edit_turn` on three photos writes three edits in one transaction and records one undo step; a photo with a crop keeps it, turned. |

### Page tests (faked API)

| Area | Tests |
|---|---|
| `EditedImage` | The shared plan fixtures give the exact width, height, transform and filter values, for contain and cover. The filter element has `color-interpolation-filters="sRGB"`. |
| Crop geometry | `resize_crop` for every handle, free and fixed ratio; the 0.05 minimum; the box never leaves the frame. `fit_crop_to_aspect` for each preset, and swapped. |
| Edit mode | Dragging a slider asks for a plan with at most one call in flight; double-click resets a slider; Auto fills the light and colour sliders from the fake's reply and keeps mono, the curve and the geometry; Reset gives identity; Enter is Done after a mouse click on Rotate; Esc cancels and sends nothing; selecting another photo sends `edit_set` with the draft. |
| Before/after | Holding `\` draws the plain picture with the caption "Original"; releasing restores the edit; a window blur restores it; the draft is unchanged. |
| Rotate keys | `]` with three photos selected calls `edit_turn` once with three ids; in a text field it types a bracket. |
| Markers | The dot and badge follow `edit_target`; the viewer draws through `EditedImage`. |
| Menu | The items and their order; each disabled state and tooltip from the table; the save items are hidden in edit mode and in `album` mode as specified; the labels follow the count; each closing rule. |
| Delete key | Asks with `file_trash_ask` for the shown, selected ids, then calls `file_trash`; moves the selection to the next photo from the reply; does nothing in a text field, the viewer or edit mode. |
| Ctrl+C | One photo calls `file_copy_image`; several call `file_copy_files`; each toast text, including the 500 limit, the paths fallback and "(without their edits)". |
| Dragging | Pointer-down calls `file_prepare_drag`; a 5 px move calls `file_start_drag` with the same ids; a 3 px move does not; a failure shows the message. |
| Capabilities | With drag-out reported as not supported, no drag call is made. |

## Open questions

1. **Is the close question in `file` mode wanted at all?** Nothing is lost by closing, so it is only a reminder. It could be dropped, or shown once per session.
2. **Does the trash library ever delete for good?** On a Windows drive with no Recycle Bin, a recycle request can turn into a permanent delete unless the right flags are set. A prototype must show that `trash` fails there instead, on Windows and on Linux mounts with no trash folder. If it cannot, the shell needs its own call. Settled on Windows: Rust sends a file to the bin only on a local fixed drive and refuses any other drive itself (see [Move to the Recycle Bin or Trash](#move-to-the-recycle-bin-or-trash)). Linux mounts are still to check.
3. **File lists on the Linux clipboard.** Settled (#147): GTK's own clipboard with both formats works on X11 and Wayland, and keeps the list while Owlbum runs, whatever has focus. See [Copy several photos](#copy-several-photos).
4. **Writing metadata.** Settled in #150: a small pure-Rust rewriter instead of `little_exif`; see [Metadata as built](#metadata-as-built).
5. **Colour management.** Settled: the renderer decodes through the handlers' `source` call and converts with `moxcms` (8- and 16-bit transforms) by the [Colour profiles](#rendering) table (#150).
6. **SVG filters on many tiles in WebKitGTK.** A grid in which most tiles carry a colour filter and a transform may scroll slowly on Linux. If it does, tiles with a colour edit need small rendered thumbnails from Rust instead.
7. **TIFF in place.** TIFF is copy-only in version 1 because writing TIFF with its metadata intact is unproven. Scans kept as TIFF would be better served by saving as TIFF.
8. **Lossless JPEG turns.** A save whose edit is only a quarter turn or a flip could turn the JPEG without re-encoding. Version 1 re-encodes at quality 95.
9. **Starting a drag from Rust.** Settled on Windows: the shell calls the `drag` crate with a list of paths and offers copy only (link is left out). On Linux the call is written but drag-out is not offered until it is shown to land on a real desktop (#147, see [Dragging photos out](#dragging-photos-out)).
10. **A file changed by another program while it has a stored edit.** The edit is kept and drawn on the new content. Whether to warn is undecided.
