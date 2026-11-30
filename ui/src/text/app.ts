// Text shown by the app feature (src/features/app).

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
    "Runs on this computer. The models are downloaded from Hugging Face only when you ask, and nothing else leaves the computer.",
  loading: "Loading photo tagging…",
  parts: {
    describe: {
      title: "Descriptions and objects",
      note: "A sentence about each photo, and the things in it.",
    },
    keywords: {
      title: "Keywords and search by meaning",
      note: "Keywords for each photo, and search that finds photos by what you mean.",
    },
    species: {
      title: "Species",
      note: "Names the bird, insect or plant in each photo, with a model you add from Hugging Face. Its names become keywords.",
    },
  },
  off: "Off",
  /** The names of the taggers this page makes, one for each group (docs/07-tagging.md, "Taggers"). */
  taggerNames: { describe: "Description", keywords: "Keywords", species: "Species" },
  sizes: { smaller: "smaller", larger: "larger" },
  details: (bytes: string, speed: string, licence: string) => `${bytes} · ${speed} · ${licence}`,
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
  downloaded: (version: string) => `Owlbum ${version} is ready to install. Owlbum will close and start again.`,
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
