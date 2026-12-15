// Text shown by the Faces page and the face picker (src/features/faces).
// docs/07-tagging.md, "Faces".

import { formatNumber } from "./i18n/locale";

const faces = (n: number) => (n === 1 ? "1 face" : `${formatNumber(n)} faces`);

const photos = (n: number) => (n === 1 ? "1 photo" : `${formatNumber(n)} photos`);

export const facesText = {
  // The picker.
  whoIsThis: "Who is this?",
  saveName: "Save",
  nameRequired: "Type a name first.",
  names: "People in this album",
  sure: (percent: number) => `${percent}%`,
  /** The accessible name of a name with a percentage. */
  nameSure: (name: string, percent: number) => `${name}, ${percent}% sure`,

  // The page.
  title: "Faces",
  back: "Back to photos",
  loading: "Comparing the faces…",
  about: "The percentage says how alike a face and the named ones are. It is a guess: check before you say yes.",
  none: "No faces yet",
  noneText: "Turn on Faces in Settings, and Owlbum looks for the faces in your photos.",
  settings: "Open Settings",
  waiting: (n: number) =>
    `${faces(n)} found by an earlier version cannot be compared yet. They can be once photo tagging has looked at the photos again.`,
  isThis: (name: string) => `Is this ${name}?`,
  alike: "The same person?",
  alikeLabel: "Group faces that look at least",
  alikeValue: (percent: number) => `${percent}% alike`,
  groups: (n: number) => (n === 1 ? "1 group" : `${formatNumber(n)} groups`),
  pickHint: "Click faces to pick several, from any group, and name them together.",
  others: "Not recognised",
  people: "People",
  peopleCount: (n: number) => (n === 1 ? "1 person" : `${formatNumber(n)} people`),
  openPerson: (name: string, n: number) => `${name}, ${photos(n)}`,
  photos,
  backToFaces: "All faces",
  inGrid: "Show in the grid",
  rename: "This is somebody else…",
  renamePerson: "Rename…",
  renameTitle: (name: string) => `Rename ${name}`,
  renameLabel: "New name",
  renameText: (n: number) => `The name changes on ${photos(n)} and on every face that has it.`,
  /** The new name is another person's already. */
  renameJoins: (name: string) => `${name} is already in this album. The two become one person.`,
  renameSame: "Type another name first.",
  renameYes: "Rename",
  renameJoin: "Make them one",
  renamed: (from: string, to: string) => `${from} is now ${to}.`,
  faceless: (n: number) => `${photos(n)} without a marked face:`,
  count: faces,
  yesAll: (n: number, name: string) => `Yes, these ${formatNumber(n)} are ${name}`,
  yesOne: (name: string) => `Yes, this is ${name}`,
  nameThese: "Name them…",
  more: (n: number) => `Show ${formatNumber(n)} more`,
  moreGroups: (n: number) => (n === 1 ? "Show 1 more group" : `Show ${formatNumber(n)} more groups`),
  face: (name: string) => (name === "" ? "Face with no name" : name),
  yes: (name: string) => `This is ${name}`,
  no: (name: string) => `This is not ${name}`,
  notAFace: "Not a face",
  unname: (name: string) => `Take the name ${name} away`,
  showPhoto: "Show the photo",
  selected: (n: number) => `${formatNumber(n)} selected`,
  nameSelected: "Name…",
  notFaces: "Not faces",
  clear: "Clear",
  cancel: "Cancel",
  done: (n: number, name: string) => `${faces(n)} named ${name}.`,
  undo: "Undo",

  // Deleting.
  deleteData: "Delete face data…",
  deleteTitle: "Delete all face data?",
  deleteText:
    "This deletes every face Owlbum found in this album, what it uses to recognise them, and which face has which name. It also turns Faces off. The names under People stay on your photos. You cannot undo this.",
  deleteBackups: "Owlbum's own backups of the album, in its .owlbum folder, keep theirs until newer backups replace them.",
  deleteYes: "Delete face data",
  deleted: "The face data of this album is deleted.",
};
