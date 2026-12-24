import { mount } from 'svelte';
import Wheel from './Wheel.svelte';

const target = document.getElementById('wheel');
if (target) mount(Wheel, { target });
