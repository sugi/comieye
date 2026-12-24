export function toggleFullScreen() {
  // Refused without a key press or click. Then nothing changes.
  if (document.fullscreenElement) leaveFullScreen();
  else document.documentElement.requestFullscreen({ navigationUI: "hide" }).catch(() => {});
}

export function leaveFullScreen() {
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
}

/** The browser itself is in full screen, and only the browser can end that. */
export const isBrowserFullScreen = () => !document.fullscreenElement && matchMedia("(display-mode: fullscreen)").matches;
