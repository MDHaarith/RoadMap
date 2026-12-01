<script lang="ts">
  // First launch, full window: who the learner is, why they came, then an AI. Everyone sees every page.
  import { onDestroy } from 'svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api } from '../lib/api';
  import { appState, aiProblem, message, refreshConfig } from '../lib/state.svelte';
  import { openProviders, serviceName } from '../components/ProviderDialog.svelte';
  import BusyLabel from '../components/BusyLabel.svelte';
  import Icon from '../components/Icon.svelte';
  const WORK = ['Student', 'Software developer', 'Engineer', 'Designer', 'Business owner', 'Teacher', 'Researcher', 'Tradesperson', 'Something else'];
  const WHY = ['Learn a skill for my job', 'Change careers', 'Build a project', 'Study for a course or exam', 'Start a business', 'Just curious'];
  // The sign-ins OpenCode can finish in a browser (src/local_ai.rs OPENCODE_SIGN_INS), then any other provider.
  const SERVICES = [
    { id: 'opencode', name: 'OpenCode account', note: 'Free models. No payment needed.', tag: 'Recommended' },
    { id: 'openai', name: 'ChatGPT', note: 'Use your ChatGPT Plus or Pro plan.' },
    { id: 'github-copilot', name: 'GitHub Copilot', note: 'Use your Copilot plan.' },
    { id: 'xai', name: 'SuperGrok', note: 'Use your SuperGrok plan.' },
    { id: 'other', name: 'Another provider', note: 'An API key, Claude Code, Ollama or a direct ChatGPT sign-in.' }
  ];
  const PAGES = ['What do you do?', 'What brings you to Roadmap?', 'Connect an AI'];
  let page = $state(0), dir = $state(1), work = $state(''), picked = $state<string[]>([]), error = $state(''), busy = $state(false);
  // Saved only at the end: the server ends the intro once a profile exists, so a settings refresh before then would close it.
  async function finish(model?: string) {
    busy = true; error = '';
    try {
      if (model) { await api('PUT', 'api/settings', { base: 'opencode', model, small: '', key: '' }); await refreshConfig(); }
      await api('PUT', 'api/profile', { work, why: picked.join('; ') });
      appState.config.intro = false;
    } catch (e) { error = message(e); } finally { busy = false; }
  }
  // OpenCode runs hidden; it is downloaded on its own the first time this page shows.
  type Status = { installed: boolean; signed_in: { id: string; name: string }[]; model: string };
  let status = $state<Status | null>(null), installing = $state(false), service = $state('opencode'), startBase = '', startOk = false;
  const signed = (id: string) => status?.signed_in.find(s => s.id === id);
  async function check() {
    error = '';
    try { status = await api<Status>('GET', 'api/opencode/status'); } catch (e) { error = message(e); }
  }
  async function prepare() {
    startBase = appState.config.base ?? ''; startOk = !aiProblem();
    if (startOk && startBase !== 'opencode') service = 'other';
    if (!status) await check();
    if (status && !status.installed && !installing) {
      installing = true;
      try { await api('POST', 'api/opencode/install'); appState.config.opencode = true; await check(); } catch (e) { error = message(e); } finally { installing = false; }
    }
    if (!startOk || startBase === 'opencode') service = SERVICES.find(s => signed(s.id))?.id ?? service;
  }
  // One sign-in at a time: OpenCode gives a page and a code; the page tells it when the learner is done.
  let attempt = $state<{ id: string; attempt: string; url: string; code: string } | null>(null), starting = $state(false), timer = 0;
  const open = (url: string) => void openUrl(url).catch(e => error = message(e));
  async function signIn(id: string) {
    cancel(); starting = true; error = '';
    try {
      const a = await api<{ attempt: string; url: string; code: string }>('POST', 'api/opencode/login', { id });
      attempt = { id, ...a }; open(a.url);
      timer = window.setInterval(() => void poll(), 2000);
    } catch (e) { error = message(e); } finally { starting = false; }
  }
  async function poll() {
    const a = attempt;
    if (!a) return;
    try {
      const s = await api<{ status: string; message?: string }>('POST', 'api/opencode/login/status', { id: a.id, attempt: a.attempt });
      if (attempt !== a || s.status === 'pending') return;
      stopPolling(); attempt = null;
      if (s.status === 'complete') await check(); else error = s.message || 'The sign-in did not finish. Try again.';
    } catch (e) { stopPolling(); attempt = null; error = message(e); }
  }
  function stopPolling() { clearInterval(timer); timer = 0; }
  function cancel() {
    const a = attempt;
    stopPolling(); attempt = null;
    if (a) void api('POST', 'api/opencode/login/cancel', { id: a.id, attempt: a.attempt }).catch(() => {});
  }
  onDestroy(cancel);
  function pick(id: string) { if (attempt && attempt.id !== id) cancel(); service = id; error = ''; }
  // Another provider counts once the dialog leaves a working AI: a new one, or the one that already worked.
  let otherReady = $derived(service === 'other' && !aiProblem() && (startOk || appState.config.base !== startBase));
  let chosen = $derived(service === 'other' ? undefined : signed(service));
  let ready = $derived(page < 2 || (service === 'other' ? otherReady : !!chosen));
  function next() {
    if (!ready || busy) return;
    if (page < 2) { dir = 1; page++; error = ''; if (page === 2) void prepare(); }
    else void finish(chosen && status?.model);
  }
  function back() { if (page > 0) { dir = -1; page--; error = ''; } }
  function keys(e: KeyboardEvent) {
    if (e.key === 'Enter' && !(e.target as Element).closest('button, a, input:not([type=radio]):not([type=checkbox]), textarea, dialog')) { e.preventDefault(); next(); }
  }
  const nameOf = (id: string) => SERVICES.find(s => s.id === id)?.name ?? id;
  // "opencode/deepseek-v4.1-flash-free" reads as "DeepSeek V4.1 Flash, free".
  const modelLabel = (m: string) => { const id = m.split('/').pop() ?? m, free = id.endsWith('-free'); return id.replace(/-free$/, '').split('-').map(w => w === 'deepseek' ? 'DeepSeek' : w[0].toUpperCase() + w.slice(1)).join(' ') + (free ? ', free' : ''); };
  // What signing in looks like, step by step; ChatGPT's page finishes by itself, the others show a code to type.
  const howTo = (id: string) => [id === 'openai' ? 'Open the ChatGPT sign-in page' : 'Open the sign-in page', id === 'openai' ? 'Sign in. The page closes by itself' : 'Enter the code shown here', 'Come back. Roadmap notices on its own'];
  let howStep = $derived(chosen ? 3 : attempt?.id === service ? 1 : 0);
</script>
<svelte:window onkeydown={keys} />
<div class="setup">
  <div class="setup-body">
    {#key page}
      <div class="setup-page" style:--dir={dir}>
        <p class="kicker">Step {page + 1} of {PAGES.length}</p>
        <h1>{PAGES[page]}</h1>
        <p class="sub">{page === 0 ? 'Roadmap picks examples and projects that fit you. Your answers stay on this computer.' : page === 1 ? 'Pick any that fit.' : 'Roadmap needs an AI to write your lessons and answer your questions.'}</p>
        {#if page === 0}
          <div class="opts two" role="radiogroup" aria-label={PAGES[0]}>{#each WORK as x}<label class="opt" class:on={work === x}><input type="radio" name="work" value={x} bind:group={work} /><span>{x}</span></label>{/each}</div>
        {:else if page === 1}
          <div class="opts two">{#each WHY as x}<label class="opt" class:on={picked.includes(x)}><input type="checkbox" value={x} bind:group={picked} /><span>{x}</span></label>{/each}</div>
        {:else}
          <div class="connect">
            <div class="opts" role="radiogroup" aria-label="AI service">{#each SERVICES as s}<label class="opt" class:on={service === s.id}><input type="radio" name="service" checked={service === s.id} onchange={() => pick(s.id)} /><span class="opt-text"><span>{s.name}</span><small>{s.note}</small></span>{#if s.id === 'other' ? otherReady : signed(s.id)}<span class="tag ok">{s.id === 'other' ? 'Connected' : 'Signed in'}</span>{:else if s.tag}<span class="tag">{s.tag}</span>{/if}</label>{/each}</div>
            <section class="detail" aria-live="polite">
              {#if service === 'other'}
                <h2>Another provider</h2>
                <p>{SERVICES[4].note}</p>
                {#if otherReady}<p class="state ok"><Icon name="check" /> Roadmap will use {serviceName(appState.config.base)}{appState.config.model ? `, ${appState.config.model}` : ''}.</p>{/if}
                <button type="button" class="btn secondary" onclick={openProviders}>{otherReady ? 'Change provider' : 'Choose a provider'}</button>
              {:else}
                {@const s = SERVICES.find(x => x.id === service)!}
                <h2>{s.name}</h2>
                <ol class="how">{#each howTo(service) as h, i}<li class:done={i < howStep} class:now={i === howStep}>{h}</li>{/each}</ol>
                {#if installing}<p class="state"><span class="spinner" aria-hidden="true"></span> Getting OpenCode ready. This happens once and takes about a minute.</p>
                {:else if !status}<p class="state">{#if !error}<span class="spinner" aria-hidden="true"></span> Checking…{/if}</p>
                {:else if chosen}<p class="state ok"><Icon name="check" /> Signed in. Roadmap will use {modelLabel(status.model)}.</p>
                {:else if attempt?.id === service}
                  {#if attempt.code}<p class="small">Enter this code on the page that opened:</p><p class="code">{attempt.code}</p>{:else}<p class="small">Finish signing in on the page that opened in your browser.</p>{/if}
                  <p class="state"><span class="spinner" aria-hidden="true"></span> Waiting for you to finish…</p>
                  <p class="row"><button type="button" class="btn secondary sm" onclick={() => open(attempt!.url)}>Open the page again</button><button type="button" class="btn ghost sm" onclick={cancel}>Cancel</button></p>
                {:else if !status.installed}<p class="state">OpenCode is not set up yet.</p>{#if !error}<button type="button" class="btn secondary sm" onclick={() => void prepare()}>Try again</button>{/if}
                {:else}<button type="button" class="btn" disabled={starting} onclick={() => void signIn(service)}><BusyLabel busy={starting} idle={`Sign in to ${s.name}`} label="Opening…" /></button>{/if}
                <p class="foot small muted">Connects through OpenCode, which runs in the background.</p>
              {/if}
            </section>
          </div>
        {/if}
        {#if error}<p class="err" role="alert">{error}{#if page === 2 && (!status || !status.installed)} <button type="button" class="link" onclick={() => void prepare()}>Try again</button>{/if}</p>{/if}
      </div>
    {/key}
  </div>
  <footer class="setup-foot">
    <button type="button" class="btn ghost" style:visibility={page === 0 ? "hidden" : null} onclick={back}>Back</button>
    <button type="button" class="btn" disabled={!ready || busy} title={ready ? '' : page === 2 ? `Sign in to ${nameOf(service)} first` : ''} onclick={next}><BusyLabel {busy} idle={page < 2 ? 'Next' : 'Start learning'} label="Saving…" /> <Icon name="arrow" /></button>
    <p class="foot-hint small muted" aria-live="polite">{page === 2 && !ready ? (service === 'other' ? 'Choose a provider to continue.' : `Sign in to ${nameOf(service)} to continue.`) : ''}</p>
    <div class="dots" aria-label={`Step ${page + 1} of ${PAGES.length}`}>{#each PAGES as _, i}<i class:on={i === page}></i>{/each}</div>
  </footer>
</div>
<style>
  .setup { position: fixed; inset: var(--top-h) 0 0; z-index: 20; display: grid; grid-template-rows: 1fr auto; background: var(--bg); overflow: auto; }
  .setup-body { display: grid; place-items: center; padding: var(--s7) var(--s6); }
  .setup-page { width: min(860px, 100%); animation: page-in var(--motion-slow) var(--motion-ease) both; }
  @keyframes page-in { from { opacity: 0; transform: translateX(calc(var(--dir) * 28px)); } }
  .kicker { justify-content: center; margin: 0 0 var(--s3); }
  .setup h1 { text-align: center; font-size: 26px; margin: 0; }
  .sub { text-align: center; color: var(--muted); margin: var(--s3) 0 var(--s7); }
  .opts { display: grid; gap: var(--s4); align-content: start; }
  .opts.two { grid-template-columns: repeat(2, 1fr); max-width: 640px; margin: 0 auto; }
  .opt { display: flex; align-items: center; gap: var(--s5); margin: 0; font-size: var(--t-lg); min-height: 48px; padding: 0 var(--s6); border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--surface); font-weight: 550; cursor: pointer; transition: border-color var(--motion-fast), background var(--motion-fast); }
  .opt:hover { border-color: var(--line-strong); }
  .opt:active { transform: scale(.995); }
  .opt-text { display: grid; gap: 1px; min-width: 0; }
  .opt-text small { font-size: var(--t-sm); font-weight: 400; color: var(--muted); }
  .connect .opt { min-height: 56px; }
  .opt.on { border-color: var(--accent); background: var(--accent-soft); }
  .opt input { appearance: none; flex: none; width: 18px; height: 18px; margin: 0; border: 1.5px solid var(--field-line); border-radius: 50%; display: grid; place-items: center; }
  .opt input[type=checkbox] { border-radius: 5px; }
  .opt input:checked { border-color: var(--accent); background: var(--accent); }
  .opt input:checked::after { content: ""; width: 8px; height: 5px; border: solid var(--on-accent); border-width: 0 0 2px 2px; transform: translateY(-1px) rotate(-45deg); }
  .opt input:focus-visible { outline: 2px solid var(--accent-ink); outline-offset: 2px; }
  .opt .tag { margin-left: auto; }
  .connect { display: grid; grid-template-columns: 1fr 1fr; gap: var(--s6); }
  .detail { padding: var(--s6) var(--s7); border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--bg-subtle); display: flex; flex-direction: column; align-items: flex-start; gap: var(--s4); }
  .detail h2 { margin: 0; font-size: var(--t-xl); }
  .detail p { margin: 0; }
  .how { list-style: none; margin: var(--s2) 0 var(--s3); padding: 0; display: grid; gap: var(--s4); counter-reset: how; }
  .how li { counter-increment: how; display: flex; align-items: center; gap: var(--s4); color: var(--muted); }
  .how li::before { content: counter(how); flex: none; width: 22px; height: 22px; display: grid; place-items: center; border-radius: 50%; border: 1px solid var(--line-strong); background: var(--surface); font-size: var(--t-xs); font-weight: 600; }
  .how li.now { color: var(--ink); font-weight: 550; }
  .how li.now::before { border-color: var(--accent); color: var(--accent-ink); }
  .how li.done::before { content: "✓"; border-color: var(--success); background: var(--success-soft); color: var(--success); }
  .detail .foot { margin-top: auto; padding-top: var(--s6); }
  .state { display: flex; align-items: center; gap: var(--s3); }
  .state.ok { color: var(--success); font-weight: 550; }
  .code { font: 650 28px/1.2 var(--mono); letter-spacing: .1em; user-select: all; }
  .spinner { width: 14px; height: 14px; border: 2px solid var(--line-strong); border-top-color: var(--accent); border-radius: 50%; animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .err { text-align: center; margin-top: var(--s6); }
  .setup-foot { display: grid; grid-template-columns: 1fr 1fr; align-items: center; gap: var(--s5) var(--s6); padding: var(--s6) var(--s6) var(--s7); }
  .setup-foot .btn:first-child { justify-self: end; grid-column: 1; }
  .setup-foot .btn:nth-child(2) { grid-column: 2; justify-self: start; min-width: 140px; justify-content: center; }
  .foot-hint { grid-column: 1 / -1; text-align: center; min-height: 1.4em; margin: 0; }
  .dots { grid-column: 1 / -1; display: flex; justify-content: center; gap: 8px; }
  .dots i { width: 7px; height: 7px; border-radius: 50%; background: var(--line-strong); transition: background var(--motion-enter); }
  .dots i.on { background: var(--accent); }
  @media (max-width: 640px) { .opts.two, .connect { grid-template-columns: 1fr; } }
  @media (prefers-reduced-motion: reduce) { .spinner, .setup-page { animation: none; } .opt:active { transform: none; } }
</style>
