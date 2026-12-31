<script setup lang="ts">
/**
 * 作品讨论页：分页展示评论与书评，并通过路由 query 同步讨论详情抽屉状态。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  ArrowUpRight,
  BookOpen,
  LoaderCircle,
  MessageCircle,
  Star,
} from "@lucide/vue";
import { useRoute, useRouter } from "vue-router";
import BookCommentCard from "../components/BookCommentCard.vue";
import BookCommentDetail from "../components/BookCommentDetail.vue";
import DiscussionDanmaku from "../components/DiscussionDanmaku.vue";
import DiscussionTabs from "../components/DiscussionTabs.vue";
import BackButton from "../components/ui/BackButton.vue";
import {
  useBookDiscussions,
  type DiscussionTab,
} from "../composables/useBookDiscussions";
import type { BookComment, MediaType } from "../types";

import { useRemote, useWorkspace } from "../desk";

const COMMENTS_PATH = "/remote-book/comments";

const remote = useRemote();
const workspace = useWorkspace();
const route = useRoute();
const router = useRouter();

const novel = computed(() =>
  remote.isSessionActive() ? remote.remoteBook.value : undefined,
);
const initialTab: DiscussionTab =
  route.query.tab === "reviews" ? "reviews" : "comments";
const { activeTab, current, highlights, selectTab, loadMore, reload } =
  useBookDiscussions(novel, 16, initialTab);
const pageElement = ref<HTMLElement>();

const compactViewport = ref(
  typeof window !== "undefined" &&
    window.matchMedia("(max-width: 900px)").matches,
);
let compactViewportQuery: MediaQueryList | undefined;

function syncCompactViewport() {
  compactViewport.value = compactViewportQuery?.matches ?? false;
}

onMounted(() => {
  compactViewportQuery = window.matchMedia("(max-width: 900px)");
  syncCompactViewport();
  compactViewportQuery.addEventListener("change", syncCompactViewport);
});
onBeforeUnmount(() => {
  compactViewportQuery?.removeEventListener("change", syncCompactViewport);
});

/** 讨论详情由 query 驱动，页面内关闭与返回手势共用这一层状态。 */
const selectedComment = computed(() => {
  const commentId = Number(route.query.comment);
  if (!commentId) return undefined;
  return current.value.items.find((item) => item.commentId === commentId);
});

const mediaKind = computed<MediaType>(
  () => novel.value?.bookshelfType || "novel",
);
const mediaLabel = computed(() =>
  mediaKind.value === "audio"
    ? "有声"
    : mediaKind.value === "comic"
      ? "漫画"
      : "小说",
);
const tabLabel = computed(() =>
  activeTab.value === "reviews" ? "书评" : "评论",
);
const coverBackdropStyle = computed(() =>
  novel.value?.novelCover
    ? { backgroundImage: `url(${JSON.stringify(novel.value.novelCover)})` }
    : undefined,
);
const contextTags = computed(() => {
  const work = novel.value;
  if (!work) return [];
  return [
    work.typeName || work.bookshelfName,
    work.categoryName,
    work.isFinish ? "已完结" : "连载中",
    ...(work.tags || []),
  ]
    .filter((tag): tag is string => Boolean(tag))
    .filter((tag, index, tags) => tags.indexOf(tag) === index)
    .slice(0, 5);
});
const latestChapter = computed(
  () =>
    novel.value?.latestChapterTitle ||
    novel.value?.latestChapterTime ||
    novel.value?.lastUpdateTime,
);

/** 替换当前讨论页 query，避免切 tab 或开关评论抽屉时增长浏览器历史。 */
function replaceCommentsQuery(query: { tab: DiscussionTab; comment?: string }) {
  void router.replace({ path: COMMENTS_PATH, query });
}

function formatMetric(value?: number) {
  if (value == null) return "--";
  if (value >= 10000)
    return `${(value / 10000).toFixed(value >= 100000 ? 0 : 1)}万`;
  return value.toLocaleString("zh-CN");
}

function formatDate(value?: string) {
  if (!value) return "";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? value
    : new Intl.DateTimeFormat("zh-CN", {
        year: "numeric",
        month: "numeric",
        day: "numeric",
      }).format(date);
}

/** 切换评论/书评页签并回滚至顶部，遵守 `prefers-reduced-motion`。 */
function switchTab(tab: DiscussionTab) {
  if (tab === activeTab.value) return;
  selectTab(tab);
  replaceCommentsQuery({ tab });
  const reduceMotion = window.matchMedia(
    "(prefers-reduced-motion: reduce)",
  ).matches;
  void nextTick(() => {
    pageElement.value?.scrollTo({
      top: 0,
      behavior: reduceMotion ? "auto" : "smooth",
    });
  });
}

/** 滚至底部阈值时加载下一页；出错或无更多内容时停止自动触发，避免死循环。 */
function handleScroll() {
  const element = pageElement.value;
  if (
    !element ||
    current.value.loading ||
    current.value.loadingMore ||
    Boolean(current.value.error) ||
    !current.value.hasMore
  ) {
    return;
  }
  if (element.scrollHeight - element.scrollTop - element.clientHeight < 240) {
    loadMore();
  }
}

function goBack() {
  workspace.back();
}

function openComment(comment: BookComment) {
  replaceCommentsQuery({
    tab: activeTab.value,
    comment: String(comment.commentId),
  });
}

function closeComment() {
  if (route.query.comment) replaceCommentsQuery({ tab: activeTab.value });
}

watch(
  () => route.query.tab,
  (value) => {
    const tab: DiscussionTab = value === "reviews" ? "reviews" : "comments";
    if (tab !== activeTab.value) selectTab(tab);
  },
);
</script>

<template>
  <main ref="pageElement" class="feedback-page" @scroll.passive="handleScroll">
    <header class="feedback-topbar">
      <div class="topbar-inner">
        <BackButton
          iconOnly
          variant="surface"
          title="返回作品详情"
          @click="goBack"
        />
        <nav class="topbar-path" aria-label="当前位置">
          <span v-if="novel" class="topbar-book">{{ novel.novelName }}</span>
        </nav>
      </div>
    </header>

    <div v-if="novel" class="feedback-layout">
      <aside v-if="!compactViewport" class="book-context">
        <section class="context-card">
          <div class="context-cover-wrap">
            <div class="context-cover-backdrop" :style="coverBackdropStyle" />
            <div class="context-cover" :class="{ empty: !novel.novelCover }">
              <img
                v-if="novel.novelCover"
                :src="novel.novelCover"
                :alt="`${novel.novelName} 封面`"
              />
              <BookOpen v-else :size="34" />
            </div>
            <span class="context-format">{{ mediaLabel }}</span>
            <span v-if="novel.score != null" class="context-score">
              <Star :size="13" fill="currentColor" />{{
                novel.score.toFixed(1)
              }}
            </span>
          </div>

          <div class="context-copy">
            <h1>{{ novel.novelName }}</h1>
            <p class="context-author">{{ novel.authorName || "未知作者" }}</p>
            <div class="context-tags">
              <span v-for="tag in contextTags" :key="tag">{{ tag }}</span>
            </div>
            <div class="context-stats">
              <div>
                <strong>{{ formatMetric(novel.chapterCount) }}</strong>
                <span>章节</span>
              </div>
              <div>
                <strong>{{ formatMetric(novel.characterCount) }}</strong>
                <span>字数</span>
              </div>
              <div>
                <strong>{{
                  formatMetric(novel.favoriteCount ?? novel.markCount)
                }}</strong>
                <span>收藏</span>
              </div>
            </div>
            <button type="button" class="context-detail" @click="goBack">
              <span>查看作品详情</span><ArrowUpRight :size="15" />
            </button>
          </div>
        </section>

        <section v-if="latestChapter" class="context-update">
          <span>最近更新</span>
          <p>{{ latestChapter }}</p>
          <time>{{
            formatDate(novel.latestChapterTime || novel.lastUpdateTime)
          }}</time>
        </section>
      </aside>

      <section class="feedback-main" aria-labelledby="feedback-tabs">
        <DiscussionDanmaku v-if="!compactViewport" :items="highlights" />
        <div class="feedback-toolbar">
          <DiscussionTabs
            id="feedback-tabs"
            :model-value="activeTab"
            @update:model-value="switchTab"
          />
        </div>

        <div
          v-if="current.loading"
          class="feedback-skeletons"
          aria-label="正在读取讨论"
        >
          <div v-for="index in 4" :key="index" class="skeleton-card">
            <span class="skeleton-avatar" />
            <div>
              <span class="skeleton-line short" />
              <span class="skeleton-line" />
              <span class="skeleton-line medium" />
            </div>
          </div>
        </div>
        <div
          v-else-if="current.error && !current.items.length"
          class="feedback-state error"
        >
          <div class="state-icon"><MessageCircle :size="25" /></div>
          <strong>{{ tabLabel }}加载失败</strong>
          <span>{{ current.error }}</span>
          <button type="button" @click="reload">重试</button>
        </div>
        <div v-else-if="!current.items.length" class="feedback-state">
          <div class="state-icon"><MessageCircle :size="26" /></div>
          <strong>暂无{{ tabLabel }}</strong>
        </div>
        <template v-else>
          <div
            class="feedback-list"
            :class="{ reviews: activeTab === 'reviews' }"
          >
            <BookCommentCard
              v-for="comment in current.items"
              :key="comment.commentId"
              :comment="comment"
              interactive
              :selected="selectedComment?.commentId === comment.commentId"
              @select="openComment"
            />
          </div>
          <footer class="feedback-footer">
            <div v-if="current.loadingMore" class="feedback-loading">
              <LoaderCircle class="spin" :size="17" />加载中
            </div>
            <button
              v-else-if="current.error"
              type="button"
              class="footer-action"
              @click="loadMore"
            >
              加载失败，点击重试
            </button>
            <button
              v-else-if="current.hasMore"
              type="button"
              class="footer-action"
              @click="loadMore"
            >
              加载更多
            </button>
            <span v-else>没有更多了</span>
          </footer>
        </template>
      </section>
    </div>

    <div v-else class="feedback-state missing">
      <div class="state-icon"><MessageCircle :size="26" /></div>
      <strong>未找到作品</strong>
    </div>

    <BookCommentDetail
      :open="Boolean(selectedComment)"
      :comment="selectedComment"
      :kind="mediaKind"
      :reviews="activeTab === 'reviews'"
      @close="closeComment"
    />
  </main>
</template>

<style scoped>
.feedback-page {
  --surface: #fffdfa;
  --surface-soft: rgba(255, 250, 246, 0.72);
  --line: #eadfd5;
  --text: #4d3f37;
  --muted: #958075;
  position: relative;
  height: 100dvh;
  overflow-y: auto;
  color: var(--text);
  background:
    radial-gradient(
      circle at 91% 2%,
      rgba(226, 148, 100, 0.16),
      transparent 31%
    ),
    radial-gradient(
      circle at 18% 88%,
      rgba(238, 184, 151, 0.12),
      transparent 28%
    ),
    linear-gradient(150deg, #fdf3ed 0%, #faece4 55%, #f9eee8 100%);
}
.feedback-topbar {
  position: sticky;
  top: 0;
  z-index: 5;
  min-height: 66px;
  border-bottom: 1px solid rgba(230, 216, 205, 0.78);
  background: rgba(253, 246, 241, 0.88);
  backdrop-filter: blur(18px);
}
.topbar-inner {
  display: flex;
  width: min(1180px, calc(100% - 56px));
  min-height: 66px;
  align-items: center;
  gap: 16px;
  margin: 0 auto;
}
.topbar-path {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 7px;
  color: #a28e82;
  font-size: 16px;
}
.topbar-path svg {
  flex: none;
  color: #c5b3a7;
}
.topbar-path span,
.topbar-path strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.topbar-book {
  max-width: 260px;
  color: #7d675b;
}
.topbar-path strong {
  color: #5c493f;
  font-weight: 600;
}
.feedback-layout {
  display: grid;
  width: min(1180px, calc(100% - 56px));
  grid-template-columns: 270px minmax(0, 1fr);
  gap: 28px;
  align-items: start;
  margin: 0 auto;
  padding: 30px 0 70px;
}
.book-context {
  position: sticky;
  top: 96px;
  display: grid;
  gap: 12px;
}
.context-card {
  overflow: hidden;
  border: 1px solid rgba(255, 255, 255, 0.84);
  border-radius: 22px;
  background: rgba(255, 252, 248, 0.68);
  box-shadow: 0 14px 38px rgba(94, 62, 44, 0.1);
  backdrop-filter: blur(18px);
}
.context-cover-wrap {
  position: relative;
  margin: 14px 14px 0;
  overflow: hidden;
  border-radius: 16px;
  background: #f1dfd3;
}
.context-cover-backdrop {
  position: absolute;
  inset: -18px;
  background-position: center;
  background-size: cover;
  filter: blur(20px) saturate(0.85);
  opacity: 0.55;
  transform: scale(1.12);
}
.context-cover-wrap::after {
  position: absolute;
  inset: 0;
  background: linear-gradient(180deg, transparent 56%, rgba(52, 33, 24, 0.28));
  content: "";
  pointer-events: none;
}
.context-cover {
  position: relative;
  display: grid;
  width: 100%;
  aspect-ratio: 3 / 4;
  overflow: hidden;
  color: #a46a54;
  place-items: center;
}
.context-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.context-format,
.context-score {
  position: absolute;
  z-index: 1;
  bottom: 10px;
  display: inline-flex;
  min-height: 27px;
  align-items: center;
  gap: 4px;
  padding: 0 9px;
  border: 1px solid rgba(255, 255, 255, 0.26);
  border-radius: 8px;
  color: #fff;
  background: rgba(50, 34, 26, 0.46);
  backdrop-filter: blur(8px);
  font-size: 12px;
}
.context-format {
  left: 10px;
}
.context-score {
  right: 10px;
  color: #fff5eb;
}
.context-copy {
  padding: 18px 16px 16px;
}
.context-copy h1 {
  display: -webkit-box;
  overflow: hidden;
  margin: 0;
  color: #493a32;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 22px;
  line-height: 1.35;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.context-author {
  margin: 7px 0 0;
  color: #8d776b;
  font-size: 13px;
}
.context-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 14px;
}
.context-tags span {
  padding: 4px 8px;
  border: 1px solid rgba(230, 212, 199, 0.72);
  border-radius: 7px;
  color: #8a7164;
  background: rgba(250, 243, 237, 0.76);
  font-size: 12px;
  line-height: 1.2;
}
.context-stats {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 4px;
  margin-top: 18px;
  padding: 14px 0;
  border-top: 1px solid rgba(234, 222, 212, 0.78);
  border-bottom: 1px solid rgba(234, 222, 212, 0.78);
}
.context-stats div {
  display: flex;
  min-width: 0;
  flex-direction: column;
  align-items: center;
  gap: 3px;
}
.context-stats strong {
  color: #5a463c;
  font-size: 15px;
  font-weight: 600;
}
.context-stats span {
  color: #a18e83;
  font-size: 12px;
}
.context-detail {
  display: flex;
  width: 100%;
  min-height: 40px;
  align-items: center;
  justify-content: space-between;
  margin-top: 14px;
  padding: 0 13px;
  border: 1px solid #e8d5c8;
  border-radius: 11px;
  color: #8c5845;
  background: rgba(255, 249, 244, 0.8);
  font: inherit;
  font-size: 12px;
  transition:
    border-color 160ms ease,
    background-color 160ms ease;
}
.context-detail:hover {
  border-color: #dfb49d;
  background: #fff6ef;
}
.context-detail:focus-visible,
.feedback-state button:focus-visible,
.footer-action:focus-visible {
  outline: 2px solid var(--theme-color);
  outline-offset: 2px;
}
.context-update {
  padding: 15px 17px;
  border: 1px solid rgba(255, 255, 255, 0.78);
  border-radius: 16px;
  background: rgba(255, 252, 248, 0.52);
}
.context-update > span {
  color: #a38d80;
  font-size: 12px;
}
.context-update p {
  display: -webkit-box;
  overflow: hidden;
  margin: 6px 0 0;
  color: #65534a;
  font-size: 13px;
  line-height: 1.55;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.context-update time {
  display: block;
  margin-top: 6px;
  color: #ac998d;
  font-size: 12px;
}
.feedback-main {
  min-width: 0;
  overflow: hidden;
  border: 1px solid rgba(255, 255, 255, 0.84);
  border-radius: 24px;
  background: var(--surface-soft);
  box-shadow: 0 16px 44px rgba(94, 62, 44, 0.1);
  backdrop-filter: blur(18px);
}
.feedback-main :deep(.discussion-danmaku) {
  margin: 16px 26px 0;
}
.feedback-toolbar {
  position: sticky;
  top: 66px;
  z-index: 3;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 16px 26px;
  background: rgba(255, 250, 246, 0.9);
  backdrop-filter: blur(16px);
}
.feedback-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  align-items: start;
  padding: 0 20px;
  margin-top: 10px;
}
.feedback-list.reviews {
  grid-template-columns: minmax(0, 1fr);
}
.feedback-skeletons {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  padding: 0 20px;
}
.skeleton-card {
  display: grid;
  min-height: 158px;
  grid-template-columns: 40px minmax(0, 1fr);
  gap: 13px;
  padding: 18px;
  border: 1px solid #efe5dc;
  border-radius: 16px;
  background: rgba(255, 254, 251, 0.66);
}
.skeleton-card > div {
  display: grid;
  align-content: start;
  gap: 11px;
}
.skeleton-avatar,
.skeleton-line {
  display: block;
  background: linear-gradient(90deg, #f1e7df, #f8f1eb, #f1e7df);
  background-size: 220% 100%;
  animation: skeleton-wave 1.6s ease-in-out infinite;
}
.skeleton-avatar {
  width: 40px;
  height: 40px;
  border-radius: 13px;
}
.skeleton-line {
  height: 10px;
  border-radius: 5px;
}
.skeleton-line.short {
  width: 36%;
}
.skeleton-line.medium {
  width: 72%;
}
.feedback-state {
  display: flex;
  min-height: 330px;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 9px;
  margin: 0 20px 16px;
  border: 1px dashed #eadbd0;
  border-radius: 18px;
  color: #9d877a;
  font-size: 13px;
  text-align: center;
}
.feedback-state strong {
  color: #705b50;
  font-size: 14px;
  font-weight: 600;
}
.state-icon {
  display: grid;
  width: 54px;
  height: 54px;
  margin-bottom: 3px;
  border: 1px solid rgba(231, 207, 192, 0.88);
  border-radius: 18px;
  color: #b17a63;
  background: rgba(255, 249, 244, 0.82);
  box-shadow: 0 8px 20px rgba(124, 81, 59, 0.08);
  place-items: center;
}
.feedback-state.error {
  color: #ad6654;
}
.feedback-state.missing {
  min-height: 60dvh;
  margin: 34px;
}
.feedback-state button,
.footer-action {
  min-height: 32px;
  margin-top: 2px;
  padding: 0 13px;
  border: 1px solid #e7c6b5;
  border-radius: 9px;
  color: #a75b40;
  background: #fffaf6;
  font: inherit;
  font-size: 12px;
  transition:
    border-color 150ms ease,
    background-color 150ms ease;
}
.feedback-state button:hover,
.footer-action:hover {
  border-color: #dfb49d;
  background: #fff6ef;
}
.feedback-footer {
  display: flex;
  min-height: 58px;
  align-items: center;
  justify-content: center;
  color: #aa978b;
  font-size: 12px;
}
.feedback-loading {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}
@keyframes skeleton-wave {
  to {
    background-position: -220% 0;
  }
}
@media (max-width: 1080px) {
  .feedback-layout {
    grid-template-columns: 240px minmax(0, 1fr);
    gap: 20px;
  }
  .feedback-list,
  .feedback-skeletons {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 900px) {
  .feedback-page {
    background: #fff;
  }
  .feedback-topbar {
    min-height: 59px;
    background: #fff;
    backdrop-filter: none;
  }
  .topbar-inner {
    width: 100%;
    min-height: 59px;
    gap: 10px;
    padding: calc(5px + env(safe-area-inset-top)) 14px 9px;
  }
  .topbar-path span:not(.topbar-book),
  .topbar-path svg {
    display: none;
  }
  .topbar-book {
    max-width: 52vw;
    color: #6b5d54;
    font-size: 14px;
    font-weight: 600;
  }
  .topbar-path strong {
    display: none;
  }
  .feedback-layout {
    display: block;
    width: 100%;
    padding: 0 16px calc(34px + env(safe-area-inset-bottom));
  }
  .book-context {
    display: none;
  }
  .feedback-main {
    overflow: visible;
    border: 0;
    border-radius: 0;
    background: #fff;
    box-shadow: none;
    backdrop-filter: none;
  }
  .feedback-main :deep(.discussion-danmaku) {
    display: none;
  }
  .feedback-toolbar {
    top: 59px;
    padding: 13px 0 11px;
    background: #fff;
    backdrop-filter: none;
  }
  .feedback-list,
  .feedback-skeletons {
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    padding: 0;
  }
  .feedback-list {
    gap: 0;
    border-top: 1px solid #eee5db;
  }
  .feedback-list :deep(.book-comment + .book-comment) {
    border-top: 1px solid #f0e8df;
  }
  .feedback-list :deep(.book-comment),
  .skeleton-card {
    min-height: 0;
  }
  .skeleton-card {
    padding: 15px;
  }
  .feedback-state {
    min-height: 260px;
    margin: 12px 0 0;
  }
  .feedback-footer {
    min-height: 52px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .context-detail,
  .feedback-state button,
  .footer-action,
  .skeleton-avatar,
  .skeleton-line {
    transition: none;
    animation: none;
  }
}
</style>
