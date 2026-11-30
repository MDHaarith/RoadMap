<script lang="ts" module>
  import type { DesignCheck as Result } from '../lib/types';
  // Kept per lesson while the app is open, like Check my work.
  const results = new Map<string, Result>();
</script>
<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { message } from '../lib/state.svelte';
  import { enc } from '../lib/format';
  import type { Course, Lesson, DesignCheck } from '../lib/types';
  import Formatted from './Formatted.svelte';
  import Waiting from './Waiting.svelte';
  import LoadError from './LoadError.svelte';
  import BusyLabel from './BusyLabel.svelte';
  let { c, l }: { c: Course; l: Lesson } = $props();
  const key = untrack(() => c.id + '/' + l.id);
  let busy = $state(false), error = $state(''), result = $state<DesignCheck | undefined>(results.get(key)), file = $state<File>();
  let input: HTMLInputElement;
  const ACCEPT = '.kicad_pcb,.kicad_sch,.stl,.fcstd,.dxf,.zip,.gbr,.ger,.gtl,.gbl,.gto,.gbo,.gts,.gbs,.gtp,.gbp,.gko,.gm1,.drl,.xln';
  const VERDICT = { ready: 'Ready to make', fix_first: 'Fix these first', rework: 'Needs rework' };
  const SEVERITY = { must: 'Must fix', should: 'Should fix', tip: 'Tip' };
  // Read as a data: URL, which is base64 already, so even a large file never goes through a JS string loop.
  const base64 = (f: File) => new Promise<string>((ok, no) => {
    const r = new FileReader();
    r.onload = () => ok(String(r.result).split(',')[1] ?? '');
    r.onerror = () => no(r.error);
    r.readAsDataURL(f);
  });
  async function check() {
    if (!file) return;
    if (file.size > 40 * 1024 * 1024) { error = 'That file is over 40 MB. Upload a smaller export.'; return; }
    busy = true; error = '';
    try {
      result = await api<DesignCheck>('POST', 'api/courses/' + enc(c.id) + '/design', { lesson: l.id, name: file.name, data: await base64(file) });
      results.set(key, result);
    } catch (e) { error = message(e); } finally { busy = false; }
  }
  function pick() {
    file = input.files?.[0];
    input.value = '';
    void check();
  }
</script>
<section class="design-check" aria-labelledby="design-check-title">
  <div class="row between"><h3 id="design-check-title">Check my design file</h3>
    <button type="button" class="btn secondary sm" disabled={busy} onclick={() => input.click()}><BusyLabel {busy} idle={result ? 'Check another file' : 'Choose a file'} label="Reading your file…" /></button>
    <input bind:this={input} type="file" accept={ACCEPT} hidden onchange={pick} />
  </div>
  <p class="small">KiCad board or schematic, STL, FreeCAD .FCStd, DXF, Gerber or drill files, or a .zip of Gerbers. The app reads the file on this computer and sends only the numbers it found (sizes, widths, counts, nets) to your AI service, never the file.</p>
  {#if busy}<Waiting skeleton="text" inline title="Checking {file?.name}" hint="usually under a minute" />{/if}
  {#if error}<LoadError what="The file could not be checked." {error} retry={() => void check()} />{/if}
  {#if result && !busy}
    <div class="note" class:ok={result.verdict === 'ready'} class:warn={result.verdict === 'rework'}>
      <strong>{VERDICT[result.verdict]}</strong> <span class="small">{result.name} · {result.format}</span>
      <p><Formatted text={result.summary} /></p>
      {#if result.issues.length}<ol class="issues">{#each result.issues as x}
        <li class={x.severity}><span class="sev">{SEVERITY[x.severity]}</span>{#if x.where}<b>{x.where}</b>{/if}<p><Formatted text={x.problem} /></p><p class="fix"><strong>Fix:</strong> <Formatted text={x.fix} /></p></li>
      {/each}</ol>{/if}
      {#if result.good.length}<p><strong>Done well</strong></p><ul>{#each result.good as g}<li><Formatted text={g} /></li>{/each}</ul>{/if}
      <details><summary>What the app read from the file</summary>
        {#if result.problems.length}<p><strong>Found for certain</strong></p><ul>{#each result.problems as p}<li>{p}</li>{/each}</ul>{/if}
        <dl>{#each result.facts as f}<dt>{f.label}</dt><dd>{f.value}</dd>{/each}</dl>
      </details>
    </div>
  {/if}
</section>

<style>
  .issues { display: grid; gap: var(--s4); padding: 0; margin: var(--s4) 0; list-style: none; }
  .issues li { padding-left: var(--s4); border-left: 3px solid var(--line-strong); }
  .issues li.must { border-left-color: var(--danger); }
  .issues li.should { border-left-color: var(--warn); }
  .issues p { margin: 2px 0 0; }
  .sev { margin-right: var(--s3); font-size: var(--t-xs); font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--muted); }
  .must .sev { color: var(--danger); }
  .fix { color: var(--ink-2); }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px var(--s4); margin: var(--s3) 0 0; font-size: var(--t-sm); }
  dt { color: var(--muted); }
  dd { margin: 0; color: var(--ink); overflow-wrap: anywhere; }
  @media (max-width: 560px) { dl { grid-template-columns: 1fr; } dd { margin-bottom: var(--s3); } }
</style>
