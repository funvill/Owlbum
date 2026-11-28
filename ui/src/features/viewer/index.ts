// The full-screen viewer (docs/04-browsing.md, "Full-screen viewer").
export { VIEWER_KEY_IDS, Viewer, viewerKeyHandlers, type ViewerKeyId, type ViewerProps } from "./Viewer";
export { closeViewer, openViewer, resetViewer, toggleDetails, useViewerStore, type ViewerState } from "./store";
// The slideshow and F11's cycle (issue 225).
export { SLIDESHOW_KEY_IDS, Slideshow, slideshowKeyHandlers, type SlideshowKeyId } from "./Slideshow";
export {
  advance,
  endSlideshow,
  resetSlideshow,
  startSlideshow,
  togglePause,
  useSlideshowStore,
  type SlideshowState,
} from "./slideshowState";
export {
  cycleFullScreen,
  enterFullScreen,
  leaveFullScreen,
  resetFullScreen,
  toggleFullScreen,
  useFullScreenEsc,
  useFullScreenStore,
  type FullScreenStep,
} from "./fullScreen";
