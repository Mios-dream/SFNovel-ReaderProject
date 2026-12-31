/**
 * 应用前端本地缓存的统一管理与阅读进度记录。
 *
 * 所有前端 `localStorage` 键在此集中登记，并严格区分「易失缓存」与「用户偏好」：
 * 清理全部缓存与统计缓存容量只作用于可重建的易失缓存，不误删阅读器/音频偏好或
 * 纪念票外观与语录。
 */

import type { ReaderSource } from "../types";
import { asRecord, readPreference, writePreference } from "./preferences";

/** 全应用使用的 `localStorage` 键名清单。 */
export const APP_CACHE_KEYS = {
  readingProgress: "sf-novel-flow.cache.reading-progress",
  readerPreferences: "sf-novel-flow.reader-preferences",
  audioPreferences: "sf-novel-flow.audio-player-preferences",
  ticketResolution: "sf-novel-flow.ticket-resolutions.v3",
  ticketCovers: "sf-novel-flow.ticket-covers.v1",
  ticketOptions: "sf-novel-flow.ticket-options.v3",
  ticketQuotes: "sf-novel-flow.ticket-quotes.v1",
} as const;

/** 属于易失缓存的键名（含旧版遗留键）；统计与「清除全部缓存」只针对这组键。 */
const VOLATILE_CACHE_KEYS: readonly string[] = [
  APP_CACHE_KEYS.readingProgress,
  APP_CACHE_KEYS.ticketResolution,
  "sf-novel-flow.ticket-card-resolution-cache.v1",
];

/** 单本书籍的文字阅读进度记录。 */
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

/**
 * 组装阅读进度存储键。
 *
 * @param source 阅读来源（本地或在线）。
 * @param bookId 本地书名或在线作品编号。
 * @returns 唯一进度键字符串。
 */
export function readingProgressKey(
  source: ReaderSource,
  bookId: string | number,
): string {
  return `${source}:${bookId}`;
}

function clampRatio(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, Number(value.toFixed(4))));
}

function sanitizeReadingProgressEntry(
  raw: unknown,
): ReadingProgress | undefined {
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

function removeStorageKey(key: string): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(key);
  } catch {
    // 忽略受限存储环境下的清理失败。
  }
}

/**
 * 读取指定书籍的阅读进度。
 *
 * @param bookKey 由 `readingProgressKey` 生成的书籍键。
 * @returns 已保存的阅读进度；不存在时返回 `undefined`。
 */
export function readReadingProgress(
  bookKey: string,
): ReadingProgress | undefined {
  if (!bookKey) return undefined;
  return readReadingProgressStore()[bookKey];
}

/**
 * 写入指定书籍的阅读进度，并在超过条数上限时按最近阅读时间淘汰旧记录。
 *
 * @param bookKey 由 `readingProgressKey` 生成的书籍键。
 * @param progress 最新阅读进度（不含 `updatedAt`，由本函数写入当前时间戳）。
 */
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

/**
 * 删除单本书籍的阅读进度（例如删除本地书籍时同步清理）。
 *
 * @param bookKey 由 `readingProgressKey` 生成的书籍键。
 */
export function removeReadingProgress(bookKey: string): void {
  if (!bookKey) return;
  const store = readReadingProgressStore();
  if (!(bookKey in store)) return;
  delete store[bookKey];
  writeReadingProgressStore(store);
}

/** 清空全部阅读进度记录。 */
export function clearReadingProgress(): void {
  removeStorageKey(APP_CACHE_KEYS.readingProgress);
}

/** 清空全部可重建的易失缓存（阅读进度与纪念票作品匹配缓存），保留用户偏好。 */
export function clearAllCaches(): void {
  for (const key of VOLATILE_CACHE_KEYS) {
    removeStorageKey(key);
  }
}

/** 设置页展示的缓存占用摘要。 */
export type CacheSummary = {
  /** 易失缓存当前占用的近似字节数（按 UTF-16 估算）。 */
  totalBytes: number;
  /** 已记录的阅读进度条数。 */
  readingProgressCount: number;
};

/**
 * 统计当前易失缓存的总占用与阅读进度数量。
 *
 * @returns 与 `clearAllCaches()` 清理范围一致的统计摘要。
 */
export function getCacheSummary(): CacheSummary {
  if (typeof window === "undefined") {
    return { totalBytes: 0, readingProgressCount: 0 };
  }
  let totalBytes = 0;
  for (const key of VOLATILE_CACHE_KEYS) {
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

/**
 * 将字节数格式化为易读的容量文本。
 *
 * @param bytes 字节数。
 * @returns 带单位（`B` / `KB` / `MB`）的字符串。
 */
export function formatCacheSize(bytes: number): string {
  if (bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
