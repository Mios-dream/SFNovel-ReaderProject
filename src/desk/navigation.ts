/**
 * 视图与路由的唯一映射及导航桥接。
 *
 * 本模块不反向依赖 `src/router.ts`（路由实例由 `router.ts` 创建后单向注入
 * `bindNavigationRouter`），从而彻底消除 `router.ts <-> navigation.ts` 循环依赖。
 * 导航真相始终以 `router.currentRoute` 为准，`returnViews` 仅记录返回目标。
 */
import { ref } from "vue";
import type { Router } from "vue-router";
import type { ViewName } from "../types";

/** 评论区挂在作品详情路径下，但返回链上是独立一层。 */
export const COMMENTS_PATH = "/remote-book/comments";

/** 月票纪念册是独立页面，返回时回到打开它的页面。 */
export const TICKET_BOOK_PATH = "/ticket-book";

/**
 * 返回链上的层。
 *
 * `ViewName` 是「侧栏与会话归属」用的粗粒度视图；返回需要更细的粒度，因此评论
 * 区与月票纪念册单独参与路由层判定，但不进入侧栏枚举。
 */
export type RouteLayer = ViewName | "comments" | "ticketBook";

/** 评论区查询参数。 */
export type CommentsQuery = { tab: string; comment?: string };

/** 离开月票纪念册时的返回目标；保留评论区查询参数或本地书名。 */
export type TicketBookReturn =
  | { layer: "comments"; query: CommentsQuery }
  | { layer: ViewName; bookName?: string };

/** 视图与路径的唯一映射；`libraryDetail` 的地址带书名，单独按前缀识别。 */
const VIEW_PATHS: Record<Exclude<ViewName, "libraryDetail">, string> = {
  discover: "/discover",
  bookshelf: "/bookshelf",
  remoteDetail: "/remote-book",
  library: "/library",
  reader: "/reader",
  comicReader: "/comic-reader",
  audioPlayer: "/audio",
};

const READER_VIEWS: readonly RouteLayer[] = [
  "reader",
  "comicReader",
  "audioPlayer",
];

let boundRouter: Router | undefined;

/**
 * 绑定全局 Vue Router 实例，由 `src/router.ts` 在初始化完成后调用一次。
 *
 * @param router 已创建的路由实例。
 */
export function bindNavigationRouter(router: Router) {
  boundRouter = router;
}

function requireRouter(): Router {
  if (!boundRouter) {
    throw new Error("Navigation router has not been bound");
  }
  return boundRouter;
}

/** 阅读类视图共享同一套返回与来源规则。 */
export function isReaderView(
  view: RouteLayer,
): view is "reader" | "comicReader" | "audioPlayer" {
  return READER_VIEWS.includes(view);
}

/** 视图对应的路径；`libraryDetail` 需要书名才能拼出真实地址。 */
function viewPath(view: ViewName, bookName?: string) {
  if (view === "libraryDetail") {
    return bookName ? `/library/${encodeURIComponent(bookName)}` : "/library";
  }
  return VIEW_PATHS[view];
}

/** 子路径也算该视图；评论区因此仍归属作品详情路径前缀。 */
function belongsTo(path: string, base: string) {
  return path === base || path.startsWith(`${base}/`);
}

/**
 * 根据给定路径反推粗粒度视图名。
 *
 * @param path 路由路径。
 * @returns 对应的 `ViewName`；未知路径按发现页处理。
 */
export function viewForPath(path: string): ViewName {
  if (path.startsWith("/library/")) return "libraryDetail";
  const entry = (Object.entries(VIEW_PATHS) as [ViewName, string][]).find(
    ([, base]) => belongsTo(path, base),
  );
  return entry ? entry[0] : "discover";
}

/**
 * 根据给定路径反推返回层。
 *
 * @param path 路由路径。
 * @returns 对应的 `RouteLayer`。
 */
export function layerForPath(path: string): RouteLayer {
  if (path === COMMENTS_PATH) return "comments";
  if (path === TICKET_BOOK_PATH) return "ticketBook";
  return viewForPath(path);
}

/** 由当前路由路径反推视图。 */
export function currentView(): ViewName {
  return viewForPath(requireRouter().currentRoute.value.path);
}

/**
 * 当前返回层。
 *
 * 与 `currentView()` 只在评论区与纪念册有分歧：返回手势将两者视作独立一层。
 */
export function currentLayer(): RouteLayer {
  return layerForPath(requireRouter().currentRoute.value.path);
}

/**
 * 注册路由切换完成后的监听，供工作区域同步浏览器前进/后退后的会话与刷新状态。
 *
 * @param listener 路由完成切换后接收目标路径的回调。
 * @returns 注销监听的函数。
 */
export function onAfterNavigate(listener: (toPath: string) => void) {
  return requireRouter().afterEach((to) => {
    listener(to.path);
  });
}

/** 进入月票纪念册；完整记下来源层、查询参数或本地书名，返回时精确恢复。 */
export async function pushTicketBook() {
  const router = requireRouter();
  const route = router.currentRoute.value;
  if (route.path === TICKET_BOOK_PATH) return;
  const layer = layerForPath(route.path);
  if (layer === "comments") {
    const tab =
      typeof route.query.tab === "string" && route.query.tab
        ? route.query.tab
        : "comments";
    const comment =
      typeof route.query.comment === "string" && route.query.comment
        ? route.query.comment
        : undefined;
    returnViews.ticketBook.value = {
      layer: "comments",
      query: comment ? { tab, comment } : { tab },
    };
  } else if (layer === "libraryDetail") {
    const encoded = route.path.slice("/library/".length);
    let bookName: string | undefined;
    try {
      bookName = encoded ? decodeURIComponent(encoded) : undefined;
    } catch {
      bookName = encoded || undefined;
    }
    returnViews.ticketBook.value = { layer: "libraryDetail", bookName };
  } else {
    returnViews.ticketBook.value = { layer: viewForPath(route.path) };
  }
  await router.push(TICKET_BOOK_PATH);
}

/** 进入评论区；tab 与定位评论通过 query 传递。 */
export async function pushComments(query: CommentsQuery) {
  const router = requireRouter();
  if (
    router.currentRoute.value.path === COMMENTS_PATH &&
    router.currentRoute.value.query.tab === query.tab &&
    router.currentRoute.value.query.comment === query.comment
  ) {
    return;
  }
  await router.push({ path: COMMENTS_PATH, query });
}

/** 跳转到目标视图；已在目标路径时只保留状态变更，不重复导航。 */
export async function pushView(view: ViewName, bookName?: string) {
  const router = requireRouter();
  const target = viewPath(view, bookName);
  if (router.currentRoute.value.path === target) return;
  await router.push(target);
}

/** 各详情会话的返回目标，进入时写入、返回时读取。 */
export const returnViews = {
  remoteDetail: ref<ViewName>("bookshelf"),
  online: ref<ViewName>("remoteDetail"),
  ticketBook: ref<TicketBookReturn>({ layer: "discover" }),
};
