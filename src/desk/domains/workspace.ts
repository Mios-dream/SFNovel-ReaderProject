/**
 * 跨域导航编排与工作区状态域。
 *
 * 统一管理视图前置准备、返回层调度、在线/本地阅读往返以及浏览器前进/后退的
 * `afterEach` 状态同步，确保无论通过界面按钮还是历史记录跳转，远端会话与侧栏
 * 高亮都保持一致。
 */
import { onBeforeUnmount, ref } from "vue";
import type { MediaType, Novel, ReaderSource, ViewName } from "../../types";
import type { BookshelfDesk } from "./bookshelf";
import type { LibraryDesk } from "./library";
import type { OnlineDesk } from "./online";
import {
  currentLayer,
  currentView,
  isReaderView,
  layerForPath,
  onAfterNavigate,
  pushComments,
  pushView,
  returnViews,
  type RouteLayer,
} from "../navigation";
import { dismissTopLayer } from "../backLayers";
import type { RemoteDesk } from "./remote";

type WorkspaceDeskOptions = {
  library: LibraryDesk;
  bookshelf: BookshelfDesk;
  online: OnlineDesk;
  remote: RemoteDesk;
};

/**
 * 跨域流程与导航。
 *
 * 这里是唯一允许同时依赖多个域的地方：进入/离开阅读、续传、返回键与路由同步都
 * 需要多个域协作。域内部的规则仍然留在各自模块里，本层只做编排与路由跳转。
 */
export function createWorkspaceDesk({
  library,
  bookshelf,
  online,
  remote,
}: WorkspaceDeskOptions) {
  const readerSource = ref<ReaderSource>("local");
  let preparedLibrary = false;
  let preparedBookshelf = false;

  /**
   * 判断进入目标路由层时是否应保留当前活动的远端详情会话。
   *
   * 评论区、纪念册以及与会话对应的阅读视图需要沿用会话，返回根页或切换详情来源
   * 时则清理旧会话。
   */
  function keepsRemoteSession(layer: RouteLayer): boolean {
    if (layer === remote.sessionView.value) return true;
    if (layer === "comments" || layer === "ticketBook") return true;
    if (isReaderView(layer)) {
      return (
        readerSource.value === "online" ||
        remote.sessionView.value === "libraryDetail"
      );
    }
    return false;
  }

  /**
   * 进入某个视图前的状态前置。
   *
   * 只改状态、不改路由：返回键与「已经在目标页」的场景同样需要它，但不应触发
   * 一次重复导航。
   */
  function prepare(view: ViewName) {
    if (remote.isSessionActive() && !keepsRemoteSession(view))
      remote.clearSession();
    if (isReaderView(view)) readerSource.value = "local";
    if (view === "bookshelf") void bookshelf.loadBookshelf();
    if (view === "library") {
      void library.ensureLibraryAssetAccess().then((granted) => {
        if (granted) void library.refreshLibrary();
      });
    }
  }

  const stopAfterNavigate = onAfterNavigate((toPath) => {
    const layer = layerForPath(toPath);
    if (remote.isSessionActive() && !keepsRemoteSession(layer)) {
      remote.clearSession();
    }
    if (layer === "bookshelf" && !preparedBookshelf) {
      void bookshelf.loadBookshelf();
    }
    if (layer === "library" && !preparedLibrary) {
      void library.ensureLibraryAssetAccess().then((granted) => {
        if (granted) void library.refreshLibrary();
      });
    }
  });
  onBeforeUnmount(stopAfterNavigate);

  /**
   * 唯一的视图跳转入口：先前置、再改路由。
   * @param view 目标视图。
   * @param bookName 详情页的目标书名，缺省时取当前已加载的本地书籍。
   */
  async function navigate(view: ViewName, bookName?: string) {
    preparedLibrary = view === "library";
    preparedBookshelf = view === "bookshelf";
    prepare(view);
    try {
      await pushView(view, bookName ?? library.localBook.value?.name);
    } finally {
      preparedLibrary = false;
      preparedBookshelf = false;
    }
  }

  /**
   * 离开阅读页：在线阅读回进入时记下的来源，本地阅读回本地作品详情。
   *
   * 三个阅读页此前各写了一份相同的判断，现由返回表统一调用。
   */
  function leaveReader() {
    if (readerSource.value === "online") backFromOnlineReading();
    else void navigate("libraryDetail");
  }

  /**
   * 路由返回表：键是当前层，值是按一次返回要执行的动作。
   *
   * 与浮层栈共用唯一的 `back()` 入口：浮层先出栈，没有浮层才执行这里的动作。
   * 评论区与纪念册是表中的普通一行；根层的动作为空——停在根页时不响应返回。
   */
  let commentsOrigin: { view: ViewName; bookName?: string } = {
    view: "remoteDetail",
  };

  const BACK_ACTIONS: Record<RouteLayer, () => void> = {
    discover: () => {},
    bookshelf: () => {},
    library: () => {},
    comments: () => void navigate(commentsOrigin.view, commentsOrigin.bookName),
    ticketBook: () => {
      const target = returnViews.ticketBook.value;
      if (target.layer === "comments") {
        void pushComments(target.query);
      } else {
        void navigate(target.layer, target.bookName);
      }
    },
    remoteDetail: () => remote.closeRemoteBookDetail(),
    libraryDetail: () => void navigate("library"),
    reader: leaveReader,
    comicReader: leaveReader,
    audioPlayer: leaveReader,
  };

  /**
   * 唯一返回入口：Android 返回键、页面返回按钮都只调用它，Esc 只调用它的浮层部分。
   *
   * 一次返回恰好弹出一层。浮层由 `backLayers` 按打开顺序维护，路由层由
   * `BACK_ACTIONS` 声明。
   */
  function back() {
    if (dismissTopLayer()) return;
    BACK_ACTIONS[currentLayer()]();
  }

  /** 进入在线文字、漫画或有声阅读，记录返回来源并准备在线会话。 */
  function startOnlineReading(
    novel: Novel,
    mode: MediaType,
    chapterId?: number,
  ) {
    if (!isReaderView(currentView())) returnViews.online.value = currentView();
    online.prepareOnlineReading(novel, mode, chapterId);
    readerSource.value = "online";
    void pushView(
      mode === "audio"
        ? "audioPlayer"
        : mode === "comic"
          ? "comicReader"
          : "reader",
    );
  }

  /**
   * 侧栏应高亮的入口。
   *
   * 详情页、评论页与阅读页没有独立入口，归属到进入它的那一栏：本地详情及其评论页
   * 固定归书库，远端详情及其评论页按进入来源归发现或书架。
   */
  function activeEntry(): ViewName {
    const layer = currentLayer();
    if (layer === "comments") {
      const owner = remote.isSessionActive()
        ? remote.sessionView.value
        : commentsOrigin.view;
      if (owner === "libraryDetail") return "library";
      return returnViews.remoteDetail.value === "discover"
        ? "discover"
        : "bookshelf";
    }
    const view = currentView();
    if (view === "remoteDetail")
      return returnViews.remoteDetail.value === "discover"
        ? "discover"
        : "bookshelf";
    if (view === "libraryDetail") return "library";
    if (view === "bookshelf" || view === "library") return view;
    return "discover";
  }

  /** 打开评论页；返回目标在进入时记录，本地与远端详情各回各的页面。 */
  function openComments(tab: string, commentId?: number) {
    if (currentLayer() !== "comments") {
      commentsOrigin = {
        view: currentView(),
        bookName:
          currentView() === "libraryDetail"
            ? library.localBook.value?.name
            : undefined,
      };
    }
    void pushComments({
      tab,
      ...(commentId == null ? {} : { comment: String(commentId) }),
    });
  }

  /** 在线阅读结束时的返回目标由进入时记录，避免写死来源页。 */
  function backFromOnlineReading() {
    const target = returnViews.online.value;
    void pushView(
      target,
      target === "libraryDetail" ? library.localBook.value?.name : undefined,
    );
  }

  return {
    readerSource,
    currentView,
    activeEntry,
    navigate,
    startOnlineReading,
    back,
    openComments,
  };
}

export type WorkspaceDesk = ReturnType<typeof createWorkspaceDesk>;
