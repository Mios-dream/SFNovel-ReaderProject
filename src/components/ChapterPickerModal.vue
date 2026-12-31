<template>
  <ModalShell :open="open" align="page" @close="handleClose">
    <section
      class="modal glass chapter-modal"
      role="dialog"
      aria-modal="true"
      :aria-label="
        novel?.novelName ? `下载 ${novel.novelName}` : '选择下载章节'
      "
    >
      <header class="picker-mobile-topbar">
        <div class="mobile-topbar-main">
          <BackButton
            iconOnly
            variant="surface"
            title="返回"
            :disabled="busy"
            @click="handleClose"
          />
          <span class="mobile-book-thumb" aria-hidden="true">
            <img
              v-if="hasCover"
              :src="novel?.novelCover"
              alt=""
              loading="lazy"
              @error="coverFailed = true"
            />
            <Headphones v-else-if="mode === 'audio'" :size="15" />
            <Image v-else-if="mode === 'comic'" :size="15" />
            <BookOpen v-else :size="15" />
          </span>
          <div class="mobile-topbar-title">
            <h2>{{ novel?.novelName || "选择下载章节" }}</h2>
            <p class="mobile-topbar-meta">
              <span v-if="loading">正在读取章节目录</span>
              <span v-else-if="!selectableIds.length">全部章节已下载</span>
              <template v-else>
                <span
                  >已选 {{ selectedCount }}/{{ selectableIds.length }} 章</span
                >
                <span v-if="selectedLockedCount > 0" class="meta-locked">
                  含 {{ selectedLockedCount }} 章未购
                </span>
              </template>
            </p>
          </div>
          <nav
            v-if="!loading && downloadModes.length > 1"
            class="mobile-mode-tabs"
            aria-label="下载类型"
          >
            <button
              v-for="item in downloadModes"
              :key="item.mode"
              type="button"
              class="mobile-mode-tab"
              :class="{ active: mode === item.mode }"
              :disabled="busy"
              @click="emit('switch-mode', item.mode)"
            >
              {{ item.label }}
            </button>
          </nav>
          <button
            v-else-if="!loading && selectedCount > 0"
            type="button"
            class="mobile-clear-btn"
            :disabled="busy"
            @click="emit('clearSelection')"
          >
            清空
          </button>
        </div>
      </header>

      <header
        class="chapter-hero"
        :class="{ 'has-cover': hasCover }"
        :style="heroBackgroundStyle"
      >
        <div class="chapter-hero-content">
          <span class="modal-icon"
            ><Headphones v-if="mode === 'audio'" :size="22" /><Image
              v-else-if="mode === 'comic'"
              :size="22" /><BookOpen v-else :size="22"
          /></span>
          <div>
            <h2>{{ novel?.novelName }}</h2>
            <p class="chapter-subtitle">
              <span>{{ novel?.authorName }}</span>
              <span>{{ novel?.isFinish ? "已完结" : "连载中" }}</span>
              <span
                >更新于
                {{ novel ? formatDate(novel.lastUpdateTime) : "" }}</span
              >
            </p>
          </div>
        </div>
        <p v-if="novel?.description" class="novel-description">
          {{ novel.description }}
        </p>
      </header>

      <div v-if="loading" class="chapter-loading">
        <LoaderCircle class="spin" :size="24" />正在读取章节目录
      </div>
      <template v-else>
        <div class="picker-select-bar">
          <div class="picker-desktop-left">
            <nav
              v-if="downloadModes.length > 1"
              class="download-tabs"
              aria-label="下载类型"
            >
              <button
                v-for="item in downloadModes"
                :key="item.mode"
                type="button"
                class="download-tab"
                :class="{ active: mode === item.mode }"
                :disabled="busy"
                @click="emit('switch-mode', item.mode)"
              >
                <BookOpen v-if="item.mode === 'novel'" :size="14" />
                <Headphones v-else :size="14" />{{ item.label }}
              </button>
            </nav>
            <span v-else class="desktop-select-summary">
              <template v-if="!selectableIds.length">全部章节已下载</template>
              <template v-else>
                已选 {{ selectedCount }}/{{ selectableIds.length }} 章
              </template>
            </span>
          </div>

          <div
            v-if="hasLockedChapters"
            class="selection-segmented"
            role="group"
            aria-label="快捷选择章节"
          >
            <button
              type="button"
              class="segment-btn"
              :class="{ active: onlyUnlockedSelected }"
              :aria-pressed="onlyUnlockedSelected"
              :disabled="busy || !unlockedIds.length"
              @click="emit('toggleUnlocked')"
            >
              <Check
                v-if="onlyUnlockedSelected"
                class="segment-check"
                :size="13"
                :stroke-width="2.75"
                aria-hidden="true"
              />
              <span>仅选已解锁</span>
              <span class="segment-count">{{ unlockedIds.length }}</span>
            </button>
            <button
              type="button"
              class="segment-btn"
              :class="{ active: allSelected }"
              :aria-pressed="allSelected"
              :disabled="busy || !selectableIds.length"
              @click="emit('toggleAll')"
            >
              <Check
                v-if="allSelected"
                class="segment-check"
                :size="13"
                :stroke-width="2.75"
                aria-hidden="true"
              />
              <span>全选未下载</span>
              <span class="segment-count">{{ selectableIds.length }}</span>
            </button>
          </div>
          <button
            v-else
            type="button"
            class="select-single-btn"
            :class="{ active: allSelected }"
            :disabled="busy || !selectableIds.length"
            @click="emit('toggleAll')"
          >
            <span class="select-single-label">
              <Check
                v-if="allSelected"
                :size="14"
                :stroke-width="2.75"
                aria-hidden="true"
              />
              {{ allSelected ? "取消全选" : "全选未下载" }}
            </span>
            <span class="segment-count">
              {{ selectedCount }}/{{ selectableIds.length }}
            </span>
          </button>
        </div>

        <div
          ref="chapterList"
          class="chapter-list"
          @scroll.passive="handleChapterScroll"
        >
          <div
            :style="{ height: `${chapterWindow.top}px` }"
            aria-hidden="true"
          ></div>
          <template v-for="row in chapterWindow.rows" :key="row.key">
            <div
              v-if="row.kind === 'gap'"
              class="picker-volume-gap"
              :style="{ height: `${row.height}px` }"
              aria-hidden="true"
            ></div>
            <div
              v-else-if="row.kind === 'volume'"
              class="picker-volume-row"
              :class="{ 'is-empty': row.isEmpty }"
            >
              <span class="volume-heading">
                <span class="volume-accent" aria-hidden="true" />
                <strong>{{ row.title }}</strong>
              </span>
              <button
                type="button"
                class="volume-select-all"
                :class="{ active: row.allSelected }"
                :disabled="busy || !row.ids.length"
                @click="togglePickerVolume(row)"
              >
                <span>{{ row.allSelected ? "取消本卷" : "全选本卷" }}</span>
                <span class="volume-count">
                  {{ row.selectedCount }}/{{ row.ids.length }}
                </span>
              </button>
            </div>
            <label
              v-else
              class="picker-chapter-row"
              :class="{
                downloaded: row.downloaded,
                selected: !row.downloaded && selectedIdSet.has(row.id),
                'is-first': row.isFirstInCard,
                'is-last': row.isLastInCard,
              }"
            >
              <input
                class="sr-checkbox"
                :checked="selectedIdSet.has(row.id)"
                :disabled="busy || !row.canSelect"
                type="checkbox"
                :value="row.id"
                @change="
                  toggleChapter(
                    row.id,
                    ($event.target as HTMLInputElement).checked,
                  )
                "
              />
              <span
                v-if="row.downloaded"
                class="chapter-check chapter-check--downloaded"
                aria-hidden="true"
              >
                <Check :size="12" :stroke-width="2.75" />
              </span>
              <span
                v-else
                class="chapter-check"
                :class="{ checked: selectedIdSet.has(row.id) }"
                aria-hidden="true"
              >
                <Check :size="12" :stroke-width="3" />
              </span>
              <span class="chapter-title">{{ row.title }}</span>
              <span v-if="row.downloaded" class="chapter-state downloaded">
                已下载
              </span>
              <span
                v-else-if="row.isVip"
                class="chapter-state vip"
                :class="{ unlocked: row.unlocked }"
              >
                <del
                  v-if="!row.unlocked && row.originPrice > row.price"
                  class="chapter-origin-price"
                  >{{ formatValue(row.originPrice) }}</del
                >
                <LockKeyholeOpen
                  v-if="row.unlocked"
                  :size="13"
                  aria-label="已解锁"
                />
                <LockKeyhole v-else :size="13" aria-label="未购章节" />
                <span>{{ row.lockLabel }}</span>
              </span>
            </label>
          </template>
          <div
            :style="{ height: `${chapterWindow.bottom}px` }"
            aria-hidden="true"
          ></div>
        </div>

        <footer class="picker-desktop-footer">
          <div v-if="selectedLockedCount > 0" class="purchase-bar">
            <div class="purchase-bar-meta">
              <strong>含 {{ selectedLockedCount }} 章未购章节</strong>
              <span v-if="!appAuthenticated" class="purchase-bar-balance">
                需连接 App 登录
              </span>
              <span
                v-else-if="profileLoading && !profile"
                class="purchase-bar-balance"
              >
                正在读取余额
              </span>
              <span
                v-else-if="profile"
                class="purchase-bar-balance"
                :class="{ insufficient: insufficientBalance }"
              >
                <span>火券 {{ formatValue(profile.fireMoneyRemain) }}</span>
                <span>代券 {{ formatValue(profile.couponsRemain) }}</span>
                <span v-if="insufficientBalance">余额不足</span>
              </span>
            </div>
            <div class="purchase-bar-cost">
              <div class="cost-header">
                <span class="cost-label">所需火券</span>
                <span v-if="selectedSavedFireMoney > 0" class="discount-pill">
                  已省 {{ formatValue(selectedSavedFireMoney) }}
                </span>
              </div>
              <div class="cost-price-line">
                <del v-if="selectedSavedFireMoney > 0" class="cost-origin">
                  {{ formatValue(selectedOriginalFireMoney) }}
                </del>
                <strong class="cost-value">
                  <Flame :size="15" aria-hidden="true" />
                  <span>{{ formatValue(selectedRequiredFireMoney) }}</span>
                  <small>火券</small>
                </strong>
              </div>
            </div>
          </div>
          <UiButton
            class="full"
            variant="primary"
            block
            :disabled="!selectedCount || busy || insufficientBalance"
            @click="emit('confirm')"
          >
            <LoaderCircle v-if="busy" class="spin" :size="15" />
            {{ confirmButtonLabel }}
          </UiButton>
        </footer>

        <footer class="picker-floating-bar" aria-label="下载与购买结算">
          <div class="floating-info">
            <div v-if="selectedLockedCount > 0" class="floating-cost">
              <strong class="cost-value">
                <Flame :size="15" aria-hidden="true" />
                <span>{{ formatValue(selectedRequiredFireMoney) }}</span>
                <small>火券</small>
              </strong>
              <del v-if="selectedSavedFireMoney > 0" class="cost-origin">
                {{ formatValue(selectedOriginalFireMoney) }}
              </del>
              <span v-if="selectedSavedFireMoney > 0" class="discount-pill">
                已省 {{ formatValue(selectedSavedFireMoney) }}
              </span>
            </div>
            <div v-else class="floating-cost">
              <strong class="floating-free-title">
                {{
                  selectedCount > 0 ? `已选 ${selectedCount} 章` : "请选择章节"
                }}
              </strong>
              <span v-if="selectedCount > 0" class="floating-free-tag">
                0 火券
              </span>
            </div>

            <div
              class="floating-balance"
              :class="{ insufficient: insufficientBalance }"
            >
              <span v-if="!appAuthenticated">需连接 App 登录</span>
              <span v-else-if="profileLoading && !profile">正在读取余额</span>
              <template v-else-if="profile">
                <span>火券 {{ formatValue(profile.fireMoneyRemain) }}</span>
                <span>代券 {{ formatValue(profile.couponsRemain) }}</span>
                <span v-if="insufficientBalance" class="balance-alert">
                  余额不足
                </span>
              </template>
              <span v-else>余额暂未获取</span>
            </div>
          </div>

          <UiButton
            class="floating-cta"
            variant="primary"
            :disabled="!selectedCount || busy || insufficientBalance"
            @click="emit('confirm')"
          >
            <LoaderCircle v-if="busy" class="spin" :size="15" />
            {{ mobileConfirmButtonLabel }}
          </UiButton>
        </footer>
      </template>
    </section>
  </ModalShell>
</template>

<script setup lang="ts">
/**
 * 章节选择弹窗：展示文字/有声/漫画目录的虚拟列表，支持快捷选择、未购章节计价与下载提交。
 */
import { computed, nextTick, ref, watch } from "vue";
import {
  BookOpen,
  Check,
  Flame,
  Headphones,
  Image,
  LoaderCircle,
  LockKeyhole,
  LockKeyholeOpen,
} from "@lucide/vue";
import { useVirtualRows } from "../composables/useVirtualRows";
import type {
  Chapter,
  ChapterVolume,
  MediaType,
  Novel,
  UserProfile,
} from "../types";
import ModalShell from "./ModalShell.vue";
import BackButton from "./ui/BackButton.vue";
import UiButton from "./ui/UiButton.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    novel?: Novel;
    mode: MediaType;
    loading: boolean;
    volumes: ChapterVolume[];
    audioChapters: Chapter[];
    comicChapters: Chapter[];
    selectedIds: number[];
    appAuthenticated?: boolean;
    profile?: UserProfile;
    profileLoading?: boolean;
    selectedLockedCount?: number;
    selectedRequiredFireMoney?: number;
    selectedOriginalFireMoney?: number;
    selectedSavedFireMoney?: number;
    purchasing?: boolean;
    /** 正在提交免费/已解锁章节下载任务，用于防止重复点击。 */
    submitting?: boolean;
    formatDate: (value: string) => string;
  }>(),
  {
    appAuthenticated: false,
    profileLoading: false,
    selectedLockedCount: 0,
    selectedRequiredFireMoney: 0,
    selectedOriginalFireMoney: 0,
    selectedSavedFireMoney: 0,
    purchasing: false,
    submitting: false,
  },
);
const emit = defineEmits<{
  close: [];
  "update:selectedIds": [value: number[]];
  toggleAll: [];
  toggleUnlocked: [];
  clearSelection: [];
  confirm: [];
  "switch-mode": [mode: MediaType];
}>();

const busy = computed(() => props.purchasing || props.submitting);
const coverFailed = ref(false);
const hasCover = computed(
  () => Boolean(props.novel?.novelCover) && !coverFailed.value,
);
const heroBackgroundStyle = computed(() =>
  hasCover.value && props.novel?.novelCover
    ? { backgroundImage: `url(${JSON.stringify(props.novel.novelCover)})` }
    : undefined,
);

watch(
  () => props.novel?.novelCover,
  () => {
    coverFailed.value = false;
  },
);

/** 购买或提交下载期间阻止关闭弹窗。 */
function handleClose() {
  if (!busy.value) emit("close");
}

const formatter = new Intl.NumberFormat("zh-CN");
function formatValue(value: number | null | undefined) {
  return value == null ? "--" : formatter.format(value);
}

type TextChapter = ChapterVolume["chapters"][number];
type SelectableChapter = (TextChapter | Chapter) & {
  downloaded?: boolean;
  isVip?: boolean;
  needFireMoney?: number;
  originNeedFireMoney?: number;
  isUnlocked?: boolean | "unknown";
  accessState?: TextChapter["accessState"];
};
type AudioVolume = { title: string; chapters: Chapter[] };
type PickerGapRow = {
  kind: "gap";
  key: string;
  height: number;
};
type PickerVolumeRow = {
  kind: "volume";
  key: string;
  height: number;
  title: string;
  ids: number[];
  selectedCount: number;
  allSelected: boolean;
  isEmpty: boolean;
};
type PickerChapterRow = {
  kind: "chapter";
  key: string;
  height: number;
  id: number;
  title: string;
  downloaded: boolean;
  isVip: boolean;
  unlocked: boolean;
  price: number;
  originPrice: number;
  lockLabel: string;
  canSelect: boolean;
  isFirstInCard: boolean;
  isLastInCard: boolean;
};
type PickerRow = PickerGapRow | PickerVolumeRow | PickerChapterRow;

const PICKER_GAP_HEIGHT = 12;
const PICKER_VOLUME_HEIGHT = 44;
const PICKER_CHAPTER_HEIGHT = 46;

/** 判断章节是否已解锁（无需额外购买即可下载）。 */
function isChapterUnlocked(chapter: SelectableChapter) {
  if (props.mode === "novel") return chapter.accessState === "available";
  if (props.mode === "comic") return chapter.isUnlocked !== false;
  return !chapter.isVip || chapter.isUnlocked === true;
}

/** 未下载的章节均允许勾选；未购章节勾选后会走购买确认流程。 */
function canSelectChapter(chapter: SelectableChapter) {
  return !chapter.downloaded;
}

const allChapters = computed<SelectableChapter[]>(() =>
  props.mode === "novel"
    ? props.volumes.flatMap((volume) => volume.chapters)
    : props.mode === "audio"
      ? props.audioChapters
      : props.comicChapters,
);
const audioVolumes = computed<AudioVolume[]>(() => {
  const grouped = new Map<string, AudioVolume>();
  for (const chapter of props.audioChapters) {
    const title = chapter.volume?.trim() || "未分卷";
    const volume = grouped.get(title);
    if (volume) volume.chapters.push(chapter);
    else grouped.set(title, { title, chapters: [chapter] });
  }
  return [...grouped.values()];
});
const downloadModes = computed(() => {
  const modes: Array<{ mode: MediaType; label: string }> = [];
  if (props.volumes.length) modes.push({ mode: "novel", label: "小说" });
  if (props.audioChapters.length) modes.push({ mode: "audio", label: "有声" });
  return modes;
});
const selectedIdSet = computed(() => new Set(props.selectedIds));
const selectableIds = computed(() =>
  allChapters.value
    .filter(canSelectChapter)
    .map((chapter) => ("chapId" in chapter ? chapter.chapId : chapter.id)),
);
const unlockedIds = computed(() =>
  allChapters.value
    .filter(
      (chapter) => canSelectChapter(chapter) && isChapterUnlocked(chapter),
    )
    .map((chapter) => ("chapId" in chapter ? chapter.chapId : chapter.id)),
);
const hasLockedChapters = computed(
  () => selectableIds.value.length > unlockedIds.value.length,
);
const selectableIdSet = computed(() => new Set(selectableIds.value));
const unlockedIdSet = computed(() => new Set(unlockedIds.value));
const selectedCount = computed(() =>
  props.selectedIds.reduce(
    (count, id) => count + (selectableIdSet.value.has(id) ? 1 : 0),
    0,
  ),
);
const selectedUnlockedCount = computed(() =>
  props.selectedIds.reduce(
    (count, id) => count + (unlockedIdSet.value.has(id) ? 1 : 0),
    0,
  ),
);
const allSelected = computed(
  () =>
    selectableIds.value.length > 0 &&
    selectedCount.value === selectableIds.value.length,
);
const onlyUnlockedSelected = computed(
  () =>
    unlockedIds.value.length > 0 &&
    selectedCount.value === unlockedIds.value.length &&
    selectedUnlockedCount.value === unlockedIds.value.length,
);

const totalBalance = computed(() => {
  const profile = props.profile;
  if (!profile) return null;
  if (profile.fireMoneyRemain === null && profile.couponsRemain === null)
    return null;
  return (profile.fireMoneyRemain ?? 0) + (profile.couponsRemain ?? 0);
});

const insufficientBalance = computed(
  () =>
    props.appAuthenticated &&
    props.selectedLockedCount > 0 &&
    props.selectedRequiredFireMoney > 0 &&
    totalBalance.value !== null &&
    totalBalance.value < props.selectedRequiredFireMoney,
);

const confirmButtonLabel = computed(() => {
  if (props.purchasing) return "购买中";
  if (props.submitting) return "提交中";
  if (props.selectedLockedCount > 0) {
    if (!props.appAuthenticated) return "连接 App 登录并购买";
    if (insufficientBalance.value) return "余额不足";
    return props.selectedRequiredFireMoney > 0
      ? `购买并下载（${formatValue(props.selectedRequiredFireMoney)} 火券）`
      : "购买并下载";
  }
  return props.mode === "audio"
    ? "下载选中有声内容"
    : props.mode === "comic"
      ? "下载选中漫画"
      : "下载选中章节";
});

const mobileConfirmButtonLabel = computed(() => {
  if (props.purchasing) return "购买中";
  if (props.submitting) return "提交中";
  if (props.selectedLockedCount > 0) {
    if (!props.appAuthenticated) return "登录购买";
    if (insufficientBalance.value) return "余额不足";
    return "购买并下载";
  }
  return "开始下载";
});

function pickerVolumeRow(
  key: string,
  title: string,
  ids: number[],
  selected: Set<number>,
  isEmpty: boolean,
): PickerVolumeRow {
  const selectedCount = ids.reduce(
    (count, id) => count + (selected.has(id) ? 1 : 0),
    0,
  );
  return {
    kind: "volume",
    key,
    height: PICKER_VOLUME_HEIGHT,
    title,
    ids,
    selectedCount,
    allSelected: ids.length > 0 && selectedCount === ids.length,
    isEmpty,
  };
}

/** 构造单条虚拟章节行，与 `isChapterUnlocked` 保持同一套权限判断。 */
function pickerChapterRow(
  key: string,
  id: number,
  title: string,
  chapter: SelectableChapter,
  isFirstInCard: boolean,
  isLastInCard: boolean,
): PickerChapterRow {
  const unlocked = isChapterUnlocked(chapter);
  const price = Math.max(0, chapter.needFireMoney || 0);
  const originPrice = unlocked
    ? 0
    : Math.max(price, chapter.originNeedFireMoney || 0);
  return {
    kind: "chapter",
    key,
    height: PICKER_CHAPTER_HEIGHT,
    id,
    title,
    downloaded: chapter.downloaded === true,
    isVip: chapter.isVip === true,
    unlocked,
    price,
    originPrice,
    lockLabel: unlocked
      ? "已解锁"
      : price > 0
        ? `${formatValue(price)} 火券`
        : "VIP",
    canSelect: canSelectChapter(chapter),
    isFirstInCard,
    isLastInCard,
  };
}

const pickerRows = computed<PickerRow[]>(() => {
  const selected = selectedIdSet.value;
  const rows: PickerRow[] = [];
  if (props.mode === "novel") {
    props.volumes.forEach((volume, volumeIndex) => {
      if (volumeIndex > 0) {
        rows.push({
          kind: "gap",
          key: `text-gap-${volume.volumeId}`,
          height: PICKER_GAP_HEIGHT,
        });
      }
      const ids = volume.chapters
        .filter(canSelectChapter)
        .map((chapter) => chapter.chapId);
      rows.push(
        pickerVolumeRow(
          `text-volume-${volume.volumeId}`,
          volume.title,
          ids,
          selected,
          volume.chapters.length === 0,
        ),
      );
      volume.chapters.forEach((chapter, index) => {
        rows.push(
          pickerChapterRow(
            `text-chapter-${chapter.chapId}`,
            chapter.chapId,
            chapter.title,
            chapter,
            false,
            index === volume.chapters.length - 1,
          ),
        );
      });
    });
  } else if (props.mode === "audio") {
    audioVolumes.value.forEach((volume, volumeIndex) => {
      if (volumeIndex > 0) {
        rows.push({
          kind: "gap",
          key: `audio-gap-${volumeIndex}`,
          height: PICKER_GAP_HEIGHT,
        });
      }
      const ids = volume.chapters
        .filter(canSelectChapter)
        .map((chapter) => chapter.id);
      rows.push(
        pickerVolumeRow(
          `audio-volume-${volumeIndex}`,
          volume.title,
          ids,
          selected,
          volume.chapters.length === 0,
        ),
      );
      volume.chapters.forEach((chapter, index) => {
        rows.push(
          pickerChapterRow(
            `audio-chapter-${chapter.id}`,
            chapter.id,
            chapter.title,
            chapter,
            false,
            index === volume.chapters.length - 1,
          ),
        );
      });
    });
  } else {
    props.comicChapters.forEach((chapter, index) => {
      rows.push(
        pickerChapterRow(
          `comic-chapter-${chapter.id}`,
          chapter.id,
          chapter.title,
          chapter,
          index === 0,
          index === props.comicChapters.length - 1,
        ),
      );
    });
  }
  return rows;
});

const {
  container: chapterList,
  windowed: chapterWindow,
  handleScroll: handleChapterScroll,
  reset: resetChapterList,
} = useVirtualRows(() => pickerRows.value);

watch(
  () => [props.open, props.mode, props.loading],
  async () => {
    if (!props.open || props.loading) return;
    await nextTick();
    if (chapterList.value) resetChapterList();
  },
  { flush: "post" },
);

function togglePickerVolume(row: PickerVolumeRow) {
  const ids = new Set(row.ids);
  const nextIds = row.allSelected
    ? props.selectedIds.filter((id) => !ids.has(id))
    : [...new Set([...props.selectedIds, ...row.ids])];
  emit("update:selectedIds", nextIds);
}

/**
 * 更新单个章节的勾选状态。
 * @param id 章节 ID。
 * @param checked 是否选中。
 */
function toggleChapter(id: number, checked: boolean) {
  emit(
    "update:selectedIds",
    checked
      ? [...props.selectedIds, id]
      : props.selectedIds.filter((selectedId) => selectedId !== id),
  );
}
</script>

<style scoped>
.modal {
  position: relative;
  width: min(410px, 100%);
  padding: 28px;
  border-radius: 20px;
  display: flex;
  flex-direction: column;
}
.chapter-modal {
  width: min(760px, 100%);
  max-height: min(86dvh, 740px);
  overflow: hidden;
}

.picker-mobile-topbar,
.picker-floating-bar {
  display: none;
}

.chapter-hero {
  position: relative;
  flex: none;
  min-height: 164px;
  margin: -28px -28px 14px;
  padding: 24px 24px 20px 28px;
  overflow: hidden;
  border-radius: 20px 20px 14px 14px;
  background: var(--brand-4);
  background-position: center 36%;
  background-size: cover;
}
.chapter-hero.has-cover::before {
  position: absolute;
  inset: 0;
  background: linear-gradient(
    0deg,
    rgba(75, 42, 34, 0.72),
    rgba(89, 51, 41, 0.5)
  );
  content: "";
}
.chapter-hero-content {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 13px;
  min-width: 0;
}
.chapter-hero .novel-description {
  position: relative;
  z-index: 1;
  max-height: 72px;
  margin: 10px 0 0;
  overflow: auto;
  scrollbar-width: auto;
  scrollbar-color: #edb18d transparent;
  font-size: 13px;
  line-height: 1.65;
  color: var(--gray-11);
}
.chapter-hero.has-cover .novel-description {
  color: rgba(255, 255, 255, 0.92);
}
.chapter-hero h2 {
  margin: 0 0 5px;
  color: var(--gray-12);
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 22px;
}
.chapter-subtitle {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin: 0;
  color: var(--gray-11);
  font-size: 12px;
  line-height: 1.5;
}
.modal-icon {
  flex: 0 0 auto;
  display: grid;
  width: 42px;
  height: 42px;
  border-radius: 13px;
  color: var(--brand-10);
  background: var(--brand-3);
  place-items: center;
}
.chapter-hero.has-cover h2,
.chapter-hero.has-cover .chapter-subtitle {
  color: #fff;
  text-shadow: 0 1px 4px rgba(51, 28, 22, 0.5);
}
.chapter-hero.has-cover .modal-icon {
  color: #fff;
  background: rgba(255, 246, 241, 0.22);
  backdrop-filter: blur(5px);
}

.picker-desktop-left {
  display: flex;
  min-width: 0;
  align-items: center;
}
.desktop-select-summary {
  color: var(--gray-11);
  font-size: 12px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
}
.download-tabs {
  display: inline-flex;
  flex: none;
  gap: 3px;
  padding: 3px;
  border-radius: 10px;
  background: var(--gray-3);
}
.download-tab {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 30px;
  padding: 0 12px;
  border: 0;
  border-radius: 7px;
  color: var(--gray-11);
  background: transparent;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    box-shadow var(--duration-fast) var(--ease-out);
}
.download-tab:hover:not(.active) {
  color: var(--gray-12);
}
.download-tab.active {
  color: var(--brand-11);
  background: var(--gray-1);
  box-shadow:
    0 1px 3px rgba(var(--glass-ink), 0.14),
    0 0 0 0.5px rgba(var(--glass-ink), 0.05);
}

.chapter-loading {
  display: grid;
  flex: 1 1 auto;
  min-height: 280px;
  gap: 10px;
  color: var(--gray-11);
  font-size: 13px;
  justify-items: center;
  place-content: center;
}

/* 桌面端单行工具条：左侧类型切换，右侧轻量选择；手机端展开为对称双选栏 */
.picker-select-bar {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 10px;
}
.selection-segmented {
  display: inline-flex;
  flex: none;
  gap: 3px;
  padding: 3px;
  border-radius: 10px;
  background: var(--gray-3);
}
.segment-btn {
  display: inline-flex;
  min-width: 0;
  height: 30px;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 0 10px;
  border: 0;
  border-radius: 7px;
  color: var(--gray-11);
  background: transparent;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  transition:
    color 180ms var(--ease-out),
    background-color 180ms var(--ease-out),
    box-shadow 180ms var(--ease-out),
    transform var(--duration-fast) var(--ease-out);
}
.segment-btn:hover:not(:disabled):not(.active) {
  color: var(--gray-12);
}
.segment-btn:active:not(:disabled) {
  transform: scale(0.98);
}
.segment-btn.active {
  color: var(--brand-11);
  background: var(--gray-1);
  box-shadow:
    0 1px 3px rgba(var(--glass-ink), 0.14),
    0 0 0 0.5px rgba(var(--glass-ink), 0.05);
}
.segment-btn:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.segment-check {
  flex: none;
  color: var(--brand-9);
}
.segment-count {
  padding: 1px 6px;
  border-radius: 999px;
  color: var(--gray-11);
  background: rgba(var(--glass-ink), 0.06);
  font-size: 12px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  line-height: 1.3;
}
.segment-btn.active .segment-count,
.select-single-btn.active .segment-count {
  color: var(--brand-11);
  background: var(--brand-3);
}

.select-single-btn {
  display: inline-flex;
  height: 36px;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 12px;
  border: 1px solid var(--gray-4);
  border-radius: 10px;
  color: var(--gray-12);
  background: var(--gray-2);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  transition:
    border-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out);
}
.select-single-btn.active {
  border-color: var(--brand-6);
  color: var(--brand-11);
  background: var(--brand-2);
}
.select-single-btn:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.select-single-label {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

/* 章节分组卡片列表 */
.chapter-list {
  flex: 1 1 auto;
  min-height: 160px;
  overflow-y: auto;
  border-radius: 16px;
  background: var(--gray-3);
  scrollbar-width: auto;
  scrollbar-color: var(--brand-7) transparent;
}
.chapter-list::-webkit-scrollbar {
  display: block;
  width: 5px;
}
.chapter-list::-webkit-scrollbar-track {
  background: transparent;
}
.chapter-list::-webkit-scrollbar-thumb {
  border-radius: 999px;
  background: rgba(226, 148, 100, 0.52);
}

.picker-volume-gap {
  flex: none;
}

.picker-volume-row {
  display: flex;
  height: 44px;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0 14px;
  border: 1px solid var(--gray-4);
  border-bottom: 1px solid var(--gray-3);
  border-radius: 16px 16px 0 0;
  background: var(--gray-2);
}
.picker-volume-row.is-empty {
  border-bottom-color: var(--gray-4);
  border-radius: 16px;
}
.volume-heading {
  display: inline-flex;
  min-width: 0;
  align-items: center;
  gap: 8px;
}
.volume-accent {
  width: 3px;
  height: 13px;
  flex: none;
  border-radius: 999px;
  background: var(--brand-9);
}
.volume-heading strong {
  min-width: 0;
  overflow: hidden;
  color: var(--gray-12);
  font-size: 13px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.volume-select-all {
  display: inline-flex;
  flex: none;
  height: 28px;
  align-items: center;
  gap: 5px;
  padding: 0 10px;
  border: 1px solid transparent;
  border-radius: 999px;
  color: var(--brand-11);
  background: var(--brand-3);
  font-size: 12px;
  font-weight: 600;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out);
}
.volume-select-all.active {
  border-color: var(--gray-5);
  color: var(--gray-11);
  background: var(--gray-1);
}
.volume-select-all:hover:not(:disabled) {
  color: var(--on-brand);
  background: var(--brand-9);
  border-color: transparent;
}
.volume-select-all:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.volume-count {
  font-variant-numeric: tabular-nums;
  opacity: 0.85;
}

.picker-chapter-row {
  position: relative;
  display: flex;
  height: 46px;
  align-items: center;
  gap: 12px;
  margin: 0;
  padding: 0 14px;
  border-right: 1px solid var(--gray-4);
  border-left: 1px solid var(--gray-4);
  color: var(--gray-12);
  background: var(--gray-1);
  font-size: 14px;
  cursor: pointer;
  transition: background-color var(--duration-fast) var(--ease-out);
}
.picker-chapter-row:not(.is-last)::after {
  position: absolute;
  right: 14px;
  bottom: 0;
  left: 46px;
  height: 1px;
  background: var(--gray-3);
  content: "";
  pointer-events: none;
}
.picker-chapter-row.is-first {
  border-top: 1px solid var(--gray-4);
  border-radius: 16px 16px 0 0;
}
.picker-chapter-row.is-last {
  border-bottom: 1px solid var(--gray-4);
  border-radius: 0 0 16px 16px;
  box-shadow: 0 6px 16px -12px rgba(var(--glass-ink), 0.22);
}
.picker-chapter-row.is-first.is-last {
  border-radius: 16px;
}
.picker-chapter-row:hover:not(.downloaded) {
  background: var(--gray-2);
}
.picker-chapter-row.selected {
  background: var(--brand-2);
}
.picker-chapter-row.downloaded {
  color: var(--gray-11);
  cursor: default;
}
.picker-chapter-row.downloaded .chapter-title {
  opacity: 0.72;
}
.picker-chapter-row:active:not(.downloaded) .chapter-check {
  transform: scale(0.88);
}

/* Apple 圆形自定义勾选控件（保留隐藏原生 checkbox 支持键盘与无障碍） */
.sr-checkbox {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: 0;
  opacity: 0;
  pointer-events: none;
}
.picker-chapter-row:has(.sr-checkbox:focus-visible) .chapter-check {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.chapter-check {
  display: inline-grid;
  width: 20px;
  height: 20px;
  flex: none;
  place-items: center;
  border: 1.5px solid var(--gray-6);
  border-radius: 999px;
  color: var(--on-brand);
  background: var(--gray-1);
  transition:
    border-color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    box-shadow var(--duration-fast) var(--ease-out),
    transform 220ms linear(0, 0.36, 0.82, 1.04, 1.02, 1);
}
.chapter-check svg {
  opacity: 0;
  transform: scale(0.5);
  transition:
    opacity var(--duration-fast) var(--ease-out),
    transform 220ms linear(0, 0.36, 0.82, 1.04, 1.02, 1);
}
.chapter-check.checked {
  border-color: var(--brand-9);
  background: var(--brand-9);
  box-shadow: 0 2px 6px -2px
    color-mix(in srgb, var(--brand-10) 60%, transparent);
}
.chapter-check.checked svg {
  opacity: 1;
  transform: scale(1);
}
.chapter-check--downloaded {
  border-color: transparent;
  color: var(--success-11);
  background: var(--success-3);
}
.chapter-check--downloaded svg {
  opacity: 1;
  transform: scale(1);
}

.chapter-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.chapter-state {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.chapter-origin-price {
  color: var(--gray-11);
  font-size: 12px;
  opacity: 0.72;
  text-decoration-thickness: 1px;
}
.chapter-state.downloaded {
  color: var(--success-11);
  font-weight: 500;
}
.chapter-state.vip {
  color: var(--brand-11);
  font-weight: 500;
}
.chapter-state.vip.unlocked {
  color: var(--success-11);
}

.picker-desktop-footer {
  flex: none;
  padding-top: 12px;
}

.purchase-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 10px;
  padding: 10px 14px;
  border: 1px solid var(--brand-6);
  border-radius: 12px;
  background: var(--brand-2);
}
.purchase-bar-meta {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 4px;
}
.purchase-bar-meta strong {
  color: var(--gray-12);
  font-size: 14px;
  font-weight: 600;
}
.purchase-bar-balance {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 10px;
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.purchase-bar-balance.insufficient {
  color: var(--danger-11);
}
.purchase-bar-cost {
  display: flex;
  flex: none;
  flex-direction: column;
  align-items: flex-end;
  gap: 4px;
}
.cost-header {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.cost-label {
  color: var(--gray-11);
  font-size: 12px;
}
.cost-price-line {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
}
.cost-origin {
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  text-decoration-thickness: 1px;
}
.discount-pill {
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border-radius: 999px;
  color: var(--brand-11);
  background: var(--brand-3);
  font-size: 12px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  line-height: 1.3;
  white-space: nowrap;
}
.cost-value {
  display: inline-flex;
  align-items: baseline;
  gap: 3px;
  color: var(--brand-11);
  font-size: 16px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1;
}
.cost-value svg {
  align-self: center;
}
.cost-value small {
  font-size: 12px;
  font-weight: 600;
}

.full {
  margin-top: 0;
}

@media (max-width: 760px) {
  .chapter-modal {
    width: 100%;
    height: 100dvh;
    max-height: none;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: var(--gray-3);
    box-shadow: none;
    backdrop-filter: none;
  }

  .chapter-hero,
  .picker-desktop-left,
  .picker-desktop-footer {
    display: none;
  }

  .picker-mobile-topbar {
    position: relative;
    z-index: 4;
    display: flex;
    flex: none;
    flex-direction: column;
    padding: calc(8px + env(safe-area-inset-top)) 16px 10px;
    background: rgba(var(--glass-tint), 0.92);
    backdrop-filter: blur(18px) saturate(135%);
  }
  .mobile-topbar-main {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
  }
  .mobile-topbar-main :deep(.ui-back-button) {
    margin-left: -4px;
  }
  .mobile-book-thumb {
    display: grid;
    width: 28px;
    height: 36px;
    flex: none;
    overflow: hidden;
    place-items: center;
    border: 1px solid var(--gray-4);
    border-radius: 7px;
    color: var(--brand-10);
    background: var(--brand-3);
  }
  .mobile-book-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .mobile-topbar-title {
    min-width: 0;
    flex: 1 1 auto;
  }
  .mobile-topbar-title h2 {
    margin: 0;
    overflow: hidden;
    color: var(--gray-12);
    font-size: 16px;
    font-weight: 600;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mobile-topbar-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 2px 0 0;
    color: var(--gray-11);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
  }
  .meta-locked {
    color: var(--brand-11);
    font-weight: 600;
  }
  .mobile-mode-tabs {
    display: inline-flex;
    flex: none;
    padding: 2px;
    border-radius: 10px;
    background: var(--gray-3);
  }
  .mobile-mode-tab {
    min-height: 28px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    color: var(--gray-11);
    background: transparent;
    font-size: 12px;
    font-weight: 600;
    transition:
      color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }
  .mobile-mode-tab.active {
    color: var(--brand-11);
    background: var(--gray-1);
    box-shadow: 0 1px 3px rgba(var(--glass-ink), 0.12);
  }
  .mobile-clear-btn {
    flex: none;
    min-height: 30px;
    padding: 0 11px;
    border: 0;
    border-radius: 999px;
    color: var(--gray-11);
    background: var(--gray-3);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    transition:
      color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out),
      transform var(--duration-fast) var(--ease-out);
  }
  .mobile-clear-btn:active:not(:disabled) {
    transform: scale(0.96);
  }
  .mobile-clear-btn:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }

  .picker-select-bar {
    position: relative;
    z-index: 4;
    display: block;
    margin-bottom: 0;
    padding: 0 16px 12px;
    border-bottom: 1px solid var(--gray-4);
    background: rgba(var(--glass-tint), 0.92);
    backdrop-filter: blur(18px) saturate(135%);
  }
  .selection-segmented {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 4px;
    padding: 4px;
    border-radius: 14px;
  }
  .segment-btn {
    height: 36px;
    border-radius: 10px;
    font-size: 13px;
  }
  .select-single-btn {
    display: flex;
    width: 100%;
    height: 40px;
    padding: 0 14px;
    border-radius: 12px;
    font-size: 13px;
  }

  .chapter-list {
    margin-top: 0;
    padding: 12px 2px calc(108px + env(safe-area-inset-bottom)) 14px;
    min-height: 0;
    border-radius: 0;
    background: var(--gray-3);
    scrollbar-width: auto;
    scrollbar-color: var(--brand-7) transparent;
  }
  .chapter-list::-webkit-scrollbar {
    display: block;
    width: 4px;
  }
  .chapter-modal::after {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    z-index: 5;
    height: calc(96px + env(safe-area-inset-bottom));
    background: linear-gradient(
      to bottom,
      transparent 0%,
      var(--gray-3) 74%
    );
    content: "";
    pointer-events: none;
  }

  .picker-floating-bar {
    position: absolute;
    right: 12px;
    bottom: calc(12px + env(safe-area-inset-bottom));
    left: 12px;
    z-index: 6;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 8px 8px 14px;
    border: 1px solid var(--glass-border);
    border-radius: 20px;
    background: rgba(var(--glass-tint), 0.95);
    box-shadow:
      inset 0 1px 0 var(--glass-border),
      0 0 0 1px rgba(var(--glass-ink), 0.06),
      0 12px 30px -8px rgba(var(--glass-ink), 0.24),
      0 2px 6px rgba(var(--glass-ink), 0.08);
    backdrop-filter: blur(22px) saturate(145%);
  }
  .floating-info {
    display: flex;
    min-width: 0;
    flex: 1 1 auto;
    flex-direction: column;
    gap: 4px;
  }
  .floating-cost {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 6px;
  }
  .floating-free-title {
    color: var(--gray-12);
    font-size: 14px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }
  .floating-free-tag {
    color: var(--gray-11);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .floating-balance {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    color: var(--gray-11);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
  }
  .floating-balance.insufficient,
  .balance-alert {
    color: var(--danger-11);
    font-weight: 600;
  }
  .floating-cta {
    flex: none;
    min-height: 44px;
    padding: 0 18px;
    border-radius: 12px;
    font-size: 14px;
    white-space: nowrap;
  }
}

@media (prefers-reduced-motion: reduce) {
  .download-tab,
  .segment-btn,
  .select-single-btn,
  .volume-select-all,
  .picker-chapter-row,
  .chapter-check,
  .chapter-check svg,
  .mobile-mode-tab,
  .mobile-clear-btn {
    transition: none;
  }
}
</style>
