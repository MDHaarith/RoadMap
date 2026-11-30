<script lang="ts" module>
  import type { ChartColor as Color } from '../lib/types';
  // Colour names the AI may use, mapped to palette colours checked for contrast; Visual.svelte uses them too.
  export const NAMED: Record<Exclude<Color, ''>, string> = { accent: 'var(--accent)', ink: 'var(--ink-2)', good: 'var(--success)', bad: 'var(--danger)', warn: 'var(--warn)', muted: 'var(--series-other)', c1: 'var(--series-1)', c2: 'var(--series-2)', c3: 'var(--series-3)', c4: 'var(--series-4)', c5: 'var(--series-5)', c6: 'var(--series-6)' };
</script>
<script lang="ts">
  // Draws every chart kind from data alone (the AI never styles a chart). LayerChart draws the plain kinds;
  // the business kinds it lacks are drawn here as SVG in the same card, axis and tooltip style (shadcn-svelte light).
  import 'layerchart/core.css';
  import { AreaChart, BarChart, LineChart, PieChart, ScatterChart } from 'layerchart/svg';
  import { scaleBand } from 'd3-scale';
  import { hierarchy, treemap } from 'd3-hierarchy';
  import { sankey, sankeyLinkHorizontal } from 'd3-sankey';
  import type { Chart, ChartColor, ChartSeries } from '../lib/types';
  import Formatted from './Formatted.svelte';
  let { chart }: { chart: Chart } = $props();
  const uid = $props.id();

  const named = (c?: ChartColor) => (c ? NAMED[c] : undefined);
  const palette = (i: number) => `var(--series-${(i % 6) + 1})`;
  const still = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

  let series = $derived(chart.series ?? []);
  let points = $derived(chart.points ?? []);
  let unit = $derived(chart.unit ?? '');
  // Plan and forecast take the actual series' colour (only their fill changes); previous is grey.
  let colors = $derived.by(() => {
    const own = series.map((s, i) => named(s.color) ?? (s.role === 'previous' ? 'var(--series-other)' : palette(i)));
    const actual = series.findIndex(s => (s.role ?? 'actual') === 'actual');
    return series.map((s, i) => (!s.color && actual >= 0 && (s.role === 'plan' || s.role === 'forecast') ? own[actual] : own[i]));
  });
  const mark = (si: number, i: number) => named(chart.highlight?.find(h => h.series === si && h.index === i)?.color);
  // Fill by role: plan outlined, forecast hatched (IBCS).
  const fillOf = (s: ChartSeries, i: number) => (s.role === 'plan' ? 'var(--surface)' : s.role === 'forecast' ? `url(#${uid}-h${i})` : colors[i]);

  const compact = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 });
  const exact = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 });
  const withUnit = (v: number, f: Intl.NumberFormat) => {
    const n = f.format(Math.abs(v)), sign = v < 0 ? '−' : '';
    return !unit ? sign + n : /^[£$€¥₹]$/.test(unit) ? sign + unit + n : sign + n + (unit === '%' ? '%' : ' ' + unit);
  };
  const short = (v: number) => withUnit(v, compact);
  const full = (v: number) => withUnit(v, exact);
  const signed = (v: number) => (v > 0 ? '+' : '') + full(v);

  // One row per label, series as s0, s1, … for LayerChart.
  let rows = $derived(chart.labels.map((label, i) => Object.fromEntries([['label', label], ...series.map((s, k) => [`s${k}`, s.values[i]])])));
  let lcSeries = $derived(series.map((s, k) => {
    const line = chart.kind === 'line' || chart.kind === 'area';
    const props = line
      ? { 'stroke-dasharray': s.role === 'plan' ? '6 4' : s.role === 'forecast' ? '2 4' : undefined, ...(chart.kind === 'area' ? { fillOpacity: 0.18 } : {}) }
      : s.role === 'plan' || s.role === 'forecast' ? { fill: fillOf(s, k), stroke: colors[k], strokeWidth: 1.5 } : {};
    return { key: `s${k}`, label: s.name || chart.y || 'Value', color: colors[k], props };
  }));
  // A highlighted label gets a tinted band behind it (bars) or a ringed point (lines).
  let annotations = $derived((chart.highlight ?? []).filter(h => chart.labels[h.index] !== undefined && series[h.series]).map(h => {
    const label = chart.labels[h.index], color = NAMED[h.color as Exclude<ChartColor, ''>];
    return chart.kind === 'line' || chart.kind === 'area'
      ? { type: 'point' as const, x: label, y: series[h.series].values[h.index], r: 6, layer: 'above' as const, props: { circle: { fill: color, stroke: 'var(--surface)', strokeWidth: 2 } } }
      : { type: 'range' as const, [chart.kind === 'hbar' ? 'y' : 'x']: [label, label], fill: `color-mix(in srgb, ${color} 16%, transparent)`, layer: 'below' as const };
  }));
  const motion = still ? undefined : { type: 'tween' as const, duration: 500 };
  // Same tick count on the value axis and its grid, so every grid line has a number.
  let stack = $derived(chart.kind === 'stacked' || (chart.kind === 'area' && series.length > 1 && series.every(s => (s.role ?? 'actual') === 'actual')));
  // Tooltips show units; a total row only where the series add up (stacked).
  let axisProps = $derived({ ...(chart.kind === 'hbar' ? { xAxis: { format: short, ticks: 6 }, grid: { xTicks: 6 } } : { yAxis: { format: short, ticks: 5 }, grid: { yTicks: 5 } }),
    tooltip: { hideTotal: !stack, item: { format: full } } });
  let labelRoom = $derived(Math.min(160, 12 + 6.5 * Math.max(0, ...chart.labels.map(l => l.length))));

  // Shared tooltip for the SVG kinds, styled like LayerChart's.
  let plot: HTMLDivElement | undefined = $state();
  let tip = $state<{ x: number; y: number; head: string; rows: [string, string, string][] } | null>(null);
  function show(e: PointerEvent, head: string, rows: [string, string, string][]) {
    const r = plot!.getBoundingClientRect();
    tip = { x: e.clientX - r.left, y: e.clientY - r.top, head, rows };
  }
  const hide = () => (tip = null);

  // Plain linear scale with round ticks for the SVG kinds.
  function scale(values: number[], from: number, to: number, zero = true) {
    let lo = Math.min(...values, ...(zero ? [0] : [])), hi = Math.max(...values, ...(zero ? [0] : []));
    if (lo === hi) hi = lo + 1;
    const raw = (hi - lo) / 4, mag = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 5, 10].map(m => m * mag).find(s => s >= raw)!;
    lo = Math.floor(lo / step) * step; hi = Math.ceil(hi / step) * step;
    const ticks: number[] = []; for (let v = lo; v <= hi + step / 2; v += step) ticks.push(+v.toFixed(10));
    const at = (v: number) => from + ((v - lo) / (hi - lo)) * (to - from);
    return { at, ticks };
  }
  // W follows the box width so SVG text stays at its CSS size.
  let box = $state(640);
  let W = $derived(Math.max(box, 360));
  const H = 280, L = 56, R = 16, T = 12, B = 32;
  const uniq = (xs: string[]) => [...new Set(xs)];

  // waterfall: start, changes, then the total the app adds.
  let fall = $derived.by(() => {
    if (chart.kind !== 'waterfall' || !series[0]) return null;
    const v = series[0].values;
    let run = 0;
    const steps = v.map((d, i) => { const a = i === 0 ? 0 : run; run = i === 0 ? d : run + d; return { label: chart.labels[i], a, b: run, d, total: i === 0 }; });
    steps.push({ label: series[0].name || 'Total', a: 0, b: run, d: run, total: true });
    const y = scale(steps.flatMap(s => [s.a, s.b]), H - B, T), band = (W - L - R) / steps.length;
    return { steps, y, band };
  });
  // combo: bar series on the left axis, line series on the right axis.
  let combo = $derived.by(() => {
    if (chart.kind !== 'combo') return null;
    const bars = series.map((s, k) => ({ s, k })).filter(({ s }) => s.as !== 'line');
    const lines = series.map((s, k) => ({ s, k })).filter(({ s }) => s.as === 'line');
    const left = scale(bars.flatMap(b => b.s.values).concat(bars.length ? [] : [0]), H - B, T);
    const right = lines.length ? scale(lines.flatMap(l => l.s.values), H - B, T) : left;
    const band = (W - L - L) / chart.labels.length;
    return { bars, lines, left, right, band, w: (band * 0.7) / Math.max(bars.length, 1) };
  });
  let vmax = $derived(Math.max(...(series[0]?.values ?? [0]), 1));
  let heat = $derived(chart.kind === 'heatmap' ? { cols: uniq(points.map(p => p.label)), rows: uniq(points.map(p => p.group)), lo: Math.min(...points.map(p => p.value!)), hi: Math.max(...points.map(p => p.value!)) } : null);
  let tree = $derived.by(() => {
    if (chart.kind !== 'treemap') return null;
    const groups = uniq(points.map(p => p.group));
    const root = hierarchy<any>({ children: groups.map(g => ({ name: g, children: points.filter(p => p.group === g) })) }).sum(d => d.value ?? 0).sort((a, b) => (b.value ?? 0) - (a.value ?? 0));
    return { leaves: treemap<any>().size([W, H]).paddingInner(2).round(true)(root).leaves(), groups };
  });
  let flow = $derived.by(() => {
    if (chart.kind !== 'sankey') return null;
    const names = uniq((chart.links ?? []).flatMap(l => [l.from, l.to]));
    return sankey<{ name: string }, {}>().nodeId(d => d.name).nodeWidth(10).nodePadding(14).extent([[1, 8], [W - 1, H - 8]])({
      nodes: names.map(name => ({ name })), links: (chart.links ?? []).map(l => ({ source: l.from, target: l.to, value: l.value })),
    });
  });
  let gantt = $derived(chart.kind === 'gantt' ? { x: scale(points.flatMap(p => [p.start!, p.end!]), 150, W - R, false), groups: uniq(points.map(p => p.group)), row: Math.min(28, (H - B) / points.length) } : null);
  let candle = $derived(chart.kind === 'candlestick' ? { y: scale(points.flatMap(p => [p.low!, p.high!]), H - B, T, false), band: (W - L - R) / points.length } : null);
  // compare: actual minus the named role, per label (IBCS variance).
  let variance = $derived.by(() => {
    const a = series.find(s => (s.role ?? 'actual') === 'actual'), ref = series.find(s => s.role === chart.compare);
    if (!chart.compare || !a || !ref || chart.labels.length < 2) return null;
    const d = a.values.map((v, i) => v - ref.values[i]);
    return { d, y: scale(d, 72, 6), band: (W - L - R) / d.length, against: ref.name || chart.compare };
  });

  let label = $derived(`${chart.title}. ${chart.kind} chart. ` + (series.length ? series.map(s => `${s.name}: ${s.values.map((v, i) => `${chart.labels[i]} ${full(v)}`).join(', ')}`).join('. ')
    : points.length ? points.map(p => [p.group, p.label, ...(['x', 'y', 'value', 'target', 'start', 'end', 'open', 'high', 'low', 'close'] as const).filter(k => p[k] !== null).map(k => `${k} ${p[k]}`)].filter(Boolean).join(' ')).join('; ')
    : (chart.links ?? []).map(l => `${l.from} to ${l.to} ${full(l.value)}`).join('; ')));
  let legend = $derived(series.length > 1 && !['donut', 'funnel', 'waterfall', 'kpi'].includes(chart.kind));
</script>

<figure class="viz" aria-label={chart.title}>
  <svg class="defs" width="0" height="0" aria-hidden="true"><defs>{#each colors as c, i}<pattern id={`${uid}-h${i}`} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="var(--surface)" /><line x1="0" y1="0" x2="0" y2="6" stroke={c} stroke-width="3" /></pattern>{/each}</defs></svg>
  {#if chart.title || chart.y}
    <header>{#if chart.title}<strong>{chart.title}</strong>{/if}{#if chart.y || chart.x}<span>{[chart.y && (unit ? `${chart.y} (${unit})` : chart.y), chart.x && `by ${chart.x}`].filter(Boolean).join(' ')}</span>{/if}</header>
  {/if}
  <div class="plot" bind:this={plot} bind:clientWidth={box} role="img" aria-label={label} onpointerleave={hide}>
    {#if chart.kind === 'kpi'}
      <div class="kpis">
        {#each series as s, k}
          {@const now = s.values[s.values.length - 1]}
          {@const was = s.values[s.values.length - 2]}
          {@const y = scale(s.values, 34, 4, false)}
          <div class="kpi">
            <span>{s.name}</span>
            <b>{full(now)}</b>
            {#if was !== undefined}<small class:up={now > was} class:down={now < was}>{now > was ? '▲' : now < was ? '▼' : '■'} {signed(now - was)}{#if was}&nbsp;({signed(((now - was) / Math.abs(was)) * 100).replace(unit, '').trim()}%){/if}</small>{/if}
            <svg viewBox="0 0 120 38" preserveAspectRatio="none" aria-hidden="true"><polyline class="grow" points={s.values.map((v, i) => `${(i / Math.max(s.values.length - 1, 1)) * 120},${y.at(v)}`).join(' ')} fill="none" stroke={named(s.color) ?? palette(k)} stroke-width="2" vector-effect="non-scaling-stroke" /></svg>
          </div>
        {/each}
      </div>
    {:else if chart.kind === 'bar' || chart.kind === 'hbar' || chart.kind === 'stacked'}
      {@const flat = chart.kind === 'hbar'}
      <div class="lc" style:height={flat ? `${Math.max(180, chart.labels.length * 30 * (series.length > 1 ? 1.6 : 1))}px` : undefined}>
        <BarChart data={rows} x={flat ? undefined : 'label'} y={flat ? 'label' : undefined} orientation={flat ? 'horizontal' : 'vertical'} series={lcSeries}
          seriesLayout={chart.kind === 'stacked' ? 'stack' : series.length > 1 ? 'group' : undefined}
          {...(series.length > 1 && chart.kind !== 'stacked' ? (flat ? { y1Scale: scaleBand().paddingInner(0.15) } : { x1Scale: scaleBand().paddingInner(0.15) }) : {})}
          bandPadding={0.25} padding={flat ? { left: labelRoom, bottom: 24 } : undefined} rule={false} {legend} {annotations} props={{ bars: { motion, radius: 4, stroke: "none" }, ...axisProps }} />
      </div>
    {:else if chart.kind === 'line'}
      <div class="lc"><LineChart data={rows} x="label" xScale={scaleBand()} series={lcSeries} rule={false} {legend} {annotations} points props={{ spline: { motion, strokeWidth: 2 }, ...axisProps }} /></div>
    {:else if chart.kind === 'area'}
      <div class="lc"><AreaChart data={rows} x="label" xScale={scaleBand()} series={lcSeries} rule={false} {legend} {annotations} seriesLayout={stack ? 'stack' : undefined} props={{ area: { motion, line: { strokeWidth: 2 } }, ...axisProps }} /></div>
    {:else if chart.kind === 'donut'}
      <div class="lc donut">
        <PieChart data={chart.labels.map((l, i) => ({ label: l, value: series[0].values[i], color: mark(0, i) ?? palette(i) }))} key="label" value="value" c="color" cRange={chart.labels.map((_, i) => mark(0, i) ?? palette(i))}
          innerRadius={-36} padAngle={0.02} cornerRadius={4} legend props={{ pie: { motion }, tooltip: { item: { format: full } } }} />
      </div>
    {:else if chart.kind === 'scatter'}
      {@const groups = uniq(points.map(p => p.group))}
      <div class="lc">
        <ScatterChart x="x" y="y" xNice yNice padding={{ top: 16, right: 20, bottom: 24, left: 36 }} r={points.some(p => p.size !== null) ? 'size' : undefined} rRange={[4, 18]} legend={groups.length > 1}
          series={groups.map((g, i) => ({ key: g || 'Items', label: g || chart.y || 'Items', color: palette(i), data: points.filter(p => p.group === g).map(p => ({ ...p, size: p.size ?? 1 })) }))}
          props={{ xAxis: { format: short }, yAxis: { format: short }, points: { fillOpacity: 0.75 }, tooltip: { item: { format: full } } }} />
      </div>
    {:else if fall}
      <svg viewBox={`0 0 ${W} ${H}`}>
        {#each fall.y.ticks as t}<line class:zero={t === 0} class="grid" x1={L} x2={W - R} y1={fall.y.at(t)} y2={fall.y.at(t)} /><text class="tick" x={L - 8} y={fall.y.at(t) + 4} text-anchor="end">{short(t)}</text>{/each}
        {#each fall.steps as s, i}
          {@const x = L + fall.band * i + fall.band * 0.15}
          {@const top = fall.y.at(Math.max(s.a, s.b))}
          {@const c = mark(0, i) ?? (s.total ? 'var(--ink-2)' : s.d >= 0 ? 'var(--success)' : 'var(--danger)')}
          {#if i > 0}<line class="link" x1={x - fall.band * 0.3} x2={x} y1={fall.y.at(s.a)} y2={fall.y.at(s.a)} />{/if}
          <rect class="grow" x={x} y={top} width={fall.band * 0.7} height={Math.max(1, Math.abs(fall.y.at(s.a) - fall.y.at(s.b)))} rx="3" fill={c} style:--i={i}
            role="presentation" onpointermove={e => show(e, s.label, [[c, s.total ? 'Total' : 'Change', s.total ? full(s.b) : signed(s.d)]])} />
          <text class="val" x={x + fall.band * 0.35} y={top - 5} text-anchor="middle">{s.total ? short(s.b) : (s.d > 0 ? '+' : '') + short(s.d)}</text>
          <text class="tick" x={x + fall.band * 0.35} y={H - B + 16} text-anchor="middle">{s.label}</text>
        {/each}
      </svg>
    {:else if combo}
      <svg viewBox={`0 0 ${W} ${H}`}>
        {#each combo.left.ticks as t}<line class:zero={t === 0} class="grid" x1={L} x2={W - L} y1={combo.left.at(t)} y2={combo.left.at(t)} /><text class="tick" x={L - 8} y={combo.left.at(t) + 4} text-anchor="end">{short(t)}</text>{/each}
        {#if combo.lines.length}{#each combo.right.ticks as t}<text class="tick" x={W - L + 8} y={combo.right.at(t) + 4}>{compact.format(t)}</text>{/each}{/if}
        {#each chart.labels as l, i}<text class="tick" x={L + combo.band * (i + 0.5)} y={H - B + 16} text-anchor="middle">{l}</text>{/each}
        {#each combo.bars as { s, k }, j}
          {#each s.values as v, i}
            {@const c = mark(k, i) ?? colors[k]}
            <rect class="grow" x={L + combo.band * (i + 0.15) + combo.w * j} y={Math.min(combo.left.at(v), combo.left.at(0))} width={Math.max(combo.w - 2, 1)} height={Math.abs(combo.left.at(v) - combo.left.at(0))} rx="3"
              fill={mark(k, i) ?? fillOf(s, k)} stroke={s.role === 'plan' || s.role === 'forecast' ? c : 'none'} stroke-width="1.5" style:--i={i}
              role="presentation" onpointermove={e => show(e, chart.labels[i], series.map((x, n) => [colors[n], x.name, x.as === 'line' ? exact.format(x.values[i]) : full(x.values[i])]))} />
          {/each}
        {/each}
        {#each combo.lines as { s, k }}
          <polyline class="grow" points={s.values.map((v, i) => `${L + combo.band * (i + 0.5)},${combo.right.at(v)}`).join(' ')} fill="none" stroke={colors[k]} stroke-width="2.5" stroke-dasharray={s.role === 'plan' ? '6 4' : s.role === 'forecast' ? '2 4' : undefined} />
          {#each s.values as v, i}<circle cx={L + combo.band * (i + 0.5)} cy={combo.right.at(v)} r={mark(k, i) ? 6 : 3.5} fill={mark(k, i) ?? colors[k]} role="presentation" onpointermove={e => show(e, chart.labels[i], series.map((x, n) => [colors[n], x.name, x.as === 'line' ? exact.format(x.values[i]) : full(x.values[i])]))} />{/each}
        {/each}
      </svg>
    {:else if chart.kind === 'funnel' && series[0]}
      {@const v = series[0].values}
      {@const row = Math.min(40, H / v.length)}
      <svg viewBox={`0 0 ${W} ${row * v.length}`}>
        {#each v as d, i}
          {@const w = Math.max(2, (d / vmax) * (W - 300))}
          {@const c = mark(0, i) ?? named(series[0].color) ?? 'var(--series-1)'}
          <text class="tick" x="136" y={row * i + row / 2 + 4} text-anchor="end">{chart.labels[i]}</text>
          <rect class="grow-x" x={150 + (W - 300 - w) / 2} y={row * i + 3} width={w} height={row - 6} rx="4" fill={c} style:--i={i} style:opacity={1 - i * 0.08}
            role="presentation" onpointermove={e => show(e, chart.labels[i], [[c, series[0].name || 'Count', full(d)]])} />
          <text class="val" x={W - 136} y={row * i + row / 2 + 4}>{short(d)}{#if i > 0 && v[0]}<tspan class="tick" dx="6">{Math.round((d / v[0]) * 100)}%</tspan>{/if}</text>
        {/each}
      </svg>
    {:else if chart.kind === 'bullet'}
      {@const row = Math.min(44, H / points.length)}
      <svg viewBox={`0 0 ${W} ${row * points.length}`}>
        {#each points as p, i}
          {@const c = mark(0, i) ?? 'var(--ink-2)'}
          {@const top = Math.max(p.value!, p.target ?? 0, p.high ?? 0) * 1.1 || 1}
          {@const x = (v: number) => 150 + (Math.max(0, v) / top) * (W - 150 - R - 60)}
          <text class="tick" x="140" y={row * i + row / 2 + 4} text-anchor="end">{p.label}</text>
          <rect x="150" y={row * i + 6} width={x(top) - 150} height={row - 12} fill="var(--surface-2)" rx="3" />
          {#if p.high !== null}<rect x="150" y={row * i + 6} width={x(p.high) - 150} height={row - 12} fill="var(--line)" rx="3" />{/if}
          {#if p.low !== null}<rect x="150" y={row * i + 6} width={x(p.low) - 150} height={row - 12} fill="var(--line-strong)" rx="3" />{/if}
          <rect class="grow-x" x="150" y={row * i + row / 2 - 4} width={x(p.value!) - 150} height="8" rx="2" fill={c} style:--i={i}
            role="presentation" onpointermove={e => show(e, p.label, [[c, 'Value', full(p.value!)], ...(p.target !== null ? [['var(--ink)', 'Target', full(p.target)] as [string, string, string]] : [])])} />
          {#if p.target !== null}<line x1={x(p.target)} x2={x(p.target)} y1={row * i + 8} y2={row * (i + 1) - 8} stroke="var(--ink)" stroke-width="2.5" />{/if}
          <text class="val" x={x(top) + 6} y={row * i + row / 2 + 4}>{short(p.value!)}</text>
        {/each}
      </svg>
    {:else if heat}
      {@const cw = (W - 120) / heat.cols.length}
      {@const ch = Math.min(34, (H - 24) / heat.rows.length)}
      <svg viewBox={`0 0 ${W} ${ch * heat.rows.length + 24}`}>
        {#each heat.cols as c, i}<text class="tick" x={120 + cw * (i + 0.5)} y={ch * heat.rows.length + 16} text-anchor="middle">{c}</text>{/each}
        {#each heat.rows as r, j}<text class="tick" x="112" y={ch * j + ch / 2 + 4} text-anchor="end">{r}</text>{/each}
        {#each points as p, n}
          {@const share = Math.round(15 + ((p.value! - heat.lo) / (heat.hi - heat.lo || 1)) * 80)}
          {@const c = mark(0, n) ?? `color-mix(in srgb, var(--series-1) ${share}%, var(--surface))`}
          <rect x={120 + cw * heat.cols.indexOf(p.label) + 1} y={ch * heat.rows.indexOf(p.group) + 1} width={cw - 2} height={ch - 2} rx="3" fill={c}
            role="presentation" onpointermove={e => show(e, `${p.group} · ${p.label}`, [[c, chart.y || 'Value', full(p.value!)]])} />
          {#if cw > 34}<text class="cell" class:light={share > 55 || !!mark(0, n)} x={120 + cw * (heat.cols.indexOf(p.label) + 0.5)} y={ch * heat.rows.indexOf(p.group) + ch / 2 + 4} text-anchor="middle">{short(p.value!)}</text>{/if}
        {/each}
      </svg>
    {:else if tree}
      <svg viewBox={`0 0 ${W} ${H}`}>
        {#each tree.leaves as n, i}
          {@const c = mark(0, points.indexOf(n.data)) ?? palette(tree.groups.indexOf(n.data.group))}
          <rect class="fade" x={n.x0} y={n.y0} width={n.x1 - n.x0} height={n.y1 - n.y0} rx="4" fill={c} style:--i={i}
            role="presentation" onpointermove={e => show(e, n.data.group ? `${n.data.group} · ${n.data.label}` : n.data.label, [[c, chart.y || 'Value', full(n.data.value)]])} />
          {#if n.x1 - n.x0 > 56 && n.y1 - n.y0 > 30}<text class="cell light" x={n.x0 + 8} y={n.y0 + 18}>{n.data.label}<tspan x={n.x0 + 8} dy="15">{short(n.data.value)}</tspan></text>{/if}
        {/each}
      </svg>
    {:else if flow}
      <svg viewBox={`0 0 ${W} ${H}`}>
        {#each flow.links as l}
          {@const s = l.source as any}
          {@const t = l.target as any}
          <path d={sankeyLinkHorizontal()(l)} fill="none" stroke={palette(s.index)} stroke-opacity="0.32" stroke-width={Math.max(1, l.width ?? 1)}
            role="presentation" onpointermove={e => show(e, `${s.name} → ${t.name}`, [[palette(s.index), chart.y || 'Flow', full(l.value)]])} />
        {/each}
        {#each flow.nodes as n}
          {@const left = (n.x0 ?? 0) < W / 2}
          <rect x={n.x0} y={n.y0} width={(n.x1 ?? 0) - (n.x0 ?? 0)} height={Math.max(1, (n.y1 ?? 0) - (n.y0 ?? 0))} rx="2" fill={palette(n.index ?? 0)} />
          <text class="val" x={left ? (n.x1 ?? 0) + 6 : (n.x0 ?? 0) - 6} y={((n.y0 ?? 0) + (n.y1 ?? 0)) / 2 + 4} text-anchor={left ? 'start' : 'end'}>{n.name} <tspan class="tick">{short(n.value ?? 0)}</tspan></text>
        {/each}
      </svg>
    {:else if gantt}
      <svg viewBox={`0 0 ${W} ${gantt.row * points.length + 24}`}>
        {#each gantt.x.ticks as t}<line class="grid" x1={gantt.x.at(t)} x2={gantt.x.at(t)} y1="0" y2={gantt.row * points.length} /><text class="tick" x={gantt.x.at(t)} y={gantt.row * points.length + 16} text-anchor="middle">{short(t)}</text>{/each}
        {#each points as p, i}
          {@const c = mark(0, i) ?? palette(gantt.groups.indexOf(p.group))}
          <text class="tick" x="142" y={gantt.row * i + gantt.row / 2 + 4} text-anchor="end">{p.label}</text>
          <rect class="grow-x" x={gantt.x.at(p.start!)} y={gantt.row * i + 4} width={gantt.x.at(p.end!) - gantt.x.at(p.start!)} height={gantt.row - 8} rx="4" fill={c} style:--i={i}
            role="presentation" onpointermove={e => show(e, p.label, [[c, p.group || 'Task', `${short(p.start!)} – ${short(p.end!)}`]])} />
        {/each}
      </svg>
    {:else if candle}
      <svg viewBox={`0 0 ${W} ${H}`}>
        {#each candle.y.ticks as t}<line class="grid" x1={L} x2={W - R} y1={candle.y.at(t)} y2={candle.y.at(t)} /><text class="tick" x={L - 8} y={candle.y.at(t) + 4} text-anchor="end">{short(t)}</text>{/each}
        {#each points as p, i}
          {@const cx = L + candle.band * (i + 0.5)}
          {@const c = mark(0, i) ?? (p.close! >= p.open! ? 'var(--success)' : 'var(--danger)')}
          <line x1={cx} x2={cx} y1={candle.y.at(p.high!)} y2={candle.y.at(p.low!)} stroke={c} stroke-width="1.5" />
          <rect class="fade" x={cx - candle.band * 0.3} y={candle.y.at(Math.max(p.open!, p.close!))} width={candle.band * 0.6} height={Math.max(1, Math.abs(candle.y.at(p.open!) - candle.y.at(p.close!)))} rx="2" fill={c} style:--i={i}
            role="presentation" onpointermove={e => show(e, p.label, [[c, 'Open', full(p.open!)], [c, 'High', full(p.high!)], [c, 'Low', full(p.low!)], [c, 'Close', full(p.close!)]])} />
          {#if i % Math.ceil(points.length / 10) === 0}<text class="tick" x={cx} y={H - B + 16} text-anchor="middle">{p.label}</text>{/if}
        {/each}
      </svg>
    {/if}
    {#if tip}
      <div class="tip" style:left={`${tip.x}px`} style:top={`${tip.y}px`}>
        <div class="tip-head">{tip.head}</div>
        {#each tip.rows as [c, name, value]}<div class="tip-row"><i style:background={c}></i><span>{name}</span><b>{value}</b></div>{/each}
      </div>
    {/if}
  </div>
  {#if variance}
    <div class="variance">
      <span>Difference from {variance.against}</span>
      <svg viewBox={`0 0 ${W} 78`} aria-label={`Difference from ${variance.against}: ${variance.d.map((d, i) => `${chart.labels[i]} ${signed(d)}`).join(', ')}`} role="img">
        <line class="grid zero" x1={L} x2={W - R} y1={variance.y.at(0)} y2={variance.y.at(0)} />
        {#each variance.d as d, i}
          {@const x = L + variance.band * (i + 0.2)}
          <rect class="grow" x={x} y={Math.min(variance.y.at(d), variance.y.at(0))} width={variance.band * 0.6} height={Math.max(1, Math.abs(variance.y.at(d) - variance.y.at(0)))} rx="2" fill={d >= 0 ? 'var(--success)' : 'var(--danger)'} style:--i={i} />
          <text class="val" x={x + variance.band * 0.3} y={d >= 0 ? variance.y.at(d) - 3 : variance.y.at(d) + 11} text-anchor="middle">{(d > 0 ? '+' : '') + short(d)}</text>
        {/each}
      </svg>
    </div>
  {/if}
  {#if (tree?.groups.length ?? 0) > 1 || (gantt?.groups.length ?? 0) > 1}<div class="legend">{#each (tree ?? gantt)!.groups as g, i}<span><i style:background={palette(i)}></i>{g || 'Other'}</span>{/each}</div>{/if}
  {#if legend && chart.kind === 'combo'}<div class="legend">{#each series as s, k}<span><i style:background={colors[k]} class:line={s.as === 'line'}></i>{s.name}</span>{/each}</div>{/if}
  {#if chart.note}<footer><Formatted text={chart.note} /></footer>{/if}
</figure>

<style>
  .viz { margin: 0 0 var(--s6); padding: var(--s6); border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--surface); box-shadow: 0 1px 2px rgba(20, 20, 30, .04); max-width: 860px;
    --color-primary: var(--accent); --color-surface-100: var(--surface); --color-surface-200: var(--surface-2); --color-surface-300: var(--line); --color-surface-content: var(--ink);
    --color-danger: var(--danger); --color-success: var(--success); --color-warning: var(--warn); }
  .defs { position: absolute; }
  header { display: grid; gap: 2px; margin-bottom: var(--s5); }
  header strong { font-size: var(--t-lg); font-weight: 600; color: var(--ink); }
  header span, .variance > span { font-size: var(--t-sm); color: var(--muted); }
  .plot { position: relative; font-size: var(--t-sm); }
  .plot > svg, .variance svg { display: block; width: 100%; height: auto; overflow: visible; }
  .lc { aspect-ratio: 16 / 7; width: 100%; }
  .lc.donut { aspect-ratio: auto; height: 260px; }
  footer { margin-top: var(--s5); font-size: var(--t-md); color: var(--ink-2); max-width: 72ch; }
  footer :global(p) { margin: 0; }
  .variance { margin-top: var(--s4); padding-top: var(--s4); border-top: 1px dashed var(--line); }

  text { font-size: 11px; fill: var(--ink-2); }
  .tick { fill: var(--muted); }
  .val { font-weight: 500; fill: var(--ink); font-variant-numeric: tabular-nums; }
  .cell { font-size: 11px; font-variant-numeric: tabular-nums; fill: var(--ink); pointer-events: none; }
  .cell.light { fill: #fff; }
  .grid { stroke: var(--line); }
  .grid.zero { stroke: var(--line-strong); }
  .link { stroke: var(--muted); stroke-dasharray: 2 2; }

  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: var(--s5); }
  .kpi { display: grid; gap: 2px; padding: var(--s5); border: 1px solid var(--line); border-radius: var(--r); }
  .kpi span { font-size: var(--t-sm); color: var(--muted); }
  .kpi b { font-size: var(--t-2xl); font-weight: 600; font-variant-numeric: tabular-nums; color: var(--ink); }
  .kpi small { font-size: var(--t-xs); color: var(--muted); font-variant-numeric: tabular-nums; }
  .kpi small.up { color: var(--success); }
  .kpi small.down { color: var(--danger); }
  .kpi svg { width: 100%; height: 38px; margin-top: var(--s2); }

  .legend { display: flex; flex-wrap: wrap; justify-content: center; gap: var(--s5); margin-top: var(--s4); font-size: var(--t-sm); color: var(--ink-2); }
  .legend i { display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 4px; vertical-align: -1px; }
  .legend i.line { height: 3px; vertical-align: 2px; }

  /* Tooltip: same look as the LayerChart one below. */
  .tip, :global(.viz .lc-tooltip-container[data-variant='default']), :global(.lc-tooltip-root.portaled .lc-tooltip-container[data-variant='default']) {
    min-width: 128px; padding: 6px 10px; border: 1px solid color-mix(in srgb, var(--line) 50%, transparent); border-radius: var(--r); background: var(--surface);
    box-shadow: 0 10px 24px -6px rgba(20, 20, 30, .14), 0 2px 6px rgba(20, 20, 30, .06); font-size: var(--t-sm); line-height: 1.5; color: var(--ink); backdrop-filter: none;
  }
  .tip { position: absolute; z-index: 5; pointer-events: none; transform: translate(12px, -50%); white-space: nowrap; }
  .tip-head { font-weight: 500; margin-bottom: 2px; }
  .tip-row { display: flex; align-items: center; gap: 6px; }
  .tip-row i { width: 10px; height: 10px; border-radius: 2px; flex: none; }
  .tip-row span { color: var(--muted); flex: 1; }
  .tip-row b { font-weight: 500; font-variant-numeric: tabular-nums; margin-left: var(--s5); }

  /* shadcn-svelte chart look over LayerChart: no tick marks or axis rules, muted labels, small legend swatches. */
  .viz :global(.lc-root-container) { width: 100%; }
  .viz :global(.lc-axis-tick) { stroke-width: 0; }
  .viz :global(.lc-axis-tick-label) { fill: var(--muted); font-weight: 400; font-size: 11px; }
  .viz :global(.lc-rule-x-line:not(.lc-grid-x-rule)), .viz :global(.lc-rule-y-line:not(.lc-grid-y-rule)), .viz :global(.lc-highlight-line) { stroke-width: 0; }
  .viz :global(.lc-grid-x-rule), .viz :global(.lc-grid-y-rule) { stroke: var(--line); }
  .viz :global(.lc-tooltip-rects-g), .viz :global(.lc-layout-svg-g) { fill: transparent; }
  .viz :global(.lc-legend-swatch) { width: 10px; height: 10px; border-radius: 2px; }
  .viz :global(.lc-legend-swatch-group) { gap: 4px; }
  .viz :global(.lc-legend-swatch-button) { display: inline-flex; align-items: center; gap: 4px; padding: 0 var(--s2); border: 0; background: none; box-shadow: none; font: inherit; font-size: var(--t-sm); color: var(--ink-2); cursor: pointer; }
  .viz :global(.lc-legend-swatch-button:hover) { background: none; color: var(--ink); }
  .viz :global(text) { stroke: transparent; }

  @media (prefers-reduced-motion: no-preference) {
    .grow { transform-box: fill-box; transform-origin: bottom; animation: grow var(--motion-slow) var(--motion-ease) both; animation-delay: calc(var(--i, 0) * 30ms); }
    .grow-x { transform-box: fill-box; transform-origin: left; animation: grow-x var(--motion-slow) var(--motion-ease) both; animation-delay: calc(var(--i, 0) * 40ms); }
    .fade { animation: fade var(--motion-slow) var(--motion-ease) both; animation-delay: calc(var(--i, 0) * 20ms); }
    polyline.grow { animation: fade var(--motion-slow) var(--motion-ease) both; }
  }
  @keyframes grow { from { transform: scaleY(0); } }
  @keyframes grow-x { from { transform: scaleX(0); } }
  @keyframes fade { from { opacity: 0; } }
</style>
