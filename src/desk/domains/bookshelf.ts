/**
 * 远端书架状态域。
 *
 * 维护书架分组筛选、分页与缓存；通过代数令牌隔离登出/切号与强制刷新，
 * 避免旧账号或在途非强制请求回填覆盖新数据。
 */
import { invoke } from "@tauri-apps/api/core";
import { computed, ref, watch, type Ref } from "vue";
import type { AuthStatus, Novel } from "../../types";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

/** 与后端 `DEFAULT_USER_NAME` 对齐的占位用户名，用于区分冷启动资料补全与真实切号。 */
const DEFAULT_PLACEHOLDER_USER = "已登录 SF 账号";

/** 后端 `get_bookshelf` 返回的书架结构。 */
export type BookshelfResponse = { categories: string[]; items: Novel[] };

type BookshelfDeskOptions = {
  auth: Ref<AuthStatus>;
  refreshAuthStatus: () => Promise<void>;
  requestCredentials: () => void;
  notify: Notify;
};

/** 创建远端书架域上下文。 */
export function createBookshelfDesk({
  auth,
  refreshAuthStatus,
  requestCredentials,
  notify,
}: BookshelfDeskOptions) {
  const bookshelf = ref<Novel[]>([]);
  const bookshelfGroupNames = ref<string[]>([]);
  const bookshelfLoading = ref(false);
  const bookshelfLoaded = ref(false);
  const bookshelfCategory = ref("全部");
  const bookshelfPage = ref(1);
  const bookshelfPageSize = 12;
  let bookshelfRequest: Promise<void> | undefined;
  let bookshelfRequestForced = false;
  let bookshelfGeneration = 0;

  const bookshelfCategoryFor = (novel: Novel) =>
    novel.bookshelfName || "未分类";
  const bookshelfCategories = computed(() => [
    "全部",
    ...Array.from(
      new Set([
        ...bookshelfGroupNames.value,
        ...bookshelf.value.map(bookshelfCategoryFor),
      ]),
    ),
  ]);
  const filteredBookshelf = computed(() =>
    bookshelfCategory.value === "全部"
      ? bookshelf.value
      : bookshelf.value.filter(
          (novel) => bookshelfCategoryFor(novel) === bookshelfCategory.value,
        ),
  );
  const bookshelfTotalPages = computed(() =>
    Math.max(1, Math.ceil(filteredBookshelf.value.length / bookshelfPageSize)),
  );
  const pagedBookshelf = computed(() =>
    filteredBookshelf.value.slice(
      (bookshelfPage.value - 1) * bookshelfPageSize,
      bookshelfPage.value * bookshelfPageSize,
    ),
  );

  /** 将已获取的书架响应同步到本域状态，并作废更早的在途请求。 */
  function applyBookshelf(response: BookshelfResponse) {
    bookshelfGeneration += 1;
    bookshelfRequest = undefined;
    bookshelfRequestForced = false;
    bookshelfLoading.value = false;
    bookshelf.value = response.items;
    bookshelfGroupNames.value = response.categories;
    bookshelfLoaded.value = true;
    if (!bookshelfCategories.value.includes(bookshelfCategory.value))
      bookshelfCategory.value = "全部";
    bookshelfPage.value = Math.min(
      Math.max(bookshelfPage.value, 1),
      bookshelfTotalPages.value,
    );
  }

  /** 清空书架缓存并递增代数，使在途旧请求不再写回状态。 */
  function clearBookshelfCache() {
    bookshelfGeneration += 1;
    bookshelfRequest = undefined;
    bookshelfRequestForced = false;
    bookshelfLoading.value = false;
    bookshelf.value = [];
    bookshelfGroupNames.value = [];
    bookshelfLoaded.value = false;
    bookshelfCategory.value = "全部";
    bookshelfPage.value = 1;
  }

  async function requestBookshelf(forceRefresh: boolean) {
    const generation = ++bookshelfGeneration;
    await refreshAuthStatus();
    if (generation !== bookshelfGeneration) return;
    if (!auth.value.appAuthenticated && !auth.value.webAuthenticated) {
      requestCredentials();
      notify("登录 App 或网站后即可读取书架");
      return;
    }
    bookshelfLoading.value = true;
    try {
      const response = await invoke<BookshelfResponse>("get_bookshelf", {
        forceRefresh,
      });
      if (generation !== bookshelfGeneration) return;
      bookshelf.value = response.items;
      bookshelfGroupNames.value = response.categories;
      bookshelfLoaded.value = true;
      if (!bookshelfCategories.value.includes(bookshelfCategory.value))
        bookshelfCategory.value = "全部";
      bookshelfPage.value = 1;
    } catch (error) {
      if (generation !== bookshelfGeneration) return;
      notify(nativeErrorMessage(error, "读取书架失败"), "error");
    } finally {
      if (generation === bookshelfGeneration) bookshelfLoading.value = false;
    }
  }

  /** 首次进入书架页时按需加载；已加载或已有在途请求时直接复用。 */
  function loadBookshelf() {
    if (bookshelfLoaded.value) return Promise.resolve();
    if (bookshelfRequest) return bookshelfRequest;
    bookshelfRequestForced = false;
    const request = requestBookshelf(false).finally(() => {
      if (bookshelfRequest === request) {
        bookshelfRequest = undefined;
        bookshelfRequestForced = false;
      }
    });
    bookshelfRequest = request;
    return request;
  }

  /** 强制刷新书架；若存在在途的非强制请求，直接以新代数取代之。 */
  function refreshBookshelf() {
    if (bookshelfRequest && bookshelfRequestForced) return bookshelfRequest;
    bookshelfRequestForced = true;
    const request = requestBookshelf(true).finally(() => {
      if (bookshelfRequest === request) {
        bookshelfRequest = undefined;
        bookshelfRequestForced = false;
      }
    });
    bookshelfRequest = request;
    return request;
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
      if (authChanged || switchedUser) clearBookshelfCache();
    },
  );

  /** 切换当前筛选分组并回到第一页。 */
  function selectBookshelfCategory(category: string) {
    bookshelfCategory.value = category;
    bookshelfPage.value = 1;
  }

  /** 跳转到指定页码，自动钳位在合法页数范围内。 */
  function setBookshelfPage(page: number) {
    bookshelfPage.value = Math.min(
      Math.max(page, 1),
      bookshelfTotalPages.value,
    );
  }

  return {
    bookshelf,
    bookshelfLoading,
    bookshelfLoaded,
    bookshelfCategory,
    bookshelfPage,
    bookshelfCategories,
    filteredBookshelf,
    bookshelfTotalPages,
    pagedBookshelf,
    applyBookshelf,
    loadBookshelf,
    refreshBookshelf,
    selectBookshelfCategory,
    setBookshelfPage,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useBookshelf` 取用。 */
export type BookshelfDesk = ReturnType<typeof createBookshelfDesk>;
