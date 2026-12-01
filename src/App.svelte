<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import {
    api,
    detectHevc,
    type Bootstrap,
    type Folder,
    type ScanProgress,
    type Tag,
    type UpdateInfo,
    type Video,
  } from "./lib/api";
  import Library from "./Library.svelte";
  import Player from "./Player.svelte";
  import SettingsView from "./Settings.svelte";

  let boot = $state<Bootstrap | null>(null);
  let videos = $state<Video[]>([]);
  let folders = $state<Folder[]>([]);
  let tags = $state<Tag[]>([]);
  let view = $state<"library" | "player" | "settings">("library");
  let playing = $state<{ video: Video; startAt: number | null } | null>(null);
  let scan = $state<ScanProgress | null>(null);
  let error = $state<string | null>(null);
  let update = $state<UpdateInfo | null>(null);

  let reloadTimer: ReturnType<typeof setTimeout> | null = null;

  async function reload() {
    try {
      [videos, folders, tags] = await Promise.all([api.listVideos(), api.listFolders(), api.listTags()]);
    } catch (e) {
      error = String(e);
    }
  }

  function scheduleReload() {
    if (reloadTimer) return;
    reloadTimer = setTimeout(() => {
      reloadTimer = null;
      reload();
    }, 400);
  }

  onMount(() => {
    const unlisten: Promise<() => void>[] = [];
    (async () => {
      await api.setCapabilities(detectHevc());
      boot = await api.bootstrap();
      if (boot.scanning) scan = { phase: "walk", done: 0, total: 0, message: null };
      await reload();
      // Startup update check (can be turned off in Settings). Failures stay silent here;
      // the Settings screen shows errors when the user checks by hand.
      if (boot.settings.autoUpdateCheck) {
        api
          .checkUpdate()
          .then((info) => {
            if (info.newer) update = info;
          })
          .catch(() => {});
      }
    })().catch((e) => (error = String(e)));

    unlisten.push(
      listen<ScanProgress>("scan-progress", (e) => {
        scan = e.payload;
        if (e.payload.phase === "error") error = e.payload.message;
        if (e.payload.phase === "done") setTimeout(() => (scan = null), 1500);
      }),
    );
    unlisten.push(listen("library-changed", () => scheduleReload()));
    unlisten.push(
      listen<{ id: number }>("thumb-ready", (e) => {
        const v = videos.find((x) => x.id === e.payload.id);
        if (v) v.hasThumb = true;
      }),
    );
    return () => unlisten.forEach((p) => p.then((f) => f()));
  });

  function play(video: Video, startAt: number | null) {
    playing = { video, startAt };
    view = "player";
  }

  async function closePlayer() {
    view = "library";
    playing = null;
    await reload();
  }

  async function closeSettings() {
    boot = await api.bootstrap();
    view = "library";
    await reload();
  }

  const scanText = $derived.by(() => {
    if (!scan) return "";
    switch (scan.phase) {
      case "walk":
        return "フォルダを調べています…";
      case "probe":
        return `動画情報を読み込み中 ${scan.done} / ${scan.total}`;
      case "done":
        return "スキャン完了";
      case "error":
        return "スキャンでエラー";
    }
  });
</script>

{#if boot}
  <div class="app">
    <div class="layer" class:hidden={view !== "library"}>
      <Library
        {boot}
        {videos}
        {folders}
        {tags}
        {scanText}
        scanning={scan !== null && scan.phase !== "done" && scan.phase !== "error"}
        onPlay={play}
        onReload={reload}
        onOpenSettings={() => (view = "settings")}
        active={view === "library"}
        {update}
        onDismissUpdate={() => (update = null)}
      />
    </div>
    {#if view === "player" && playing}
      <div class="layer">
        <Player
          video={playing.video}
          startAt={playing.startAt}
          skipSeconds={boot.settings.skipSeconds}
          onClose={closePlayer}
        />
      </div>
    {/if}
    {#if view === "settings"}
      <div class="layer">
        <SettingsView {boot} {folders} onClose={closeSettings} onReload={reload} />
      </div>
    {/if}
    {#if error}
      <div class="toast" role="alert">
        <span>{error}</span>
        <button onclick={() => (error = null)}>閉じる</button>
      </div>
    {/if}
  </div>
{:else if error}
  <div class="center">起動に失敗しました: {error}</div>
{:else}
  <div class="center muted">読み込み中…</div>
{/if}

<style>
  .app {
    position: relative;
    height: 100%;
  }
  .layer {
    position: absolute;
    inset: 0;
  }
  .hidden {
    visibility: hidden;
    pointer-events: none;
  }
  .center {
    height: 100%;
    display: grid;
    place-items: center;
  }
  .toast {
    position: absolute;
    right: 16px;
    bottom: 16px;
    max-width: 560px;
    display: flex;
    gap: 12px;
    align-items: center;
    background: #3a1f24;
    border: 1px solid var(--danger);
    border-radius: 8px;
    padding: 10px 14px;
    z-index: 50;
  }
</style>
