<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, fmtDuration, type Video } from "./lib/api";

  type Props = { video: Video; startAt: number | null; skipSeconds: number; onClose: () => void };
  let { video, startAt, skipSeconds, onClose }: Props = $props();

  let status = $state<"loading" | "converting" | "ready" | "error">("loading");
  let progress = $state(0);
  let message = $state<string | null>(null);
  let url = $state<string | null>(null);

  let el = $state<HTMLVideoElement | null>(null);
  let paused = $state(true);
  let currentTime = $state(0);
  let duration = $state(0);
  let volume = $state(Number(localStorage.getItem("volume") ?? "1"));
  let muted = $state(false);
  let osd = $state<string | null>(null);
  let controlsVisible = $state(true);
  let fullscreen = $state(false);

  // Playback speed 0.1–2.0 in 0.1 steps. Kept across videos for this app session
  // (sessionStorage), back to 1.0 after the app restarts.
  const RATE_MIN = 0.1;
  const RATE_MAX = 2.0;
  const RATES = Array.from({ length: 20 }, (_, i) => (i + 1) / 10);
  let rate = $state(readRate());
  let rateMenu = $state(false);

  // Repeat (loop) the current video. Starts off for every video.
  let repeat = $state(false);

  function toggleRepeat() {
    repeat = !repeat;
    showOsd(repeat ? "リピート オン" : "リピート オフ");
    poke();
  }

  function readRate(): number {
    const v = Number(sessionStorage.getItem("playbackRate"));
    return v >= RATE_MIN && v <= RATE_MAX ? v : 1;
  }

  let osdTimer: ReturnType<typeof setTimeout> | undefined;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let clickTimer: ReturnType<typeof setTimeout> | undefined;
  let closed = false;

  $effect(() => {
    localStorage.setItem("volume", String(volume));
  });

  async function prepare() {
    try {
      const info = await api.preparePlayback(video.id);
      status = info.status;
      progress = info.progress;
      message = info.message;
      if (info.status === "ready") url = info.url;
    } catch (e) {
      status = "error";
      message = String(e);
    }
  }

  function savePosition() {
    if (!el || status !== "ready" || !isFinite(el.duration) || el.duration <= 0) return;
    api.savePosition(video.id, el.currentTime, el.duration).catch(() => {});
  }

  function showOsd(text: string) {
    osd = text;
    clearTimeout(osdTimer);
    osdTimer = setTimeout(() => (osd = null), 700);
  }

  function seek(delta: number) {
    if (!el) return;
    const max = isFinite(el.duration) ? el.duration : Infinity;
    el.currentTime = Math.min(Math.max(0, el.currentTime + delta), max);
    showOsd(`${delta > 0 ? "+" : "−"}${Math.abs(delta)}秒`);
    poke();
  }

  function togglePlay() {
    if (!el) return;
    if (el.paused) el.play().catch(() => {});
    else el.pause();
    poke();
  }

  function changeVolume(d: number) {
    volume = Math.round(Math.min(1, Math.max(0, volume + d)) * 100) / 100;
    muted = false;
    showOsd(`音量 ${Math.round(volume * 100)}%`);
  }

  function setRate(r: number) {
    const next = Math.round(Math.min(RATE_MAX, Math.max(RATE_MIN, r)) * 10) / 10;
    rate = next;
    if (el) {
      el.defaultPlaybackRate = next;
      el.playbackRate = next;
    }
    sessionStorage.setItem("playbackRate", String(next));
    showOsd(`速度 ${next.toFixed(1)}x`);
    poke();
  }

  async function setFullscreen(on: boolean) {
    try {
      await getCurrentWindow().setFullscreen(on);
      fullscreen = on;
    } catch {
      /* ignore */
    }
  }

  async function close() {
    if (closed) return;
    closed = true;
    savePosition();
    el?.pause();
    if (fullscreen) await setFullscreen(false);
    onClose();
  }

  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    switch (e.key) {
      case "ArrowLeft":
        seek(-skipSeconds);
        break;
      case "ArrowRight":
        seek(skipSeconds);
        break;
      case " ":
      case "k":
      case "K":
        togglePlay();
        break;
      case "ArrowUp":
        changeVolume(0.05);
        break;
      case "ArrowDown":
        changeVolume(-0.05);
        break;
      case "m":
      case "M":
        muted = !muted;
        showOsd(muted ? "ミュート" : "ミュート解除");
        break;
      case "f":
      case "F":
        setFullscreen(!fullscreen);
        break;
      case "Home":
        if (el) el.currentTime = 0;
        break;
      case "[":
        setRate(rate - 0.1);
        break;
      case "]":
        setRate(rate + 0.1);
        break;
      case "\\":
      case "¥":
        setRate(1);
        break;
      case "r":
      case "R":
        toggleRepeat();
        break;
      case "Escape":
        if (rateMenu) rateMenu = false;
        else if (fullscreen) setFullscreen(false);
        else close();
        break;
      default:
        return;
    }
    // Handle the key ourselves so Chromium's built-in media keys never double-seek.
    e.preventDefault();
    e.stopPropagation();
  }

  function poke() {
    controlsVisible = true;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (el && !el.paused && !rateMenu) controlsVisible = false;
    }, 2500);
  }

  function onVideoClick() {
    if (rateMenu) {
      rateMenu = false;
      return;
    }
    clearTimeout(clickTimer);
    clickTimer = setTimeout(togglePlay, 220);
  }

  function onVideoDblClick() {
    clearTimeout(clickTimer);
    setFullscreen(!fullscreen);
  }

  function onLoaded() {
    if (!el) return;
    if (startAt && startAt > 0 && startAt < el.duration - 3) el.currentTime = startAt;
    el.defaultPlaybackRate = rate;
    el.playbackRate = rate;
    el.play().catch(() => {});
    poke();
  }

  function onMediaError() {
    const err = el?.error;
    status = "error";
    message = `再生できませんでした（${err?.message || `コード ${err?.code ?? "?"}`}）`;
  }

  onMount(() => {
    window.addEventListener("keydown", onKey, { capture: true });
    const timer = setInterval(() => {
      if (el && !el.paused) savePosition();
    }, 5000);
    const offs = [
      listen<{ id: number; progress: number }>("transcode-progress", (e) => {
        if (e.payload.id === video.id) progress = e.payload.progress;
      }),
      listen<{ id: number; ok: boolean; message: string | null }>("transcode-done", (e) => {
        if (e.payload.id !== video.id) return;
        if (e.payload.ok) prepare();
        else {
          status = "error";
          message = e.payload.message;
        }
      }),
    ];
    // Start only after the listeners are registered, so a fast "done" event is not missed.
    Promise.all(offs).then(prepare);
    return () => {
      window.removeEventListener("keydown", onKey, { capture: true });
      clearInterval(timer);
      clearTimeout(hideTimer);
      clearTimeout(osdTimer);
      clearTimeout(clickTimer);
      savePosition();
      offs.forEach((p) => p.then((f) => f()));
    };
  });

  const nofocus = (e: MouseEvent) => e.preventDefault();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="player" class:hide-cursor={!controlsVisible} onmousemove={poke}>
  {#if status === "ready" && url}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video
      bind:this={el}
      src={url}
      bind:paused
      bind:currentTime
      bind:duration
      bind:volume
      bind:muted
      preload="auto"
      loop={repeat}
      onloadedmetadata={onLoaded}
      onpause={savePosition}
      onended={savePosition}
      onerror={onMediaError}
      onclick={onVideoClick}
      ondblclick={onVideoDblClick}
    ></video>
  {:else}
    <div class="state">
      {#if status === "loading"}
        <p class="muted">準備中…</p>
      {:else if status === "converting"}
        <p>再生用に変換しています（初回のみ）</p>
        <div class="bar"><div style={`width:${Math.round(progress * 100)}%`}></div></div>
        <p class="muted">{Math.round(progress * 100)}%</p>
      {:else}
        <p class="err">{message}</p>
        <button onclick={close}>一覧へ戻る</button>
      {/if}
    </div>
  {/if}

  {#if osd}<div class="osd">{osd}</div>{/if}

  <div class="top" class:gone={!controlsVisible}>
    <button onmousedown={nofocus} onclick={close}>← 一覧</button>
    <span class="title" title={video.path}>{video.fileName}</span>
  </div>

  {#if status === "ready"}
    <div class="controls" class:gone={!controlsVisible}>
      <input
        class="seekbar"
        type="range"
        min="0"
        max={duration || 0}
        step="0.1"
        value={currentTime}
        oninput={(e) => {
          if (el) el.currentTime = Number((e.target as HTMLInputElement).value);
        }}
      />
      <div class="row">
        <button onmousedown={nofocus} onclick={togglePlay} class="play">{paused ? "▶" : "❚❚"}</button>
        <button onmousedown={nofocus} onclick={() => seek(-skipSeconds)}>−{skipSeconds}秒</button>
        <button onmousedown={nofocus} onclick={() => seek(skipSeconds)}>+{skipSeconds}秒</button>
        <span class="time">{fmtDuration(currentTime)} / {fmtDuration(duration)}</span>
        <div class="ratewrap">
          <button
            onmousedown={nofocus}
            onclick={() => {
              rateMenu = !rateMenu;
              poke();
            }}
            class="ratebtn"
            class:changed={rate !== 1}
            title="再生速度（[ で遅く、] で速く、\ で 1.0x）"
          >
            {rate.toFixed(1)}x
          </button>
          {#if rateMenu}
            <div class="ratemenu" role="menu">
              {#each RATES as r (r)}
                <button
                  role="menuitemradio"
                  aria-checked={r === rate}
                  class:on={r === rate}
                  onmousedown={nofocus}
                  onclick={() => {
                    setRate(r);
                    rateMenu = false;
                  }}>{r.toFixed(1)}</button
                >
              {/each}
            </div>
          {/if}
        </div>
        <button
          onmousedown={nofocus}
          onclick={toggleRepeat}
          class="repeatbtn"
          class:on={repeat}
          aria-pressed={repeat}
          title="リピート再生（R）"
        >
          🔁 {repeat ? "オン" : "オフ"}
        </button>
        <span class="hint muted">← → {skipSeconds}秒 ・ Space 再生 ・ [ ] 速度 ・ R リピート ・ ↑↓ 音量 ・ F 全画面 ・ Esc 戻る</span>
        <button onmousedown={nofocus} onclick={() => (muted = !muted)}>{muted || volume === 0 ? "🔇" : "🔊"}</button>
        <input class="vol" type="range" min="0" max="1" step="0.01" bind:value={volume} />
        <button onmousedown={nofocus} onclick={() => setFullscreen(!fullscreen)}>{fullscreen ? "全画面解除" : "全画面"}</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .player {
    position: absolute;
    inset: 0;
    background: #000;
    overflow: hidden;
  }
  .hide-cursor {
    cursor: none;
  }
  video {
    width: 100%;
    height: 100%;
    display: block;
    object-fit: contain;
    background: #000;
  }
  .state {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .bar {
    width: 420px;
    height: 8px;
    background: #2a2d35;
    border-radius: 4px;
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transition: width 0.3s;
  }
  .err {
    color: var(--danger);
    max-width: 640px;
    text-align: center;
  }
  .osd {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    background: rgba(0, 0, 0, 0.65);
    padding: 12px 22px;
    border-radius: 10px;
    font-size: 22px;
    pointer-events: none;
  }
  .top {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 12px 16px 28px;
    background: linear-gradient(rgba(0, 0, 0, 0.7), transparent);
    transition: opacity 0.25s;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .controls {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    padding: 28px 16px 12px;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.8));
    transition: opacity 0.25s;
  }
  .gone {
    opacity: 0;
    pointer-events: none;
  }
  .seekbar {
    width: 100%;
    padding: 0;
    accent-color: var(--accent);
  }
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 6px;
  }
  .row button {
    background: rgba(255, 255, 255, 0.08);
    border-color: transparent;
  }
  .play {
    width: 48px;
  }
  .time {
    font-variant-numeric: tabular-nums;
    margin-left: 6px;
  }
  .hint {
    flex: 1;
    font-size: 12px;
    text-align: right;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .ratewrap {
    position: relative;
  }
  .repeatbtn {
    min-width: 76px;
  }
  .row .repeatbtn.on {
    color: var(--accent);
    background: rgba(91, 124, 250, 0.18);
  }
  .ratebtn {
    min-width: 56px;
    font-variant-numeric: tabular-nums;
  }
  .ratebtn.changed {
    color: var(--accent);
  }
  .ratemenu {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 50%;
    transform: translateX(-50%);
    display: grid;
    grid-template-columns: repeat(5, 52px);
    gap: 4px;
    padding: 8px;
    background: rgba(20, 22, 28, 0.96);
    border: 1px solid var(--line);
    border-radius: 8px;
    z-index: 10;
  }
  .ratemenu button {
    padding: 4px 0;
    font-variant-numeric: tabular-nums;
  }
  .ratemenu button.on {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }
  .vol {
    width: 100px;
    padding: 0;
    accent-color: var(--accent);
  }
  input[type="range"] {
    background: transparent;
    border: none;
  }
</style>
