import { invoke } from "@tauri-apps/api/core";
import { computed, ref } from "vue";
import type {
  Chapter,
  ChapterVolume,
  Novel,
  OnlineAudioTrack,
  OnlineComicChapter,
  OnlineTextChapter,
  MediaType,
} from "../../types";
import { localAssetSource, nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

type OnlineDeskOptions = {
  notify: Notify;
  /** 购买章节后强制刷新账户余额。 */
  refreshAccountProfile: () => Promise<boolean>;
};

type ChapterIdentity = { id: number };

type DirectorySnapshot = {
  textVolumes: ChapterVolume[];
  audioChapters: Chapter[];
  comicChapters: Chapter[];
};

/** 内存中保留的在线内容数量，文字章节可用缓存覆盖当前及前后各一章。 */
const ONLINE_CONTENT_CACHE_LIMIT = 5;
/** 目录快照上限，覆盖详情页的三种媒体及少量其他作品。 */
const DIRECTORY_CACHE_LIMIT = 6;

/**
 * 在线浏览的共享状态。
 *
 * 目录按作品与媒体类型缓存，详情页与阅读器之间往返时复用；退出详情后由上层
 * 释放。文字章节会保留在内存中，并在打开一章后预取前后相邻章节，减少连续阅读
 * 时的等待；漫画按页懒加载，有声通过原生媒体协议流式播放。
 */
export function createOnlineDesk({
  notify,
  refreshAccountProfile,
}: OnlineDeskOptions) {
  const onlineBook = ref<Novel>();
  const onlineMode = ref<MediaType>("novel");
  const pendingChapterId = ref<number>();
  const textVolumes = ref<ChapterVolume[]>([]);
  const audioChapters = ref<Chapter[]>([]);
  const comicChapters = ref<Chapter[]>([]);
  const directoryLoading = ref(false);
  const directoryError = ref("");
  const chapterLoading = ref(false);
  const chapterError = ref("");
  const purchasingChapters = ref(false);
  const textChapter = ref<OnlineTextChapter>();
  const comicChapter = ref<OnlineComicChapter>();
  const audioTrack = ref<OnlineAudioTrack>();
  const audioTrackLoading = ref(false);
  let loadedDirectoryKey = "";
  let cacheGeneration = 0;
  let textOpenRequest = 0;
  let comicOpenRequest = 0;
  let audioOpenRequest = 0;

  const textChapterCache = new Map<number, OnlineTextChapter>();
  const comicChapterCache = new Map<number, OnlineComicChapter>();
  const audioTrackCache = new Map<number, OnlineAudioTrack>();
  const directoryCache = new Map<string, DirectorySnapshot>();
  const textChapterRequests = new Map<number, Promise<OnlineTextChapter>>();
  const comicChapterRequests = new Map<number, Promise<OnlineComicChapter>>();
  const audioTrackRequests = new Map<number, Promise<OnlineAudioTrack>>();
  const directoryRequests = new Map<string, Promise<DirectorySnapshot>>();
  let directoryRequestId = 0;

  const textChapters = computed(() =>
    textVolumes.value.flatMap((volume) =>
      volume.chapters.map((chapter) => ({
        id: chapter.chapId,
        title: chapter.title,
        volume: volume.title,
        isVip: chapter.isVip,
        needFireMoney: chapter.needFireMoney,
        originNeedFireMoney: chapter.originNeedFireMoney,
        isUnlocked: chapter.accessState === "available",
      })),
    ),
  );

  function directoryKey(book: Novel, mode: MediaType) {
    return `${mode}:${book.novelId}:${book.mediaId || ""}:${book.sourcePath || ""}`;
  }

  function restoreDirectorySnapshot(key: string) {
    const snapshot = directoryCache.get(key);
    textVolumes.value = snapshot?.textVolumes || [];
    audioChapters.value = snapshot?.audioChapters || [];
    comicChapters.value = snapshot?.comicChapters || [];
    loadedDirectoryKey = snapshot ? key : "";
  }

  function cacheDirectorySnapshot(key: string, snapshot: DirectorySnapshot) {
    directoryCache.delete(key);
    directoryCache.set(key, snapshot);
    while (directoryCache.size > DIRECTORY_CACHE_LIMIT) {
      const oldest = directoryCache.keys().next().value;
      if (oldest === undefined) break;
      directoryCache.delete(oldest);
    }
  }

  async function loadDirectorySnapshot(
    book: Novel,
    mode: MediaType,
    force = false,
    reuseCache = true,
  ): Promise<DirectorySnapshot> {
    const key = directoryKey(book, mode);
    if (reuseCache && !force) {
      const cached = directoryCache.get(key);
      if (cached) return cached;
    }
    const pending =
      reuseCache && !force ? directoryRequests.get(key) : undefined;
    if (pending) return pending;
    const generation = cacheGeneration;
    const request = (async () => {
      if (mode === "novel") {
        const volumes = await invoke<ChapterVolume[]>("get_chapter_volumes", {
          novelId: book.novelId,
        });
        return {
          textVolumes: volumes,
          audioChapters: [],
          comicChapters: [],
        };
      }
      if (mode === "audio") {
        const catalog = await invoke<{ chapters: Chapter[] }>(
          "get_audio_chapters",
          {
            novelId: book.novelId,
            albumId: book.mediaId,
            titleHint: book.novelName,
          },
        );
        return {
          textVolumes: [],
          audioChapters: catalog.chapters,
          comicChapters: [],
        };
      }
      const catalog = await invoke<{ chapters: Chapter[] }>(
        "get_comic_chapters",
        {
          comicId: book.novelId,
          sourcePath: book.sourcePath,
          titleHint: book.novelName,
        },
      );
      return {
        textVolumes: [],
        audioChapters: [],
        comicChapters: catalog.chapters,
      };
    })();
    directoryRequests.set(key, request);
    try {
      const snapshot = await request;
      if (reuseCache && generation === cacheGeneration)
        cacheDirectorySnapshot(key, snapshot);
      return snapshot;
    } finally {
      if (directoryRequests.get(key) === request)
        directoryRequests.delete(key);
    }
  }

  /**
   * 章节选择弹窗的目录查询。
   *
   * 与阅读页共用同一份目录缓存：弹窗里看到的章节必须与打开阅读后一致，因此这里
   * 不直接调命令，而是复用 `loadDirectorySnapshot`。
   * @param reuseCache 是否复用详情页已经取过的目录。
   */
  async function pickerCatalog(
    book: Novel,
    mode: MediaType,
    reuseCache: boolean,
  ): Promise<{ volumes?: ChapterVolume[]; chapters?: Chapter[] }> {
    const snapshot = await loadDirectorySnapshot(book, mode, false, reuseCache);
    if (mode === "novel") return { volumes: snapshot.textVolumes };
    return {
      chapters:
        mode === "audio" ? snapshot.audioChapters : snapshot.comicChapters,
    };
  }

  function rememberChapter<Key, Value>(
    cache: Map<Key, Value>,
    key: Key,
    value: Value,
  ) {
    // 重新插入以维护最近使用顺序，并限制常驻内容数量。
    cache.delete(key);
    cache.set(key, value);
    while (cache.size > ONLINE_CONTENT_CACHE_LIMIT) {
      const oldest = cache.keys().next().value;
      if (oldest === undefined) break;
      cache.delete(oldest);
    }
  }

  function clearChapterCaches() {
    cacheGeneration += 1;
    textChapterCache.clear();
    comicChapterCache.clear();
    audioTrackCache.clear();
    textChapterRequests.clear();
    comicChapterRequests.clear();
    audioTrackRequests.clear();
  }

  /**
   * 准备进入在线阅读或切换内容形态。
   *
   * 每次准备都无条件递增章节/音轨请求序号并复位加载标志，使旧请求自然淘汰，
   * 避免切书或切媒体类型时把加载状态永久锁死。
   *
   * @param book 目标作品。
   * @param mode 目标内容形态。
   * @param chapterId 可选的初始章节编号。
   */
  function prepareOnlineReading(
    book: Novel,
    mode: MediaType,
    chapterId?: number,
  ) {
    const nextDirectoryKey = directoryKey(book, mode);
    const currentDirectoryKey = onlineBook.value
      ? directoryKey(onlineBook.value, onlineMode.value)
      : "";
    const sameBook = onlineBook.value?.novelId === book.novelId;
    if (
      !onlineBook.value ||
      !sameBook ||
      currentDirectoryKey !== nextDirectoryKey
    ) {
      restoreDirectorySnapshot(nextDirectoryKey);
      clearChapterCaches();
      directoryLoading.value = false;
      directoryRequestId += 1;
    }
    textOpenRequest += 1;
    comicOpenRequest += 1;
    audioOpenRequest += 1;
    chapterLoading.value = false;
    audioTrackLoading.value = false;
    onlineBook.value = book;
    onlineMode.value = mode;
    pendingChapterId.value = chapterId;
    directoryError.value = "";
    chapterError.value = "";
    textChapter.value = undefined;
    comicChapter.value = undefined;
    audioTrack.value = undefined;
  }

  /**
   * 在详情页提前准备目录，并复用阅读器所用的同一份共享缓存。
   * 同一作品的详情刷新不会清空已下载的章节内容。
   */
  async function primeOnlineDirectory(
    book: Novel,
    mode: MediaType,
    force = false,
  ) {
    const nextKey = directoryKey(book, mode);
    const currentKey = onlineBook.value
      ? directoryKey(onlineBook.value, onlineMode.value)
      : "";
    if (currentKey !== nextKey) {
      prepareOnlineReading(book, mode);
    } else {
      onlineBook.value = book;
      onlineMode.value = mode;
    }
    await loadDirectory(force);
  }

  async function loadDirectory(force = false) {
    const book = onlineBook.value;
    if (!book) throw new Error("未选择在线作品");
    const key = directoryKey(book, onlineMode.value);
    if (!force && loadedDirectoryKey === key) return;
    const generation = cacheGeneration;
    const requestId = ++directoryRequestId;
    directoryLoading.value = true;
    directoryError.value = "";
    try {
      const snapshot = await loadDirectorySnapshot(book, onlineMode.value, force);
      if (generation !== cacheGeneration || requestId !== directoryRequestId)
        return;
      textVolumes.value = snapshot.textVolumes;
      audioChapters.value = snapshot.audioChapters;
      comicChapters.value = snapshot.comicChapters;
      loadedDirectoryKey = key;
    } catch (error) {
      if (generation === cacheGeneration && requestId === directoryRequestId)
        directoryError.value = nativeErrorMessage(error, "读取在线目录失败");
      throw error;
    } finally {
      if (requestId === directoryRequestId) directoryLoading.value = false;
    }
  }

  /** 离开作品详情时丢弃该次浏览产生的目录和章节缓存。 */
  function resetOnlineReadingSession() {
    cacheGeneration += 1;
    directoryRequestId += 1;
    textOpenRequest += 1;
    comicOpenRequest += 1;
    audioOpenRequest += 1;
    directoryCache.clear();
    directoryRequests.clear();
    loadedDirectoryKey = "";
    textVolumes.value = [];
    audioChapters.value = [];
    comicChapters.value = [];
    directoryLoading.value = false;
    directoryError.value = "";
    chapterLoading.value = false;
    chapterError.value = "";
    textChapter.value = undefined;
    comicChapter.value = undefined;
    audioTrack.value = undefined;
    audioTrackLoading.value = false;
    onlineBook.value = undefined;
    pendingChapterId.value = undefined;
    clearChapterCaches();
  }

  function surroundingChapterIds(
    chapters: ChapterIdentity[],
    chapterId: number,
  ) {
    const index = chapters.findIndex((chapter) => chapter.id === chapterId);
    if (index < 0) return [];
    // 优先预取下一章，随后预取上一章；没有的一侧自动跳过。
    return [chapters[index + 1]?.id, chapters[index - 1]?.id].filter(
      (id): id is number => typeof id === "number",
    );
  }

  /**
   * 章节内容的请求去重与最近使用缓存。
   *
   * 三种媒态的取数命令不同，但「命中缓存 → 复用进行中的请求 → 成功后写入缓存」
   * 完全一致；抽成泛型后各媒态只保留自己的参数组装。
   */
  function cachedChapter<T>(
    cache: Map<number, T>,
    requests: Map<number, Promise<T>>,
    chapterId: number,
    load: () => Promise<T>,
  ): Promise<T> {
    const cached = cache.get(chapterId);
    if (cached !== undefined) {
      rememberChapter(cache, chapterId, cached);
      return Promise.resolve(cached);
    }
    const pending = requests.get(chapterId);
    if (pending) return pending;
    const generation = cacheGeneration;
    const request = load()
      .then((value) => {
        if (generation === cacheGeneration)
          rememberChapter(cache, chapterId, value);
        return value;
      })
      .finally(() => {
        if (requests.get(chapterId) === request) requests.delete(chapterId);
      });
    requests.set(chapterId, request);
    return request;
  }

  function fetchOnlineTextChapter(chapterId: number) {
    return cachedChapter(
      textChapterCache,
      textChapterRequests,
      chapterId,
      async () => {
        const book = onlineBook.value;
        if (!book) throw new Error("未选择在线作品");
        const payload = await invoke<OnlineTextChapter>(
          "load_online_text_chapter",
          { novelId: book.novelId, chapterId },
        );
        return {
          ...payload,
          images: payload.images.map((path) => localAssetSource(path) || path),
        };
      },
    );
  }

  async function prefetchOnlineTextNeighbors(chapterId: number) {
    const ids = surroundingChapterIds(textChapters.value, chapterId).filter(
      (id) => {
        const target = textChapters.value.find((item) => item.id === id);
        return !target || !target.isVip || target.isUnlocked;
      },
    );
    await Promise.allSettled(ids.map(fetchOnlineTextChapter));
  }

  /**
   * 购买指定章节并刷新目录与账户余额。
   *
   * 已存在进行中的购章请求时直接忽略重入；失败时抛出原始错误，由调用方决定提示文案。
   *
   * @param book 目标作品。
   * @param mode 内容形态。
   * @param chapterIds 待购买的章节编号列表。
   * @returns 购买后刷新的目录快照；无有效章节或正在购买中时返回 `undefined`。
   */
  async function purchaseChapters(
    book: Novel,
    mode: MediaType,
    chapterIds: number[],
  ): Promise<{ snapshot?: DirectorySnapshot; refreshError?: unknown } | undefined> {
    if (purchasingChapters.value) return undefined;
    const uniqueIds = [...new Set(chapterIds.filter((id) => id > 0))];
    if (!uniqueIds.length) return undefined;
    purchasingChapters.value = true;
    try {
      await invoke<void>("order_chapters", {
        kind: mode,
        novelId: book.novelId,
        mediaId: book.mediaId ?? null,
        titleHint: book.novelName,
        chapterIds: uniqueIds,
      });
      for (const id of uniqueIds) {
        textChapterCache.delete(id);
        comicChapterCache.delete(id);
        audioTrackCache.delete(id);
      }
      void refreshAccountProfile();
      const key = directoryKey(book, mode);
      try {
        const snapshot = await loadDirectorySnapshot(book, mode, true, true);
        if (
          onlineBook.value &&
          directoryKey(onlineBook.value, onlineMode.value) === key
        ) {
          textVolumes.value = snapshot.textVolumes;
          audioChapters.value = snapshot.audioChapters;
          comicChapters.value = snapshot.comicChapters;
          loadedDirectoryKey = key;
        }
        return { snapshot };
      } catch (refreshError) {
        return { refreshError };
      }
    } finally {
      purchasingChapters.value = false;
    }
  }

  /**
   * 打开在线文字章节；新的打开请求通过递增序号淘汰旧请求，不因加载中阻塞切换。
   *
   * @param chapterId 目标章节编号。
   * @param silent 为 `true` 时失败不弹轻提示。
   */
  async function openOnlineTextChapter(chapterId: number, silent = false) {
    const book = onlineBook.value;
    if (!book) return;
    const generation = cacheGeneration;
    const request = ++textOpenRequest;
    chapterLoading.value = true;
    chapterError.value = "";
    try {
      await loadDirectory();
      const payload = await fetchOnlineTextChapter(chapterId);
      if (generation !== cacheGeneration || request !== textOpenRequest) return;
      textChapter.value = payload;
      pendingChapterId.value = chapterId;
      void prefetchOnlineTextNeighbors(chapterId);
    } catch (error) {
      if (generation === cacheGeneration && request === textOpenRequest) {
        chapterError.value = nativeErrorMessage(error, "读取在线章节失败");
        if (!silent) notify(chapterError.value, "error");
      }
    } finally {
      if (request === textOpenRequest) chapterLoading.value = false;
    }
  }

  /**
   * 读取在线文字章节但不改变当前阅读状态，供翻页模式预渲染相邻章节边界页。
   * 命中预取缓存时不会再次请求网络。
   * @returns 章节内容；读取失败时返回 undefined。
   */
  async function peekOnlineTextChapter(chapterId: number) {
    if (!onlineBook.value) return undefined;
    try {
      await loadDirectory();
      return await fetchOnlineTextChapter(chapterId);
    } catch {
      return undefined;
    }
  }

  function fetchOnlineComicChapter(chapterId: number) {
    return cachedChapter(
      comicChapterCache,
      comicChapterRequests,
      chapterId,
      async () => {
        const book = onlineBook.value;
        if (!book) throw new Error("未选择在线作品");
        const chapter = comicChapters.value.find((item) => item.id === chapterId);
        return invoke<OnlineComicChapter>("load_online_comic_chapter", {
          comicId: book.novelId,
          chapterId,
          chapterTitle: chapter?.title || `章节 ${chapterId}`,
        });
      },
    );
  }

  /**
   * 打开在线漫画章节；新请求通过递增序号接管结果，避免在途请求阻塞切章。
   *
   * @param chapterId 目标漫画章节编号。
   */
  async function openOnlineComicChapter(chapterId: number) {
    const book = onlineBook.value;
    if (!book) return;
    const generation = cacheGeneration;
    const request = ++comicOpenRequest;
    chapterLoading.value = true;
    chapterError.value = "";
    try {
      await loadDirectory();
      const payload = await fetchOnlineComicChapter(chapterId);
      if (generation !== cacheGeneration || request !== comicOpenRequest) return;
      comicChapter.value = payload;
      pendingChapterId.value = chapterId;
    } catch (error) {
      if (generation === cacheGeneration && request === comicOpenRequest) {
        chapterError.value = nativeErrorMessage(error, "读取在线漫画失败");
        notify(chapterError.value, "error");
      }
    } finally {
      if (request === comicOpenRequest) chapterLoading.value = false;
    }
  }

  function fetchOnlineAudioTrack(chapterId: number) {
    return cachedChapter(
      audioTrackCache,
      audioTrackRequests,
      chapterId,
      async () => {
        if (!onlineBook.value) throw new Error("未选择在线作品");
        const chapter = audioChapters.value.find((item) => item.id === chapterId);
        return invoke<OnlineAudioTrack>("load_online_audio_track", {
          chapterId,
          chapterTitle: chapter?.title || `章节 ${chapterId}`,
          chapterVolume: chapter?.volume || "",
        });
      },
    );
  }

  /**
   * 加载在线有声轨道；新请求通过递增序号覆盖旧请求，命中当前轨道时同样作废旧请求。
   *
   * @param chapterId 目标有声章节编号。
   * @param play 是否同步更新待播章节编号。
   * @returns 加载完成的轨道信息；被新请求取代或失败时返回 `undefined`。
   */
  async function loadOnlineAudioTrack(chapterId: number, play = false) {
    const book = onlineBook.value;
    if (!book) return undefined;
    if (audioTrack.value?.id === chapterId) {
      audioOpenRequest += 1;
      audioTrackLoading.value = false;
      if (play) pendingChapterId.value = chapterId;
      return audioTrack.value;
    }
    const generation = cacheGeneration;
    const request = ++audioOpenRequest;
    audioTrackLoading.value = true;
    chapterError.value = "";
    try {
      const payload = await fetchOnlineAudioTrack(chapterId);
      if (generation !== cacheGeneration || request !== audioOpenRequest)
        return undefined;
      audioTrack.value = payload;
      pendingChapterId.value = chapterId;
      return payload;
    } catch (error) {
      if (generation === cacheGeneration && request === audioOpenRequest) {
        chapterError.value = nativeErrorMessage(error, "读取在线音频失败");
        notify(chapterError.value, "error");
      }
      return undefined;
    } finally {
      if (request === audioOpenRequest) audioTrackLoading.value = false;
    }
  }

  return {
    onlineBook,
    pendingChapterId,
    textVolumes,
    audioChapters,
    comicChapters,
    textChapters,
    directoryLoading,
    directoryError,
    chapterLoading,
    chapterError,
    purchasingChapters,
    textChapter,
    comicChapter,
    audioTrack,
    audioTrackLoading,
    prepareOnlineReading,
    primeOnlineDirectory,
    loadDirectory,
    pickerCatalog,
    purchaseChapters,
    openOnlineTextChapter,
    peekOnlineTextChapter,
    openOnlineComicChapter,
    loadOnlineAudioTrack,
    resetOnlineReadingSession,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useOnline` 取用。 */
export type OnlineDesk = ReturnType<typeof createOnlineDesk>;
