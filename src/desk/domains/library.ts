/**
 * 本地书库与离线阅读状态域。
 *
 * 管理已下载书库列表、单本本地详情、文字/漫画/有声本地读取、导出与删除；
 * 所有异步读取均通过递增请求序号淘汰过期响应，避免跨书切换时串书。
 */
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { onMounted, ref } from "vue";
import type {
  Book,
  ExportFormat,
  LocalBookDetail,
  LocalChapterContent,
  LocalComicChapter,
  LocalWorkMetadata,
  MediaType,
  Novel,
} from "../../types";
import { readingProgressKey, removeReadingProgress } from "../../utils/cache";
import { localAssetSource, nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

/** 将本地书籍详情里的封面、音频和漫画封面路径转换为 WebView 可访问地址。 */
function hydrateLocalBookAssets(bookDetail: LocalBookDetail) {
  for (const media of [bookDetail.novel, bookDetail.audio, bookDetail.comic]) {
    if (media) media.cover = localAssetSource(media.cover);
  }
  bookDetail.epubHref = localAssetSource(bookDetail.epubHref);
  bookDetail.audioTracks = bookDetail.audioTracks.map((track) => ({
    ...track,
    href: localAssetSource(track.href) || "",
  }));
  bookDetail.comicChapters = (bookDetail.comicChapters || []).map((chapter) => ({
    ...chapter,
    cover: localAssetSource(chapter.cover),
  }));
}

/**
 * 将本地清单重建为详情页使用的作品对象。
 *
 * 本地只保存标识、标题与元数据快照；详情扩展、媒体探测、评论和续传都以这份
 * 对象为起点，缺省的远端字段由详情接口补齐。
 */
export function novelFromLocalWork(
  work: LocalWorkMetadata,
  mode: MediaType,
  lastUpdateTime = "",
): Novel {
  const identity =
    mode === "audio"
      ? { novelId: work.catalogId || work.id, mediaId: work.id }
      : { novelId: work.id, mediaId: undefined };
  return {
    ...identity,
    bookshelfType: mode,
    sourcePath: work.onlinePath,
    novelName: work.title,
    authorName: work.author,
    novelCover: work.cover || "",
    lastUpdateTime: lastUpdateTime || work.lastUpdateTime || "",
    description: work.description,
    isFinish: work.isFinished,
    typeName: work.typeName,
    tags: work.tags,
    score: work.score,
    chapterCount: work.chapterCount,
    characterCount: work.characterCount,
    viewCount: work.viewCount,
    markCount: work.markCount,
    pointCount: work.pointCount,
    favoriteCount: work.favoriteCount,
    ticketCount: work.ticketCount,
    latestChapterTitle: work.latestChapterTitle,
    latestChapterTime: work.latestChapterTime,
  };
}

type LibraryDeskOptions = {
  notify: Notify;
};

export function createLibraryDesk({ notify }: LibraryDeskOptions) {
  const books = ref<Book[]>([]);
  const libraryManaging = ref(false);
  const confirmBook = ref<Book>();
  /** 正在执行删除本地书籍，用于禁用确认弹窗的重复点击与中途关闭。 */
  const deletingBook = ref(false);
  const localBook = ref<LocalBookDetail>();
  const localChapter = ref<LocalChapterContent>();
  const localComicChapter = ref<LocalComicChapter>();
  const localAudioTrackIndex = ref(0);
  const exportingFormat = ref<ExportFormat>();
  const openingDownloadDirectory = ref(false);
  let libraryAssetVersion = 0;
  let libraryRequestId = 0;
  let localBookRequestId = 0;
  let chapterRequestId = 0;

  /** 重新扫描本地书库列表；并发刷新时只采纳最后一次结果。 */
  async function refreshLibrary() {
    const requestId = ++libraryRequestId;
    try {
      const listed = await invoke<Book[]>("list_local_library");
      if (requestId !== libraryRequestId) return;
      libraryAssetVersion += 1;
      books.value = listed.map((book) => ({
        ...book,
        cover: localAssetSource(book.cover, libraryAssetVersion),
      }));
    } catch (error) {
      if (requestId !== libraryRequestId) return;
      // 空书库是成功返回空数组，走到这里说明目录不可读，必须让用户知道。
      notify(nativeErrorMessage(error, "读取本地书库失败"), "error");
    }
  }

  /** 刷新当前已打开的本地书籍详情；切书或删除后自动丢弃过期响应。 */
  async function refreshLocalBook() {
    const name = localBook.value?.name;
    if (!name) return;
    const requestId = ++localBookRequestId;
    try {
      const bookDetail = await invoke<LocalBookDetail>("get_local_book", {
        name,
      });
      if (
        requestId !== localBookRequestId ||
        localBook.value?.name !== name
      ) {
        return;
      }
      hydrateLocalBookAssets(bookDetail);
      localBook.value = bookDetail;
    } catch {
      // A content checkpoint may be read while the native task is writing it.
    }
  }

  /**
   * Requests Android's all-files access only after the user enters the local
   * library. The public library directory cannot be read by the WebView asset
   * protocol without this permission.
   */
  async function ensureLibraryAssetAccess() {
    try {
      const granted = await invoke<boolean>("ensure_external_storage_access");
      if (!granted)
        notify("请在系统设置中允许管理所有文件，然后返回本地书库");
      return granted;
    } catch {
      // Browser previews do not expose the mobile command.
      return true;
    }
  }

  /**
   * 打开系统文件管理器中的本地书库目录。
   *
   * 安卓端会先确认公开下载目录的访问权限，桌面端则直接交给系统打开应用书库目录。
   */
  async function openDownloadDirectory() {
    if (openingDownloadDirectory.value) return;
    openingDownloadDirectory.value = true;
    try {
      if (!(await ensureLibraryAssetAccess())) return;
      await invoke<void>("open_download_directory");
      notify("已打开下载目录");
    } catch (error) {
      notify(nativeErrorMessage(error, "无法打开下载目录"), "error");
    } finally {
      openingDownloadDirectory.value = false;
    }
  }

  /** 在书库管理态下弹出删除确认框；删除进行中忽略点击。 */
  function deleteBook(book: Book) {
    if (libraryManaging.value && !deletingBook.value) confirmBook.value = book;
  }

  /**
   * 确认删除当前选中的本地书籍。
   *
   * 成功后同步移除本地阅读进度缓存；若被删书籍正是当前打开的本地书，
   * 同时清空其详情与已加载章节并作废在途读取请求。
   */
  async function confirmDeleteBook() {
    const book = confirmBook.value;
    if (!book || deletingBook.value) return;
    deletingBook.value = true;
    try {
      await invoke<void>("delete_local_book", { name: book.name });
      books.value = books.value.filter((item) => item.name !== book.name);
      removeReadingProgress(readingProgressKey("local", book.name));
      removeReadingProgress(readingProgressKey("local", `audio:${book.name}`));
      removeReadingProgress(readingProgressKey("local", `comic:${book.name}`));
      if (localBook.value?.name === book.name) {
        localBookRequestId += 1;
        chapterRequestId += 1;
        localBook.value = undefined;
        localChapter.value = undefined;
        localComicChapter.value = undefined;
        localAudioTrackIndex.value = 0;
      }
      notify(`已删除《${book.name}》本地内容`);
    } catch (error) {
      notify(nativeErrorMessage(error, "删除本地内容失败"), "error");
    } finally {
      deletingBook.value = false;
      confirmBook.value = undefined;
    }
  }

  /**
   * 加载指定目录名的本地书籍详情。
   *
   * @param name 本地书库目录名。
   * @returns 加载完成的详情；失败或已被更新请求取代时返回 `undefined`。
   */
  async function loadLocalBook(name: string) {
    const requestId = ++localBookRequestId;
    try {
      const bookDetail = await invoke<LocalBookDetail>("get_local_book", {
        name,
      });
      if (requestId !== localBookRequestId) return undefined;
      hydrateLocalBookAssets(bookDetail);
      localBook.value = bookDetail;
      return bookDetail;
    } catch (error) {
      if (requestId !== localBookRequestId) return undefined;
      notify(nativeErrorMessage(error, "无法读取本地书籍详情"), "error");
      return undefined;
    }
  }

  /**
   * 读取当前本地书籍的漫画章节；核对请求序号与所属书名以防止跨书覆写。
   *
   * @param chapterId 目标漫画章节编号。
   * @returns 加载完成的漫画章节；失败或过期时返回 `undefined`。
   */
  async function openLocalComicChapter(chapterId: number) {
    const book = localBook.value;
    if (!book) return undefined;
    const bookName = book.name;
    const requestId = ++chapterRequestId;
    try {
      const chapter = await invoke<LocalComicChapter>(
        "get_local_comic_chapter",
        {
          name: bookName,
          chapterId,
        },
      );
      if (
        requestId !== chapterRequestId ||
        localBook.value?.name !== bookName
      ) {
        return undefined;
      }
      chapter.pages = chapter.pages.map((page) => localAssetSource(page) || "");
      localChapter.value = undefined;
      localComicChapter.value = chapter;
      return chapter;
    } catch (error) {
      if (
        requestId === chapterRequestId &&
        localBook.value?.name === bookName
      ) {
        notify(nativeErrorMessage(error, "无法读取本地漫画章节"), "error");
      }
      return undefined;
    }
  }

  /**
   * 读取当前本地书籍的文字章节；核对请求序号与所属书名以防止跨书覆写。
   *
   * @param chapterId 目标文字章节编号。
   * @param silent 为 `true` 时失败不弹提示。
   * @returns 加载完成的章节正文；失败或过期时返回 `undefined`。
   */
  async function openLocalChapter(chapterId: number, silent = false) {
    const book = localBook.value;
    if (!book) return undefined;
    const bookName = book.name;
    const requestId = ++chapterRequestId;
    try {
      const chapter = await invoke<LocalChapterContent>("get_local_chapter", {
        name: bookName,
        chapterId,
      });
      if (
        requestId !== chapterRequestId ||
        localBook.value?.name !== bookName
      ) {
        return undefined;
      }
      localComicChapter.value = undefined;
      localChapter.value = chapter;
      return chapter;
    } catch (error) {
      if (
        requestId === chapterRequestId &&
        localBook.value?.name === bookName &&
        !silent
      ) {
        notify(nativeErrorMessage(error, "无法读取本地章节"), "error");
      }
      return undefined;
    }
  }

  /**
   * 读取指定章节内容但不改变当前阅读状态，供翻页模式预渲染相邻章节边界页。
   * @returns 章节内容；读取失败时返回 undefined。
   */
  async function peekLocalChapter(chapterId: number) {
    const book = localBook.value;
    if (!book) return undefined;
    try {
      return await invoke<LocalChapterContent>("get_local_chapter", {
        name: book.name,
        chapterId,
      });
    } catch {
      return undefined;
    }
  }

  function openLocalAudioPlayer(trackIndex = 0) {
    if (!localBook.value?.audioTracks.length) {
      notify("本地没有可播放的有声章节");
      return;
    }
    localAudioTrackIndex.value = Math.min(
      Math.max(0, trackIndex),
      localBook.value.audioTracks.length - 1,
    );
  }

  /** 导出当前本地书籍为指定格式；已有导出任务进行中时忽略重入。 */
  async function exportBook(format: ExportFormat) {
    const book = localBook.value;
    if (!book || exportingFormat.value) return;
    exportingFormat.value = format;
    try {
      const extension =
        format === "epub" ? "epub" : format === "txt" ? "txt" : "zip";
      const suffix =
        format === "markdown"
          ? "-Markdown"
          : format === "audio"
            ? "-有声"
            : format === "comic"
              ? "-漫画"
              : "";
      const selectedPath = await save({
        title: "选择导出位置",
        defaultPath: `${book.name}${suffix}.${extension}`,
        filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
      });
      if (!selectedPath) return;
      const isDocumentUri = selectedPath.startsWith("content://");
      const outputPath =
        isDocumentUri || selectedPath.toLowerCase().endsWith(`.${extension}`)
          ? selectedPath
          : `${selectedPath}.${extension}`;
      const result = await invoke<{ href: string; fileName: string }>(
        "export_local_book",
        { name: book.name, format, outputPath },
      );
      notify(`已导出到 ${result.href}`);
    } catch (error) {
      notify(nativeErrorMessage(error, "导出失败"), "error");
    } finally {
      exportingFormat.value = undefined;
    }
  }

  onMounted(() => {
    void refreshLibrary();
  });

  return {
    books,
    libraryManaging,
    confirmBook,
    deletingBook,
    localBook,
    localChapter,
    localComicChapter,
    localAudioTrackIndex,
    exportingFormat,
    openingDownloadDirectory,
    refreshLibrary,
    refreshLocalBook,
    ensureLibraryAssetAccess,
    openDownloadDirectory,
    loadLocalBook,
    deleteBook,
    confirmDeleteBook,
    openLocalChapter,
    peekLocalChapter,
    openLocalComicChapter,
    openLocalAudioPlayer,
    exportBook,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useLibrary` 取用。 */
export type LibraryDesk = ReturnType<typeof createLibraryDesk>;
