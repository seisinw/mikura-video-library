<script lang="ts">
  import { onMount } from "svelte";
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import {
    api,
    fmtSize,
    fmtVersion,
    type Bootstrap,
    type CacheInfo,
    type Folder,
    type Settings,
    type UpdateInfo,
  } from "./lib/api";

  type Props = { boot: Bootstrap; folders: Folder[]; onClose: () => void; onReload: () => Promise<void> };
  let { boot, folders, onClose, onReload }: Props = $props();

  // svelte-ignore state_referenced_locally
  let form = $state<Settings>({ ...boot.settings });
  let cache = $state<CacheInfo | null>(null);
  let saved = $state(false);
  let err = $state<string | null>(null);
  let checking = $state(false);
  let updateInfo = $state<UpdateInfo | null>(null);

  async function checkUpdate() {
    checking = true;
    updateInfo = null;
    try {
      updateInfo = await api.checkUpdate();
    } catch (e) {
      err = String(e);
    } finally {
      checking = false;
    }
  }

  async function openRelease(url: string) {
    await run(() => api.openReleasePage(url));
  }

  async function refreshCache() {
    cache = await api.cacheInfo();
  }
  onMount(refreshCache);

  async function run(f: () => Promise<unknown>) {
    err = null;
    try {
      await f();
    } catch (e) {
      err = String(e);
    }
  }

  async function addFolder() {
    const dir = await open({ directory: true, multiple: false, title: "動画フォルダを選ぶ" });
    if (typeof dir === "string") await run(async () => {
      await api.addFolder(dir);
      await onReload();
    });
  }

  async function removeFolder(f: Folder) {
    const ok = await ask(`「${f.path}」を一覧から外しますか？\n動画ファイル自体は消えません。タグ・お気に入り・再生位置の記録は消えます。`, {
      title: "フォルダを外す",
      kind: "warning",
    });
    if (ok) await run(async () => {
      await api.removeFolder(f.id);
      await onReload();
    });
  }

  async function toggleFolder(f: Folder) {
    await run(async () => {
      await api.setFolderEnabled(f.id, !f.enabled);
      await onReload();
    });
  }

  async function pickCacheDir() {
    const dir = await open({ directory: true, multiple: false, title: "変換キャッシュの保存先" });
    if (typeof dir === "string") form.cacheDir = dir;
  }

  async function pickFfmpegDir() {
    const dir = await open({ directory: true, multiple: false, title: "ffmpeg.exe と ffprobe.exe があるフォルダ" });
    if (typeof dir === "string") form.ffmpegDir = dir;
  }

  async function save() {
    await run(async () => {
      form = await api.saveSettings({ ...form, skipSeconds: Number(form.skipSeconds), cacheMaxGb: Number(form.cacheMaxGb) });
      saved = true;
      setTimeout(() => (saved = false), 1500);
      await refreshCache();
    });
  }

  async function clearCache() {
    const ok = await ask("変換済みの動画キャッシュをすべて削除しますか？（元の動画は消えません）", {
      title: "キャッシュ削除",
      kind: "warning",
    });
    if (ok) await run(async () => {
      await api.clearCache();
      await refreshCache();
      await onReload();
    });
  }
</script>

<div class="settings">
  <header>
    <button onclick={onClose}>← 一覧へ戻る</button>
    <h1>設定</h1>
  </header>

  <div class="body">
    <section>
      <h2>動画フォルダ</h2>
      <p class="muted">サブフォルダも含めて調べます。チェックを外すと一覧に出なくなります（記録は残ります）。</p>
      <ul class="folders">
        {#each folders as f (f.id)}
          <li>
            <label>
              <input type="checkbox" checked={f.enabled} onchange={() => toggleFolder(f)} />
              <span class="path" class:missing={!f.exists}>{f.path}</span>
            </label>
            <span class="muted">{f.exists ? `${f.videoCount} 本` : "見つかりません"}</span>
            <button class="danger" onclick={() => removeFolder(f)}>外す</button>
          </li>
        {:else}
          <li class="muted">フォルダが登録されていません。</li>
        {/each}
      </ul>
      <div class="row">
        <button class="primary" onclick={addFolder}>＋ フォルダを追加</button>
        <button onclick={() => run(() => api.startScan())}>今すぐ再スキャン</button>
      </div>
    </section>

    <section>
      <h2>プレイヤー</h2>
      <label class="field">
        <span>← → キーで戻る／進む秒数</span>
        <input type="range" min="1" max="15" step="1" bind:value={form.skipSeconds} />
        <strong class="num">{form.skipSeconds} 秒</strong>
      </label>
      <p class="muted">1〜15 秒（既定 5 秒）。保存すると次に開く動画から反映されます。</p>
    </section>

    <section>
      <h2>変換キャッシュ（MKV など）</h2>
      <p class="muted">ブラウザで直接再生できない動画は、初回再生時に MP4 へ変換してここに保存します。</p>
      <label class="field">
        <span>保存先</span>
        <input class="grow" bind:value={form.cacheDir} />
        <button onclick={pickCacheDir}>選ぶ</button>
      </label>
      <label class="field">
        <span>上限</span>
        <input type="number" min="1" step="1" bind:value={form.cacheMaxGb} class="short" />
        <span>GB（超えたら古く使ったものから削除）</span>
      </label>
      {#if cache}
        <div class="row">
          <span>使用中: {fmtSize(cache.usedBytes)}（{cache.files} 本）</span>
          <button class="danger" onclick={clearCache} disabled={cache.files === 0}>キャッシュを全削除</button>
        </div>
      {/if}
    </section>

    <section>
      <h2>ffmpeg</h2>
      <label class="field">
        <span>フォルダ（空欄なら同梱版を使用）</span>
        <input class="grow" bind:value={form.ffmpegDir} placeholder="例: C:\ffmpeg\bin" />
        <button onclick={pickFfmpegDir}>選ぶ</button>
      </label>
      <p class="muted">現在使用中: ffmpeg = {boot.ffmpeg ?? "見つかりません"} ／ ffprobe = {boot.ffprobe ?? "見つかりません"}</p>
    </section>

    <section>
      <h2>アプリの更新</h2>
      <p class="muted">GitHub に公開されている最新のリリースを確認します。送るのは問い合わせだけで、動画やフォルダの情報は送りません。</p>
      <div class="row">
        <span>現在のバージョン: <strong>{fmtVersion(boot.appVersion)}</strong></span>
        <button onclick={checkUpdate} disabled={checking}>{checking ? "確認しています…" : "更新を確認"}</button>
      </div>
      {#if updateInfo}
        <div class="row update-result">
          {#if updateInfo.error}
            <span class="err">確認できませんでした: {updateInfo.error}</span>
          {:else if updateInfo.newer}
            <span class="ok">新しいバージョン {fmtVersion(updateInfo.latest)} が公開されています。</span>
            <button class="primary" onclick={() => openRelease(updateInfo!.url)}>リリースページを開く</button>
          {:else}
            <span>最新のバージョンです（公開中の最新: {fmtVersion(updateInfo.latest)}）。</span>
          {/if}
        </div>
      {/if}
      <label class="field">
        <input type="checkbox" bind:checked={form.autoUpdateCheck} />
        <span>起動時に新しいバージョンを確認する（保存すると次の起動から反映されます）</span>
      </label>
    </section>

    <section>
      <p class="muted">データの保存先: {boot.dataDir}</p>
    </section>
  </div>

  <footer>
    {#if err}<span class="err">{err}</span>{/if}
    {#if saved}<span class="ok">保存しました</span>{/if}
    <button class="primary" onclick={save}>設定を保存</button>
  </footer>
</div>

<style>
  .settings {
    position: absolute;
    inset: 0;
    background: var(--bg);
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 12px 20px;
    border-bottom: 1px solid var(--line);
  }
  h1 {
    font-size: 18px;
    margin: 0;
  }
  .body {
    flex: 1;
    overflow-y: auto;
    padding: 8px 24px 24px;
    max-width: 900px;
  }
  section {
    border-bottom: 1px solid var(--line);
    padding: 14px 0;
  }
  h2 {
    font-size: 15px;
    margin: 0 0 6px;
  }
  p {
    margin: 4px 0 10px;
    font-size: 13px;
  }
  .folders {
    list-style: none;
    padding: 0;
    margin: 0 0 10px;
  }
  .folders li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 0;
  }
  .folders label {
    flex: 1;
    display: flex;
    gap: 8px;
    align-items: center;
    min-width: 0;
  }
  .path {
    word-break: break-all;
  }
  .path.missing {
    color: var(--danger);
  }
  .row {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .field {
    display: flex;
    gap: 10px;
    align-items: center;
    margin: 8px 0;
  }
  .field input[type="range"] {
    width: 260px;
    accent-color: var(--accent);
  }
  .num {
    min-width: 50px;
  }
  .grow {
    flex: 1;
  }
  .short {
    width: 90px;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 14px;
    padding: 12px 20px;
    border-top: 1px solid var(--line);
  }
  .err {
    color: var(--danger);
  }
  .update-result {
    margin-top: 8px;
  }
  .ok {
    color: var(--ok);
  }
</style>
