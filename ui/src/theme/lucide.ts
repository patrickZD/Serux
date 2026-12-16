/*!
 * Icon shapes from Lucide (lucide-static 1.77.0, https://lucide.dev), copied
 * as data: only the geometry of each shape is kept. Generated, do not edit by
 * hand; to add an icon take it from the same package (DESIGN.md 3.1.14).
 *
 * @license ISC, and MIT for the icons derived from Feather (listed below)
 * ISC License
 *
 * Copyright (c) 2026 Lucide Icons and Contributors
 *
 * Permission to use, copy, modify, and/or distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 *
 * ---
 *
 * The following Lucide icons are derived from the Feather project:
 *
 * airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out
 *
 * The MIT License (MIT) (for the icons listed above)
 *
 * Copyright (c) 2013-present Cole Bemis
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all
 * copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

export type Shape =
  | ["path", { d: string }]
  | ["circle", { cx: string; cy: string; r: string }]
  | ["rect", { x: string; y: string; width: string; height: string; rx?: string; ry?: string }]
  | ["line", { x1: string; y1: string; x2: string; y2: string }]
  | ["polyline" | "polygon", { points: string }]
  | ["ellipse", { cx: string; cy: string; rx: string; ry: string }];

/** The app's icon names, each with the Lucide icon it is drawn from. */
export const LUCIDE_NAMES = {
  edit: "pen-line",
  close: "x",
  warning: "triangle-alert",
  trash: "trash-2",
  panelClose: "panel-left-close",
  panelOpen: "panel-left-open",
  serial: "cable",
  ssh: "square-terminal",
  // Figure 5 draws the local terminal tab with the SSH tab's shape; its color tells them apart.
  localTab: "square-terminal",
  terminal: "terminal",
  search: "search",
  copy: "copy",
  download: "download",
  upload: "upload",
  thumbsUp: "thumbs-up",
  thumbsDown: "thumbs-down",
  flag: "flag",
  paste: "clipboard-paste",
  selectAll: "text-select",
  clearScreen: "eraser",
  plus: "plus",
  clock: "clock",
  history: "history",
  // Adapted from chart-gantt: three staggered bars and a left axis (not a clock).
  timeline: "chart-gantt",
  arrowDown: "arrow-down",
  arrowUp: "arrow-up",
  arrowRight: "arrow-right",
  eye: "eye",
  eyeOff: "eye-off",
  type: "type",
  layers: "layers",
  scan: "scan",
  chevronUp: "chevron-up",
  chevronDown: "chevron-down",
  chevronRight: "chevron-right",
  check: "check",
  settings: "settings",
  devices: "cpu",
  cpu: "cpu",
  gpu: "gpu",
  memory: "memory-stick",
  unplug: "unplug",
  restore: "rotate-ccw",
  guide: "book-open",
  send: "send",
  attach: "paperclip",
  stop: "square",
  aiPanelClose: "panel-right-close",
  aiPanelOpen: "panel-right-open",
  // The two toolstrip icons are the prototype's own drawings (figure 2), not Lucide shapes.
  newSession: "prototype:new-session",
  deviceHost: "prototype:device-host",
  // The welcome page's SSH card, as figure 2 draws it.
  sshLock: "prototype:ssh-lock",
  // The two chat bubbles of the selection bar, as figure 5 draws them.
  askAi: "prototype:ask-ai",
  toChat: "prototype:to-chat",
  // The tick, the fold arrow and the page of the step rows, as figure 15 draws them.
  stepCheck: "prototype:step-check",
  stepChevron: "prototype:step-chevron",
  stepPage: "prototype:step-page",
  // The power mark of a request for the person to act, as figure 15 draws it.
  userAction: "prototype:user-action",
  // The question mark of an ask_user card, as figure 5 draws it.
  askUser: "prototype:ask-user",
  // Feedback result icons (DESIGN.md 3.6.5).
  minus: "minus",
  helpCircle: "help-circle",
  smile: "smile",
  meh: "meh",
  frown: "frown",
  // Todo list actions (execute now).
  play: "play",
  // Bottom panel dock controls (ADR-0071 D2).
  moreH: "more-horizontal",
  maximize: "maximize-2",
  columns: "columns-2",
} as const;

export const SHAPES: Record<keyof typeof LUCIDE_NAMES, readonly Shape[]> = {
  edit: [
    ["path", {"d":"M13 21h8"}],
    ["path", {"d":"M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"}],
  ],
  close: [
    ["path", {"d":"M18 6 6 18"}],
    ["path", {"d":"m6 6 12 12"}],
  ],
  warning: [
    ["path", {"d":"m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"}],
    ["path", {"d":"M12 9v4"}],
    ["path", {"d":"M12 17h.01"}],
  ],
  trash: [
    ["path", {"d":"M10 11v6"}],
    ["path", {"d":"M14 11v6"}],
    ["path", {"d":"M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"}],
    ["path", {"d":"M3 6h18"}],
    ["path", {"d":"M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"}],
  ],
  panelClose: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
    ["path", {"d":"M9 3v18"}],
    ["path", {"d":"m16 15-3-3 3-3"}],
  ],
  panelOpen: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
    ["path", {"d":"M9 3v18"}],
    ["path", {"d":"m14 9 3 3-3 3"}],
  ],
  serial: [
    ["path", {"d":"M17 19a1 1 0 0 1-1-1v-2a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a1 1 0 0 1-1 1z"}],
    ["path", {"d":"M17 21v-2"}],
    ["path", {"d":"M19 14V6.5a1 1 0 0 0-7 0v11a1 1 0 0 1-7 0V10"}],
    ["path", {"d":"M21 21v-2"}],
    ["path", {"d":"M3 5V3"}],
    ["path", {"d":"M4 10a2 2 0 0 1-2-2V6a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2a2 2 0 0 1-2 2z"}],
    ["path", {"d":"M7 5V3"}],
  ],
  ssh: [
    ["path", {"d":"m7 11 2-2-2-2"}],
    ["path", {"d":"M11 13h4"}],
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2","ry":"2"}],
  ],
  localTab: [
    ["path", {"d":"m7 11 2-2-2-2"}],
    ["path", {"d":"M11 13h4"}],
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2","ry":"2"}],
  ],
  terminal: [
    ["path", {"d":"M12 19h8"}],
    ["path", {"d":"m4 17 6-6-6-6"}],
  ],
  search: [
    ["path", {"d":"m21 21-4.34-4.34"}],
    ["circle", {"cx":"11","cy":"11","r":"8"}],
  ],
  copy: [
    ["rect", {"width":"14","height":"14","x":"8","y":"8","rx":"2","ry":"2"}],
    ["path", {"d":"M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"}],
  ],
  thumbsUp: [
    ["path", {"d":"M7 10v12"}],
    ["path", {"d":"M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"}],
  ],
  thumbsDown: [
    ["path", {"d":"M17 14V2"}],
    ["path", {"d":"M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z"}],
  ],
  flag: [
    ["path", {"d":"M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z"}],
    ["path", {"d":"M4 22v-7"}],
  ],
  upload: [
    ["path", {"d":"M12 3v12"}],
    ["path", {"d":"m17 8-5-5-5 5"}],
    ["path", {"d":"M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"}],
  ],
  download: [
    ["path", {"d":"M12 15V3"}],
    ["path", {"d":"M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"}],
    ["path", {"d":"m7 10 5 5 5-5"}],
  ],
  paste: [
    ["path", {"d":"M11 14h10"}],
    ["path", {"d":"M16 4h2a2 2 0 0 1 2 2v1.344"}],
    ["path", {"d":"m17 18 4-4-4-4"}],
    ["path", {"d":"M8 4H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 1.793-1.113"}],
    ["rect", {"x":"8","y":"2","width":"8","height":"4","rx":"1"}],
  ],
  selectAll: [
    ["path", {"d":"M14 21h1"}],
    ["path", {"d":"M14 3h1"}],
    ["path", {"d":"M19 3a2 2 0 0 1 2 2"}],
    ["path", {"d":"M21 14v1"}],
    ["path", {"d":"M21 19a2 2 0 0 1-2 2"}],
    ["path", {"d":"M21 9v1"}],
    ["path", {"d":"M3 14v1"}],
    ["path", {"d":"M3 9v1"}],
    ["path", {"d":"M5 21a2 2 0 0 1-2-2"}],
    ["path", {"d":"M5 3a2 2 0 0 0-2 2"}],
    ["path", {"d":"M7 12h10"}],
    ["path", {"d":"M7 16h6"}],
    ["path", {"d":"M7 8h8"}],
    ["path", {"d":"M9 21h1"}],
    ["path", {"d":"M9 3h1"}],
  ],
  clearScreen: [
    ["path", {"d":"M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0 0 1 0 2.828L12.834 21"}],
    ["path", {"d":"m5.082 11.09 8.828 8.828"}],
  ],
  plus: [
    ["path", {"d":"M5 12h14"}],
    ["path", {"d":"M12 5v14"}],
  ],
  clock: [
    ["circle", {"cx":"12","cy":"12","r":"10"}],
    ["path", {"d":"M12 6v6l4 2"}],
  ],
  history: [
    ["path", {"d":"M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"}],
    ["path", {"d":"M3 3v5h5"}],
    ["path", {"d":"M12 7v5l4 2"}],
  ],
  timeline: [
    ["path", {"d":"M3 4v16"}],
    ["path", {"d":"M8 6h10"}],
    ["path", {"d":"M6 12h9"}],
    ["path", {"d":"M11 18h7"}],
  ],
  arrowDown: [
    ["path", {"d":"M12 5v14"}],
    ["path", {"d":"m19 12-7 7-7-7"}],
  ],
  arrowUp: [
    ["path", {"d":"m5 12 7-7 7 7"}],
    ["path", {"d":"M12 19V5"}],
  ],
  arrowRight: [
    ["path", {"d":"M5 12h14"}],
    ["path", {"d":"m12 5 7 7-7 7"}],
  ],
  chevronUp: [
    ["path", {"d":"m18 15-6-6-6 6"}],
  ],
  chevronDown: [
    ["path", {"d":"m6 9 6 6 6-6"}],
  ],
  chevronRight: [
    ["path", {"d":"m9 18 6-6-6-6"}],
  ],
  check: [
    ["path", {"d":"M20 6 9 17l-5-5"}],
  ],
  settings: [
    ["path", {"d":"M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"}],
    ["circle", {"cx":"12","cy":"12","r":"3"}],
  ],
  devices: [
    ["path", {"d":"M12 20v2"}],
    ["path", {"d":"M12 2v2"}],
    ["path", {"d":"M17 20v2"}],
    ["path", {"d":"M17 2v2"}],
    ["path", {"d":"M2 12h2"}],
    ["path", {"d":"M2 17h2"}],
    ["path", {"d":"M2 7h2"}],
    ["path", {"d":"M20 12h2"}],
    ["path", {"d":"M20 17h2"}],
    ["path", {"d":"M20 7h2"}],
    ["path", {"d":"M7 20v2"}],
    ["path", {"d":"M7 2v2"}],
    ["rect", {"x":"4","y":"4","width":"16","height":"16","rx":"2"}],
    ["rect", {"x":"8","y":"8","width":"8","height":"8","rx":"1"}],
  ],
  cpu: [
    ["path", {"d":"M12 20v2"}],
    ["path", {"d":"M12 2v2"}],
    ["path", {"d":"M17 20v2"}],
    ["path", {"d":"M17 2v2"}],
    ["path", {"d":"M2 12h2"}],
    ["path", {"d":"M2 17h2"}],
    ["path", {"d":"M2 7h2"}],
    ["path", {"d":"M20 12h2"}],
    ["path", {"d":"M20 17h2"}],
    ["path", {"d":"M20 7h2"}],
    ["path", {"d":"M7 20v2"}],
    ["path", {"d":"M7 2v2"}],
    ["rect", {"x":"4","y":"4","width":"16","height":"16","rx":"2"}],
    ["rect", {"x":"8","y":"8","width":"8","height":"8","rx":"1"}],
  ],
  gpu: [
    ["path", {"d":"M2 21V3"}],
    ["path", {"d":"M2 5h18a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H2"}],
    ["path", {"d":"M7 17v3a1 1 0 0 0 1 1h5a1 1 0 0 0 1-1v-3"}],
    ["circle", {"cx":"16","cy":"11","r":"2"}],
    ["circle", {"cx":"8","cy":"11","r":"2"}],
  ],
  memory: [
    ["path", {"d":"M6 19v-3"}],
    ["path", {"d":"M10 19v-3"}],
    ["path", {"d":"M14 19v-3"}],
    ["path", {"d":"M18 19v-3"}],
    ["path", {"d":"M8 11V9"}],
    ["path", {"d":"M16 11V9"}],
    ["path", {"d":"M12 11V9"}],
    ["path", {"d":"M2 15h20"}],
    ["path", {"d":"M2 7a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v1.1a2 2 0 0 0 0 3.837V17a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-5.1a2 2 0 0 0 0-3.837Z"}],
  ],
  unplug: [
    ["path", {"d":"m19 5 3-3"}],
    ["path", {"d":"m2 22 3-3"}],
    ["path", {"d":"M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z"}],
    ["path", {"d":"M7.5 13.5 10 11"}],
    ["path", {"d":"M10.5 16.5 13 14"}],
    ["path", {"d":"m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z"}],
  ],
  restore: [
    ["path", {"d":"M3 12a9 9 0 1 0 3-6.7L3 8"}],
    ["path", {"d":"M3 3v5h5"}],
  ],
  guide: [
    ["path", {"d":"M12 7v14"}],
    ["path", {"d":"M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"}],
  ],
  newSession: [
    ["rect", {"x":"2","y":"3","width":"20","height":"14","rx":"2"}],
    ["path", {"d":"M8 21h8"}],
    ["path", {"d":"M12 17v4"}],
    ["path", {"d":"m8 8 3 3-3 3"}],
    ["path", {"d":"M13 14h4"}],
  ],
  deviceHost: [
    ["rect", {"x":"2","y":"7","width":"20","height":"12","rx":"2"}],
    ["path", {"d":"M6 11v4"}],
    ["path", {"d":"M10 11v4"}],
    ["circle", {"cx":"17","cy":"13","r":"1.5"}],
  ],
  sshLock: [
    ["rect", {"x":"3","y":"11","width":"18","height":"10","rx":"2"}],
    ["path", {"d":"M7 11V7a5 5 0 0 1 10 0v4"}],
  ],
  askAi: [
    ["path", {"d":"M7.9 20A9 9 0 1 0 4 16.1L2 22l5.9-2z"}],
  ],
  toChat: [
    ["path", {"d":"M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"}],
  ],
  stepCheck: [
    ["path", {"d":"M20 6 9 17l-5-5"}],
  ],
  stepChevron: [
    ["path", {"d":"m9 6 6 6-6 6"}],
  ],
  stepPage: [
    ["path", {"d":"M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"}],
    ["path", {"d":"M14 3v5h5"}],
  ],
  userAction: [
    ["path", {"d":"M12 2v10"}],
    ["path", {"d":"M18.4 6.6a9 9 0 1 1-12.77.04"}],
  ],
  askUser: [
    ["path", {"d":"M7.9 20A9 9 0 1 0 4 16.1L2 22Z"}],
    ["path", {"d":"M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"}],
    ["path", {"d":"M12 17h.01"}],
  ],
  eye: [
    ["path", {"d":"M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"}],
    ["circle", {"cx":"12","cy":"12","r":"3"}],
  ],
  eyeOff: [
    ["path", {"d":"M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49"}],
    ["path", {"d":"M14.084 14.158a3 3 0 0 1-4.242-4.242"}],
    ["path", {"d":"M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"}],
    ["path", {"d":"m2 2 20 20"}],
  ],
  type: [
    ["path", {"d":"M12 4v16"}],
    ["path", {"d":"M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2"}],
    ["path", {"d":"M9 20h6"}],
  ],
  layers: [
    ["path", {"d":"M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.84z"}],
    ["path", {"d":"M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.66 0l8.6-3.91A1 1 0 0 0 22 12"}],
    ["path", {"d":"M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.66 0l8.6-3.91A1 1 0 0 0 22 17"}],
  ],
  scan: [
    ["path", {"d":"M3 7V5a2 2 0 0 1 2-2h2"}],
    ["path", {"d":"M17 3h2a2 2 0 0 1 2 2v2"}],
    ["path", {"d":"M21 17v2a2 2 0 0 1-2 2h-2"}],
    ["path", {"d":"M7 21H5a2 2 0 0 1-2-2v-2"}],
  ],
  send: [
    ["path", {"d":"M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.5.5 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"}],
    ["path", {"d":"m21.854 2.147-10.94 10.939"}],
  ],
  attach: [
    ["path", {"d":"m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"}],
  ],
  stop: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
  ],
  aiPanelClose: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
    ["path", {"d":"M15 3v18"}],
    ["path", {"d":"m8 9 3 3-3 3"}],
  ],
  aiPanelOpen: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
    ["path", {"d":"M15 3v18"}],
    ["path", {"d":"m10 15-3-3 3-3"}],
  ],
  minus: [
    ["path", {"d":"M5 12h14"}],
  ],
  helpCircle: [
    ["circle", {"cx":"12","cy":"12","r":"10"}],
    ["path", {"d":"M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"}],
    ["path", {"d":"M12 17h.01"}],
  ],
  smile: [
    ["circle", {"cx":"12","cy":"12","r":"10"}],
    ["path", {"d":"M8 14s1.5 2 4 2 4-2 4-2"}],
    ["line", {"x1":"9","y1":"9","x2":"9.01","y2":"9"}],
    ["line", {"x1":"15","y1":"9","x2":"15.01","y2":"9"}],
  ],
  meh: [
    ["circle", {"cx":"12","cy":"12","r":"10"}],
    ["line", {"x1":"8","y1":"15","x2":"16","y2":"15"}],
    ["line", {"x1":"9","y1":"9","x2":"9.01","y2":"9"}],
    ["line", {"x1":"15","y1":"9","x2":"15.01","y2":"9"}],
  ],
  frown: [
    ["circle", {"cx":"12","cy":"12","r":"10"}],
    ["path", {"d":"M16 16s-1.5-2-4-2-4 2-4 2"}],
    ["line", {"x1":"9","y1":"9","x2":"9.01","y2":"9"}],
    ["line", {"x1":"15","y1":"9","x2":"15.01","y2":"9"}],
  ],
  play: [
    ["polygon", {"points":"6 3 20 12 6 21 6 3"}],
  ],
  moreH: [
    ["circle", {"cx":"12","cy":"12","r":"1"}],
    ["circle", {"cx":"19","cy":"12","r":"1"}],
    ["circle", {"cx":"5","cy":"12","r":"1"}],
  ],
  maximize: [
    ["polyline", {"points":"15 3 21 3 21 9"}],
    ["polyline", {"points":"9 21 3 21 3 15"}],
    ["line", {"x1":"21","x2":"14","y1":"3","y2":"10"}],
    ["line", {"x1":"3","x2":"10","y1":"21","y2":"14"}],
  ],
  columns: [
    ["rect", {"width":"18","height":"18","x":"3","y":"3","rx":"2"}],
    ["path", {"d":"M12 3v18"}],
  ],
};

