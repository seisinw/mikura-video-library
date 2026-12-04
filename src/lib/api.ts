import { invoke } from "@tauri-apps/api/core";

export type Video = {
  id: number;
  folderId: number;
  path: string;
  fileName: string;
  size: number;
  mtime: number;
  container: string | null;
  durationSec: number | null;
  width: number | null;
  height: number | null;
  videoCodec: string | null;
  audioCodec: string | null;
  audioChannels: number | null;
  bitrate: number | null;
  probed: boolean;
  hasThumb: boolean;
  favorite: boolean;
  missing: boolean;
  addedAt: number;
  positionSec: number | null;
  tagIds: number[];
  cached: boolean;
  needsTranscode: boolean;
};

export type Folder = { id: number; path: string; enabled: boolean; exists: boolean; videoCount: number };
export type Tag = { id: number; name: string; count: number };
export type Settings = {
  skipSeconds: number;
  cacheDir: string;
  cacheMaxGb: number;
  ffmpegDir: string;
  autoUpdateCheck: boolean;
};
export type UpdateInfo = {
  current: string;
  latest: string | null;
  newer: boolean;
  url: string;
  publishedAt: string | null;
  error: string | null;
};
export type Bootstrap = {
  baseUrl: string;
  token: string;
  settings: Settings;
  ffmpeg: string | null;
  ffprobe: string | null;
  dataDir: string;
  scanning: boolean;
  appVersion: string;
};
export type PlaybackInfo = {
  status: "ready" | "converting" | "error";
  url: string | null;
  progress: number;
  message: string | null;
};
export type CacheInfo = { dir: string; usedBytes: number; files: number; maxGb: number };
export type ScanProgress = { phase: "walk" | "probe" | "done" | "error"; done: number; total: number; message: string | null };

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  listVideos: () => invoke<Video[]>("list_videos"),
  setCapabilities: (hevc: boolean) => invoke<void>("set_capabilities", { hevc }),
  probeJson: (id: number) => invoke<string | null>("video_probe_json", { id }),
  listFolders: () => invoke<Folder[]>("list_folders"),
  addFolder: (path: string) => invoke<void>("add_folder", { path }),
  removeFolder: (id: number) => invoke<void>("remove_folder", { id }),
  setFolderEnabled: (id: number, enabled: boolean) => invoke<void>("set_folder_enabled", { id, enabled }),
  startScan: () => invoke<void>("start_scan"),
  setFavorite: (id: number, favorite: boolean) => invoke<void>("set_favorite", { id, favorite }),
  listTags: () => invoke<Tag[]>("list_tags"),
  addTag: (videoId: number, name: string) => invoke<number>("add_tag", { videoId, name }),
  removeTag: (videoId: number, tagId: number) => invoke<void>("remove_tag", { videoId, tagId }),
  preparePlayback: (id: number) => invoke<PlaybackInfo>("prepare_playback", { id }),
  savePosition: (id: number, position: number, duration: number) =>
    invoke<void>("save_position", { id, position, duration }),
  cacheInfo: () => invoke<CacheInfo>("cache_info"),
  clearCache: () => invoke<void>("clear_cache"),
  reveal: (id: number) => invoke<void>("reveal_in_explorer", { id }),
  deleteVideo: (id: number) => invoke<void>("delete_video", { id }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  openReleasePage: (url: string) => invoke<void>("open_release_page", { url }),
};

/** "v0.2.0" / "0.2.0" -> "v0.2.0" */
export function fmtVersion(v: string | null | undefined): string {
  if (!v) return "-";
  return v.startsWith("v") || v.startsWith("V") ? v : `v${v}`;
}

/** Can this WebView decode HEVC in MP4? (depends on GPU / HEVC Video Extensions) */
export function detectHevc(): boolean {
  const types = ['video/mp4; codecs="hvc1.1.6.L120.90"', 'video/mp4; codecs="hev1.1.6.L120.90"'];
  const v = document.createElement("video");
  return types.some(
    (t) => v.canPlayType(t) === "probably" || (typeof MediaSource !== "undefined" && MediaSource.isTypeSupported(t)),
  );
}

export function thumbUrl(boot: Bootstrap, v: Video): string | null {
  if (!v.hasThumb) return null;
  return `${boot.baseUrl}/thumb/${v.id}?t=${boot.token}&v=${v.mtime}`;
}

export function fmtDuration(sec: number | null | undefined): string {
  if (sec == null || !isFinite(sec)) return "--:--";
  const s = Math.max(0, Math.floor(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function fmtSize(bytes: number | null | undefined): string {
  if (bytes == null) return "-";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(i >= 3 ? 2 : i === 0 ? 0 : 1)} ${units[i]}`;
}

export function fmtDate(unixSec: number): string {
  const d = new Date(unixSec * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function fmtBitrate(bps: number | null): string {
  if (!bps) return "-";
  return bps >= 1_000_000 ? `${(bps / 1_000_000).toFixed(1)} Mbps` : `${Math.round(bps / 1000)} kbps`;
}

/** Normalize for search: NFKC (full/half width) + lower case. */
export function norm(s: string): string {
  return s.normalize("NFKC").toLowerCase();
}

export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}
