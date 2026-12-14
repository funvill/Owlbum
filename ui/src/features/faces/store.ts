// Whether the Faces page shows in place of the photos (docs/07-tagging.md,
// "Faces"; issue 356), opened from the More menu.

import { create } from "zustand";

export const useFacesPage = create<{ open: boolean }>(() => ({ open: false }));

export function openFaces(): void {
  useFacesPage.setState({ open: true });
}

export function closeFaces(): void {
  useFacesPage.setState({ open: false });
}
