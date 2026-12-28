/**
 * 应用前端本地缓存的统一管理与阅读进度记录。
 *
 * 所有前端 `localStorage` 缓存键在这里集中登记，提供一致的安全读写、
 * 容量统计、按分类清理以及带 LRU 上限的阅读进度记录。
 */

import { asRecord, readPreference, writePreference } from "./preferences";

export const APP_CACHE_KEYS = {
  readingProgress: "sf-novel-flow.cache.reading-progress",
  readerPreferences: "sf-novel-flow.reader-preferences",
  audioPreferences: "sf-novel-flow.audio-player-preferences",
  ticketResolution: "sf-novel-flow.ticket-card-resolution-cache.v1",
} as const;

export type AppCacheKey = (typeof APP_CACHE_KEYS)[keyof typeof APP_CACHE_KEYS];

export type ReadingSource = "local" | "online";

export type ReadingProgress = {
  chapterId: number;
  chapterTitle?: string;
  /** 滚动模式下当前章节内的滚动比例（0 ~ 1）。 */
  scrollRatio: number;
  /** 翻页模式下的页码索引（从 0 开始）。 */
  pageIndex: number;
  /** 最近阅读时间戳（毫秒）。 */
  updatedAt: number;
};

type ReadingProgressStore = Record<string, ReadingProgress>;

const MAX_READING_PROGRESS_RECORDS = 200;

export function readingProgressKey(
  source: ReadingSource,
  bookId: string | number,
): string {
  return `${source}:${bookId}`;
}

function clampRatio(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, Number(value.toFixed(4))));
}

function sanitizeReadingProgressEntry(raw: unknown): ReadingProgress | undefined {
  const record = asRecord(raw);
  const chapterId = record.chapterId;
  if (typeof chapterId !== "number" || !Number.isFinite(chapterId))
    return undefined;
  return {
    chapterId,
    chapterTitle:
      typeof record.chapterTitle === "string" ? record.chapterTitle : undefined,
    scrollRatio:
      typeof record.scrollRatio === "number"
        ? clampRatio(record.scrollRatio)
        : 0,
    pageIndex:
      typeof record.pageIndex === "number" && Number.isFinite(record.pageIndex)
        ? Math.max(0, Math.round(record.pageIndex))
        : 0,
    updatedAt:
      typeof record.updatedAt === "number" && Number.isFinite(record.updatedAt)
        ? record.updatedAt
        : 0,
  };
}

function sanitizeReadingProgressStore(raw: unknown): ReadingProgressStore {
  const record = asRecord(raw);
  const store: ReadingProgressStore = {};
  for (const [key, value] of Object.entries(record)) {
    const entry = sanitizeReadingProgressEntry(value);
    if (entry) store[key] = entry;
  }
  return store;
}

function readReadingProgressStore(): ReadingProgressStore {
  return readPreference(
    APP_CACHE_KEYS.readingProgress,
    sanitizeReadingProgressStore,
    () => ({}),
  );
}

function writeReadingProgressStore(store: ReadingProgressStore): void {
  const entries = Object.entries(store);
  if (entries.length > MAX_READING_PROGRESS_RECORDS) {
    entries.sort((a, b) => b[1].updatedAt - a[1].updatedAt);
    const trimmed: ReadingProgressStore = {};
    for (const [key, value] of entries.slice(0, MAX_READING_PROGRESS_RECORDS)) {
      trimmed[key] = value;
    }
    writePreference(APP_CACHE_KEYS.readingProgress, trimmed);
    return;
  }
  writePreference(APP_CACHE_KEYS.readingProgress, store);
}

export function readReadingProgress(bookKey: string): ReadingProgress | undefined {
  if (!bookKey) return undefined;
  return readReadingProgressStore()[bookKey];
}

export function writeReadingProgress(
  bookKey: string,
  progress: Omit<ReadingProgress, "updatedAt">,
): void {
  if (!bookKey) return;
  const store = readReadingProgressStore();
  store[bookKey] = {
    chapterId: progress.chapterId,
    chapterTitle: progress.chapterTitle,
    scrollRatio: clampRatio(progress.scrollRatio),
    pageIndex: Math.max(0, Math.round(progress.pageIndex)),
    updatedAt: Date.now(),
  };
  writeReadingProgressStore(store);
}

export function removeReadingProgress(bookKey: string): void {
  if (!bookKey) return;
  const store = readReadingProgressStore();
  if (!(bookKey in store)) return;
  delete store[bookKey];
  writeReadingProgressStore(store);
}

export function removeCacheKey(key: AppCacheKey): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(key);
  } catch {
    // 忽略受限存储环境下的清理失败。
  }
}

export function clearReadingProgress(): void {
  removeCacheKey(APP_CACHE_KEYS.readingProgress);
}

export function clearAllCaches(): void {
  for (const key of Object.values(APP_CACHE_KEYS)) {
    removeCacheKey(key);
  }
}

export type CacheSummary = {
  totalBytes: number;
  readingProgressCount: number;
};

export function getCacheSummary(): CacheSummary {
  if (typeof window === "undefined") {
    return { totalBytes: 0, readingProgressCount: 0 };
  }
  let totalBytes = 0;
  for (const key of Object.values(APP_CACHE_KEYS)) {
    try {
      const value = window.localStorage.getItem(key);
      if (value) totalBytes += (key.length + value.length) * 2;
    } catch {
      // 跳过不可读键。
    }
  }
  const readingProgressCount = Object.keys(readReadingProgressStore()).length;
  return { totalBytes, readingProgressCount };
}

export function formatCacheSize(bytes: number): string {
  if (bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
