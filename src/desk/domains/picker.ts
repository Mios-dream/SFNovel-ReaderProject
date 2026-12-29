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
  ) => Promise<DirectorySnapshot | undefined>;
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

  function closeChapterPicker() {
    if (purchasing.value) return;
    purchaseConfirmOpen.value = false;
    chapterModalOpen.value = false;
  }

  async function openChapterPicker(novel: Novel, mode: MediaType) {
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
        chapterNovel.value = { ...novel, ...(details || {}) };
        chapterVolumes.value = (await loadCatalog(novel, "novel")).volumes || [];
        if (auth.value.appAuthenticated) {
          const audio = await loadCatalog(novel, "audio").catch(
            () => undefined,
          );
          audioChapters.value = audio?.chapters || [];
        }
      } else if (mode === "audio") {
        audioChapters.value = (await loadCatalog(novel, "audio")).chapters || [];
      } else {
        const details = await loadDetail(novel, "comic").catch(
          () => undefined,
        );
        if (details) {
          chapterNovel.value = { ...novel, ...details };
        }
        comicChapters.value = (await loadCatalog(novel, "comic")).chapters || [];
      }
      selectDownloadableChapters();
    } catch (error) {
      chapterModalOpen.value = false;
      notify(nativeErrorMessage(error, "读取章节目录失败"), "error");
    } finally {
      chapterLoading.value = false;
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

  function toggleUnlockedChapters() {
    const unlocked = downloadableChapterIds();
    if (!unlocked.length) return;
    const selected = new Set(selectedChapterIds.value);
    const onlyUnlockedSelected =
      selected.size === unlocked.length &&
      unlocked.every((id) => selected.has(id));
    selectedChapterIds.value = onlyUnlockedSelected ? [] : unlocked;
  }

  function clearSelectedChapters() {
    selectedChapterIds.value = [];
  }

  function toggleAllChapters() {
    const selectable = undownloadedChapterIds();
    const selected = new Set(selectedChapterIds.value);
    selectedChapterIds.value =
      selectable.length > 0 && selectable.every((id) => selected.has(id))
        ? []
        : selectable;
  }

  function switchChapterMode(mode: MediaType) {
    if (mode === "novel" && !chapterVolumes.value.length) return;
    if (mode === "audio" && !audioChapters.value.length) return;
    if (mode === "comic" && !comicChapters.value.length) return;
    purchaseConfirmOpen.value = false;
    chapterMode.value = mode;
    selectedChapterIds.value = downloadableChapterIds(mode);
  }

  async function confirmChapterDownload() {
    const novel = chapterNovel.value;
    if (!novel || !selectedChapterIds.value.length)
      return notify("请至少选择一章");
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
    try {
      await enqueueDownload(chapterMode.value, novel, selectedChapterIds.value);
      chapterModalOpen.value = false;
    } catch (error) {
      notify(nativeErrorMessage(error, "创建下载任务失败"), "error");
    }
  }

  async function confirmPurchaseAndDownload() {
    const novel = chapterNovel.value;
    const lockedIds = selectedLockedChapters.value.map((item) => item.id);
    if (!novel || !lockedIds.length || purchasing.value) return;
    purchasing.value = true;
    try {
      const snapshot = await purchaseChapters(
        novel,
        chapterMode.value,
        lockedIds,
      );
      if (snapshot) {
        if (chapterMode.value === "novel")
          chapterVolumes.value = snapshot.textVolumes;
        else if (chapterMode.value === "audio")
          audioChapters.value = snapshot.audioChapters;
        else comicChapters.value = snapshot.comicChapters;
      }
      purchaseConfirmOpen.value = false;
      await enqueueDownload(chapterMode.value, novel, selectedChapterIds.value);
      chapterModalOpen.value = false;
    } catch (error) {
      notify(nativeErrorMessage(error, "购买章节失败"), "error");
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
