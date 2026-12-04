<script lang="ts">
  import { ask, message } from "@tauri-apps/plugin-dialog";
  import {
    api,
    fmtBitrate,
    fmtDate,
    fmtDuration,
    fmtSize,
    fmtVersion,
    folderName,
    norm,
    thumbUrl,
    type Bootstrap,
    type Folder,
    type Tag,
    type UpdateInfo,
    type Video,
  } from "./lib/api";

  type Props = {
    boot: Bootstrap;
    videos: Video[];
    folders: Folder[];
    tags: Tag[];
    scanText: string;
    scanning: boolean;
    onPlay: (v: Video, startAt: number | null) => void;
    onReload: () => Promise<void>;
    onOpenSettings: () => void;
    active: boolean;
    update: UpdateInfo | null;
    onDismissUpdate: () => void;
  };
  let {
    boot,
    videos,
    folders,
    tags,
    scanText,
    scanning,
    onPlay,
    onReload,
    onOpenSettings,
    active,
    update,
    onDismissUpdate,
  }: Props = $props();

  async function openRelease(url: string) {
    try {
      await api.openReleasePage(url);
    } catch {
      /* the Settings screen shows errors; nothing to do here */
    }
  }

  type Filter =
    | { kind: "all" }
    | { kind: "folder"; id: number }
    | { kind: "fav" }
    | { kind: "resume" }
    | { kind: "tag"; id: number }
    | { kind: "missing" };
  type SortKey = "name" | "added" | "mtime" | "size" | "duration";

  let search = $state("");
  let filter = $state<Filter>({ kind: "all" });
  // Sort order and grid/list view are kept across app restarts (localStorage).
  const VIEW_KEY = "libraryView";
  const SORT_KEYS: SortKey[] = ["name", "added", "mtime", "size", "duration"];
  const savedView = loadView();
  let sortKey = $state<SortKey>(savedView.sortKey);
  let sortDesc = $state(savedView.sortDesc);
  let viewMode = $state<"grid" | "list">(savedView.viewMode);

  function loadView(): { sortKey: SortKey; sortDesc: boolean; viewMode: "grid" | "list" } {
    const fallback = { sortKey: "name" as SortKey, sortDesc: false, viewMode: "grid" as const };
    try {
      const v = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "null");
      if (!v || typeof v !== "object") return fallback;
      return {
        sortKey: SORT_KEYS.includes(v.sortKey) ? v.sortKey : fallback.sortKey,
        sortDesc: v.sortDesc === true,
        viewMode: v.viewMode === "list" ? "list" : "grid",
      };
    } catch {
      return fallback;
    }
  }

  $effect(() => {
    localStorage.setItem(VIEW_KEY, JSON.stringify({ sortKey, sortDesc, viewMode }));
  });
  let selectedId = $state<number | null>(null);
  let newTag = $state("");
  let probeText = $state<string | null>(null);

  const collator = new Intl.Collator("ja", { numeric: true, sensitivity: "base" });

  const filtered = $derived.by(() => {
    const terms = norm(search).split(/\s+/).filter(Boolean);
    const f = filter;
    let list = videos.filter((v) => {
      if (f.kind === "missing") {
        if (!v.missing) return false;
      } else if (v.missing) return false;
      if (f.kind === "folder" && v.folderId !== f.id) return false;
      if (f.kind === "fav" && !v.favorite) return false;
      if (f.kind === "resume" && v.positionSec == null) return false;
      if (f.kind === "tag" && !v.tagIds.includes(f.id)) return false;
      if (terms.length) {
        const hay = norm(v.path);
        if (!terms.every((t) => hay.includes(t))) return false;
      }
      return true;
    });
    const dir = sortDesc ? -1 : 1;
    const key = sortKey;
    list = list.slice().sort((a, b) => {
      let r = 0;
      if (key === "name") r = collator.compare(a.fileName, b.fileName);
      else if (key === "added") r = a.addedAt - b.addedAt;
      else if (key === "mtime") r = a.mtime - b.mtime;
      else if (key === "size") r = a.size - b.size;
      else if (key === "duration") r = (a.durationSec ?? 0) - (b.durationSec ?? 0);
      return r * dir || collator.compare(a.fileName, b.fileName);
    });
    return list;
  });

  const selected = $derived(videos.find((v) => v.id === selectedId) ?? null);
  const tagById = $derived(new Map(tags.map((t) => [t.id, t])));
  const counts = $derived.by(() => {
    const live = videos.filter((v) => !v.missing);
    return {
      all: live.length,
      fav: live.filter((v) => v.favorite).length,
      resume: live.filter((v) => v.positionSec != null).length,
      missing: videos.length - live.length,
    };
  });

  function isActive(f: Filter): boolean {
    const cur = filter as Filter & { id?: number };
    return cur.kind === f.kind && (cur.id ?? null) === ((f as { id?: number }).id ?? null);
  }

  function closeDetail() {
    selectedId = null;
    probeText = null;
    newTag = "";
  }

  function select(v: Video) {
    if (selectedId !== v.id) probeText = null;
    selectedId = v.id;
  }

  async function toggleFavorite(v: Video) {
    v.favorite = !v.favorite;
    await api.setFavorite(v.id, v.favorite);
  }

  async function addTag(v: Video) {
    const name = newTag.trim();
    if (!name) return;
    await api.addTag(v.id, name);
    newTag = "";
    await onReload();
  }

  async function removeTag(v: Video, tagId: number) {
    await api.removeTag(v.id, tagId);
    await onReload();
  }

  async function showProbe(v: Video) {
    const raw = await api.probeJson(v.id);
    try {
      probeText = raw ? JSON.stringify(JSON.parse(raw), null, 2) : "（情報なし）";
    } catch {
      probeText = raw;
    }
  }

  function playMode(v: Video): string {
    if (!v.probed) return "解析待ち";
    if (!v.needsTranscode) return "そのまま再生";
    if (v.cached) return "変換済み（キャッシュ）";
    return v.videoCodec === "h264" ? "初回は音声を変換（数秒〜）" : "初回は映像も変換（時間がかかります）";
  }

  let deleting = false;

  async function deleteVideo(v: Video) {
    if (deleting) return;
    deleting = true;
    try {
      const text = v.missing
        ? `「${v.fileName}」を一覧から外しますか？\nファイルはすでに見つかりません。タグ・お気に入り・再生位置の記録も消えます。`
        : `「${v.fileName}」をごみ箱に移動しますか？\n${v.path}\n\nタグ・お気に入り・再生位置の記録も消えます。`;
      const ok = await ask(text, { title: "動画の削除", kind: "warning", okLabel: "削除", cancelLabel: "キャンセル" });
      if (!ok) return;
      const list = filtered;
      const i = list.findIndex((x) => x.id === v.id);
      const next = list[i + 1] ?? list[i - 1] ?? null;
      try {
        await api.deleteVideo(v.id);
      } catch (err) {
        await message(String(err), { title: "削除できませんでした", kind: "error" });
        return;
      }
      if (selectedId === v.id) {
        closeDetail();
        if (next) {
          select(next);
          document.getElementById(`v-${next.id}`)?.focus();
        }
      }
      await onReload();
    } finally {
      deleting = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    const t = e.target as HTMLElement | null;
    if (!active || !selected) return;
    // Leave keys to focused controls (e.g. Enter on a button must not start playback).
    // Esc closes the detail panel, also when one of its buttons has focus (not while typing).
    if (e.key === "Escape") {
      if (t?.closest("input, select, textarea, [contenteditable]")) return;
      e.preventDefault();
      closeDetail();
      return;
    }
    // Video cards are buttons too, but they keep list navigation.
    const ctl = t?.closest("input, select, textarea, button, a, [contenteditable]");
    if (ctl && !ctl.classList.contains("card")) return;
    if (e.key === "Enter") {
      e.preventDefault();
      onPlay(selected, selected.positionSec);
    } else if (e.key === "Delete") {
      e.preventDefault();
      deleteVideo(selected);
    } else if (e.key === "ArrowRight" || e.key === "ArrowLeft" || e.key === "ArrowDown" || e.key === "ArrowUp") {
      const i = filtered.findIndex((v) => v.id === selected.id);
      if (i < 0) return;
      const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : -1;
      const next = filtered[i + step];
      if (next) {
        e.preventDefault();
        select(next);
        document.getElementById(`v-${next.id}`)?.scrollIntoView({ block: "nearest" });
      }
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="lib">
  <aside class="side">
    <div class="brand">Mikura<span>Video Library</span></div>
    <nav>
      <button class:active={isActive({ kind: "all" })} onclick={() => (filter = { kind: "all" })}>
        すべて <span class="n">{counts.all}</span>
      </button>
      <button class:active={isActive({ kind: "fav" })} onclick={() => (filter = { kind: "fav" })}>
        ★ お気に入り <span class="n">{counts.fav}</span>
      </button>
      <button class:active={isActive({ kind: "resume" })} onclick={() => (filter = { kind: "resume" })}>
        ▶ 再生途中 <span class="n">{counts.resume}</span>
      </button>

      <div class="sec">フォルダ</div>
      {#each folders.filter((f) => f.enabled) as f (f.id)}
        <button
          class:active={isActive({ kind: "folder", id: f.id })}
          title={f.path}
          onclick={() => (filter = { kind: "folder", id: f.id })}
        >
          {folderName(f.path)}
          {#if !f.exists}<span class="warn" title="フォルダが見つかりません">!</span>{/if}
          <span class="n">{f.videoCount}</span>
        </button>
      {/each}

      {#if tags.length}
        <div class="sec">タグ</div>
        {#each tags as t (t.id)}
          <button class:active={isActive({ kind: "tag", id: t.id })} onclick={() => (filter = { kind: "tag", id: t.id })}>
            # {t.name} <span class="n">{t.count}</span>
          </button>
        {/each}
      {/if}

      {#if counts.missing}
        <div class="sec">その他</div>
        <button class:active={isActive({ kind: "missing" })} onclick={() => (filter = { kind: "missing" })}>
          見つからないファイル <span class="n">{counts.missing}</span>
        </button>
      {/if}
    </nav>
    <div class="side-foot">
      <button onclick={() => api.startScan()} disabled={scanning}>再スキャン</button>
      <button onclick={onOpenSettings}>設定</button>
    </div>
  </aside>

  <main class="main">
    <header class="bar">
      <input class="search" type="search" placeholder="ファイル名・パスで検索（空白で AND）" bind:value={search} />
      <select bind:value={sortKey} title="並べ替え">
        <option value="name">名前</option>
        <option value="added">追加日</option>
        <option value="mtime">更新日</option>
        <option value="size">サイズ</option>
        <option value="duration">長さ</option>
      </select>
      <button onclick={() => (sortDesc = !sortDesc)} title="昇順／降順">{sortDesc ? "↓ 降順" : "↑ 昇順"}</button>
      <div class="seg">
        <button class:on={viewMode === "grid"} onclick={() => (viewMode = "grid")}>グリッド</button>
        <button class:on={viewMode === "list"} onclick={() => (viewMode = "list")}>リスト</button>
      </div>
      <span class="count muted">{filtered.length} 件</span>
      {#if scanText}<span class="scan">{scanText}</span>{/if}
    </header>

    {#if !boot.ffprobe}
      <div class="notice">ffmpeg / ffprobe が見つかりません。設定画面で ffmpeg のフォルダを指定してください。</div>
    {/if}

    {#if update?.newer}
      <div class="update" role="status">
        <span>
          新しいバージョン <strong>{fmtVersion(update.latest)}</strong> が公開されています（いまは {fmtVersion(update.current)}）。
        </span>
        <button class="primary" onclick={() => openRelease(update.url)}>リリースページを開く</button>
        <button onclick={onDismissUpdate} title="閉じる" aria-label="閉じる">×</button>
      </div>
    {/if}

    <div class="scroll">
      {#if filtered.length === 0}
        <div class="empty muted">
          {videos.length === 0 ? (scanning ? "スキャン中です…" : "動画がありません。設定でフォルダを追加してください。") : "条件に合う動画がありません。"}
        </div>
      {:else if viewMode === "grid"}
        <div class="grid">
          {#each filtered as v (v.id)}
            {@const thumb = thumbUrl(boot, v)}
            <button
              id={`v-${v.id}`}
              class="card"
              class:sel={v.id === selectedId}
              onclick={() => select(v)}
              ondblclick={() => onPlay(v, v.positionSec)}
            >
              <div class="thumb">
                {#if thumb}
                  <img src={thumb} alt="" loading="lazy" decoding="async" />
                {:else}
                  <div class="ph">{v.container?.toUpperCase() ?? ""}</div>
                {/if}
                <span class="dur">{fmtDuration(v.durationSec)}</span>
                {#if v.favorite}<span class="fav">★</span>{/if}
                {#if v.positionSec != null && v.durationSec}
                  <span class="prog" style={`width:${Math.min(100, (v.positionSec / v.durationSec) * 100)}%`}></span>
                {/if}
              </div>
              <div class="name" title={v.fileName}>{v.fileName}</div>
            </button>
          {/each}
        </div>
      {:else}
        <table class="list">
          <thead>
            <tr><th></th><th>名前</th><th>長さ</th><th>解像度</th><th>サイズ</th><th>更新日</th></tr>
          </thead>
          <tbody>
            {#each filtered as v (v.id)}
              <tr
                id={`v-${v.id}`}
                class:sel={v.id === selectedId}
                onclick={() => select(v)}
                ondblclick={() => onPlay(v, v.positionSec)}
              >
                <td class="star">{v.favorite ? "★" : ""}</td>
                <td class="lname" title={v.path}>{v.fileName}</td>
                <td>{fmtDuration(v.durationSec)}</td>
                <td>{v.width ? `${v.width}×${v.height}` : "-"}</td>
                <td>{fmtSize(v.size)}</td>
                <td>{fmtDate(v.mtime)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </div>
  </main>

  {#if selected}
    {@const v = selected}
    {@const thumb = thumbUrl(boot, v)}
    <aside class="detail">
      <div class="dhead">
        <span class="muted">動画情報</span>
        <button class="close" onclick={closeDetail} title="閉じる (Esc)" aria-label="閉じる">×</button>
      </div>
      <div class="dthumb">
        {#if thumb}<img src={thumb} alt="" />{:else}<div class="ph">サムネイルなし</div>{/if}
      </div>
      <h2 title={v.fileName}>{v.fileName}</h2>
      <div class="actions">
        {#if v.positionSec != null}
          <button class="primary" onclick={() => onPlay(v, v.positionSec)} disabled={v.missing}>
            ▶ 続きから（{fmtDuration(v.positionSec)}）
          </button>
          <button onclick={() => onPlay(v, 0)} disabled={v.missing}>最初から</button>
        {:else}
          <button class="primary" onclick={() => onPlay(v, 0)} disabled={v.missing}>▶ 再生</button>
        {/if}
        <button class="favbtn" class:on={v.favorite} onclick={() => toggleFavorite(v)} title="お気に入り">
          {v.favorite ? "★" : "☆"}
        </button>
      </div>

      <dl>
        <dt>長さ</dt><dd>{fmtDuration(v.durationSec)}</dd>
        <dt>解像度</dt><dd>{v.width ? `${v.width} × ${v.height}` : "-"}</dd>
        <dt>映像</dt><dd>{v.videoCodec ?? "-"}</dd>
        <dt>音声</dt><dd>{v.audioCodec ?? "-"}{v.audioChannels ? ` (${v.audioChannels}ch)` : ""}</dd>
        <dt>ビットレート</dt><dd>{fmtBitrate(v.bitrate)}</dd>
        <dt>形式</dt><dd>{v.container ?? "-"}</dd>
        <dt>サイズ</dt><dd>{fmtSize(v.size)}</dd>
        <dt>更新日</dt><dd>{fmtDate(v.mtime)}</dd>
        <dt>追加日</dt><dd>{fmtDate(v.addedAt)}</dd>
        <dt>再生方法</dt><dd>{playMode(v)}</dd>
        <dt>場所</dt><dd class="path">{v.path}</dd>
      </dl>

      <div class="tags">
        {#each v.tagIds as tid (tid)}
          {@const t = tagById.get(tid)}
          {#if t}
            <span class="tag">#{t.name}<button onclick={() => removeTag(v, tid)} title="外す">×</button></span>
          {/if}
        {/each}
      </div>
      <form
        class="tagform"
        onsubmit={(e) => {
          e.preventDefault();
          addTag(v);
        }}
      >
        <input list="tag-names" placeholder="タグを追加" bind:value={newTag} />
        <button type="submit">追加</button>
        <datalist id="tag-names">
          {#each tags as t (t.id)}<option value={t.name}></option>{/each}
        </datalist>
      </form>

      <div class="more">
        <button onclick={() => api.reveal(v.id)}>エクスプローラーで表示</button>
        <button onclick={() => (probeText ? (probeText = null) : showProbe(v))}>
          {probeText ? "詳細を閉じる" : "詳細情報 (ffprobe)"}
        </button>
      </div>
      {#if probeText}<pre class="probe">{probeText}</pre>{/if}
    </aside>
  {/if}
</div>

<style>
  .lib {
    display: flex;
    height: 100%;
  }
  .side {
    width: 230px;
    flex: none;
    background: var(--panel);
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
  }
  .brand {
    font-weight: 600;
    font-size: 18px;
    padding: 16px 16px 8px;
  }
  .brand span {
    display: block;
    font-weight: normal;
    font-size: 12px;
    color: var(--muted);
    letter-spacing: 0.04em;
  }
  nav {
    flex: 1;
    overflow-y: auto;
    padding: 4px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  nav button {
    background: transparent;
    border: none;
    text-align: left;
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 6px 10px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  nav button:hover {
    background: var(--panel-2);
  }
  nav button.active {
    background: #2b3350;
  }
  .n {
    margin-left: auto;
    color: var(--muted);
    font-size: 12px;
  }
  .warn {
    color: var(--danger);
    font-weight: bold;
  }
  .sec {
    font-size: 12px;
    color: var(--muted);
    margin: 12px 10px 4px;
  }
  .side-foot {
    display: flex;
    gap: 8px;
    padding: 12px;
    border-top: 1px solid var(--line);
  }
  .side-foot button {
    flex: 1;
  }

  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 10px 14px;
    border-bottom: 1px solid var(--line);
  }
  .search {
    flex: 1;
    min-width: 160px;
  }
  .seg {
    display: flex;
  }
  .seg button {
    border-radius: 0;
  }
  .seg button:first-child {
    border-radius: 6px 0 0 6px;
  }
  .seg button:last-child {
    border-radius: 0 6px 6px 0;
    border-left: none;
  }
  .seg button.on {
    background: #2b3350;
  }
  .count {
    white-space: nowrap;
  }
  .scan {
    white-space: nowrap;
    color: var(--accent);
    font-size: 12px;
  }
  .notice {
    margin: 10px 14px 0;
    padding: 8px 12px;
    border: 1px solid var(--fav);
    border-radius: 6px;
    color: var(--fav);
  }
  .update {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 14px 0;
    padding: 8px 12px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: rgba(91, 124, 250, 0.12);
  }
  .update span {
    flex: 1;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 14px;
  }
  .empty {
    padding: 40px;
    text-align: center;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 14px;
  }
  .card {
    padding: 0;
    background: transparent;
    border: 2px solid transparent;
    border-radius: 8px;
    text-align: left;
    overflow: hidden;
  }
  .card:hover {
    background: var(--panel);
    border-color: transparent;
  }
  .card.sel {
    border-color: var(--accent);
    background: var(--panel);
  }
  .thumb {
    position: relative;
    aspect-ratio: 16 / 9;
    background: #0b0c0f;
    border-radius: 6px;
    overflow: hidden;
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .ph {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: #555b68;
    font-size: 13px;
  }
  .dur {
    position: absolute;
    right: 6px;
    bottom: 6px;
    background: rgba(0, 0, 0, 0.75);
    font-size: 12px;
    padding: 1px 5px;
    border-radius: 4px;
  }
  .fav {
    position: absolute;
    left: 6px;
    top: 4px;
    color: var(--fav);
    text-shadow: 0 0 3px #000;
  }
  .prog {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: #e53935;
  }
  .name {
    padding: 6px 4px 8px;
    font-size: 13px;
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-all;
  }

  .list {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
  }
  .list th {
    text-align: left;
    color: var(--muted);
    font-weight: normal;
    padding: 4px 8px;
    border-bottom: 1px solid var(--line);
    position: sticky;
    top: -14px;
    background: var(--bg);
  }
  .list td {
    padding: 5px 8px;
    border-bottom: 1px solid #1d2027;
    white-space: nowrap;
  }
  .list tr {
    cursor: default;
  }
  .list tr:hover {
    background: var(--panel);
  }
  .list tr.sel {
    background: #2b3350;
  }
  .lname {
    max-width: 0;
    width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .star {
    color: var(--fav);
    width: 18px;
  }

  .detail {
    width: 380px;
    flex: none;
    border-left: 1px solid var(--line);
    background: var(--panel);
    overflow-y: auto;
    padding: 14px;
  }
  .dhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: -4px 0 8px;
    font-size: 12px;
  }
  .close {
    background: transparent;
    border-color: transparent;
    font-size: 18px;
    line-height: 1;
    padding: 4px 10px;
  }
  .close:hover {
    background: var(--panel-2);
    border-color: var(--line);
  }
  .dthumb {
    aspect-ratio: 16 / 9;
    background: #0b0c0f;
    border-radius: 6px;
    overflow: hidden;
  }
  .dthumb img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  h2 {
    font-size: 15px;
    margin: 12px 0;
    word-break: break-all;
    line-height: 1.4;
  }
  .actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .favbtn {
    margin-left: auto;
    font-size: 16px;
    padding: 4px 12px;
  }
  .favbtn.on {
    color: var(--fav);
  }
  dl {
    display: grid;
    grid-template-columns: 90px 1fr;
    gap: 6px 10px;
    margin: 16px 0;
    font-size: 13px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .path {
    word-break: break-all;
    font-size: 12px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 8px;
  }
  .tag {
    background: #2b3350;
    border-radius: 12px;
    padding: 2px 4px 2px 10px;
    font-size: 12px;
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .tag button {
    background: transparent;
    border: none;
    padding: 2px 8px;
    margin: -2px 0;
    color: var(--muted);
    font-size: 14px;
    line-height: 1;
  }
  .tag button:hover {
    color: var(--danger);
  }
  .tagform {
    display: flex;
    gap: 6px;
  }
  .tagform input {
    flex: 1;
    min-width: 0;
  }
  .more {
    display: flex;
    gap: 8px;
    margin-top: 14px;
    flex-wrap: wrap;
  }
  .probe {
    font-size: 11px;
    background: #0e0f13;
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 8px;
    max-height: 400px;
    overflow: auto;
    white-space: pre;
  }
</style>
