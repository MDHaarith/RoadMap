import { mount } from 'svelte';
import App from './App.svelte';
import '@fontsource-variable/fraunces';
import './app.css';
import { api } from './lib/api';

// Errors no screen caught go to crash.log, and to the crash reports when statistics are on. At most 20 per run.
let reported = 0;
function report(e: unknown) {
  if (reported++ >= 20) return;
  const err = e instanceof Error ? e : new Error(String(e));
  api('POST', 'api/crash', { message: err.message, stack: err.stack ?? '' }).catch(() => {});
}
addEventListener('error', e => report(e.error ?? e.message));
addEventListener('unhandledrejection', e => report(e.reason));

mount(App, { target: document.getElementById('app')! });
