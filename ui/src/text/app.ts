// Text shown by the app feature (src/features/app).

import { shortTime } from "./album";
import { formatNumber } from "./i18n/locale";

export const appText = {
  name: "Owlbum",
  version: (version: string) => `Version ${version}`,
  loading: "Starting…",
};

/** The Settings dialog (docs/08-desktop-and-release.md, "Settings dialog"). */
export const settingsText = {
  title: "Settings",
  open: "Settings",
  close: "Close",
  /** The tab list's name, and the tabs (owner's feedback on 0.2.2, issue 268). */
  tabs: "Setting categories",
  general: "General",
  editing: "Editing",
  appearance: "Appearance",
  reopenLast: "Reopen the last album at start",
  /** Owlbum as the program that opens pictures (issue 184). */
  openPictures: "Open pictures with Owlbum",
  openPicturesNote:
    "Offers Owlbum for every kind of picture it can show. Windows then opens Default apps, where you choose Owlbum to make it the default.",
  openPicturesConfirm: "Choose Owlbum in Default apps to finish.",
  /** The slideshow's interval (issue 225). */
  slideshowInterval: "Slideshow: each photo shows for",
  seconds: (n: number) => (n === 1 ? "1 second" : `${n} seconds`),
  cache: "Thumbnail cache",
  cacheLimit: "Cache limit in GB",
  cacheUses: (used: string) => `Uses ${used} of`,
  cacheUnit: "GB",
  cacheUnknown: "…",
  cacheNote: "Thumbnails are made again when needed. Clearing loses nothing.",
  cacheRange: "Use a whole number from 1 to 1000. The limit was put back.",
  clearCache: "Clear cache",
  clearConfirm: (size: string) => `Clear ${size} of thumbnails? They are made again as you browse.`,
  clearCancel: "Cancel",
  clear: "Clear",
  cleared: (size: string) => `Cleared ${size} of thumbnails.`,
  editTarget: "When I edit a photo",
  /** `save_all.ask` (owner's feedback, issue 209). */
  saveAllAsk: "Ask before Save all overwrites the photo files",
  /** `trash.ask` (owner's feedback on 0.2.0, issue 236). */
  trashAsk: (bin: string) => `Ask before moving photos to the ${bin}`,
  editAlbum: "Keep the edit in the album",
  editAlbumNote: "Done is the save. The photo file is never touched.",
  editFile: "Save edits into the photo file",
  editFileNote: "An edit waits as “not saved” until Save writes it into the file.",
  /** Where the thumbnails sit (issue 185). */
  gridPlace: "Thumbnails",
  gridLeft: "At the left",
  gridBottom: "Along the bottom, under the preview",
  /** The colour theme (issue 75). */
  theme: "Theme",
  themeSystem: "Same as Windows",
  themeSystemNote: "Light or dark, as chosen in Windows' colour settings.",
  themeDark: "Dark",
  themeLight: "Light",
  /** The interface language (issue 76). */
  language: "Language",
  /** The first choice: the system's language, or English when there is no translation of it. */
  languageSystem: (name: string) => `Same as Windows (${name})`,
  languageNote: "The new language is shown the next time Owlbum starts.",
  maps: "Maps",
  mapsOnline: "Load maps from the internet",
  mapsNote: "Map pictures come from OpenStreetMap. Your photos and their locations are never sent.",
  /** The Photo info tab (issue 311). */
  fields: "Photo info",
  tagging: "Photo tagging",
  updates: "Updates",
  updatesAuto: "Check for a new version once a day",
  versionLine: (version: string, checked: string) => `Owlbum ${version} · last checked ${checked}`,
  never: "never",
  today: (time: string) => `today at ${time}`,
  onDay: (day: string, time: string) => `${day} at ${time}`,
  couldNotKeep: (reason: string) => `Couldn't keep the setting: ${reason}`,
};

/** The About box (docs/08-desktop-and-release.md, "About box"). */
export const aboutText = {
  title: "About Owlbum",
  name: (version: string) => `Owlbum ${version}`,
  /** On Linux the package kind follows: deb or AppImage (none for a development build). */
  versionLine: (version: string, platform: string, arch: string, packageKind = "") => {
    const kind = platform === "linux" ? ({ deb: " deb", appimage: " AppImage" }[packageKind] ?? "") : "";
    return `Version ${version} (${platform} ${arch})${kind}`;
  },
  description:
    "Look through folders of photos, star the best ones, find things by what is in them, and drag photos into other programs.",
  /** The author's line; "@funvill" is a link to the author's blog. */
  createdBy: "Created by Steven Smethurst",
  author: "@funvill",
  dataFolder: "Its thumbnails, settings and models are kept in:",
  credits: "Built from the open-source project funvill/Owlbum on GitHub, under the MIT License.",
  includes: "It includes software from other projects, each under its own licence: see Third-party notices.",
  /** The model runtime's version, or that it has not loaded yet. */
  onnxRuntime: (version: string | null) =>
    version === null ? "ONNX Runtime: loads with the first photo-tagging model" : `ONNX Runtime ${version}`,
  repository: "Owlbum on GitHub",
  feedback: "Give feedback",
  checkForUpdates: "Check for updates",
  licence: "Licence",
  notices: "Third-party notices",
  ok: "OK",
  loading: "…",
};

/** Settings → Photo tagging (docs/07-tagging.md, "Settings → Photo tagging"). */
export const taggingSettingsText = {
  intro:
    "Pick a job. Owlbum gets the model it needs from Hugging Face, then tags the open album. Everything runs on this computer; your photos are never sent anywhere.",
  loading: "Loading photo tagging…",
  modelTest: {
    empty: "No results to show for this photo.",
    unavailable: "Download or resume this output before testing it.",
    effect: "Saves this job’s result to the selected photo and identical copies. Leaves the rest of the album waiting.",
    saved: "This result is saved in the selected photo’s details and its identical copies. The rest of the album was not started.",
  },
  addModel: {
    open: "Add Model",
    choose: "Choose a model",
    name: "Name the output",
    suggested: "Suggested models",
    link: "Hugging Face model link",
    check: "Check model",
    linkNote: "Paste a model link or owner/model. Owlbum checks its files and licence before downloading anything.",
    incompatible: "This model cannot run in Owlbum. Choose a suggested model, or use a local program such as Ollama for other formats.",
    program: "Set up a local program",
    detected: (method: string) => `Method: ${method} (detected from the model)`,
    output: "Output name",
    install: "Add Model",
    download: (size: string) => `Add Model and download ${size}`,
    import: (size: string) => `Add Model and copy ${size}`,
    noStart: "The output appears in photo details. Use Start tagging when you want to tag the album.",
    selected: (name: string) => `Choose ${name}`,
    installed: "Installed",
    options: "Output settings",
    added: (name: string) => `${name} was added. Follow its download in Advanced, then use Start tagging.`,
  },
  /** The page of jobs (docs/07-tagging.md, "Settings → Photo tagging"; issue 329). */
  jobs: {
    title: "What would you like to know about your photos?",
    yours: "Your jobs",
    list: "Jobs",
    another: "Add another",
    recommended: "Recommended",
    examples: "For example",
    job: {
        objects: {
          label: "Objects",
          note: "Finds and counts people, animals and everyday objects without writing a description.",
          examples: ["person ×3", "dog ×2", "car"],
        },
      tags: {
        label: "Tags",
        note: "Short words for what is in each photo. Also lets you search by describing a photo.",
        examples: ["beach", "sunset", "dog"],
      },
      descriptions: {
        label: "Descriptions",
        note: "A sentence or two about each photo, for search and captions. Also counts the objects in it.",
        examples: ["A dog runs along a sandy beach.", "dog ×2"],
      },
      birds: {
        label: "Birds and animals",
        note: "The name of the bird or insect in a photo.",
        examples: ["great blue heron", "blue jay", "red admiral"],
      },
      faces: {
        label: "Faces",
        note: "Draws a box around every face. Type a name on a box, then search your photos for that person.",
        examples: ["face ×3"],
      },
    },
    /** Under Birds and animals with the models Owlbum offers: what they cannot do yet. */
    birdsOnly: "It cannot name mammals, reptiles or other animals yet.",
    /** Under the Birds and animals card while its model is BioCLIP (docs/07, "The list's vectors are made once and cached"). */
    slowStart:
      "The first start is slow: it reads a list of 31,000 species once, which takes from a few minutes to an hour. Your other jobs go first.",
    get: "Get",
    getLabel: (job: string, model: string) => `Get ${job} with ${model}`,
    start: "Start",
    startLabel: (job: string, model: string) => `Start ${job} with ${model}`,
    change: "Change model",
    changeLabel: (job: string, model: string) => `Change the model for ${job}, now ${model}`,
    changeMenu: "Change model…",
    setUp: {
      title: "Not sure? Start with the two recommended jobs.",
      note: (jobs: string, size: string) => `${jobs} for your photos. ${size} to download.`,
      noteReady: (jobs: string) => `${jobs} for your photos. The models are already on this computer.`,
      and: (a: string, b: string) => `${a} and ${b}`,
      model: (job: string, model: string) => `${job}: ${model}`,
      button: "Set up recommended",
    },
    /** A model's size, such as "156 MB". */
    size: (bytes: string) => bytes,
    downloaded: (bytes: string) => `${bytes}, already downloaded`,
    estimate: (seconds: number, photos: number) =>
      `estimate: ${shortTime(seconds)} for this album's ${formatNumber(photos)} ${photos === 1 ? "photo" : "photos"}`,
    notMeasured: "time per photo not measured",
    estimateNote:
      "Times are estimates, worked out from a desktop computer with a six-core processor. This computer may be faster or slower.",
    getNote: "Get downloads the model, then starts tagging the open album.",
    getNoteNoAlbum: "Get downloads the model. No album is open, so tagging waits until you open one and press Start tagging.",
    getNoteViewOnly: "Get downloads the model. The open album is view-only, so its photos are not tagged.",
    /** Said after Get, Set up recommended or Change model. */
    added: (names: string) => `${names} added.`,
    changed: (name: string, model: string) => `${name} now uses ${model}.`,
    thenDownload: "Tagging starts when the model is downloaded.",
    thenTag: "The open album's photos are tagged from now on.",
    thenViewOnly: "The open album is view-only, so its photos are not tagged.",
    thenOpen: "Open an album and press Start tagging to use it.",
    /** Change model (one job's models). */
    choose: {
      title: (job: string) => `${job}: choose a model`,
      note: (name: string) => `The name stays "${name}" whichever model you pick.`,
      models: "Models",
      use: (model: string) => `Use ${model}`,
      again: "Changing the model tags your photos again. The old results stay until the new ones are ready.",
      inUse: "In use",
      program: "To use a program of your own, such as a vision model in Ollama, add a Local program under Advanced.",
      own: "Make your own: EVA02",
      ownNote:
        "EVA02, trained on iNaturalist, knows 10,000 species of birds, mammals, insects, plants and other wildlife. Nobody offers it ready to download, so you make it once with a script that comes with Owlbum, then add its folder. The manual shows how.",
    },
    models: {
      "clip-base-q8": "The smaller and quicker one.",
      "clip-large-q8": "The larger one. Takes about five times as long for each photo.",
      "florence2-base-q8": "The smaller and quicker one.",
      "florence2-large-q8": "The larger one. Good to leave running overnight.",
      bioclip: "Names 11,000 birds and 20,000 insects. Its first start reads the whole list once, from a few minutes to an hour.",
      birdClassifier: "Knows 525 kinds of birds and nothing else. No slow first start.",
      dfine: "Counts 80 kinds of everyday objects. It can mislabel unfamiliar wildlife and is not a species identifier. Apache-2.0 is stated by the original D-FINE model linked by the ONNX conversion.",
      "yunet-sface":
        "It finds faces and suggests who they are, from the ones you named. You give the names. Faces and names stay on this computer. The two models are OpenCV's and were trained on pictures of people gathered for research.",
      added: "A model you added.",
    },
    /** A model's name where its repository's would say little. */
    bioclip: "BioCLIP",
    dfine: "D-FINE small",
    status: {
      finished: (photos: number) => `${formatNumber(photos)} ${photos === 1 ? "photo" : "photos"} done.`,
      start: "Start tagging",
    },
    queued: "Waits for the other download",
    queuedCancel: (model: string) => `Cancel the download of ${model}`,
    advanced: "Advanced",
  },
  /** A model's licence, shown when it is downloaded and when it is chosen (issue 329). */
  licence: {
    named: (name: string) => `${name} licence`,
    opens: "opens in your browser",
    notStated: "Licence not stated",
    nonCommercial: "not for commercial use",
  },
  methods: {
    describe: "Describe",
    match_words: "Match words",
    classify: "Classify",
    detect: "Detect objects",
    find_faces: "Find faces",
    local_program: "Local program",
  },
  methodNotes: {
    describe: "Writes a sentence about each photo, and lists the things in it with counts.",
    match_words: "Compares each photo with a list of words and keeps the closest ones.",
    classify: "Runs an image classifier, such as a bird or plant model, and keeps its best labels.",
    detect: "Finds objects and their places, and counts each kind. It does not write a description.",
    find_faces: "Finds the faces in each photo. You name them on the photo.",
    local_program:
      "Sends each photo to a program on this computer, such as a script or a local Ollama model, and keeps the text and labels it answers. Nothing leaves the computer.",
  },
  /** A Local program tagger (docs/07-tagging.md, "Local program"; issue 286). */
  program: {
    form: "Runs",
    forms: { command: "A program", endpoint: "An address on this computer" },
    command: "Program",
    commandNote: "The program's full path, or its name if it is on the PATH. It is run once per photo, never through a shell.",
    args: "Arguments, one per line",
    argsNote: "{path} is the photo's file; {image} is a JPEG of the photo, made for the run and deleted after; {title} is its title, or nothing. Each line is passed as one argument.",
    url: "Address",
    urlPlaceholder: "localhost:11434/api/generate",
    urlNote: "Only localhost, 127.0.0.1 and [::1] are allowed. The photo is sent as JSON with a base64 JPEG in \"image\".",
    body: "Request body (JSON; empty: Owlbum's own)",
    bodyNote: "Write {image} where the base64 JPEG goes, {path} or {name} for the photo's file or file name, and {title} for its title (nothing when it has none).",
    timeLimit: "Time limit in seconds (1 to 600; empty: 60)",
    needsCommand: "Give the program to run.",
    needsUrl: "Give the address to send the photo to.",
    badTimeLimit: "The time limit must be a whole number of seconds from 1 to 600.",
    replyNote: "The program answers JSON: {\"text\": \"…\", \"labels\": [\"…\" or {\"label\": \"…\", \"score\": 0.9}]}.",
    test: "Test on this photo",
    testing: "Testing…",
    testLabel: (name: string) => `Test on this photo: ${name}`,
    noPhoto: "Select a photo first, then test.",
    replyText: "Text",
    replyLabels: "Labels",
    replyBoxes: "Object boxes",
    noText: "(no text)",
    noLabels: "(no labels)",
    label: (label: string, score: number) => (score >= 1 ? label : `${label} (${score.toFixed(2)})`),
  },
  /** A row's first line under the name: "Match words · CLIP base (smaller)". */
  taggerLine: (method: string, model: string) => `${method} · ${model}`,
  noModel: "no model chosen",
  modelGone: "Its model is not on this computer. Remove this tagger, or add its model again.",
  paused: "Paused",
  notWorking: "Not working",
  waiting: "Waits until its model is downloaded.",
  pause: "Pause",
  pauseLabel: (name: string) => `Pause ${name}`,
  menu: (name: string) => `More for ${name}`,
  rename: "Rename",
  /** Edit… opens the tagger's fields (issue 294). */
  edit: "Edit…",
  editTitle: (name: string) => `Edit ${name}`,
  moveUp: "Move up",
  moveDown: "Move down",
  removeTagger: "Remove",
  alreadyFirst: "It is already first.",
  alreadyLast: "It is already last.",
  renameLabel: (name: string) => `New name for ${name}`,
  save: "Save",
  confirmRemoveTagger: (name: string) =>
    `Remove ${name}? The results it already wrote stay in your albums.`,
  /** Search by meaning (docs/07-tagging.md, "Search by meaning"). */
  meaning: {
    label: "Search by meaning uses",
    first: "The first tagger that can",
    firstNamed: (name: string) => `The first tagger that can (now ${name})`,
    none: "Search by meaning needs the Tags job, or another Match words tagger with a CLIP model.",
  },
  /** Models on this computer, with Remove. */
  models: {
    title: "Models on this computer",
    usedBy: (names: string) => `Used by ${names}`,
    unused: "Not used by any tagger",
    removeLabel: (label: string) => `Remove the model ${label}`,
    addAgain: "Its files are missing or changed. Remove it, then add its folder again.",
    confirm: (label: string, taggers: string) =>
      taggers === ""
        ? `Remove ${label}? Its files are deleted from this computer.`
        : `Remove ${label}? Its files are deleted, and the taggers that use it (${taggers}) are removed. Results already in albums stay.`,
  },
  /** Add tagger… (issue 284). */
  add: {
    open: "Add tagger…",
    title: "Add a tagger",
    templates: "Start from",
    template: {
      description: { label: "Description", note: "A sentence about each photo, with Florence-2." },
      objects: { label: "Objects", note: "The things in each photo with counts, such as \"dog ×2\", with Florence-2." },
      keywords: { label: "Keywords", note: "Keywords from a list of 564 words, with CLIP. Also gives search by meaning." },
      species: { label: "Species", note: "The bird, insect or plant, with a model you find on Hugging Face." },
      birds: {
        label: "Birds",
        note: "The species of bird, insect, plant or other wildlife, with EVA02 trained on iNaturalist: the most accurate. You make its model once on this computer.",
      },
      own: { label: "Your own words", note: "Looks for words you give, such as receipt, whiteboard, screenshot, with CLIP." },
      program: { label: "Local program", note: "A program or a local server of your own, such as an Ollama vision model." },
      blank: { label: "Blank", note: "Choose everything yourself." },
    },
    next: "Next",
    back: "Back",
    cancel: "Cancel",
    submit: "Add tagger",
    name: "Name",
    method: "Method",
    model: "Model",
    chooseModel: "Choose a model",
    modelOption: (label: string, size: string, state: string) => (state === "" ? `${label} (${size})` : `${label} (${size}) · ${state}`),
    notDownloaded: "not downloaded yet",
    findModel: "Find a model on Hugging Face",
    hideFind: "Hide the Hugging Face search",
    addFolder: "Add from this computer…",
    addFolderNote: "A folder with a compatible ONNX classifier or D-FINE detector, config.json and picture settings. The Birds conversion script makes one for its classifier.",
    birdsNote:
      "The Birds model is made once on this computer by a script that comes with Owlbum, then added with Add from this computer. The manual's Birds section shows how. Its licence (CC-BY-NC-4.0) allows any use but commercial use.",
    openManual: "Open the manual",
    lookCloser: "Look closer",
    lookCloserNote: "Also looks at parts of each photo, so a small bird or insect is seen larger. About 20 times slower.",
    words: "Word list",
    wordLists: { keywords: "Owlbum's 564 keywords", species: "Owlbum's species list", own: "Your own words" },
    speciesFirstRun: "The first run reads all 31,000 names of the species list through this model, which can take from a few minutes to an hour. Owlbum keeps the result.",
    ownWords: "Your words, separated by commas or new lines",
    ownPlaceholder: "receipt, whiteboard, screenshot",
    threshold: "Threshold (0 to 1; empty: the model's default)",
    maxLabels: "Most labels to keep (1 to 100; empty: the default)",
    maxObjects: "Most objects to keep (1 to 100; empty: 100)",
    maxFaces: "Most faces to keep (empty: 100)",
    needsName: "Give the tagger a name.",
    nameTaken: (name: string) => `There is already a tagger called ${name}.`,
    badThreshold: "The threshold must be above 0 and at most 1.",
    badMaxLabels: "The most labels to keep must be from 1 to 100.",
    needsModel: "Choose a model that this kind of tagger can run.",
    downloadAfter: "The tagger waits until its model is downloaded; download it from the tagger's row.",
  },
  sizes: { smaller: "smaller", larger: "larger" },
  lessThanASecond: "less than a second a photo",
  aboutSeconds: (n: number) => `about ${n} s a photo`,
  download: "Download",
  continueDownload: "Continue download",
  downloadAgain: "Not working · Download again",
  busyDownloading: "Another model is downloading. Wait for it, or cancel it.",
  cancel: "Cancel",
  remove: "Remove",
  checking: "Checking…",
  downloading: (label: string) => `Downloading ${label}`,
  percent: (n: number) => `${n}%`,
  confirm: (label: string, size: string) => `Download ${label}, ${size}, from Hugging Face?`,
  /** A custom model's line: "34 MB · mit". */
  customDetails: (bytes: string, licence: string) => `${bytes} · ${licence}`,
  /** Finding a model on Hugging Face (docs/07-tagging.md, "Custom models"). */
  search: {
    label: "Find a model on Hugging Face",
    placeholder: "bird, insect, butterfly…",
    button: "Search",
    searching: "Searching Hugging Face…",
    tooShort: "Type at least 2 letters to search.",
    none: (query: string) => `No image classifiers or CLIP models on Hugging Face match "${query}".`,
    results: "Models on Hugging Face",
    downloads: (n: number) => `${n.toLocaleString()} downloads`,
    noLicence: "licence not stated",
    notUsable: (why: string) => `Can't be used: ${why}`,
    added: "Added",
    add: "Add",
    adding: "Adding…",
    addLabel: (repo: string) => `Add ${repo}`,
    sizeUnknown: "size not known yet",
    confirm: (repo: string, size: string, licence: string) =>
      `Add ${repo} (${size}, licence ${licence}) and download it from Hugging Face?`,
    confirmAdd: "Add and download",
    note: "Image classifiers with an ONNX file work, and CLIP models such as BioCLIP with an image and a text ONNX file; a CLIP model names birds and insects from Owlbum's list of 31,000 species, and its first start, which reads the whole list, can take half an hour. Each model is pinned to the version you add and checked before it runs; nothing in it is run but the model itself.",
  },
};

/** Updates (docs/08-desktop-and-release.md, "Messages" and "What the first start says"). */
export const updateText = {
  title: "Owlbum",
  notice:
    "Owlbum checks GitHub for a new version once a day. Nothing about you or your photos is sent. You can turn this off in Settings.",
  /** The notice's buttons (owner's feedback on 0.2.0, issue 236): either one closes it for good. */
  turnOn: "Turn on",
  turnOff: "Turn off",
  ok: "OK",
  found: (latest: string, current: string) => `Owlbum ${latest} is available (you have ${current}).`,
  download: "Download",
  releaseNotes: "Release notes",
  later: "Later",
  upToDate: (current: string) => `You have the newest version of Owlbum (${current}).`,
  checkFailed: (reason: string) => `Could not check for updates: ${reason}`,
  devBuild: "Updates only work in the installed Owlbum.",
  notSetUp: "This copy of Owlbum cannot update itself. Download new versions from the release page.",
  openReleasePage: "Open the release page",
  close: "Close",
  downloadFailed: (reason: string) => `The update did not download: ${reason}`,
  tryAgain: "Try again",
  downloaded: (version: string, onClose: boolean) =>
    `Owlbum ${version} is ready to install. Owlbum will close and start again. ${
      onClose
        ? "If you choose Later, Owlbum installs it when you close it."
        : "If you choose Later and close Owlbum, the update has to be downloaded again."
    }`,
  restartNow: "Restart now",
  cannotInstall: (problem: string) =>
    `Owlbum cannot install this update by itself: ${problem} Download it from the release page and install it from there.`,
  installFailed: (reason: string) => `The update did not install: ${reason}`,
  /** A Linux package installs through the system's password prompt. */
  adminPassword: "Your system will ask for an administrator password to install the update.",
  continue: "Continue",
  cancel: "Cancel",
  checkNow: "Check now",
};

/** What's new (docs/08-desktop-and-release.md, "What's new"). */
export const whatsNewText = {
  title: (version: string) => `What's new in Owlbum ${version}`,
  nothing: "Nothing new to show for this version.",
  ok: "OK",
};

/** The fatal error dialog drawn by the page (docs/08, "The fatal error dialog"). */
export const fatalText = {
  copyDetails: "Copy details",
  copied: "The details are on the clipboard.",
  openLogFolder: "Open the log folder",
  restart: "Restart",
  close: "Close",
};

/**
 * The More menu beside the Settings gear (docs/08-desktop-and-release.md,
 * "The More menu"; owner's feedback, issue 197). It holds what the menu bar
 * and the Tidy button did.
 */
export const moreText = {
  open: "More",
  openFolder: "Open folder…",
  /** A submenu of the last folders opened (issue 263). */
  openRecent: "Open recent",
  noRecent: "No folders opened yet",
  /** A recent folder that is not there now. */
  recentGone: "Not found — is the drive connected?",
  closeFolder: "Close folder",
  rescan: "Rescan",
  tidy: "Tidy…",
  faces: "Faces",
  noPhotos: "The album has no photos yet.",
  thumbnails: "Thumbnails",
  details: "Details panel",
  thumbnailsBottom: "Thumbnails at the bottom",
  fullScreen: "Full screen",
  dataFolder: "Open the data folder",
  shortcuts: "Keyboard shortcuts",
  whatsNew: "What's new",
  /** Opens the user manual on Owlbum's website in the browser (issue 269). */
  manual: "Manual",
  feedback: "Give feedback",
  about: "About Owlbum",
  reload: "Reload",
  developerTools: "Developer tools",
  quit: "Quit",
  noAlbum: "Open a folder first",
  /** The update item follows the updater's state (docs/08, "States"). */
  update: {
    check: "Check for updates…",
    checking: "Checking for updates…",
    download: (version: string) => `Download update ${version}…`,
    downloading: (percent: number) => `Downloading update… ${percent} %`,
    install: (version: string) => `Install update ${version}…`,
    installing: "Installing update…",
    busy: "Wait for the updater to finish",
  },
};

/** Settings → Photo info: the album's photo info fields (issue 311). */
export const fieldsText = {
  sidecars: "Keep a .xmp file beside each photo",
  sidecarsHelp:
    "Titles, notes, people, places and tags are written to a small file next to each photo (IMG_1234.jpg.xmp), so other programs can read them and they stay with the photo when the folder is copied. The photos themselves are not changed.",
  sidecarsWaiting: (n: number) =>
    n === 1 ? "Writing the files: 1 photo to go. Untick to stop." : `Writing the files: ${n.toLocaleString()} photos to go. Untick to stop.`,
  noAlbum: "Open an album to choose its photo info fields.",
  intro:
    "The fields you can fill in for each photo in this album. Turn off the ones you do not use, or add your own. A field that is off keeps what was typed in it.",
  list: "Photo info fields",
  title: "Title",
  notes: "Notes",
  placeName: "Place name",
  kinds: {
    short: "One line of text",
    long: "Longer text",
    one: "One from a list",
    many: "Several from a list",
  },
  sections: { notes: "Notes", place: "Place" },
  /** A field's line under its name: "One line of text · in Notes · on 12 photos". */
  about: (kind: string, section: string, used: number, builtin: boolean, written: string) =>
    [
      kind,
      `in ${section}`,
      used === 0 ? "not used yet" : used === 1 ? "on 1 photo" : `on ${used.toLocaleString("en")} photos`,
      written,
      builtin ? "built in" : null,
    ]
      .filter((x) => x !== null)
      .join(" · "),
  moveUp: (name: string) => `Move ${name} up`,
  moveDown: (name: string) => `Move ${name} down`,
  atTop: "This field is already first.",
  atBottom: "This field is already last.",
  change: (name: string) => `Change ${name}`,
  remove: (name: string) => `Delete ${name}`,
  confirmRemove: (name: string, used: number) =>
    used === 0
      ? `Delete the field ${name}? No photo has a value in it.`
      : used === 1
        ? `Delete the field ${name}? 1 photo has a value in it, and that value is deleted too. Ctrl+Z brings it back while this album stays open.`
        : `Delete the field ${name}? ${used.toLocaleString("en")} photos have a value in it, and those values are deleted too. Ctrl+Z brings them back while this album stays open.`,
  removeConfirm: "Delete field",
  addButton: "Add field…",
  full: (max: number) => `An album can have at most ${max} fields of your own.`,
  addTitle: "Add a field",
  changeTitle: (name: string) => `Change ${name}`,
  name: "Name",
  kind: "What it holds",
  kindNote: "What a field holds cannot be changed after it is added.",
  section: "Shown in",
  choices: "Choices, one on each line",
  /** Where a field's value goes in an exported copy or a .xmp file. */
  property: "Written as",
  propertyHelp:
    "Where the value goes in an exported copy or a .xmp file. Other photo programs read the standard ones; only Owlbum reads its own.",
  properties: {
    owlbum: "Owlbum's own field",
    title: "Title",
    description: "Description",
    keywords: "Keywords",
    headline: "Headline",
    creator: "Creator",
    copyright: "Copyright",
    location: "Location",
    city: "City",
    state: "State or province",
    country: "Country",
  } as Record<string, string>,
  writtenAs: (property: string) =>
    property === "owlbum" ? "written as Owlbum's own" : `written as ${fieldsText.properties[property] ?? property}`,
  needName: "Give the field a name.",
  needChoices: "Add at least one choice.",
  add: "Add field",
  save: "Save",
  cancel: "Cancel",
};
