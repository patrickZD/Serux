// jsdom's window is 1024 px wide. The app folds the AI panel below 1200 px, so tests
// that look at the open panel need a normal desktop width; the folding tests set their own.
// Some tests run in the node environment, where there is no window.
if (typeof window !== "undefined") {
  window.innerWidth = 1440;
}
