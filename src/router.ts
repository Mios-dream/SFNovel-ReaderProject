/**
 * 应用前端路由定义。
 *
 * 使用 Hash 历史适配桌面与移动端 WebView；所有未知路径统一重定向到发现页，
 * 创建完成后单向注入 `navigation.ts`，避免与导航辅助模块产生循环依赖。
 */
import { createRouter, createWebHashHistory } from "vue-router";
import { bindNavigationRouter } from "./desk/navigation";
import AudioPlayerPage from "./pages/AudioPlayerPage.vue";
import BookshelfPage from "./pages/BookshelfPage.vue";
import ComicReaderPage from "./pages/ComicReaderPage.vue";
import DiscoverPage from "./pages/DiscoverPage.vue";
import LibraryPage from "./pages/LibraryPage.vue";
import LocalBookDetailPage from "./pages/LocalBookDetailPage.vue";
import ReaderPage from "./pages/ReaderPage.vue";
import RemoteBookDetailPage from "./pages/RemoteBookDetailPage.vue";
import RemoteBookCommentsPage from "./pages/RemoteBookCommentsPage.vue";
import TicketBookPage from "./pages/TicketBookPage.vue";

/** 全局 Vue Router 实例。 */
export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/", redirect: "/discover" },
    { path: "/discover", component: DiscoverPage },
    { path: "/bookshelf", component: BookshelfPage },
    { path: "/remote-book", component: RemoteBookDetailPage },
    { path: "/remote-book/comments", component: RemoteBookCommentsPage },
    { path: "/library", component: LibraryPage },
    { path: "/library/:name", component: LocalBookDetailPage },
    { path: "/reader", component: ReaderPage },
    { path: "/comic-reader", component: ComicReaderPage },
    { path: "/audio", component: AudioPlayerPage },
    { path: "/ticket-book", component: TicketBookPage },
    { path: "/:pathMatch(.*)*", redirect: "/discover" },
  ],
});

bindNavigationRouter(router);
