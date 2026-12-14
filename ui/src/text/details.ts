// Text shown by the details feature (src/features/details).
// docs/04-browsing.md, "The details panel".

export const detailsText = {
  // The panel
  region: "Details",
  noPhoto: "No photo selected",
  /** The small copy button after a value (owner's feedback on 0.2.2). */
  copyValue: (label: string) => `Copy ${label}`,
  copiedValue: (label: string) => `${label} copied`,
  viewOnlyNote: "This album is view-only, so nothing here can be changed.",
  couldNotRead: "The details of this photo could not be read.",

  // Section titles, by id
  sections: {
    photo: "Photo",
    camera: "Camera",
    histogram: "Histogram",
    place: "Place",
    people: "People",
    notes: "Notes",
    exif: "EXIF",
  },

  // Moving a section (owner's feedback on 0.2.2, issue 266): drag its
  // header, or use its right-click menu or Alt+Up and Alt+Down.
  sectionMenu: (title: string) => `${title} section`,
  moveUp: "Move up",
  moveDown: "Move down",
  moveUpKeys: "Alt+↑",
  moveDownKeys: "Alt+↓",
  resetOrder: "Reset order",
  atTop: "This section is already at the top",
  atBottom: "This section is already at the bottom",
  inDefaultOrder: "The sections are already in the default order",
  /** Read out after a move, as the header keeps focus. */
  movedTo: (title: string, place: number, count: number) => `${title} moved to ${place} of ${count}`,

  // Fact rows
  taken: "Taken",
  size: "Size",
  length: "Length",
  resolution: "Resolution",
  shape: "Shape",
  format: "Format",
  folder: "Folder",
  path: "Path",
  copyPath: "Copy path",
  /** Beside Pick on map when the photo has a place (docs/04-browsing.md, "Show on map"). */
  showOnMap: "Show on map",
  showOnMapTooltip: "Switch to the map with this photo's marker in the middle",
  unknown: "Unknown",
  changed: "changed",
  changedTooltip: "The date was changed here; the camera's is kept in the photo",
  square: "Square",
  landscape: "Landscape",
  portrait: "Portrait",
  months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],

  // Camera rows
  camera: "Camera",
  lens: "Lens",
  focalLength: "Focal length",
  aperture: "Aperture",
  shutter: "Shutter",
  iso: "ISO",
  exposure: "Exposure",
  flash: "Flash",
  flashFired: "Fired",
  flashNotFired: "Did not fire",
  in35mm: (mm: string) => ` (${mm} mm in 35 mm terms)`,
  noCamera: "No camera details in this file",

  // EXIF (owner's feedback, issue 167)
  noExif: "No EXIF data in this file",
  exifFailed: "The EXIF data could not be read.",
  /** The pen button on an EXIF row that can be changed (owner's feedback on 0.2.3, issue 280). */
  editExif: (name: string) => `Change ${name}`,
  exifValue: (name: string) => `${name} value`,
  exifChangedTooltip: (fileValue: string) =>
    `Changed in this album. The file still has "${fileValue}"; saving the photo writes the new value into it.`,
  useFileValue: "Use the file's value",
  /** Why an EXIF row has no pen, after its name in the name's tooltip. */
  exifLock: {
    structure: "Owlbum does not change this: it describes how the file is stored.",
    date: "Owlbum does not change this date. The date taken is changed on the Taken row.",
    place: "The place is changed in the Place section.",
    format: "Owlbum cannot write EXIF into this kind of file.",
    value: "This value is not one plain text or number, so it cannot be changed here.",
    other: "Owlbum does not change this tag.",
  },

  // Histogram
  histogramLabel: "Histogram of brightness and the red, green and blue channels",
  shadowsClipped: (pct: string) => `Shadows clipped ${pct} %`,
  highlightsClipped: (pct: string) => `Highlights clipped ${pct} %`,
  histogramFailed: "The histogram could not be drawn.",

  // Place rows
  countryLooking: "…",
  coordinates: "Coordinates",
  placeName: "Place name",
  /** Photo info fields (issue 311). */
  title: "Title",
  noFields: "Every field here is turned off. Turn fields on in Settings, under Photo info.",
  noChoice: "None",
  choiceGone: (choice: string) => `${choice} (no longer in the list)`,
  noPlace: "None",
  /** The Location row: city, state or province, country, the known ones. */
  locationParts: (parts: string[]) => parts.join(", "),
  nameNeedsCoordinates: "Pick the place on the map first",

  // Typed info (docs/04-browsing.md, "How typed fields save")
  saved: "Saved",
  location: "Location",
  latitude: "Latitude",
  longitude: "Longitude",
  people: "People",
  addName: "Add a name, press Enter",
  suggestions: "Names used in this album",
  dateTaken: "Date and time taken",
  /** The pen button on the Photo section's Taken row (owner's feedback on 0.2.3, issue 278). */
  editTaken: "Change the date and time",
  datePlaceholder: "YYYY-MM-DD HH:MM",
  pickDate: "Pick the date and time",
  useCameraDate: "Use the camera's date",
  clearDate: "Clear the date",
  notes: "Notes",
  invalidDate: "That is not a valid date and time. Use YYYY-MM-DD HH:MM.",
  latNumber: "Latitude must be a number.",
  lonNumber: "Longitude must be a number.",
  latRange: "Latitude must be between -90 and 90.",
  lonRange: "Longitude must be between -180 and 180.",
  bothNeeded: "Enter both latitude and longitude.",
  personOn: (name: string) => `Show only photos with ${name}`,
  personOff: (name: string) => `Stop showing only photos with ${name}`,
  takeOff: "Take a person off this photo",
  nameNeedsPlace: "Add a latitude and longitude for this place, or clear the name.",
};

/** A section that is always there, by its id. */
export type FixedSectionId = keyof typeof detailsText.sections;
/**
 * A section's id: a fixed section, or a tagger's, `tagger:{id}`, titled
 * with the tagger's name (issue 285).
 */
export type SectionId = FixedSectionId | `tagger:${string}`;

/** A tagger's section (docs/07-tagging.md, "A section for each tagger"). */
export const taggerSectionText = {
  boxes: "Object boxes",
  /** The eye beside a model's label (issue 358); `name` is the label. */
  showBoxes: (name: string) => `Show the boxes of ${name}`,
  hideBoxes: (name: string) => `Hide the boxes of ${name}`,
  showDrawn: "Show the boxes you drew",
  hideDrawn: "Hide the boxes you drew",
  showFaces: "Show the boxes of the faces",
  hideFaces: "Hide the boxes of the faces",
  yourBoxes: "Boxes you checked or drew",
  /** The People whose faces another program placed in the file (issue 330). */
  faces: "Faces",
  unnamedFace: (n: number) => `Face ${n}, no name yet`,
  findFaces: "Owlbum can find the faces in your photos, so you can name them.",
  findFacesLink: "Turn on Faces in Settings",
  /** The boxes Look closer left: the part of the photo a label came from (issue 330). */
  parts: "Where it looked closer",
  partLabel: (label: string, score: number | null) =>
    score === null ? label : `${label}, model score ${Math.round(score * 100)}%`,
  boxLabel: (label: string, index: number, score: number | null) =>
    score === null ? `${label}, box ${index}` : `${label}, box ${index}, model score ${Math.round(score * 100)}%`,
  notWorking: "Not working: its model is damaged or would not load. See Settings.",
  notLookedAt: "Not looked at yet",
  waitingFor: (label: string) => `Waiting for ${label}`,
  couldNotLook: "Couldn't look at this photo",
  tryAgain: "Try again",
  regenerating: "Generating again…",
  regenerateLabel: "Regenerate the description",
  regenerateTagsLabel: "Regenerate the labels and objects",
  regenerateUnavailable: "This output cannot run here yet. Download or resume its model in Settings.",
  generatedBy: (model: string) => `Generated on this computer by ${model}.`,
  modelUnknown: "The model is not recorded for this saved result.",
  /** The name the description's copy button and toast use. */
  description: "Description",
  /** The Photo section's row of the colour keyword. */
  colour: "Colour",
  filterOn: "Show only photos with this",
  filterOff: "Stop filtering by this",
  count: (label: string, count: number) => (count > 1 ? `${label} ×${count}` : label),
};
