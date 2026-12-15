<script lang="ts">
  import { appInfo, type AppInfo } from './lib/backend';

  let info = $state<AppInfo | null>(null);
  let error = $state<string | null>(null);

  appInfo().then(
    (v) => (info = v),
    (e) => (error = String(e)),
  );
</script>

<main>
  {#if info}
    <h1 data-testid="name">{info.name}</h1>
    <p data-testid="version">버전 {info.version}</p>
  {:else if error}
    <p data-testid="error">오류: {error}</p>
  {:else}
    <p>불러오는 중…</p>
  {/if}
</main>

<style>
  main { display: grid; place-content: center; height: 100vh; text-align: center; }
  h1 { margin: 0 0 0.5rem; font-size: 3rem; }
  p { margin: 0; color: #a8a8b8; }
</style>
