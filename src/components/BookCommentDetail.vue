<script setup lang="ts">
/**
 * 讨论详情抽屉：展示单条评论正文与分页回复列表。
 *
 * 由外层常驻挂载并通过 `open` 控制开关，保留最近一次非空评论快照以确保
 * `DrawerShell` 完整播放退场动画。
 */
import { computed, reactive, ref, useId, watch } from "vue";
import { Heart, LoaderCircle, MessageCircle } from "@lucide/vue";
import type { BookComment, BookCommentReply, MediaType } from "../types";
import { useRemote } from "../desk";
import { nativeErrorMessage } from "../utils/native";
import { cleanCommentText, formatCommentDate } from "./commentHelpers";
import DrawerShell from "./DrawerShell.vue";

const props = defineProps<{
  /** 抽屉打开状态。 */
  open: boolean;
  /** 当前展示的评论；关闭退场期间允许为空。 */
  comment?: BookComment;
  kind: MediaType;
  reviews: boolean;
}>();
const emit = defineEmits<{ close: [] }>();

const remote = useRemote();
const repliesTitleId = useId();

const cachedComment = ref<BookComment | undefined>(props.comment);
const replies = ref<BookCommentReply[]>([]);
const loading = ref(false);
const loadingMore = ref(false);
const error = ref("");
const page = ref(-1);
const hasMore = ref(false);
const avatarFailed = ref(false);
const failedReplies = reactive(new Set<number>());
let request = 0;

const activeComment = computed(() => props.comment ?? cachedComment.value);
const initial = computed(
  () => activeComment.value?.userName.trim().slice(0, 1) || "读",
);
const content = computed(() =>
  activeComment.value ? cleanCommentText(activeComment.value.content) : "",
);
const createdAt = computed(() =>
  activeComment.value
    ? formatCommentDate(activeComment.value.createdAt, true)
    : "",
);
const displayReplyCount = computed(() =>
  Math.max(activeComment.value?.replyCount ?? 0, replies.value.length),
);

/**
 * 加载评论回复分页。
 *
 * @param reset 为 `true` 时重置并读取首页；为 `false` 时加载下一页并防止并发重复触发。
 */
async function load(reset = true) {
  const target = props.comment;
  if (!props.open || !target) return;
  if (!reset && (loading.value || loadingMore.value || !hasMore.value)) return;
  const currentRequest = ++request;
  const currentPage = reset ? 0 : page.value + 1;
  error.value = "";
  if (reset) {
    loading.value = true;
    loadingMore.value = false;
  } else {
    loadingMore.value = true;
  }
  try {
    const result = await remote.fetchReplies({
      kind: props.kind,
      commentId: target.commentId,
      reviews: props.reviews,
      page: currentPage,
      size: 20,
    });
    if (currentRequest !== request) return;
    const known = new Set(replies.value.map((reply) => reply.replyId));
    replies.value = reset
      ? result.replies
      : [
          ...replies.value,
          ...result.replies.filter((reply) => !known.has(reply.replyId)),
        ];
    page.value = result.page;
    hasMore.value = result.hasMore;
  } catch (cause) {
    if (currentRequest === request) {
      error.value = nativeErrorMessage(cause, "回复加载失败");
    }
  } finally {
    if (currentRequest === request) {
      loading.value = false;
      loadingMore.value = false;
    }
  }
}

function close() {
  emit("close");
}

watch(
  () =>
    [props.open, props.comment?.commentId, props.kind, props.reviews] as const,
  ([open, commentId]) => {
    if (props.comment) cachedComment.value = props.comment;
    if (!open || commentId == null) {
      request += 1;
      loading.value = false;
      loadingMore.value = false;
      return;
    }
    replies.value = [];
    error.value = "";
    page.value = -1;
    hasMore.value = false;
    avatarFailed.value = false;
    failedReplies.clear();
    void load(true);
  },
  { immediate: true },
);
</script>

<template>
  <DrawerShell
    :open="open && Boolean(activeComment)"
    align="end"
    size="detail"
    title="讨论详情"
    @close="close"
  >
    <div v-if="activeComment" class="detail-body">
      <section class="detail-comment">
        <div class="detail-avatar">
          <span>{{ initial }}</span>
          <img
            v-if="activeComment.avatar && !avatarFailed"
            :src="activeComment.avatar"
            :alt="`${activeComment.userName} 的头像`"
            @error="avatarFailed = true"
          />
        </div>
        <div class="detail-author">
          <div>
            <strong>{{ activeComment.userName }}</strong>
            <span v-if="activeComment.roleName" class="detail-role">{{
              activeComment.roleName
            }}</span>
            <span v-if="activeComment.isStick" class="detail-role stick"
              >置顶</span
            >
          </div>
          <time v-if="createdAt">{{ createdAt }}</time>
        </div>
        <h2 v-if="activeComment.title">{{ activeComment.title }}</h2>
        <p class="detail-content">{{ content }}</p>
        <footer class="detail-stats">
          <span
            ><MessageCircle :size="15" />{{ displayReplyCount }} 条回复</span
          >
          <span><Heart :size="15" />{{ activeComment.likeCount }} 人喜欢</span>
        </footer>
      </section>

      <section class="replies-section" :aria-labelledby="repliesTitleId">
        <header class="replies-heading">
          <h3 :id="repliesTitleId">回复</h3>
          <span>{{ displayReplyCount }}</span>
        </header>

        <div v-if="loading" class="replies-state">
          <LoaderCircle class="spin" :size="20" />正在读取回复
        </div>
        <div v-else-if="error && !replies.length" class="replies-state error">
          <span>{{ error }}</span>
          <button type="button" @click="load(true)">重试</button>
        </div>
        <div v-else-if="!replies.length" class="replies-state">
          <MessageCircle :size="20" />暂无回复
        </div>
        <template v-else>
          <div class="reply-list">
            <article
              v-for="reply in replies"
              :key="reply.replyId"
              class="reply-item"
            >
              <div class="reply-avatar">
                <span>{{ reply.userName.trim().slice(0, 1) || "读" }}</span>
                <img
                  v-if="reply.avatar && !failedReplies.has(reply.replyId)"
                  :src="reply.avatar"
                  :alt="`${reply.userName} 的头像`"
                  @error="failedReplies.add(reply.replyId)"
                />
              </div>
              <div class="reply-copy">
                <header>
                  <strong>{{ reply.userName }}</strong>
                  <span v-if="reply.repliedUserName"
                    >回复 {{ reply.repliedUserName }}</span
                  >
                  <time>{{ formatCommentDate(reply.createdAt) }}</time>
                </header>
                <p>{{ cleanCommentText(reply.content) }}</p>
                <span v-if="reply.likeCount" class="reply-like">
                  <Heart :size="13" />{{ reply.likeCount }}
                </span>
              </div>
            </article>
          </div>
          <div v-if="error" class="replies-more-error" role="alert">
            <span>{{ error }}</span>
            <button type="button" :disabled="loadingMore" @click="load(false)">
              重试
            </button>
          </div>
          <button
            v-else-if="hasMore"
            type="button"
            class="load-more-replies"
            :disabled="loadingMore"
            @click="load(false)"
          >
            <LoaderCircle v-if="loadingMore" class="spin" :size="16" />
            {{ loadingMore ? "正在加载" : "加载更多回复" }}
          </button>
        </template>
      </section>
    </div>
  </DrawerShell>
</template>

<style scoped>
.detail-body {
  padding: 28px 28px 34px;
}
.detail-comment {
  display: grid;
  grid-template-columns: 48px minmax(0, 1fr);
  gap: 14px;
}
.detail-avatar {
  position: relative;
  display: grid;
  width: 48px;
  height: 48px;
  grid-row: span 2;
  overflow: hidden;
  border-radius: 15px;
  color: #96563f;
  background:
    linear-gradient(145deg, rgba(255, 255, 255, 0.55), transparent 60%),
    #f2dfd3;
  font-size: 16px;
  font-weight: 600;
  place-items: center;
}
.detail-avatar span,
.detail-avatar img {
  grid-area: 1 / 1;
  width: 100%;
  height: 100%;
}
.detail-avatar img {
  object-fit: cover;
}
.detail-author {
  display: flex;
  min-width: 0;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.detail-author > div {
  display: flex;
  min-width: 0;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.detail-author strong {
  overflow: hidden;
  color: #514239;
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.detail-author time {
  flex: none;
  color: #aa998f;
  font-size: 12px;
}
.detail-role {
  padding: 2px 6px;
  border-radius: 5px;
  color: #8e786b;
  background: #f1eae4;
  font-size: 12px;
}
.detail-role.stick {
  color: #a55a3e;
  background: #f9e7dc;
}
.detail-comment h2 {
  grid-column: 2;
  margin: 18px 0 0;
  color: #4c3e35;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 22px;
  line-height: 1.45;
}
.detail-content {
  grid-column: 2;
  margin: 12px 0 0;
  color: #6f6259;
  font-size: 14px;
  line-height: 1.95;
  overflow-wrap: anywhere;
  white-space: pre-line;
}
.detail-stats {
  display: flex;
  grid-column: 2;
  flex-wrap: wrap;
  gap: 16px;
  margin-top: 18px;
  color: #a38b7e;
}
.detail-stats span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
}
.replies-section {
  margin-top: 28px;
  padding-top: 22px;
  border-top: 1px solid #eee2d8;
}
.replies-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
}
.replies-heading h3 {
  margin: 0;
  color: #514239;
  font-size: 15px;
  font-weight: 600;
}
.replies-heading span {
  display: grid;
  min-width: 21px;
  height: 21px;
  padding: 0 6px;
  border-radius: 7px;
  color: #a5684e;
  background: #f7e7dd;
  font-size: 11px;
  place-items: center;
}
.replies-state {
  display: flex;
  min-height: 132px;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: #a38f83;
  font-size: 13px;
}
.replies-state.error {
  flex-direction: column;
  color: #ad6654;
  text-align: center;
}
.replies-more-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 10px;
  padding: 10px 12px;
  border: 1px solid #e9cbbb;
  border-radius: 10px;
  color: #ad6654;
  background: #fff8f5;
  font-size: 12px;
}
.replies-state button,
.replies-more-error button,
.load-more-replies {
  min-height: 32px;
  padding: 0 12px;
  border: 1px solid #e9cbbb;
  border-radius: 9px;
  color: #a75b40;
  background: #fffdfa;
  font: inherit;
  font-size: 12px;
}
.reply-list {
  display: grid;
  gap: 2px;
}
.reply-item {
  display: grid;
  grid-template-columns: 34px minmax(0, 1fr);
  gap: 11px;
  padding: 14px 0;
}
.reply-item + .reply-item {
  border-top: 1px solid #f1e8e1;
}
.reply-avatar {
  position: relative;
  display: grid;
  width: 34px;
  height: 34px;
  overflow: hidden;
  border-radius: 11px;
  color: #9c5b42;
  background: #f3e2d7;
  font-size: 12px;
  font-weight: 600;
  place-items: center;
}
.reply-avatar span,
.reply-avatar img {
  grid-area: 1 / 1;
  width: 100%;
  height: 100%;
}
.reply-avatar img {
  object-fit: cover;
}
.reply-copy {
  min-width: 0;
}
.reply-copy header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.reply-copy header strong {
  color: #57483f;
  font-size: 13px;
  font-weight: 600;
}
.reply-copy header span {
  color: #a48b7d;
  font-size: 12px;
}
.reply-copy header time {
  margin-left: auto;
  color: #b3a39a;
  font-size: 12px;
}
.reply-copy p {
  margin: 6px 0 0;
  color: #74665d;
  font-size: 13px;
  line-height: 1.75;
  overflow-wrap: anywhere;
  white-space: pre-line;
}
.reply-like {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-top: 7px;
  color: #ab8f80;
  font-size: 12px;
}
.load-more-replies {
  display: inline-flex;
  width: 100%;
  min-height: 38px;
  align-items: center;
  justify-content: center;
  gap: 7px;
  margin-top: 10px;
  border-radius: 11px;
}
.load-more-replies:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
@media (max-width: 900px) {
  .detail-body {
    padding: 22px 20px 26px;
  }
  .detail-comment {
    grid-template-columns: 42px minmax(0, 1fr);
    gap: 12px;
  }
  .detail-avatar {
    width: 42px;
    height: 42px;
    border-radius: 13px;
  }
}
</style>
