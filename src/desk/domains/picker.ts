import { computed, ref, type Ref } from "vue";
import type {
  AuthStatus,
  Chapter,
  ChapterVolume,
  MediaType,
  Novel,
} from "../../types";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

type DirectorySnapshot = {
  textVolumes: ChapterVolume[];
  audioChapters: Chapter[];
  comicChapters: Chapter[];
};

type PickerDeskOptions = {
  auth: Ref<AuthStatus>;
  notify: Notify;
  /** 目录由在线阅读域提供：弹窗与阅读页必须看到同一份目录。 */
  loadCatalog: (
    novel: Novel,
    mode: MediaType,
  ) => Promise<{ volumes?: ChapterVolume[]; chapters?: Chapter[] }>;
  /** 详情由远端详情域提供：复用会话缓存，避免重复请求。 */
  loadDetail: (
    novel: Novel,
    kind: "novel" | "comic",
  ) => Promise<Partial<Novel> | undefined>;
  /** 打开弹窗或购买确认前刷新账户余额。 */
  loadAccountProfile: (force?: boolean) => Promise<boolean>;
  /** 未连接 App 登录时引导打开 App 登录弹窗。 */
  openAppCredentials: () => void;
  /** 购买未购章节并刷新目录与账户余额。 */
  purchaseChapters: (
    novel: Novel,
    mode: MediaType,
    chapterIds: number[],
  ) => Promise<{ snapshot?: DirectorySnapshot; refreshError?: unknown } | undefined>;
  /** 创建下载任务；入队、提示与队列刷新都由下载域完成。 */
  enqueueDownload: (
    mode: MediaType,
    novel: Novel,
    chapterIds: number[],
  ) => Promise<void>;
};

/**
 * 章节选择弹窗。
 *
 * 只负责「选哪些章」、未购章节购买确认与弹窗开关；目录与购买来自在线阅读域、
 * 任务创建来自下载域，因此这里不维护独立的目录缓存。
 */
export function createPickerDesk({
  auth,
  notify,
  loadCatalog,
  loadDetail,
  loadAccountProfile,
  openAppCredentials,
  purchaseChapters,
  enqueueDownload,
}: PickerDeskOptions) {
  const chapterModalOpen = ref(false);
  const chapterLoading = ref(false);
  const chapterMode = ref<MediaType>("novel");
  const chapterNovel = ref<Novel>();
  const chapterVolumes = ref<ChapterVolume[]>([]);
  const audioChapters = ref<Chapter[]>([]);
  const comicChapters = ref<Chapter[]>([]);
  const selectedChapterIds = ref<number[]>([]);
  const purchaseConfirmOpen = ref(false);
  const purchasing = ref(false);
  /** 正在提交普通下载任务，防止双击创建重复队列项。 */
  const submitting = ref(false);
  /** 单调请求序号：打开或关闭弹窗时自增，防止旧作品目录晚到覆写当前弹窗。 */
  let pickerRequestId = 0;

  /** 关闭章节选择弹窗并作废在途目录加载；购章或提交下载期间禁止关闭。 */
  function closeChapterPicker() {
    if (purchasing.value || submitting.value) return;
    pickerRequestId += 1;
    chapterLoading.value = false;
    purchaseConfirmOpen.value = false;
    chapterModalOpen.value = false;
  }

  /**
   * 打开指定作品的章节选择弹窗并拉取最新目录。
   *
   * 每次调用递增 `pickerRequestId`，所有 `await` 返回后先核对序号，
   * 防止跨书切换时旧请求回填目录导致误购火券。
   *
   * @param novel 目标作品。
   * @param mode 初始打开的内容形态。
   */
  async function openChapterPicker(novel: Novel, mode: MediaType) {
    if (purchasing.value || submitting.value) return;
    const requestId = ++pickerRequestId;
    chapterNovel.value = novel;
    chapterMode.value = mode;
    chapterModalOpen.value = true;
    chapterLoading.value = true;
    purchaseConfirmOpen.value = false;
    chapterVolumes.value = [];
    audioChapters.value = [];
    comicChapters.value = [];
    selectedChapterIds.value = [];
    if (auth.value.appAuthenticated) {
      void loadAccountProfile(true);
    }
    try {
      if (mode === "novel") {
        const details = await loadDetail(novel, "novel").catch(() => ({}));
        if (requestId !== pickerRequestId) return;
        chapterNovel.value = { ...novel, ...(details || {}) };
        const volumes = (await loadCatalog(novel, "novel")).volumes || [];
        if (requestId !== pickerRequestId) return;
        chapterVolumes.value = volumes;
        if (auth.value.appAuthenticated) {
          const audio = await loadCatalog(novel, "audio").catch(
            () => undefined,
          );
          if (requestId !== pickerRequestId) return;
          audioChapters.value = audio?.chapters || [];
        }
      } else if (mode === "audio") {
        const chapters = (await loadCatalog(novel, "audio")).chapters || [];
        if (requestId !== pickerRequestId) return;
        audioChapters.value = chapters;
      } else {
        const details = await loadDetail(novel, "comic").catch(
          () => undefined,
        );
        if (requestId !== pickerRequestId) return;
        if (details) {
          chapterNovel.value = { ...novel, ...details };
        }
        const chapters = (await loadCatalog(novel, "comic")).chapters || [];
        if (requestId !== pickerRequestId) return;
        comicChapters.value = chapters;
      }
      if (requestId !== pickerRequestId) return;
      selectDownloadableChapters();
    } catch (error) {
      if (requestId !== pickerRequestId) return;
      chapterModalOpen.value = false;
      notify(nativeErrorMessage(error, "读取章节目录失败"), "error");
    } finally {
      if (requestId === pickerRequestId) chapterLoading.value = false;
    }
  }

  function downloadableChapterIds(mode = chapterMode.value): number[] {
    if (mode === "novel")
      return chapterVolumes.value.flatMap((volume) =>
        volume.chapters
          .filter(
            (chapter) =>
              !chapter.downloaded && chapter.accessState === "available",
          )
          .map((chapter) => chapter.chapId),
      );
    if (mode === "audio")
      return audioChapters.value
        .filter(
          (chapter) =>
            !chapter.downloaded &&
            (!chapter.isVip || chapter.isUnlocked === true),
        )
        .map((chapter) => chapter.id);
    return comicChapters.value
      .filter((chapter) => !chapter.downloaded && chapter.isUnlocked !== false)
      .map((chapter) => chapter.id);
  }

  function undownloadedChapterIds(mode = chapterMode.value): number[] {
    if (mode === "novel")
      return chapterVolumes.value.flatMap((volume) =>
        volume.chapters
          .filter((chapter) => !chapter.downloaded)
          .map((chapter) => chapter.chapId),
      );
    if (mode === "audio")
      return audioChapters.value
        .filter((chapter) => !chapter.downloaded)
        .map((chapter) => chapter.id);
    return comicChapters.value
      .filter((chapter) => !chapter.downloaded)
      .map((chapter) => chapter.id);
  }

  const selectedLockedChapters = computed(() => {
    const selected = new Set(selectedChapterIds.value);
    if (!selected.size) return [];
    if (chapterMode.value === "novel") {
      return chapterVolumes.value.flatMap((volume) =>
        volume.chapters
          .filter(
            (chapter) =>
              selected.has(chapter.chapId) &&
              !chapter.downloaded &&
              chapter.accessState !== "available",
          )
          .map((chapter) => {
            const price = Math.max(0, chapter.needFireMoney || 0);
            return {
              id: chapter.chapId,
              title: chapter.title,
              price,
              originPrice: Math.max(price, chapter.originNeedFireMoney || 0),
            };
          }),
      );
    }
    if (chapterMode.value === "audio") {
      return audioChapters.value
        .filter(
          (chapter) =>
            selected.has(chapter.id) &&
            !chapter.downloaded &&
            chapter.isVip === true &&
            chapter.isUnlocked !== true,
        )
        .map((chapter) => {
          const price = Math.max(0, chapter.needFireMoney || 0);
          return {
            id: chapter.id,
            title: chapter.title,
            price,
            originPrice: Math.max(price, chapter.originNeedFireMoney || 0),
          };
        });
    }
    return comicChapters.value
      .filter(
        (chapter) =>
          selected.has(chapter.id) &&
          !chapter.downloaded &&
          chapter.isUnlocked === false,
      )
      .map((chapter) => {
        const price = Math.max(0, chapter.needFireMoney || 0);
        return {
          id: chapter.id,
          title: chapter.title,
          price,
          originPrice: Math.max(price, chapter.originNeedFireMoney || 0),
        };
      });
  });

  const selectedLockedCount = computed(
    () => selectedLockedChapters.value.length,
  );
  const selectedLockedTitle = computed(() =>
    selectedLockedChapters.value.length === 1
      ? selectedLockedChapters.value[0].title
      : "",
  );
  const selectedRequiredFireMoney = computed(() =>
    selectedLockedChapters.value.reduce((sum, item) => sum + item.price, 0),
  );
  const selectedOriginalFireMoney = computed(() =>
    selectedLockedChapters.value.reduce(
      (sum, item) => sum + item.originPrice,
      0,
    ),
  );
  const selectedSavedFireMoney = computed(() =>
    Math.max(
      0,
      selectedOriginalFireMoney.value - selectedRequiredFireMoney.value,
    ),
  );

  function selectDownloadableChapters() {
    selectedChapterIds.value = downloadableChapterIds();
  }

  /** 在“只选已解锁章节”与“清空选择”之间切换；购章或提交中锁定。 */
  function toggleUnlockedChapters() {
    if (purchasing.value || submitting.value) return;
    const unlocked = downloadableChapterIds();
    if (!unlocked.length) return;
    const selected = new Set(selectedChapterIds.value);
    const onlyUnlockedSelected =
      selected.size === unlocked.length &&
      unlocked.every((id) => selected.has(id));
    selectedChapterIds.value = onlyUnlockedSelected ? [] : unlocked;
  }

  /** 清空当前已勾选章节；购章或提交中锁定。 */
  function clearSelectedChapters() {
    if (purchasing.value || submitting.value) return;
    selectedChapterIds.value = [];
  }

  /** 全选或取消全选所有未下载章节；购章或提交中锁定。 */
  function toggleAllChapters() {
    if (purchasing.value || submitting.value) return;
    const selectable = undownloadedChapterIds();
    const selected = new Set(selectedChapterIds.value);
    selectedChapterIds.value =
      selectable.length > 0 && selectable.every((id) => selected.has(id))
        ? []
        : selectable;
  }

  /** 切换弹窗内展示的内容形态并重置勾选；购章或提交中锁定。 */
  function switchChapterMode(mode: MediaType) {
    if (purchasing.value || submitting.value) return;
    if (mode === "novel" && !chapterVolumes.value.length) return;
    if (mode === "audio" && !audioChapters.value.length) return;
    if (mode === "comic" && !comicChapters.value.length) return;
    purchaseConfirmOpen.value = false;
    chapterMode.value = mode;
    selectedChapterIds.value = downloadableChapterIds(mode);
  }

  /**
   * 确认下载所选章节；包含未购章节时转入购买确认，否则带防重入锁直接入队。
   */
  async function confirmChapterDownload() {
    if (purchasing.value || submitting.value) return;
    const novel = chapterNovel.value;
    const mode = chapterMode.value;
    const chapterIds = [...selectedChapterIds.value];
    if (!novel || !chapterIds.length) return notify("请至少选择一章");
    if (selectedLockedCount.value > 0) {
      if (!auth.value.appAuthenticated) {
        notify("购买章节需要先连接 App 登录", "warning");
        openAppCredentials();
        return;
      }
      purchaseConfirmOpen.value = true;
      void loadAccountProfile(true);
      return;
    }
    submitting.value = true;
    try {
      await enqueueDownload(mode, novel, chapterIds);
      chapterModalOpen.value = false;
    } catch (error) {
      notify(nativeErrorMessage(error, "创建下载任务失败"), "error");
    } finally {
      submitting.value = false;
    }
  }

  /**
   * 确认购买未购章节并入队下载。
   *
   * 发起购买前先对 `mode` 与 `chapterIds` 做快照，并区分「购买失败」与
   * 「购买成功但入队失败」，避免误导用户重复扣费。
   */
  async function confirmPurchaseAndDownload() {
    const novel = chapterNovel.value;
    const mode = chapterMode.value;
    const chapterIds = [...selectedChapterIds.value];
    const lockedIds = selectedLockedChapters.value.map((item) => item.id);
    if (!novel || !lockedIds.length || purchasing.value || submitting.value)
      return;
    purchasing.value = true;
    try {
      let result:
        | { snapshot?: DirectorySnapshot; refreshError?: unknown }
        | undefined;
      try {
        result = await purchaseChapters(novel, mode, lockedIds);
      } catch (error) {
        notify(nativeErrorMessage(error, "购买章节失败"), "error");
        return;
      }
      if (!result) return;
      if (result.snapshot) {
        if (mode === "novel")
          chapterVolumes.value = result.snapshot.textVolumes;
        else if (mode === "audio")
          audioChapters.value = result.snapshot.audioChapters;
        else comicChapters.value = result.snapshot.comicChapters;
      }
      purchaseConfirmOpen.value = false;
      try {
        await enqueueDownload(mode, novel, chapterIds);
        chapterModalOpen.value = false;
      } catch (error) {
        notify(
          nativeErrorMessage(error, "章节已购买，但创建下载任务失败"),
          "error",
        );
      }
    } finally {
      purchasing.value = false;
    }
  }

  return {
    chapterModalOpen,
    chapterLoading,
    chapterMode,
    chapterNovel,
    chapterVolumes,
    audioChapters,
    comicChapters,
    selectedChapterIds,
    selectedLockedCount,
    selectedLockedTitle,
    selectedRequiredFireMoney,
    selectedOriginalFireMoney,
    selectedSavedFireMoney,
    purchaseConfirmOpen,
    purchasing,
    submitting,
    openChapterPicker,
    closeChapterPicker,
    toggleUnlockedChapters,
    toggleAllChapters,
    clearSelectedChapters,
    confirmChapterDownload,
    confirmPurchaseAndDownload,
    switchChapterMode,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `usePicker` 取用。 */
export type PickerDesk = ReturnType<typeof createPickerDesk>;
