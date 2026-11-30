// Arithmetic for a chart's live model. Formulas come from the AI, so they are parsed here and never run as code:
// numbers, known names, + - * / ^, brackets and a few functions. Anything else throws, and the page keeps the fixed chart.
export type Vars = Record<string, number>;
export type Fn = (v: Vars) => number;
const FUNCS: Record<string, (...a: number[]) => number> = { min: Math.min, max: Math.max, abs: Math.abs, round: Math.round, sqrt: Math.sqrt };

export function compile(src: string, names: string[]): Fn {
  const tokens = src.match(/\d*\.?\d+(?:e[+-]?\d+)?|[A-Za-z_]\w*|\S/gi) || [];
  let i = 0;
  const peek = () => tokens[i], take = (t?: string) => { if (t && tokens[i] !== t) throw new Error(`Expected ${t} in ${src}`); return tokens[i++]; };
  const sum = (): Fn => { let f = product(); while (peek() === '+' || peek() === '-') { const op = take(), a = f, b = product(); f = op === '+' ? v => a(v) + b(v) : v => a(v) - b(v); } return f; };
  const product = (): Fn => { let f = unary(); while (peek() === '*' || peek() === '/') { const op = take(), a = f, b = unary(); f = op === '*' ? v => a(v) * b(v) : v => a(v) / b(v); } return f; };
  // -2 ^ 2 is -(2 ^ 2), as in maths; ^ groups to the right.
  const unary = (): Fn => { if (peek() === '-') { take(); const a = unary(); return v => -a(v); } if (peek() === '+') take(); return power(); };
  const power = (): Fn => { const a = atom(); if (peek() !== '^') return a; take(); const b = unary(); return v => a(v) ** b(v); };
  const atom = (): Fn => {
    const t = take();
    if (t === undefined) throw new Error(`Unfinished formula ${src}`);
    if (t === '(') { const f = sum(); take(')'); return f; }
    if (/^\d|^\./.test(t)) { const n = Number(t); return () => n; }
    if (FUNCS[t] && peek() === '(') {
      take('('); const args = [sum()]; while (peek() === ',') { take(); args.push(sum()); } take(')');
      return v => FUNCS[t](...args.map(a => a(v)));
    }
    if (names.includes(t)) return v => v[t];
    throw new Error(`Unknown name ${t} in ${src}`);
  };
  const f = sum();
  if (i < tokens.length) throw new Error(`Unexpected ${tokens[i]} in ${src}`);
  return f;
}

// Fractional index where a - b first changes sign (b defaults to zero), for a break-even mark; null when it never does.
export function crossing(a: number[], b?: number[]): number | null {
  const d = a.map((v, i) => v - (b ? b[i] : 0));
  for (let i = 0; i < d.length - 1; i++) {
    const p = d[i], q = d[i + 1];
    if (p === 0) return i;
    if (p * q <= 0) return i + p / (p - q);
  }
  return d[d.length - 1] === 0 ? d.length - 1 : null;
}

// The AI's fixed chart numbers must match its own formulas at the starting values (labels are the x values).
// A mismatch means a wrong formula, such as a yearly rate used as a monthly one, so the page keeps the fixed chart.
export function agrees(labels: string[], series: number[][], lines: Fn[], vars: Vars, x: string): boolean {
  const xs = labels.map(l => /\d/.test(l) ? Number(l.replace(/[^\d.eE-]/g, '')) : NaN);
  if (lines.length !== series.length || xs.some(v => !Number.isFinite(v))) return false;
  const scale = Math.max(1, ...series.flat().map(Math.abs));
  return series.every((s, k) => s.length === xs.length && s.every((v, i) => Math.abs(lines[k]({ ...vars, [x]: xs[i] }) - v) <= 0.02 * scale));
}

// Polygons between two series, split where they cross; pos is true where a is at or above b.
export function bands(xs: number[], a: number[], b: number[]): { pos: boolean; pts: [number, number][] }[] {
  const out: { pos: boolean; pts: [number, number][] }[] = [];
  let top: [number, number][] = [], bot: [number, number][] = [], pos: boolean | null = null;
  const flush = () => { if (top.length > 1 && pos !== null) out.push({ pos, pts: [...top, ...bot.reverse()] }); };
  for (let i = 0; i < xs.length; i++) {
    const d = a[i] - b[i], p = d >= 0;
    if (pos !== null && p !== pos) {
      const d0 = a[i - 1] - b[i - 1], t = d0 / (d0 - d);
      const c: [number, number] = [xs[i - 1] + (xs[i] - xs[i - 1]) * t, a[i - 1] + (a[i] - a[i - 1]) * t];
      top.push(c); bot.push(c); flush(); top = [c]; bot = [c];
    }
    pos = p; top.push([xs[i], a[i]]); bot.push([xs[i], b[i]]);
  }
  flush();
  return out;
}

// How a prediction is judged: within half a percent of the starting value counts as staying the same.
export function direction(before: number, after: number): 'up' | 'down' | 'same' {
  return Math.abs(after - before) <= 0.005 * Math.max(Math.abs(before), 1) ? 'same' : after > before ? 'up' : 'down';
}
