<script setup lang="ts">
/**
 * 章节购买卡片：展示单章与全部未购章节的价格、账号余额及购买入口。
 */
import { computed, ref, watch, type ComponentPublicInstance } from "vue";
import { LoaderCircle, LockKeyhole } from "@lucide/vue";
import type { UserProfile } from "../types";
import UiButton from "./ui/UiButton.vue";

export type PurchaseScope = "single" | "all";
const SCOPE_ORDER: PurchaseScope[] = ["single", "all"];

const props = withDefaults(
  defineProps<{
    chapterTitle: string;
    cover?: string;
    price: number;
    allLockedCount?: number;
    allLockedPrice?: number;
    appAuthenticated: boolean;
    profile?: UserProfile;
    profileLoading?: boolean;
    purchasing?: boolean;
    compact?: boolean;
    /** 嵌入抽屉或弹窗容器时去除外层卡片边框与阴影，避免双层嵌套。 */
    frameless?: boolean;
  }>(),
  {
    cover: "",
    allLockedCount: 0,
    allLockedPrice: 0,
    profileLoading: false,
    purchasing: false,
    compact: false,
    frameless: false,
  },
);

const emit = defineEmits<{
  purchase: [scope: PurchaseScope];
  login: [];
  "refresh-balance": [];
}>();

const formatter = new Intl.NumberFormat("zh-CN");
const selectedScope = ref<PurchaseScope>("single");
const coverFailed = ref(false);
const optionButtons = ref<HTMLButtonElement[]>([]);

/** 记录购买范围单选按钮节点，供方向键切换时移动焦点。 */
function setOptionButton(index: number, el: Element | ComponentPublicInstance | null) {
  if (el instanceof HTMLButtonElement) optionButtons.value[index] = el;
}

/** 支持 radiogroup 方向键切换购买范围，购买进行中时忽略。 */
function handleScopeKeydown(event: KeyboardEvent) {
  if (props.purchasing) return;
  if (
    event.key !== "ArrowLeft" &&
    event.key !== "ArrowRight" &&
    event.key !== "ArrowUp" &&
    event.key !== "ArrowDown"
  ) {
    return;
  }
  event.preventDefault();
  const currentIndex = SCOPE_ORDER.indexOf(effectiveScope.value);
  const offset =
    event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : -1;
  const nextIndex = (currentIndex + offset + SCOPE_ORDER.length) % SCOPE_ORDER.length;
  selectedScope.value = SCOPE_ORDER[nextIndex];
  optionButtons.value[nextIndex]?.focus();
}

const singlePrice = computed(() => Math.max(0, props.price || 0));
const allCount = computed(() =>
  Math.max(0, Math.floor(props.allLockedCount || 0)),
);
const allPrice = computed(() => Math.max(0, props.allLockedPrice || 0));

const canBuyAll = computed(() => allCount.value > 1 && allPrice.value > 0);
const effectiveScope = computed<PurchaseScope>(() =>
  canBuyAll.value ? selectedScope.value : "single",
);
const activePrice = computed(() =>
  effectiveScope.value === "all" ? allPrice.value : singlePrice.value,
);
const showCover = computed(() => Boolean(props.cover) && !coverFailed.value);

watch(
  () => props.cover,
  () => {
    coverFailed.value = false;
  },
);

watch(
  () => [props.chapterTitle, allCount.value],
  () => {
    selectedScope.value = "single";
  },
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
    totalBalance.value !== null &&
    activePrice.value > 0 &&
    totalBalance.value < activePrice.value,
);

const shortfall = computed(() =>
  totalBalance.value === null
    ? 0
    : Math.max(0, activePrice.value - totalBalance.value),
);

function formatValue(value: number | null | undefined) {
  return value == null ? "--" : formatter.format(value);
}

const ctaLabel = computed(() => {
  if (props.purchasing) return "正在购买";
  if (insufficientBalance.value) return "余额不足";
  return effectiveScope.value === "all" ? "购买全部" : "购买本章";
});
</script>

<template>
  <section
    class="purchase-card"
    :class="{
      'purchase-card--compact': compact,
      'purchase-card--frameless': frameless,
    }"
    :aria-label="`购买 ${chapterTitle}`"
    @click.stop
  >
    <div class="purchase-overview">
      <div v-if="showCover" class="purchase-cover">
        <img
          :src="cover"
          :alt="`${chapterTitle} 封面`"
          @error="coverFailed = true"
        />
      </div>
      <span v-else class="purchase-badge" aria-hidden="true">
        <LockKeyhole :size="20" />
      </span>

      <div class="overview-details">
        <div class="overview-prices">
          <div v-if="canBuyAll" class="overview-line">
            <span class="overview-tag">购买全部</span>
            <span class="overview-metric">
              <span class="metric-unit"
                ><strong>{{ formatValue(allPrice) }}</strong
                >火券</span
              >
              <span class="metric-sep">/</span>
              <span class="metric-unit"
                ><strong>{{ formatValue(allCount) }}</strong
                >章</span
              >
            </span>
          </div>

          <div class="overview-line">
            <span class="overview-tag">购买本章</span>
            <span class="overview-metric">
              <span class="metric-unit"
                ><strong>{{ formatValue(singlePrice) }}</strong
                >火券</span
              >
            </span>
          </div>
        </div>

        <div class="overview-balance">
          <span v-if="!appAuthenticated">未连接 App 登录</span>
          <span v-else-if="profileLoading && !profile" class="balance-loading">
            <LoaderCircle class="spin" :size="12" />读取余额中
          </span>
          <span v-else-if="profile">
            余额 {{ formatValue(profile.fireMoneyRemain) }} 火券 /
            {{ formatValue(profile.couponsRemain) }} 代券
          </span>
          <button
            v-else
            type="button"
            class="purchase-refresh"
            @click="emit('refresh-balance')"
          >
            刷新余额
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="canBuyAll"
      class="purchase-options"
      role="radiogroup"
      aria-label="选择购买范围"
      @keydown="handleScopeKeydown"
    >
      <button
        :ref="(el) => setOptionButton(0, el)"
        type="button"
        class="purchase-option"
        :class="{ active: effectiveScope === 'single' }"
        role="radio"
        :aria-checked="effectiveScope === 'single'"
        :tabindex="effectiveScope === 'single' ? 0 : -1"
        :disabled="purchasing"
        @click="selectedScope = 'single'"
      >
        <span class="option-label">购买本章</span>
        <span class="option-price">{{ formatValue(singlePrice) }} 火券</span>
      </button>

      <button
        :ref="(el) => setOptionButton(1, el)"
        type="button"
        class="purchase-option"
        :class="{ active: effectiveScope === 'all' }"
        role="radio"
        :aria-checked="effectiveScope === 'all'"
        :tabindex="effectiveScope === 'all' ? 0 : -1"
        :disabled="purchasing"
        @click="selectedScope = 'all'"
      >
        <span class="option-label">购买全部</span>
        <span class="option-price">{{ formatValue(allPrice) }} 火券</span>
      </button>
    </div>

    <p v-if="insufficientBalance" class="purchase-shortfall" role="status">
      余额不足，还差 {{ formatValue(shortfall) }} 火券
    </p>

    <div class="purchase-actions">
      <UiButton
        v-if="!appAuthenticated"
        variant="primary"
        block
        @click="emit('login')"
      >
        连接 App 登录
      </UiButton>
      <UiButton
        v-else
        variant="primary"
        block
        :disabled="purchasing || insufficientBalance"
        @click="emit('purchase', effectiveScope)"
      >
        <LoaderCircle v-if="purchasing" class="spin" :size="15" />
        {{ ctaLabel }}
      </UiButton>
    </div>
  </section>
</template>

<style scoped>
.purchase-card {
  width: min(420px, 100%);
  padding: 18px;
  border: 1px solid var(--reader-border, var(--glass-border));
  border-radius: 20px;
  color: var(--reader-ink, var(--gray-12));
  background: var(--reader-surface, rgba(var(--glass-tint), 0.94));
  box-shadow:
    inset 0 1px 0 var(--glass-border),
    0 14px 32px -14px rgba(var(--glass-ink), 0.22);
  text-align: left;
}
.purchase-card--compact {
  width: 100%;
  max-width: 440px;
  margin: 0 auto;
  padding: 16px;
}
.purchase-card--frameless {
  width: 100%;
  max-width: none;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}

/* 仿照参考图：左侧封面，右侧价格、章节数与账号余额 */
.purchase-overview {
  display: flex;
  align-items: stretch;
  gap: 12px;
  padding: 12px;
  border: 1px solid var(--gray-5);
  border-radius: 14px;
  background: var(--gray-2);
}
.purchase-cover {
  width: 60px;
  height: 80px;
  flex: none;
  overflow: hidden;
  border: 1px solid var(--gray-4);
  border-radius: 9px;
  background: var(--gray-3);
}
.purchase-cover img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.purchase-badge {
  display: grid;
  width: 60px;
  height: 80px;
  flex: none;
  border-radius: 9px;
  color: var(--brand-10);
  background: var(--brand-3);
  place-items: center;
}

.overview-details {
  display: flex;
  min-width: 0;
  flex: 1 1 auto;
  flex-direction: column;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 0;
}
.overview-prices {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.overview-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 6px;
  font-size: 12px;
  line-height: 1.4;
}
.overview-tag {
  flex: none;
  padding: 2px 7px;
  border-radius: 999px;
  color: var(--gray-12);
  background: var(--gray-4);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
}
.overview-metric {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px 3px;
  color: var(--gray-12);
  font-variant-numeric: tabular-nums;
}
.metric-unit {
  white-space: nowrap;
}
.metric-unit strong {
  margin-right: 1px;
  color: var(--brand-11);
  font-size: 13px;
  font-weight: 700;
}
.metric-sep {
  color: var(--gray-11);
  opacity: 0.7;
}

.overview-balance {
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
}
.balance-loading {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.purchase-refresh {
  padding: 0;
  border: 0;
  color: var(--brand-11);
  background: transparent;
  font-size: 12px;
  font-weight: 600;
}
.purchase-refresh:hover {
  text-decoration: underline;
}

/* 等高对称双选按钮：仅展示选项名与价格 */
.purchase-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-top: 12px;
}
.purchase-option {
  display: flex;
  min-width: 0;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  padding: 10px 12px;
  border: 1.5px solid transparent;
  border-radius: 12px;
  color: var(--gray-12);
  background: var(--gray-3);
  text-align: center;
  transition:
    border-color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    transform var(--duration-fast) var(--ease-out);
}
.purchase-option:hover:not(.active):not(:disabled) {
  background: var(--gray-4);
}
.purchase-option:active:not(:disabled) {
  transform: scale(0.98);
}
.purchase-option:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
.purchase-option.active {
  border-color: var(--brand-9);
  background: var(--brand-2);
}
.purchase-option:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}

.option-label {
  color: var(--gray-12);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
}
.purchase-option.active .option-label {
  color: var(--brand-11);
}
.option-price {
  color: var(--gray-11);
  font-size: 12px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  line-height: 1.35;
  white-space: nowrap;
}
.purchase-option.active .option-price {
  color: var(--brand-11);
  font-weight: 600;
}

.purchase-shortfall {
  margin: 10px 2px 0;
  color: var(--danger-11);
  font-size: 12px;
  line-height: 1.4;
}
.purchase-actions {
  margin-top: 14px;
}

@media (max-width: 520px) {
  .purchase-card:not(.purchase-card--frameless) {
    padding: 14px;
  }
  .purchase-overview {
    gap: 10px;
    padding: 10px;
  }
  .purchase-cover,
  .purchase-badge {
    width: 56px;
    height: 74px;
  }
  .overview-tag {
    padding: 2px 6px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .purchase-option {
    transition: none;
  }
  .purchase-option:active {
    transform: none;
  }
}
</style>
