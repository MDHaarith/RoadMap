// Receives the app's anonymous statistics and crash reports, and lets the owner download them as JSON.
// POST /e        one event from the app: {event, install, time, props}
// GET  /export   every event (or those since ?since=YYYY-MM-DD), with the EXPORT_KEY secret as a Bearer token
const MAX_BODY = 32 * 1024;

async function sameSecret(a, b) {
  // Hashing first makes both sides the same length, as timingSafeEqual requires.
  const enc = new TextEncoder();
  const [x, y] = await Promise.all([a, b].map(s => crypto.subtle.digest('SHA-256', enc.encode(s))));
  return crypto.subtle.timingSafeEqual(x, y);
}

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    const cors = { 'Access-Control-Allow-Origin': env.SITE, 'Access-Control-Allow-Headers': 'Authorization', 'Access-Control-Allow-Methods': 'GET', 'Vary': 'Origin' };
    if (req.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });

    if (req.method === 'POST' && url.pathname === '/e') {
      const text = await req.text();
      if (text.length > MAX_BODY) return new Response('Too large', { status: 413 });
      let b;
      try { b = JSON.parse(text); } catch { return new Response('Bad JSON', { status: 400 }); }
      const props = b && b.props;
      if (!/^[a-z_]{1,40}$/.test(b?.event) || !/^[0-9a-f]{64}$/.test(b?.install) || !props || typeof props !== 'object' || Array.isArray(props))
        return new Response('Bad event', { status: 400 });
      // shortcut: no rate limit per install; add Cloudflare's rate-limiting binding if junk events show up.
      await env.DB.prepare('INSERT INTO events (received, sent, event, install, version, os, props) VALUES (?, ?, ?, ?, ?, ?, ?)')
        .bind(new Date().toISOString(), String(b.time ?? '').slice(0, 40), b.event, b.install, String(props.app_version ?? '').slice(0, 20), String(props.os ?? '').slice(0, 20), JSON.stringify(props))
        .run();
      return new Response(null, { status: 204 });
    }

    if (req.method === 'GET' && url.pathname === '/export') {
      const auth = req.headers.get('Authorization') || '';
      if (!env.EXPORT_KEY || !(await sameSecret(auth, `Bearer ${env.EXPORT_KEY}`))) return new Response('Wrong key', { status: 401, headers: cors });
      const since = /^\d{4}-\d{2}-\d{2}$/.test(url.searchParams.get('since') || '') ? url.searchParams.get('since') : '0000';
      const { results } = await env.DB.prepare('SELECT received, sent, event, install, version, os, props FROM events WHERE received >= ? ORDER BY id LIMIT 200000').bind(since).all();
      const events = results.map(r => ({ ...r, props: JSON.parse(r.props) }));
      const day = new Date().toISOString().slice(0, 10);
      return new Response(JSON.stringify({ exported: new Date().toISOString(), since: since === '0000' ? null : since, count: events.length, events }, null, 1), {
        headers: { ...cors, 'Content-Type': 'application/json', 'Content-Disposition': `attachment; filename="roadmap-telemetry-${day}.json"` }
      });
    }

    return new Response('Not found', { status: 404, headers: cors });
  }
};
