import { mount } from 'svelte';
import Wheel from './Wheel.svelte';
import { loadFirstLanguage } from '../lib/i18n';

const target = document.getElementById('wheel');
if (target) {
  void loadFirstLanguage().then((firstLanguage) => mount(Wheel, { target, props: { firstLanguage } }));
}
