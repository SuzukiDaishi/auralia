import './styles.css';
import App from './App.svelte';
import { mount } from 'svelte';

const automationWindow = window as Window & { __auraliaAutomationErrors?: string[] };
automationWindow.__auraliaAutomationErrors = [];
window.addEventListener('error', (event) => {
  automationWindow.__auraliaAutomationErrors?.push(event.message);
});
window.addEventListener('unhandledrejection', (event) => {
  automationWindow.__auraliaAutomationErrors?.push(String(event.reason));
});

if ('__TAURI__' in window) {
  void import('@wdio/tauri-plugin');
}

mount(App, { target: document.getElementById('app')! });
