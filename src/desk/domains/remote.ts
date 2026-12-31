import { invoke } from "@tauri-apps/api/core";
import { ref, watch, type Ref } from "vue";
import type {
  AuthStatus,
  BookCommentPage,
  BookCommentReplyPage,
  MediaType,
  Novel,
} from "../../types";
import { currentView, pushView, returnViews } from "../navigation";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";
import type { BookshelfResponse } from "./bookshelf";

/** 远端作品按内容形态分组；作品未标注形态时按小说处理。 */
type RemoteMedia = Partial<Record<MediaType, Novel>>;

/** 与后端 `DEFAULT_USER_NAME` 对齐的占位用户名。 */
const DEFAULT_PLACEHOLDER_USER = "已登录 SF 账号";

type RemoteDeskOptions = {
  auth: Ref<AuthStatus>;
  notify: Notify;
  /** 收藏变化后用同一次书架回读结果同步书架页，避免重复请求 `get_bookshelf`。 */
  syncBookshelf: (response: BookshelfResponse) => void;
  /** 离开详情会话时释放在线阅读缓冲。 */
  resetOnlineSession: () => void;
};

function remoteMediaType(novel: Novel): MediaType {
  return novel.bookshelfType || "novel";
}

function normalizeRemoteWorkName(value: string) {
  return value.replace(/\s+/g, "").trim();
}

/** 同一部作品在不同内容形态下的标题与作者可能略有差异。 */
function isSameRemoteWork(candidate: Novel, source: Novel) {
  if (
    normalizeRemoteWorkName(candidate.novelName) !==
    normalizeRemoteWorkName(source.novelName)
  ) {
    return false;
  }
  return (
    !source.authorName ||
    source.authorName === "未知作者" ||
    !candidate.authorName ||
    candidate.authorName === "未知作者" ||
    candidate.authorName === source.authorName
  );
}

function remoteDetailKey(novel: Novel) {
  return `${remoteMediaType(novel)}:${novel.novelId}:${novel.mediaId || ""}:${novel.sourcePath || ""}`;
}

/**
 * 生成带内容形态前缀的收藏键，严格隔离小说、有声与漫画的编号空间。
 *
 * 漫画在搜索结果中 `mediaId === novelId`、在书架结果中 `mediaId` 为空，
 * 因此小说与漫画统一只按 `kind:novelId` 建键，有声按 `audio:novelId:mediaId` 建键。
 */
function remoteFavoriteKey(novel: Novel) {
  const kind = remoteMediaType(novel);
  if (kind === "audio") {
    return `audio:${novel.novelId}:${novel.mediaId || ""}`;
  }
  return `${kind}:${novel.novelId}`;
}

/** 返回可用于收藏态匹配的全部形态安全键，避免跨媒体同编号误判。 */
function remoteFavoriteAliases(novel: Novel) {
  const kind = remoteMediaType(novel);
  const keys = [remoteFavoriteKey(novel)];
  if (kind === "audio" && novel.mediaId) {
    keys.push(`audio:media:${novel.mediaId}`);
  }
  return keys;
}

/**
 * 远端详情会话。
 *
 * 负责单次进入详情页期间的作品、媒体变体、收藏状态与请求去重。会话有明确生命
 * 周期（进入建立、离开清理），因此所有缓存都留在域内，不进入任何全局集合。
 */
export function createRemoteDesk({
  auth,
  notify,
  syncBookshelf,
  resetOnlineSession,
}: RemoteDeskOptions) {
  const remoteBook = ref<Novel>();
  const remoteBookLoading = ref(false);
  const remoteMedia = ref<RemoteMedia>({});
  const remoteMediaDetecting = ref(false);
  const remoteFavoriteKeys = ref<Set<string>>(new Set());
  const remoteFavoriteLoading = ref("");
  /** 当前会话归属的详情页：远端详情或本地书籍详情。 */
  const sessionView = ref<"remoteDetail" | "libraryDetail">("remoteDetail");

  const detailCache = new Map<string, Novel>();
  const detailRequests = new Map<string, Promise<Novel>>();
  let favoritesRequest: Promise<void> | undefined;
  let favoritesGeneration = 0;

  /** 会话是否处于活动状态；与路由无关，进入/离开时显式维护。 */
  const sessionActive = ref(false);
  let localSessionKey = "";
  let bookRequest = 0;
  let generation = 0;

  function isSessionActive() {
    return sessionActive.value;
  }

  function hasRemoteFavorite(novel: Novel) {
    return remoteFavoriteAliases(novel).some((key) =>
      remoteFavoriteKeys.value.has(key),
    );
  }

  function isRemoteFavorite(novel?: Novel) {
    return novel ? hasRemoteFavorite(novel) : false;
  }

  function isRemoteFavoriteLoading(novel?: Novel) {
    return !!novel && remoteFavoriteLoading.value === remoteFavoriteKey(novel);
  }

  /**
   * 从服务端书架重建收藏态。
   *
   * 书架是唯一真相：每次都整体替换，避免旧的收藏键残留。官方移出书架接口
   * 实时生效，写操作完成后强制回读一次即可得到最终状态，界面无需再维护
   * 任何本地状态。
   *
   * 不用前端 auth 快照短路：它与后端实际会话可能不同步，若快照滞后会让按钮
   * 永远显示「未收藏」，而后端写接口却认为作品已在书架。
   */
  function loadRemoteFavorites(forceRefresh = false) {
    if (!forceRefresh && favoritesRequest) return favoritesRequest;
    const currentGeneration = ++favoritesGeneration;
    const request = (async () => {
      try {
        const response = await invoke<BookshelfResponse>("get_bookshelf", {
          forceRefresh,
        });
        // 并发回读时只认最后一次结果，避免旧请求的书架快照覆盖新状态。
        if (currentGeneration !== favoritesGeneration) return;
        const keys = new Set<string>();
        for (const item of response.items)
          for (const alias of remoteFavoriteAliases(item)) keys.add(alias);
        remoteFavoriteKeys.value = keys;
        if (forceRefresh) syncBookshelf(response);
      } catch (error) {
        // 读取失败时保留上一次结果：清空会把已收藏误显示为未收藏。
        console.error("[SF Novel Flow] 读取书架失败", error);
      }
    })();
    const pending = request.finally(() => {
      if (favoritesRequest === pending) favoritesRequest = undefined;
    });
    favoritesRequest = pending;
    return pending;
  }

  /** 切换作品的远端书架收藏状态，并用单次强制回读同时更新按钮与书架页。 */
  async function toggleRemoteFavorite(novel: Novel) {
    const key = remoteFavoriteKey(novel);
    if (remoteFavoriteLoading.value) return;
    const favorited = hasRemoteFavorite(novel);
    remoteFavoriteLoading.value = key;
    try {
      await invoke(
        favorited ? "remove_remote_favorite" : "add_remote_favorite",
        {
          kind: remoteMediaType(novel),
          novelId: novel.novelId,
          mediaId: novel.mediaId,
        },
      );
      // 写操作实时生效；单次强制回读同时刷新收藏态与书架页数据。
      await loadRemoteFavorites(true);
      notify(favorited ? "已取消收藏" : "已收藏");
    } catch (error) {
      // 失败时同样回读，避免把过期状态一直留在界面上。
      void loadRemoteFavorites(true);
      notify(
        nativeErrorMessage(error, favorited ? "取消收藏失败" : "收藏失败"),
        "error",
      );
    } finally {
      if (remoteFavoriteLoading.value === key) remoteFavoriteLoading.value = "";
    }
  }

  watch(
    [
      () => auth.value.appAuthenticated,
      () => auth.value.webAuthenticated,
      () => auth.value.userName,
    ],
    (
      [appAuthenticated, webAuthenticated, userName],
      [previousApp, previousWeb, previousUser],
    ) => {
      const authChanged =
        appAuthenticated !== previousApp || webAuthenticated !== previousWeb;
      const switchedUser =
        Boolean(previousUser) &&
        Boolean(userName) &&
        previousUser !== DEFAULT_PLACEHOLDER_USER &&
        userName !== previousUser;
      if (!authChanged && !switchedUser) return;
      favoritesGeneration += 1;
      favoritesRequest = undefined;
      remoteFavoriteKeys.value = new Set();
      remoteFavoriteLoading.value = "";
      if ((appAuthenticated || webAuthenticated) && sessionActive.value) {
        void loadRemoteFavorites();
      }
    },
  );

  function requestDetail(
    novel: Novel,
    kind: MediaType = remoteMediaType(novel),
  ): Promise<Partial<Novel> | undefined> {
    if (kind === "comic") {
      return invoke<Partial<Novel>>("get_comic_details", {
        comicId: novel.novelId,
      });
    }
    if (kind === "audio") {
      return novel.mediaId
        ? invoke<Partial<Novel>>("get_audio_details", {
            albumId: novel.mediaId,
            novelId: novel.novelId,
          })
        : Promise.resolve(undefined);
    }
    return invoke<Partial<Novel>>("get_novel_details", {
      novelId: novel.novelId,
    });
  }

  function fetchDetail(novel: Novel, requestGeneration: number) {
    if (novel.novelId <= 0) return Promise.resolve(novel);
    const key = remoteDetailKey(novel);
    const cached = detailCache.get(key);
    if (cached) return Promise.resolve(cached);
    const pending = detailRequests.get(key);
    if (pending) return pending;
    const request = (async () => {
      const details = await requestDetail(novel);
      const hydrated = details ? { ...novel, ...details } : novel;
      if (requestGeneration === generation) detailCache.set(key, hydrated);
      return hydrated;
    })();
    detailRequests.set(key, request);
    const settle = () => {
      if (detailRequests.get(key) === request) detailRequests.delete(key);
    };
    request.then(settle, settle);
    return request;
  }

  /** 章节选择弹窗复用详情缓存时的解析入口。 */
  async function resolveDetail(
    novel: Novel,
    kind: "novel" | "comic",
  ): Promise<Partial<Novel> | undefined> {
    if (
      sessionActive.value &&
      remoteBook.value &&
      remoteDetailKey(remoteBook.value) === remoteDetailKey(novel)
    ) {
      return remoteBook.value;
    }
    const details = await requestDetail(novel, kind);
    return details ? { ...novel, ...details } : novel;
  }

  /**
   * 作品评论 / 书评分页。
   *
   * 评论页与详情页共用同一组上游参数，集中到这里后页面只负责分页状态。
   */
  function fetchComments(query: {
    kind: MediaType;
    novelId: number;
    mediaId?: number;
    reviews: boolean;
    page: number;
    size: number;
  }) {
    return invoke<BookCommentPage>("get_book_comments", {
      kind: query.kind,
      novelId: query.novelId,
      mediaId: query.mediaId ?? null,
      page: query.page,
      size: query.size,
      reviews: query.reviews,
    });
  }

  /** 单条评论的回复分页。 */
  function fetchReplies(query: {
    kind: MediaType;
    commentId: number;
    reviews: boolean;
    page: number;
    size: number;
  }) {
    return invoke<BookCommentReplyPage>("get_comment_replies", {
      kind: query.kind,
      commentId: query.commentId,
      reviews: query.reviews,
      page: query.page,
      size: query.size,
    });
  }

  /** 结束当前详情会话，清空作品、媒体变体、探测状态与在线阅读缓冲。 */
  function clearSession() {
    sessionActive.value = false;
    localSessionKey = "";
    bookRequest += 1;
    generation += 1;
    remoteBook.value = undefined;
    remoteBookLoading.value = false;
    remoteMedia.value = {};
    remoteMediaDetecting.value = false;
    detailCache.clear();
    detailRequests.clear();
    resetOnlineSession();
  }

  /**
   * 拉取当前作品详情，并探测同一作品的有声与漫画变体。
   *
   * 变体探测仅填充缺失的媒体形态，绝不以稀疏搜索结果覆写已加载的完整详情。
   *
   * @param novel 当前作品。
   * @param requestGeneration 会话代数。
   * @param request 本次打开请求序号。
   * @param preserveMedia 切换内容形态时跳过变体探测。
   */
  async function hydrateSession(
    novel: Novel,
    requestGeneration: number,
    request: number,
    preserveMedia: boolean,
  ) {
    const cached = detailCache.get(remoteDetailKey(novel));
    remoteBookLoading.value = !cached;
    try {
      const hydrated = await fetchDetail(novel, requestGeneration);
      if (request === bookRequest) {
        remoteBook.value = hydrated;
        remoteMedia.value = {
          ...remoteMedia.value,
          [remoteMediaType(novel)]: remoteBook.value,
        };
      }
    } catch (error) {
      // 本地详情已有本地元数据可用，远端详情只做增强，离线失败不打扰用户。
      if (request === bookRequest && sessionView.value !== "libraryDetail")
        notify(nativeErrorMessage(error, "读取作品详情失败"), "error");
    } finally {
      if (request === bookRequest) remoteBookLoading.value = false;
    }

    if (preserveMedia) return;
    try {
      const candidates = await invoke<Novel[]>("search_novels", {
        query: novel.novelName,
      });
      if (request !== bookRequest) return;
      const detected: RemoteMedia = { ...remoteMedia.value };
      for (const candidate of candidates) {
        if (isSameRemoteWork(candidate, novel)) {
          const kind = remoteMediaType(candidate);
          if (!detected[kind]) detected[kind] = candidate;
        }
      }
      remoteMedia.value = detected;
    } catch {
      // 媒体变体探测是可选增强，失败时详情仍可用。
    } finally {
      if (request === bookRequest) remoteMediaDetecting.value = false;
    }
  }

  /**
   * 打开远端作品详情。
   * @param preserveMedia 切换内容形态时保留当前会话与缓存。
   */
  async function open(novel: Novel, preserveMedia = false) {
    if (!preserveMedia && currentView() !== "remoteDetail") {
      returnViews.remoteDetail.value = currentView();
    }
    if (!preserveMedia) {
      clearSession();
      sessionActive.value = true;
      sessionView.value = "remoteDetail";
    }
    const requestGeneration = preserveMedia ? generation : ++generation;
    const request = ++bookRequest;
    remoteBook.value = novel;
    if (!preserveMedia) {
      void pushView("remoteDetail");
      void loadRemoteFavorites();
      remoteMedia.value = { [remoteMediaType(novel)]: novel };
      remoteMediaDetecting.value = true;
    } else {
      remoteMediaDetecting.value = false;
    }
    await hydrateSession(novel, requestGeneration, request, preserveMedia);
  }

  /**
   * 打开本地书籍详情会话。
   *
   * 与远端详情共用作品详情、媒体探测、收藏与评论数据，但不跳转路由；同一本书
   * 的会话已存在时直接复用，避免从阅读页或评论页返回时丢失当前内容形态。
   */
  async function openLocalDetail(
    key: string,
    novel: Novel,
    seedMedia?: RemoteMedia,
  ) {
    if (
      sessionActive.value &&
      sessionView.value === "libraryDetail" &&
      localSessionKey === key
    )
      return;
    clearSession();
    sessionActive.value = true;
    sessionView.value = "libraryDetail";
    localSessionKey = key;
    const requestGeneration = ++generation;
    const request = ++bookRequest;
    remoteBook.value = novel;
    void loadRemoteFavorites();
    remoteMedia.value = seedMedia
      ? { ...seedMedia, [remoteMediaType(novel)]: novel }
      : { [remoteMediaType(novel)]: novel };
    remoteMediaDetecting.value = true;
    await hydrateSession(novel, requestGeneration, request, false);
  }

  function selectMedia(media: MediaType) {
    const target = remoteMedia.value[media];
    if (target) void open(target, true);
  }

  function close() {
    const target = returnViews.remoteDetail.value;
    clearSession();
    void pushView(target);
  }

  return {
    remoteBook,
    remoteBookLoading,
    remoteMedia,
    remoteMediaDetecting,
    sessionView,
    isRemoteFavorite,
    isRemoteFavoriteLoading,
    toggleRemoteFavorite,
    openRemoteBookDetail: open,
    openLocalBookDetail: openLocalDetail,
    closeRemoteBookDetail: close,
    selectRemoteMedia: selectMedia,
    resolveDetail,
    fetchComments,
    fetchReplies,
    isSessionActive,
    clearSession,
  };
}

export type RemoteDesk = ReturnType<typeof createRemoteDesk>;
