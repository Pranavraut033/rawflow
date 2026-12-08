// SPDX-License-Identifier: GPL-3.0-or-later
// Runs before the bundle (S10 §2.7.7): puts the theme class on <html> before the first paint.
// Settings.tsx keeps the localStorage copy ("rawflow.theme": system, light, dark or high-contrast) in step.
try {
  let theme = localStorage.getItem("rawflow.theme");
  if (theme !== "light" && theme !== "dark" && theme !== "high-contrast") {
    theme = matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
  }
  document.documentElement.classList.add("theme-" + theme);
} catch {
  // No storage: the default theme stays.
}
