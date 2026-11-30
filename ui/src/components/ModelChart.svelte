<script lang="ts">
  // A chart the learner drives: predict a change, move the sliders to check it, then explain it before seeing the working.
  import type { Chart as ChartData, Model } from '../lib/types';
  import { agrees, bands, compile, crossing, direction } from '../lib/model';
  import Viz from './Viz.svelte';
  import Formatted from './Formatted.svelte';
  import Icon from './Icon.svelte';
  let { chart }: { chart: ChartData } = $props();
  const uid = $props.id();
  const N = 49, W = 640, H = 300, L = 62, R = 14, T = 34, B = 42;
  // Whole numbers from 100 up, two decimals below: "1,263", "3.4".
  const fmt = (v: number) => v.toLocaleString(undefined, { maximumFractionDigits: Math.abs(v) >= 100 ? 0 : 2 });
  const signed = (v: number) => (v > 0 ? '+' : v < 0 ? '−' : '') + fmt(Math.abs(v));
  const CHOICES = [['up', 'It goes up', 'M2 12l4.5-4.5 3 3L14 5M10 5h4v4'], ['down', 'It goes down', 'M2 4l4.5 4.5 3-3L14 11M10 11h4V7'], ['same', 'It stays about the same', 'M2 8h12M11 5l3 3-3 3']] as const;
  const SURE = ['Guessing', 'Fairly sure', 'Certain'];
  const WORDS = { up: 'go up', down: 'go down', same: 'stay about the same' };

  let m: Model = $derived(chart.model!);
  const start = () => Object.fromEntries(chart.model!.inputs.map(i => [i.name, i.value]));
  let values = $state<Record<string, number>>(start());
  let guess = $state<'up' | 'down' | 'same' | null>(null);
  let sure = $state(1), because = $state(''), why = $state('');
  let locked = $state(true), shown = $state(false);

  // Formulas go through the arithmetic parser only. A formula it rejects, or one that disagrees with the
  // AI's own fixed numbers, leaves the plain chart with no sliders.
  let fns = $derived.by(() => {
    const names = m.inputs.map(i => i.name);
    try {
      const lines = m.lines.map(l => compile(l.formula, [...names, m.x]));
      if (!agrees(chart.labels, chart.series.map(s => s.values), lines, start(), m.x)) return null;
      return { lines, outcome: m.predict ? compile(m.predict.outcome, names) : null };
    } catch { return null; }
  });
  let predict = $derived(fns?.outcome ? m.predict : null);
  let open = $derived(!predict || !locked);

  let xs = $derived(Array.from({ length: N }, (_, i) => m.from + (m.to - m.from) * i / (N - 1)));
  const run = (vars: Record<string, number>) => fns!.lines.map(f => xs.map(x => f({ ...vars, [m.x]: x })));
  // Plain variables, not state: the last finite set of lines, and the widest values seen, so the axis holds still while dragging.
  let lastLines: number[][] = [];
  let seen: number[] = [];
  let lines = $derived.by(() => { const ls = run(values); if (ls.flat().every(Number.isFinite)) lastLines = ls; return lastLines; });
  let ghost = $derived(m.inputs.some(i => values[i.name] !== i.value) ? run(start())[0] : null);
  let span = $derived.by(() => {
    const v = [...lines.flat(), ...(ghost || []).filter(Number.isFinite)];
    seen = [Math.min(0, ...seen, ...v), Math.max(...seen, ...v)];
    return seen;
  });
  let ticks = $derived.by(() => {
    const [lo, hi] = span, raw = (hi - lo || 1) / 4, mag = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 5, 10].map(k => k * mag).find(s => s >= raw)!;
    const out = []; for (let v = Math.ceil(lo / step) * step; v <= hi + step / 2; v += step) out.push(+v.toFixed(10));
    return out;
  });
  let y0 = $derived(Math.min(span[0], ticks[0])), y1 = $derived(Math.max(span[1], ticks[ticks.length - 1]));
  const X = (v: number) => L + (W - L - R) * (v - m.from) / (m.to - m.from);
  const Y = (v: number) => T + (H - T - B) * (1 - (v - y0) / (y1 - y0 || 1));
  const path = (vs: number[]) => vs.map((v, i) => `${X(xs[i]).toFixed(1)},${Y(v).toFixed(1)}`).join(' ');

  // The compared pair: the first two lines, or the only line against zero.
  let pair = $derived(lines.length ? [lines[0], lines[1] || xs.map(() => 0)] : null);
  let areas = $derived(pair ? bands(xs, pair[0], pair[1]) : []);
  let cross = $derived.by(() => {
    if (!m.mark || !pair) return null;
    const at = crossing(pair[0], pair[1]);
    if (at === null) return null;
    const i = Math.floor(at), t = at - i, x = xs[i] + (xs[Math.min(i + 1, N - 1)] - xs[i]) * t;
    return { x, y: pair[0][i] + ((pair[0][Math.min(i + 1, N - 1)] ?? pair[0][i]) - pair[0][i]) * t };
  });
  let atInput = $derived(m.at ? m.inputs.find(i => i.name === m.at) : undefined);
  let now = $derived.by(() => {
    if (!atInput || !fns) return null;
    const x = values[atInput.name], y = fns.lines[0]({ ...values, [m.x]: x });
    const other = fns.lines[1] ? fns.lines[1]({ ...values, [m.x]: x }) : 0;
    return { x, y, good: y >= other };
  });
  let gap = $derived(m.gap && cross && now ? now.x - cross.x : null);

  const input = (name: string) => m.inputs.find(i => i.name === name)!;
  const at = (name: string, v: number) => Math.abs(values[name] - v) <= input(name).step / 2 + 1e-9;
  const outcome = (vars: Record<string, number>) => fns?.outcome ? fns.outcome(vars) : 0;
  let target = $derived(predict ? { ...start(), ...Object.fromEntries(predict.set.map(s => [s.name, s.value])) } : start());
  let before = $derived(outcome(start())), after = $derived(outcome(target));
  let answer = $derived(direction(before, after));
  let reached = $derived(!!predict && !locked && predict.set.every(s => at(s.name, s.value)));
  let right = $derived(guess === answer);
  let label = $derived(predict?.label || 'The result');
  let plain = $derived(label.replace(/\s*\([^)]*\)/g, '').trim());
  let step = $derived(!predict ? -1 : locked ? 0 : !reached ? 1 : shown ? 3 : 2);

  function lock() { locked = false; }
  function reset() { seen = []; values = start(); guess = null; sure = 1; because = ''; why = ''; locked = true; shown = false; }
  const fill = (i: Model['inputs'][number]) => `${(values[i.name] - i.min) / (i.max - i.min) * 100}%`;
</script>

{#if !fns}<Viz {chart} />
{:else}
<div class="lab">
  <div class="lab-head">
    <div>{#if chart.title}<h3>{chart.title}</h3>{/if}{#if chart.note}<p class="muted"><Formatted text={chart.note} /></p>{/if}</div>
    {#if predict}<div class="lab-steps"><ol>{#each ['Predict', 'Check', 'Explain'] as s, k}<li class:now={step === k} class:done={step > k}>{#if step > k}<Icon name="check" />{:else}<span>{k + 1}</span>{/if}{s}</li>{/each}</ol>{#if step > 0}<button type="button" class="btn ghost sm" onclick={reset}>Start over</button>{/if}</div>{/if}
  </div>

  {#if predict}
    <section class="lab-card">
      <p class="overline">Make your call</p>
      <p class="lab-q">{predict.question}</p>
      <div class="lab-choices" role="group" aria-label="Your prediction">
        {#each CHOICES as [id, text, d]}<button type="button" aria-pressed={guess === id} class:right={reached && id === answer} class:wrong={reached && id === guess && id !== answer} disabled={!locked} onclick={() => guess = id}><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path {d} /></svg>{text}</button>{/each}
      </div>
      <div class="lab-reason">
        <label>Because…<input type="text" bind:value={because} disabled={!locked} placeholder="One line on why you think so" maxlength="200" /></label>
        <div><span id="sure-label">How sure are you?</span><div class="lab-pills" role="group" aria-labelledby="sure-label">{#each SURE as s, k}<button type="button" aria-pressed={sure === k} disabled={!locked} onclick={() => sure = k}>{s}</button>{/each}</div></div>
      </div>
      <div class="lab-foot"><span class="muted">{!locked ? 'Your guess is locked in.' : guess ? 'You can change it until you lock it in.' : 'Pick an answer to unlock the sliders.'}</span>{#if locked}<button type="button" class="btn" disabled={!guess} onclick={lock}>Lock in my guess</button>{/if}</div>
    </section>
  {/if}

  <section class="lab-card" class:later={!open} inert={!open}>
    <div class="lab-kicker"><p class="overline">{predict ? 'Move the sliders to check' : 'Move the sliders'}</p>{#if predict && !locked && !reached}<span class="muted">Move the marked {predict.set.length === 1 ? 'slider' : 'sliders'} to {predict.set.length === 1 ? 'its target' : 'their targets'}</span>{:else if !open}<span class="muted">Locked until you predict</span>{/if}</div>
    {#if cross || gap !== null || predict}
      <div class="lab-kpis">
        {#if cross}<div><span>{m.mark}</span><b>{fmt(cross.x)}</b></div>{/if}
        {#if gap !== null && now}<div><span>{m.gap}</span><b class:bad={gap < 0}>{gap < 0 ? `${fmt(-gap)} short` : fmt(gap)}</b>{#if gap > 0 && now.x}<small class="good">{Math.round(gap / now.x * 100)}%</small>{/if}</div>{/if}
        {#if predict}{@const o = outcome(values)}<div><span>{label}</span><b class:bad={o < 0}>{fmt(o)}</b>{#if Math.abs(o - before) > 1e-9}<small class={o > before ? 'good' : 'bad'}>{signed(o - before)}</small>{/if}</div>{/if}
      </div>
    {/if}
    <svg class="lab-plot" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`${chart.title}. ${m.lines.map((l, k) => `${l.name} from ${fmt(lines[k][0])} to ${fmt(lines[k][N - 1])}`).join('; ')}.${cross ? ` ${m.mark} at ${fmt(cross.x)}.` : ''}`}>
      <defs><clipPath id={`plot-${uid}`}><rect x={L} y={T} width={W - L - R} height={H - T - B} /></clipPath></defs>
      {#each ticks as t}<line x1={L} x2={W - R} y1={Y(t)} y2={Y(t)} class={t === 0 ? 'axis' : 'grid'} /><text x={L - 8} y={Y(t) + 4} text-anchor="end">{fmt(t)}</text>{/each}
      {#each [0, 1, 2, 3, 4, 5, 6] as k}{@const v = m.from + (m.to - m.from) * k / 6}<text x={X(v)} y={H - B + 17} text-anchor="middle">{fmt(v)}</text>{/each}
      {#if chart.x}<text x={(L + W - R) / 2} y={H - 4} text-anchor="middle" class="axis-name">{chart.x}</text>{/if}
      {#if chart.y}<text x={12} y={(T + H - B) / 2} text-anchor="middle" class="axis-name" transform={`rotate(-90 12 ${(T + H - B) / 2})`}>{chart.y}</text>{/if}
      <g clip-path={`url(#plot-${uid})`}>
        {#each areas as a}<polygon points={a.pts.map(([x, y]) => `${X(x).toFixed(1)},${Y(y).toFixed(1)}`).join(' ')} class={a.pos ? 'area-good' : 'area-bad'} />{/each}
        {#if ghost}<polyline points={path(ghost)} class="ghost" />{/if}
        {#each lines as l, k}<polyline points={path(l)} class={k === 0 ? 'line-1' : k === 1 ? 'line-2' : 'line-ref'} />{/each}
      </g>
      {#if now}
        <line x1={X(now.x)} x2={X(now.x)} y1={Y(now.y)} y2={Y(y0)} class="now-line" /><circle cx={X(now.x)} cy={Y(now.y)} r="3.5" class="now-dot" />
        <text x={X(now.x) + (X(now.x) > W - 110 ? -7 : 7)} y={Y(now.y) - 8} text-anchor={X(now.x) > W - 110 ? 'end' : 'start'} class="now-label halo">Now {fmt(now.x)}</text>
      {/if}
      {#if cross}
        {@const cx = X(cross.x)}
        {@const text = `${m.mark} ${fmt(cross.x)}`}
        {@const w = text.length * 6.6 + 18}
        {@const flip = cx > W - w}
        {#if gap !== null && now}{@const a = Math.min(cx, X(now.x))}{@const b = Math.max(cx, X(now.x))}{@const by = Y(y0) - 12}
          <g class={now.good ? 'bracket good' : 'bracket bad'}><line x1={a} x2={b} y1={by} y2={by} /><line x1={a} x2={a} y1={by - 4} y2={by + 4} /><line x1={b} x2={b} y1={by - 4} y2={by + 4} /></g>
          {#if b - a > 110}<text x={(a + b) / 2} y={by - 6} text-anchor="middle" class={`halo bracket-label ${now.good ? 'good' : 'bad'}`}>{m.gap}</text>{/if}
        {/if}
        <line x1={cx} x2={cx} y1={T - 6} y2={Y(y0)} class="mark-line" /><circle cx={cx} cy={Y(cross.y)} r="5" class="mark-dot" />
        <g transform={`translate(${flip ? cx - w + 10 : cx - 10},${T - 30})`}><rect width={w} height="22" rx="11" class="pill" /><text x={w / 2} y="15" text-anchor="middle" class="pill-text">{text}</text></g>
      {/if}
    </svg>
    <div class="lab-legend">
      {#each m.lines as l, k}<span><i class={k === 0 ? 'line-1' : k === 1 ? 'line-2' : 'line-ref'}></i>{l.name}</span>{/each}
      {#if areas.some(a => a.pos)}<span><i class="sw good"></i>{m.lines[1] ? `${m.lines[0].name} above` : 'Above zero'}</span>{/if}
      {#if areas.some(a => !a.pos)}<span><i class="sw bad"></i>{m.lines[1] ? `${m.lines[0].name} below` : 'Below zero'}</span>{/if}
      {#if ghost}<span><i class="ghost"></i>At the starting values</span>{/if}
    </div>
    <div class="lab-sliders">
      {#each m.inputs as i (i.name)}
        {@const goal = !locked ? predict?.set.find(s => s.name === i.name) : undefined}
        <label><span class="sl-head"><span>{i.label || i.name}{#if goal}<span class="aim" class:hit={at(i.name, goal.value)}>{#if at(i.name, goal.value)}<Icon name="check" />{:else}→ {/if}{fmt(goal.value)}</span>{/if}</span><b>{fmt(values[i.name])}</b></span>
          <input type="range" min={i.min} max={i.max} step={i.step} bind:value={values[i.name]} style:--fill={fill(i)} aria-valuetext={`${fmt(values[i.name])}${goal ? `, target ${fmt(goal.value)}` : ''}`} /></label>
      {/each}
    </div>
    {#if reached && guess}
      <div class={right ? 'lab-verdict ok' : 'lab-verdict no'} role="status">
        <span class="mark" aria-hidden="true">{right ? '✓' : '✕'}</span>
        <strong>{right ? (sure === 0 ? 'Right, though you were guessing.' : 'Right.') : sure === 2 ? 'You were certain, and it went the other way.' : 'Not this time.'}</strong>
        <p>{label} goes from {fmt(before)} to {fmt(after)} ({signed(after - before)}). {right ? (sure === 0 ? 'Check your reason below so it is not luck next time.' : 'Now pin down why, below.') : sure === 2 ? 'Confident misses are the ones worth a closer look.' : 'The next step is to work out why.'}</p>
      </div>
    {/if}
  </section>

  {#if predict}
    <section class="lab-card" class:later={!reached} inert={!reached}>
      <p class="overline">Explain it</p>
      <p class="lab-q">Why does {plain.charAt(0).toLowerCase() + plain.slice(1)} {WORDS[answer]}?</p>
      <label class="sr" for={`why-${uid}`}>Your explanation</label>
      <textarea id={`why-${uid}`} rows="2" bind:value={why} disabled={shown} placeholder="In your own words" maxlength="600"></textarea>
      <div class="lab-foot"><span class="muted">Write your answer before you see the working.</span>{#if !shown}<button type="button" class="btn" disabled={why.trim().length < 3} onclick={() => shown = true}>Show the working</button>{/if}</div>
      {#if shown}
        <div class="lab-working">
          {#if predict.working && predict.expect === answer}<p><Formatted text={predict.working} /></p>{/if}
          <div class="lab-table"><table>
            <thead><tr><th></th>{#each predict.set as s}<th>{input(s.name).label || s.name}</th>{/each}<th>{label}</th></tr></thead>
            <tbody>
              <tr><td>Before</td>{#each predict.set as s}<td>{fmt(input(s.name).value)}</td>{/each}<td>{fmt(before)}</td></tr>
              <tr class="hl"><td>After</td>{#each predict.set as s}<td>{fmt(s.value)}</td>{/each}<td class={after > before ? 'good' : after < before ? 'bad' : ''}>{fmt(after)}</td></tr>
            </tbody>
          </table></div>
          {#if because.trim()}<p class="lab-quote">You said: <b>“{because.trim()}”</b> Compare it with the working above.</p>{/if}
        </div>
      {/if}
    </section>
  {/if}
</div>
{/if}

<style>
  .lab { display: grid; gap: var(--s5); margin: 0 0 var(--s6); }
  .lab-head { display: flex; flex-wrap: wrap; align-items: flex-start; justify-content: space-between; gap: var(--s4) var(--s7); }
  .lab-head h3 { margin: 0 0 2px; font: 650 var(--t-xl)/1.3 var(--display); letter-spacing: -.01em; }
  .lab-head p { margin: 0; max-width: 64ch; }
  .lab-steps { display: flex; align-items: center; gap: var(--s4); }
  .lab-steps ol { display: flex; gap: var(--s1); margin: 0; padding: 0; list-style: none; }
  .lab-steps li { display: flex; align-items: center; gap: var(--s2); padding: 3px 10px 3px 4px; border-radius: 999px; font-size: var(--t-sm); color: var(--muted); }
  .lab-steps li > span, .lab-steps li > :global(.icon) { display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; font-size: var(--t-xs); font-weight: 650; background: var(--surface-2); }
  .lab-steps li.now { background: var(--accent-soft); color: var(--ink); font-weight: 550; }
  .lab-steps li.now > span { background: var(--accent); color: var(--on-accent); }
  .lab-steps li.done > :global(.icon) { padding: 3px; background: var(--success-soft); color: var(--success); }

  .lab-card { border: 1px solid var(--line); border-radius: var(--r-lg); padding: var(--s6) var(--s6) var(--s5); background: var(--surface); transition: opacity var(--motion-enter) var(--motion-ease); }
  .lab-card.later { opacity: .5; }
  .lab-card > .overline, .lab-kicker .overline { margin: 0 0 var(--s3); }
  .lab-kicker { display: flex; justify-content: space-between; gap: var(--s4); align-items: baseline; }
  .lab-kicker .muted { font-size: var(--t-sm); }
  .lab-q { margin: 0 0 var(--s5); font-size: var(--t-xl); font-weight: 550; line-height: 1.45; max-width: 62ch; }

  .lab-choices { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--s2); }
  .lab-choices button { display: flex; align-items: center; gap: var(--s3); min-height: 38px; padding: var(--s3) var(--s5); border: 1px solid var(--line-strong); border-radius: var(--r); background: var(--surface); color: var(--ink); font: inherit; font-size: var(--t-lg); text-align: left; cursor: pointer; transition: border-color .15s, background .15s; }
  .lab-choices button:hover:not(:disabled) { border-color: var(--accent-line); background: var(--accent-soft); }
  .lab-choices button[aria-pressed='true'] { border-color: var(--accent); background: var(--accent-soft); box-shadow: inset 0 0 0 1px var(--accent); }
  .lab-choices button.right { border-color: var(--success); background: var(--success-soft); box-shadow: inset 0 0 0 1px var(--success); }
  .lab-choices button.wrong { border-color: var(--danger); background: var(--danger-soft); box-shadow: inset 0 0 0 1px var(--danger); }
  .lab-choices button:disabled { cursor: default; color: var(--ink); }
  .lab-choices svg { flex: none; width: 16px; height: 16px; }
  .lab-reason { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s5) var(--s6); align-items: end; margin-top: var(--s6); }
  .lab-reason label, .lab-reason span { margin: 0; font-weight: 400; display: grid; gap: 5px; font-size: var(--t-sm); color: var(--muted); }
  .lab-pills { display: inline-flex; padding: 3px; border-radius: 999px; background: var(--surface-2); }
  .lab-pills button { padding: 4px 12px; border: 0; border-radius: 999px; background: transparent; color: var(--muted); font: inherit; font-size: var(--t-md); cursor: pointer; }
  .lab-pills button[aria-pressed='true'] { background: var(--surface); color: var(--ink); font-weight: 550; box-shadow: 0 1px 2px rgba(20, 20, 30, .14); }
  .lab-pills button:disabled { cursor: default; }
  .lab-foot { display: flex; align-items: center; justify-content: space-between; gap: var(--s5); margin-top: var(--s6); font-size: var(--t-sm); }

  .lab-kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 1px; margin-bottom: var(--s4); overflow: hidden; border: 1px solid var(--line); border-radius: var(--r); background: var(--line); }
  .lab-kpis > div { padding: var(--s3) var(--s5); background: var(--surface); }
  .lab-kpis span { display: block; font-size: var(--t-xs); color: var(--muted); }
  .lab-kpis b { font-size: var(--t-2xl); font-weight: 650; letter-spacing: -.01em; }
  .lab-kpis small { margin-left: var(--s2); font-size: var(--t-sm); font-weight: 600; }
  .good { color: var(--success); } .bad { color: var(--danger); }

  .lab-plot { display: block; width: 100%; height: auto; max-height: 52dvh; overflow: visible; }
  .lab-plot text { font-size: 11px; fill: var(--muted); }
  .lab-plot .axis-name { fill: var(--ink); }
  .lab-plot .grid { stroke: var(--line); }
  .lab-plot .axis { stroke: var(--line-strong); }
  .lab-plot polyline { fill: none; stroke-linejoin: round; stroke-linecap: round; }
  .line-1 { stroke: var(--accent); stroke-width: 2.5; }
  .line-2 { stroke: var(--ink); stroke-width: 2.25; }
  .line-ref { stroke: var(--muted); stroke-width: 1.25; stroke-dasharray: 2 3; }
  .lab-plot .ghost { stroke: var(--accent); stroke-opacity: .4; stroke-width: 1.5; stroke-dasharray: 4 4; }
  .area-good { fill: var(--success); fill-opacity: .14; }
  .area-bad { fill: var(--danger); fill-opacity: .13; }
  .mark-line { stroke: var(--ink); stroke-opacity: .5; stroke-dasharray: 3 3; }
  .mark-dot { fill: var(--surface); stroke: var(--ink); stroke-width: 2; }
  .lab-plot .pill { fill: var(--ink); }
  .lab-plot .pill-text { fill: var(--bg); font-weight: 600; font-size: 11.5px; }
  .now-line { stroke: var(--accent); stroke-width: 1.25; stroke-dasharray: 2 3; }
  .now-dot { fill: var(--accent); }
  .lab-plot .now-label { fill: var(--accent); font-weight: 600; }
  .bracket line { stroke-width: 1.5; }
  .bracket.good line { stroke: var(--success); } .bracket.bad line { stroke: var(--danger); }
  .lab-plot .bracket-label { font-weight: 600; font-size: 10.5px; }
  .lab-plot .bracket-label.good { fill: var(--success); } .lab-plot .bracket-label.bad { fill: var(--danger); }
  .lab-plot .halo { paint-order: stroke; stroke: var(--surface); stroke-width: 5px; stroke-linejoin: round; }

  .lab-legend { display: flex; flex-wrap: wrap; gap: var(--s2) var(--s6); margin-top: var(--s2); font-size: var(--t-sm); color: var(--ink-2); }
  .lab-legend i { display: inline-block; width: 14px; height: 0; margin-right: var(--s2); vertical-align: middle; border-top: 2.5px solid; }
  .lab-legend i.line-1 { border-color: var(--accent); } .lab-legend i.line-2 { border-color: var(--ink); }
  .lab-legend i.line-ref { border-top: 1.5px dashed var(--muted); }
  .lab-legend i.ghost { border-top: 1.5px dashed color-mix(in srgb, var(--accent) 45%, transparent); }
  .lab-legend i.sw { width: 11px; height: 11px; border: 0; border-radius: 3px; vertical-align: -1px; }
  .lab-legend i.sw.good { background: color-mix(in srgb, var(--success) 26%, transparent); }
  .lab-legend i.sw.bad { background: color-mix(in srgb, var(--danger) 24%, transparent); }

  .lab-sliders { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s1) var(--s7); margin-top: var(--s5); padding-top: var(--s5); border-top: 1px solid var(--line); }
  .lab-sliders label { display: grid; margin: 0; font-weight: 400; }
  .lab-sliders .sl-head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--s3); font-size: var(--t-sm); color: var(--muted); }
  .lab-sliders b { color: var(--ink); font-size: var(--t-lg); font-weight: 600; }
  .aim { display: inline-flex; align-items: center; gap: 2px; margin-left: var(--s2); padding: 0 7px; border-radius: 999px; font-size: var(--t-xs); font-weight: 600; background: var(--accent-soft); color: var(--accent-ink); }
  .aim.hit { background: var(--success-soft); color: var(--success); }
  .aim :global(.icon) { width: 11px; height: 11px; }
  /* Native range input, restyled: WebKit and Firefox rules stay in separate blocks or both are dropped. */
  input[type='range'] { --track: 5px; --thumb: 17px; --rest: var(--line-strong); appearance: none; width: 100%; height: 30px; margin: 0; padding: 0; border: 0; background: transparent; cursor: pointer; }
  input[type='range']::-webkit-slider-runnable-track { height: var(--track); border-radius: 999px; background: linear-gradient(to right, var(--accent) var(--fill), var(--rest) var(--fill)); }
  input[type='range']::-webkit-slider-thumb { -webkit-appearance: none; appearance: none; width: var(--thumb); height: var(--thumb); margin-top: calc((var(--track) - var(--thumb)) / 2); border: 2px solid var(--accent); border-radius: 50%; background: var(--surface); box-shadow: 0 1px 3px rgba(20, 20, 30, .22); }
  input[type='range']::-moz-range-track { height: var(--track); border-radius: 999px; background: var(--rest); }
  input[type='range']::-moz-range-progress { height: var(--track); border-radius: 999px; background: var(--accent); }
  input[type='range']::-moz-range-thumb { width: var(--thumb); height: var(--thumb); border: 2px solid var(--accent); border-radius: 50%; background: var(--surface); }
  input[type='range']:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; border-radius: 6px; }

  .lab-verdict { display: grid; grid-template-columns: auto 1fr; gap: 2px var(--s5); margin-top: var(--s5); padding: var(--s5) var(--s6); border-radius: var(--r); }
  .lab-verdict .mark { grid-row: span 2; display: grid; place-items: center; width: 26px; height: 26px; border-radius: 50%; color: var(--on-accent); font-weight: 700; }
  .lab-verdict.ok { background: var(--success-soft); } .lab-verdict.ok .mark { background: var(--success); }
  .lab-verdict.no { background: var(--danger-soft); } .lab-verdict.no .mark { background: var(--danger); }
  .lab-verdict p { margin: 0; color: var(--ink-2); }

  .lab-working { margin-top: var(--s6); padding-top: var(--s6); border-top: 1px solid var(--line); }
  .lab-working > p { max-width: 66ch; color: var(--ink-2); }
  .lab-table { overflow-x: auto; }
  .lab-table table { width: 100%; border-collapse: collapse; font-size: var(--t-lg); }
  .lab-table th { padding: 0 var(--s5) var(--s2) 0; font-size: var(--t-xs); font-weight: 500; color: var(--muted); text-align: right; border-bottom: 1px solid var(--line); }
  .lab-table td { padding: var(--s3) var(--s5) var(--s3) 0; text-align: right; border-bottom: 1px solid var(--line); }
  .lab-table th:first-child, .lab-table td:first-child { text-align: left; }
  .lab-table tr.hl td { font-weight: 650; }
  .lab-quote { margin: var(--s5) 0 0; padding: var(--s4) var(--s5); border-radius: var(--r); background: var(--surface-2); font-size: var(--t-md); color: var(--muted); }
  .lab-quote b { color: var(--ink); font-weight: 600; }

  @media (max-width: 720px) { .lab-choices, .lab-reason, .lab-sliders { grid-template-columns: minmax(0, 1fr); } }
  @media (prefers-reduced-motion: reduce) { .lab-card { transition: none; } }
</style>
