<script lang="ts">
  // Draws diagrams, data-structure players and Python traces from data alone: the AI never lays out or styles them.
  // Diagrams and graph-shaped frames are laid out by dagre; a trace steps through the app's own run of the code.
  import dagre from '@dagrejs/dagre';
  import { flip } from 'svelte/animate';
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { message } from '../lib/state.svelte';
  import { highlight } from '../lib/highlight';
  import type { ChartColor, TraceRun, Visual, VisualEdge } from '../lib/types';
  import { NAMED } from './Viz.svelte';
  import Formatted from './Formatted.svelte';
  import BusyLabel from './BusyLabel.svelte';
  import LoadError from './LoadError.svelte';
  let { visual }: { visual: Visual } = $props();
  const uid = $props.id();
  const still = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
  const tint = (c?: ChartColor) => (c ? NAMED[c as Exclude<ChartColor, ''>] : undefined);
  // Width of a label in px at the node font size; dagre needs sizes before anything is drawn.
  const width = (s: string, px = 7.4) => s.length * px;
  const kind = $derived(visual.kind);
  const isDiagram = $derived(['flowchart', 'class', 'er', 'state', 'architecture'].includes(kind));

  type Spec = { id: string; label: string; shape?: string; fields?: string[]; group?: string };
  type Pt = { x: number; y: number };
  function smooth(p: Pt[]) {
    if (p.length < 3) return p.map((q, i) => `${i ? 'L' : 'M'}${q.x},${q.y}`).join('');
    let d = `M${p[0].x},${p[0].y}`;
    for (let i = 1; i < p.length - 1; i++) d += `Q${p[i].x},${p[i].y} ${(p[i].x + p[i + 1].x) / 2},${(p[i].y + p[i + 1].y) / 2}`;
    return d + `L${p[p.length - 1].x},${p[p.length - 1].y}`;
  }
  function layout(nodes: Spec[], edges: VisualEdge[], dir: 'TB' | 'LR', round = false, tree = false) {
    const g = new dagre.graphlib.Graph({ multigraph: true, compound: true });
    g.setGraph({ rankdir: dir, nodesep: 28, ranksep: 46, marginx: 12, marginy: 26 });
    g.setDefaultEdgeLabel(() => ({}));
    for (const n of nodes) {
      const fields = n.fields ?? [];
      let w = Math.max(round ? 40 : 60, width(n.label) + 28, ...fields.map(f => width(f, 6.8) + 24));
      let h = fields.length ? 36 + fields.length * 18 : 40;
      if (n.shape === 'diamond') { w *= 1.35; h = 60; }
      if (n.shape === 'circle' || round) h = w = Math.max(w, 40);
      g.setNode(n.id, { width: w, height: h });
      if (n.group) { g.setNode('group:' + n.group, {}); g.setParent(n.id, 'group:' + n.group); }
    }
    edges.forEach((e, i) => g.setEdge(e.from, e.to, { label: e.label, width: e.label ? width(e.label, 6.6) + 10 : 0, height: e.label ? 18 : 0 }, 'e' + i));
    dagre.layout(g);
    const boxes = nodes.map(n => { const p = g.node(n.id); return { ...n, x: p.x, y: p.y, w: p.width, h: p.height }; });
    const groups = g.nodes().filter(id => id.startsWith('group:')).map(id => { const p = g.node(id); return { name: id.slice(6), x: p.x - p.width / 2, y: p.y - p.height / 2, w: p.width, h: p.height }; });
    const lines = edges.map((e, i) => { const p = g.edge({ v: e.from, w: e.to, name: 'e' + i }); return { key: e.from + '>' + e.to + i, d: smooth(p.points ?? []), label: e.label, x: p.x ?? 0, y: p.y ?? 0 }; });
    const size = g.graph();
    if (tree) return ordered(boxes, edges, lines, size.height ?? 0);
    return { boxes, groups, lines, w: size.width ?? 0, h: size.height ?? 0 };
  }
  // Dagre swaps children to cut crossings, but a tree's left and right mean something (a search tree), so
  // keep dagre's rows and place children in the order their edges were given: leaves in slots, parents centred.
  function ordered(boxes: (Spec & { x: number; y: number; w: number; h: number })[], edges: VisualEdge[], lines: { key: string; d: string; label: string; x: number; y: number }[], h: number) {
    const step = Math.max(40, ...boxes.map(b => b.w)) + 28;
    const at = new Map(boxes.map(b => [b.id, b]));
    const placed = new Set<string>();
    let slot = 0;
    const place = (id: string): number => {
      placed.add(id);
      const b = at.get(id)!;
      const kids = edges.filter(e => e.from === id && !placed.has(e.to)).map(e => place(e.to));
      b.x = kids.length ? (kids[0] + kids[kids.length - 1]) / 2 : 12 + step / 2 + step * slot++;
      return b.x;
    };
    const hasParent = new Set(edges.map(e => e.to));
    for (const b of boxes) if (!hasParent.has(b.id) && !placed.has(b.id)) place(b.id);
    for (const b of boxes) if (!placed.has(b.id)) place(b.id);
    lines = edges.map((e, i) => {
      const a = at.get(e.from)!, c = at.get(e.to)!;
      return { ...lines[i], d: `M${a.x},${a.y + a.h / 2}L${c.x},${c.y - c.h / 2}`, x: (a.x + c.x) / 2, y: (a.y + c.y) / 2 };
    });
    return { boxes, groups: [], lines, w: 24 + step * slot, h };
  }
  const diagram = $derived(isDiagram ? layout(visual.nodes, visual.edges, kind === 'state' || kind === 'architecture' ? 'LR' : 'TB') : null);

  // Sequence: participants in columns, messages top to bottom in order.
  const seq = $derived.by(() => {
    if (kind !== 'sequence') return null;
    const col = Math.max(130, ...visual.nodes.map(n => width(n.label) + 32), ...visual.edges.map(e => Math.min(width(e.label, 6.6) + 24, 260)));
    const at = new Map(visual.nodes.map((n, i) => [n.id, col / 2 + i * col]));
    return { col, at, w: col * visual.nodes.length, h: 70 + visual.edges.length * 42 };
  });

  // Players and traces step through frames.
  let run = $state<TraceRun | undefined>(untrack(() => visual.run));
  let frame = $state(0), playing = $state(false), busy = $state(false), error = $state('');
  const total = $derived(kind === 'trace' ? run?.steps.length ?? 0 : visual.frames.length);
  const last = $derived(frame >= total - 1);
  $effect(() => {
    if (!playing) return;
    const t = setInterval(() => { if (frame >= total - 1) playing = false; else frame++; }, kind === 'trace' ? 700 : 1100);
    return () => clearInterval(t);
  });
  function play() {
    if (!playing && last) frame = 0;
    playing = !playing;
  }
  const go = (n: number) => { playing = false; frame = Math.max(0, Math.min(total - 1, n)); };

  const cur = $derived(visual.frames[frame]);
  const marks = $derived(new Map(cur?.marks.map(m => [m.id, tint(m.color)])));
  const pointers = $derived.by(() => {
    const m = new Map<string, string[]>();
    for (const p of cur?.pointers ?? []) m.set(p.at, [...(m.get(p.at) ?? []), p.name]);
    return m;
  });
  const graphKind = $derived(kind === 'list' || kind === 'tree' || kind === 'graph');
  // Every frame laid out up front, so the box keeps one size and nodes glide between frames.
  const frames = $derived(graphKind ? visual.frames.map(f => layout(f.nodes, f.edges, kind === 'tree' ? 'TB' : 'LR', kind !== 'list', kind === 'tree')) : []);
  const box = $derived({ w: Math.max(0, ...frames.map(f => f.w)), h: Math.max(0, ...frames.map(f => f.h)) });

  // Trace
  const lines = $derived(visual.code.replace(/\n+$/, '').split('\n'));
  const step = $derived(run?.steps[frame]);
  const before = $derived.by(() => {
    const prev = run?.steps[frame - 1];
    return prev && step && prev.stack.length === step.stack.length ? new Map(prev.vars) : null;
  });
  const lineNote = $derived(visual.notes.find(n => n.line === step?.line)?.note ?? '');
  async function trace() {
    busy = true; error = '';
    try { run = await api<TraceRun>('POST', 'api/trace', { code: visual.code }); frame = 0; }
    catch (e) { error = message(e); } finally { busy = false; }
  }
  const label = $derived(`${visual.title || kind}: ${kind === 'trace' ? 'step through the code' : isDiagram || kind === 'sequence' ? `${visual.nodes.length} parts` : `${total} steps`}`);
</script>

{#snippet controls()}
  <div class="controls">
    <button type="button" class="btn secondary sm" disabled={frame === 0} onclick={() => go(frame - 1)}>Back</button>
    <button type="button" class="btn sm" onclick={play}>{playing ? 'Pause' : last ? 'Replay' : 'Play'}</button>
    <button type="button" class="btn secondary sm" disabled={last} onclick={() => go(frame + 1)}>Next</button>
    <input type="range" min="0" max={Math.max(0, total - 1)} value={frame} oninput={e => go(+e.currentTarget.value)} aria-label="Step" />
    <span class="count">Step {frame + 1} of {total}</span>
  </div>
{/snippet}

{#snippet shape(b: { label: string; shape?: string; fields?: string[]; w: number; h: number }, fill?: string)}
  {@const w = b.w}{@const h = b.h}
  {#if b.fields?.length}
    <rect class="node" x={-w / 2} y={-h / 2} width={w} height={h} rx="6" />
    <text class="title" y={-h / 2 + 22} text-anchor="middle">{b.label}</text>
    <line class="rule" x1={-w / 2} x2={w / 2} y1={-h / 2 + 32} y2={-h / 2 + 32} />
    {#each b.fields as f, i}<text class="field" x={-w / 2 + 12} y={-h / 2 + 50 + i * 18}>{f}</text>{/each}
  {:else}
    {#if b.shape === 'diamond'}<polygon class="node" points="0,{-h / 2} {w / 2},0 0,{h / 2} {-w / 2},0" style:fill-opacity={fill ? 0.18 : null} style:fill style:stroke={fill} />
    {:else if b.shape === 'circle'}<ellipse class="node" rx={w / 2} ry={h / 2} style:fill-opacity={fill ? 0.18 : null} style:fill style:stroke={fill} />
    {:else if b.shape === 'cylinder'}<path class="node" d="M{-w / 2},{-h / 2 + 6}a{w / 2},6 0 0 0 {w},0a{w / 2},6 0 0 0 {-w},0v{h - 12}a{w / 2},6 0 0 0 {w},0v{12 - h}" />
    {:else}<rect class="node" x={-w / 2} y={-h / 2} width={w} height={h} rx={b.shape === 'round' ? h / 2 : 6} style:fill-opacity={fill ? 0.18 : null} style:fill style:stroke={fill} />{/if}
    <text class="label" text-anchor="middle" dy="4.5">{b.label}</text>
  {/if}
{/snippet}

{#snippet edges(ls: { key: string; d: string; label: string; x: number; y: number }[])}
  {#each ls as l (l.key)}
    <path class="edge" d={l.d} marker-end="url(#{uid}-arrow)" />
    {#if l.label}<g transform="translate({l.x},{l.y})"><rect class="edge-bg" x={-(width(l.label, 6.6) + 10) / 2} y="-9" width={width(l.label, 6.6) + 10} height="18" rx="4" /><text class="edge-label" text-anchor="middle" dy="4">{l.label}</text></g>{/if}
  {/each}
{/snippet}

<figure class="visual" aria-label={label}>
  {#if visual.title}<figcaption><strong>{visual.title}</strong></figcaption>{/if}
  <svg class="defs" width="0" height="0" aria-hidden="true"><defs><marker id="{uid}-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0L10,5L0,10z" class="arrow" /></marker></defs></svg>

  {#if diagram}
    <div class="scroll"><svg width={diagram.w} height={diagram.h} viewBox="0 0 {diagram.w} {diagram.h}" role="img" aria-label={label}>
      {#each diagram.groups as g}<rect class="group" x={g.x} y={g.y} width={g.w} height={g.h} rx="10" /><text class="group-label" x={g.x + 8} y={g.y - 7}>{g.name}</text>{/each}
      {@render edges(diagram.lines)}
      {#each diagram.boxes as b (b.id)}<g transform="translate({b.x},{b.y})">{@render shape(b)}</g>{/each}
    </svg></div>
  {:else if seq}
    <div class="scroll"><svg width={seq.w} height={seq.h} viewBox="0 0 {seq.w} {seq.h}" role="img" aria-label={label}>
      {#each visual.nodes as n}{@const x = seq.at.get(n.id) ?? 0}
        <line class="life" x1={x} x2={x} y1="36" y2={seq.h - 6} />
        <g transform="translate({x},20)">{@render shape({ label: n.label, w: Math.min(seq.col - 16, width(n.label) + 28), h: 32 })}</g>
      {/each}
      {#each visual.edges as e, k}{@const a = seq.at.get(e.from) ?? 0}{@const b = seq.at.get(e.to) ?? 0}{@const y = 66 + k * 42}
        {#if a === b}<path class="edge" d="M{a},{y - 8}h34v16h-32" marker-end="url(#{uid}-arrow)" /><text class="edge-label" x={a + 40} y={y + 4}>{e.label}</text>
        {:else}<path class="edge" d="M{a},{y}L{b},{y}" marker-end="url(#{uid}-arrow)" /><text class="edge-label" x={(a + b) / 2} y={y - 7} text-anchor="middle">{e.label}</text>{/if}
      {/each}
    </svg></div>
  {:else if kind === 'trace'}
    <div class="trace">
      <div class="code" role="list" aria-label="Code">
        {#each lines as text, i}
          <div role="listitem" class="ln" class:now={step?.line === i + 1} class:err={last && run?.error && run.error_line === i + 1} aria-current={step?.line === i + 1 ? 'step' : undefined}>
            <span class="no">{i + 1}</span><code>{@html highlight(text, 'python') || ' '}</code>
          </div>
        {/each}
      </div>
      <div class="side">
        {#if !run}
          <p class="small">The app runs this code itself, in the same sandbox as your exercises, and you step through it line by line.</p>
          <button type="button" class="btn sm" disabled={busy} onclick={() => void trace()}><BusyLabel {busy} idle="Run it step by step" label="Running…" /></button>
          {#if error}<LoadError what="The code could not be run." {error} retry={() => void trace()} />{/if}
        {:else}
          {#if step}
            <div><h4>Calls</h4><p class="stack">{#each step.stack as s, i}{#if i}<span aria-hidden="true"> › </span>{/if}<span class:now={i === step.stack.length - 1}>{s}</span>{/each}</p></div>
            <div><h4>Variables</h4>
              {#if step.vars.length}<table><tbody>{#each step.vars as [k, v]}<tr class:changed={before && before.get(k) !== v}><th scope="row">{k}</th><td>{v}</td></tr>{/each}</tbody></table>{:else}<p class="small">None yet.</p>{/if}
              {#if step.ret !== undefined}<p class="small">{step.stack[step.stack.length - 1]} returns <code>{step.ret}</code></p>{/if}
            </div>
          {/if}
          <div><h4>Printed</h4><pre class="out">{(last ? run.output : run.output.slice(0, step?.out ?? 0)) || ' '}</pre></div>
          {#if last && run.error}<p class="note warn" role="status"><strong>Stopped{run.error_line ? ` on line ${run.error_line}` : ''}:</strong> {run.error}</p>{/if}
          {#if last && run.truncated}<p class="small">Only the first {total} steps are shown.</p>{/if}
        {/if}
      </div>
    </div>
    {#if run && total}<p class="frame-note" aria-live="polite">{#if lineNote}<Formatted text={lineNote} />{:else}About to run line {step?.line}.{/if}</p>{@render controls()}{/if}
  {:else if cur}
    {#if graphKind}
      {@const f = frames[frame]}
      <div class="scroll"><svg width={box.w} height={box.h} viewBox="0 0 {box.w} {box.h}" role="img" aria-label="{label}, step {frame + 1}">
        {@render edges(f.lines)}
        {#each f.boxes as b (b.id)}
          <g class="mover" style:transform="translate({b.x}px,{b.y}px)" style:transition={still ? 'none' : null}>
            {@render shape({ ...b, shape: kind === 'list' ? 'box' : 'circle' }, marks.get(b.id))}
            {#if pointers.get(b.id)}<text class="ptr" y={-b.h / 2 - 6} text-anchor="middle">{pointers.get(b.id)?.join(', ')}</text>{/if}
          </g>
        {/each}
      </svg></div>
    {:else if kind === 'hashmap'}
      <div class="entries">
        {#each cur.nodes as n (n.id)}{@const [k, ...v] = n.label.split(':')}
          <div class="entry" animate:flip={{ duration: still ? 0 : 300 }} style:--mark={marks.get(n.id)}><b>{k}</b><span>{v.join(':').trim()}</span>{#if pointers.get(n.id)}<small>{pointers.get(n.id)?.join(', ')}</small>{/if}</div>
        {/each}
      </div>
    {:else}
      <div class="cells {kind}">
        {#each cur.nodes as n, i (n.id)}
          <div class="cell" animate:flip={{ duration: still ? 0 : 300 }} style:--mark={marks.get(n.id)}>
            <small class="ptr">{pointers.get(n.id)?.join(', ') ?? ''}</small>
            <b>{n.label}</b>
            <small>{kind === 'array' ? i : kind === 'stack' ? (i === cur.nodes.length - 1 ? 'top' : '') : i === 0 ? 'front' : i === cur.nodes.length - 1 ? 'back' : ''}</small>
          </div>
        {:else}<p class="small">Empty</p>{/each}
      </div>
    {/if}
    {#if cur.note}<p class="frame-note" aria-live="polite"><Formatted text={cur.note} /></p>{/if}
    {#if total > 1}{@render controls()}{/if}
  {/if}
  {#if visual.note}<footer><Formatted text={visual.note} /></footer>{/if}
</figure>

<style>
  .visual { margin: 0 0 var(--s6); padding: var(--s6); border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--surface); box-shadow: 0 1px 2px rgba(20, 20, 30, .04); max-width: 860px; }
  figcaption { margin-bottom: var(--s5); font-size: var(--t-lg); font-weight: 600; color: var(--ink); }
  .defs { position: absolute; }
  .scroll { overflow-x: auto; }
  .scroll svg { display: block; margin: 0 auto; overflow: visible; }
  footer { margin-top: var(--s5); font-size: var(--t-md); color: var(--ink-2); max-width: 72ch; }
  footer :global(p), .frame-note :global(p) { margin: 0; }

  .node { fill: var(--surface); stroke: var(--line-strong); stroke-width: 1.2; }
  .label, .title { font-size: 13px; fill: var(--ink); }
  .title { font-weight: 600; }
  .field { font-size: 12px; fill: var(--ink-2); font-family: var(--mono, ui-monospace, monospace); }
  .rule { stroke: var(--line); }
  .edge { fill: none; stroke: var(--muted); stroke-width: 1.3; }
  .arrow { fill: var(--muted); }
  .edge-bg { fill: var(--surface); }
  .edge-label { font-size: 11.5px; fill: var(--ink-2); }
  .group { fill: var(--surface-2); stroke: var(--line); stroke-dasharray: 4 3; }
  .group-label { font-size: 11.5px; font-weight: 600; fill: var(--muted); text-transform: uppercase; letter-spacing: .04em; }
  .life { stroke: var(--line-strong); stroke-dasharray: 3 3; }
  .ptr { font-size: 11px; font-weight: 600; fill: var(--accent); color: var(--accent); }
  .mover { transition: transform .35s ease; }

  .cells { display: flex; flex-wrap: wrap; gap: 6px; justify-content: center; padding-block: var(--s3); }
  .cells.stack { flex-direction: column-reverse; align-items: center; }
  .cell { display: grid; justify-items: center; gap: 2px; min-width: 48px; }
  .cell b { display: grid; place-items: center; min-width: 48px; height: 44px; padding: 0 10px; border: 1.2px solid var(--mark, var(--line-strong)); border-radius: 8px; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--ink);
    background: color-mix(in srgb, var(--mark, transparent) 18%, var(--surface)); }
  .cell small { min-height: 1.2em; font-size: 11px; color: var(--muted); }
  .entries { display: grid; gap: 4px; max-width: 420px; margin: 0 auto; }
  .entry { display: grid; grid-template-columns: minmax(80px, 1fr) 2fr auto; gap: var(--s4); align-items: center; padding: 6px 10px; border: 1.2px solid var(--mark, var(--line)); border-radius: 8px;
    background: color-mix(in srgb, var(--mark, transparent) 18%, var(--surface)); }
  .entry small { font-size: 11px; font-weight: 600; color: var(--accent); }
  @media (prefers-reduced-motion: no-preference) {
    .cell b, .entry { animation: pop .25s ease both; }
    @keyframes pop { from { transform: scale(.85); opacity: 0; } }
  }

  .frame-note { margin: var(--s4) 0 0; min-height: 1.5em; font-size: var(--t-md); color: var(--ink-2); }
  .controls { display: flex; flex-wrap: wrap; gap: var(--s3); align-items: center; margin-top: var(--s4); }
  .controls input { flex: 1; min-width: 120px; accent-color: var(--accent); }
  .count { font-size: var(--t-sm); color: var(--muted); font-variant-numeric: tabular-nums; }

  .trace { display: grid; grid-template-columns: minmax(0, 1fr) minmax(200px, 280px); gap: var(--s5); }
  @media (max-width: 640px) { .trace { grid-template-columns: 1fr; } }
  .code { overflow-x: auto; padding: var(--s3) 0; border: 1px solid var(--line); border-radius: var(--r); background: var(--surface-2); font: 13px/1.6 var(--mono, ui-monospace, monospace); }
  .ln { display: flex; gap: var(--s4); padding: 0 var(--s4); border-left: 3px solid transparent; white-space: pre; }
  .ln.now { border-left-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); }
  .ln.err { border-left-color: var(--danger); background: color-mix(in srgb, var(--danger) 10%, transparent); }
  .ln code { padding: 0; background: none; font-size: inherit; }
  .no { min-width: 2ch; text-align: right; color: var(--muted); user-select: none; }
  .side { display: grid; gap: var(--s4); align-content: start; }
  .side h4 { margin: 0 0 4px; font-size: var(--t-xs); font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--muted); }
  .stack { margin: 0; font-size: var(--t-sm); color: var(--ink-2); }
  .stack .now { font-weight: 600; color: var(--ink); }
  table { width: 100%; border-collapse: collapse; font: 12.5px/1.5 var(--mono, ui-monospace, monospace); }
  th { padding: 2px 8px 2px 0; text-align: left; font-weight: 500; color: var(--ink-2); white-space: nowrap; vertical-align: top; }
  td { padding: 2px 0; color: var(--ink); word-break: break-all; }
  tr.changed td, tr.changed th { background: color-mix(in srgb, var(--warn) 18%, transparent); }
  .out { margin: 0; max-height: 10em; overflow: auto; padding: var(--s3); border: 1px solid var(--line); border-radius: var(--r); background: var(--surface-2); font: 12.5px/1.5 var(--mono, ui-monospace, monospace); white-space: pre-wrap; }
</style>
