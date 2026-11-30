<script lang="ts">
  import { icon } from '../lib/format';
  let { name }: { name: string } = $props();
</script>
{#if name === 'empty-route'}
  <svg class="empty-route" viewBox="0 0 88 48" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M8 36h22c16 0 8-24 26-24h24" /><circle cx="8" cy="36" r="4" fill="var(--bg)" /><circle cx="44" cy="24" r="4" fill="var(--bg)" /><circle cx="80" cy="12" r="4" fill="var(--accent)" stroke="var(--accent)" /></svg>
{:else}{@html icon(name)}{/if}
