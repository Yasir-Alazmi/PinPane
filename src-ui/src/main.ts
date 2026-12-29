import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { loadFirstLanguage } from './lib/i18n';

// Apply cached theme preference immediately before first Svelte mount to prevent FOUC
try {
  const saved = localStorage.getItem('pinpane-theme');
  const prefersDark =
    typeof window !== 'undefined' &&
    window.matchMedia('(prefers-color-scheme: dark)').matches;
  const resolvedDark =
    saved === 'dark' ? true : saved === 'light' ? false : prefersDark || saved === null;
  document.documentElement.classList.toggle('dark', resolvedDark);
  document.documentElement.classList.toggle('light', !resolvedDark);
  document.documentElement.dataset.theme = resolvedDark ? 'dark' : 'light';
} catch {
  // Ignore storage restrictions
}

const target = document.getElementById('app');
if (target) {
  void loadFirstLanguage().then((firstLanguage) => mount(App, { target, props: { firstLanguage } }));
}
