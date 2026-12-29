<script setup lang="ts">
import { computed } from "vue";
import { Flame, LoaderCircle, LockKeyhole } from "@lucide/vue";
import type { UserProfile } from "../types";
import UiButton from "./ui/UiButton.vue";

const props = withDefaults(
  defineProps<{
    chapterTitle: string;
    volumeTitle?: string;
    price: number;
    appAuthenticated: boolean;
    profile?: UserProfile;
    profileLoading?: boolean;
    purchasing?: boolean;
    compact?: boolean;
  }>(),
  {
    volumeTitle: "",
    profileLoading: false,
    purchasing: false,
    compact: false,
  },
);

const emit = defineEmits<{
  purchase: [];
  login: [];
  "refresh-balance": [];
}>();

const formatter = new Intl.NumberFormat("zh-CN");
const normalizedPrice = computed(() => Math.max(0, props.price || 0));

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
    normalizedPrice.value > 0 &&
    totalBalance.value < normalizedPrice.value,
);

const shortfall = computed(() =>
  totalBalance.value === null
    ? 0
    : Math.max(0, normalizedPrice.value - totalBalance.value),
);

function formatValue(value: number | null | undefined) {
  return value == null ? "--" : formatter.format(value);
}
</script>

<template>
  <section
    class="purchase-card"
    :class="{ 'purchase-card--compact': compact }"
    aria-label="购买章节"
    @click.stop
  >
    <header class="purchase-header">
      <span class="purchase-badge" aria-hidden="true">
        <LockKeyhole :size="19" />
      </span>
      <div class="purchase-heading">
        <span v-if="volumeTitle" class="purchase-volume">{{ volumeTitle }}</span>
        <h3>{{ chapterTitle }}</h3>
      </div>
    </header>

    <div class="purchase-summary">
      <div class="purchase-row">
        <span class="purchase-label">所需火券</span>
        <strong class="purchase-price">
          <Flame :size="15" aria-hidden="true" />
          <span>{{ formatValue(normalizedPrice) }}</span>
          <small>火券</small>
        </strong>
      </div>

      <div class="purchase-divider" aria-hidden="true" />

      <div class="purchase-row">
        <span class="purchase-label">账号余额</span>
        <span v-if="!appAuthenticated" class="purchase-status">未连接 App 登录</span>
        <span v-else-if="profileLoading && !profile" class="purchase-status">
          <LoaderCircle class="spin" :size="14" />读取中
        </span>
        <div v-else-if="profile" class="purchase-balances">
          <span>火券 <strong>{{ formatValue(profile.fireMoneyRemain) }}</strong></span>
          <span>代券 <strong>{{ formatValue(profile.couponsRemain) }}</strong></span>
        </div>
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
        @click="emit('purchase')"
      >
        <LoaderCircle v-if="purchasing" class="spin" :size="15" />
        {{
          purchasing
            ? "正在购买"
            : insufficientBalance
              ? "余额不足"
              : "购买本章"
        }}
      </UiButton>
    </div>
  </section>
</template>

<style scoped>
.purchase-card {
  width: min(380px, 100%);
  padding: 20px;
  border: 1px solid var(--reader-border, var(--glass-border));
  border-radius: 20px;
  color: var(--reader-ink, var(--gray-12));
  background: var(--reader-surface, rgba(var(--glass-tint), 0.92));
  box-shadow:
    inset 0 1px 0 var(--glass-border),
    0 14px 32px -14px rgba(var(--glass-ink), 0.22);
  text-align: left;
}
.purchase-card--compact {
  width: 100%;
  max-width: 440px;
  margin: 0 auto;
  padding: 18px;
}
.purchase-header {
  display: flex;
  align-items: center;
  gap: 12px;
}
.purchase-badge {
  display: grid;
  width: 40px;
  height: 40px;
  flex: none;
  border-radius: 12px;
  color: var(--brand-10);
  background: var(--brand-3);
  place-items: center;
}
.purchase-heading {
  min-width: 0;
  flex: 1 1 auto;
}
.purchase-volume {
  display: block;
  overflow: hidden;
  color: var(--reader-muted, var(--gray-11));
  font-size: 12px;
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.purchase-heading h3 {
  display: -webkit-box;
  margin: 0;
  overflow: hidden;
  color: var(--reader-ink, var(--gray-12));
  font-size: 16px;
  font-weight: 600;
  line-height: 1.4;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.purchase-summary {
  margin-top: 16px;
  padding: 12px 14px;
  border: 1px solid var(--gray-5);
  border-radius: 12px;
  background: var(--gray-2);
}
.purchase-row {
  display: flex;
  min-height: 28px;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.purchase-divider {
  height: 1px;
  margin: 8px 0;
  background: var(--gray-4);
}
.purchase-label {
  flex: none;
  color: var(--gray-11);
  font-size: 12px;
}
.purchase-price {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  color: var(--brand-11);
  font-size: 18px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1;
}
.purchase-price svg {
  align-self: center;
}
.purchase-price small {
  font-size: 12px;
  font-weight: 600;
}
.purchase-balances {
  display: inline-flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 12px;
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.purchase-balances strong {
  color: var(--gray-12);
  font-size: 13px;
  font-weight: 600;
}
.purchase-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--gray-11);
  font-size: 12px;
}
.purchase-refresh {
  padding: 4px 8px;
  border: 1px solid var(--gray-6);
  border-radius: 8px;
  color: var(--brand-11);
  background: var(--gray-1);
  font-size: 12px;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out);
}
.purchase-refresh:hover {
  color: var(--on-brand);
  background: var(--brand-9);
}
.purchase-shortfall {
  margin: 10px 2px 0;
  color: var(--danger-11);
  font-size: 12px;
  line-height: 1.5;
}
.purchase-actions {
  margin-top: 16px;
}
</style>
