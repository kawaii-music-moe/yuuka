<script setup lang="ts" generic="T extends string">
// 計画・記録の種類を 1 つ選ぶチップ（追加・編集の画面で共通）。
defineProps<{ options: { value: T; label: string }[] }>();
const selected = defineModel<T>({ required: true });
</script>

<template>
  <div class="type-chips" role="radiogroup" aria-label="種類">
    <button v-for="item in options" :key="item.value" type="button" class="chip" role="radio" :aria-checked="selected === item.value" :class="{ active: selected === item.value }" @click="selected = item.value">{{ item.label }}</button>
  </div>
</template>

<style scoped>
.type-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.chip { padding: 6px 12px; border: 1px solid var(--line); border-radius: 16px; background: transparent; color: var(--text-medium); font-size: 13px; }
.chip.active { color: var(--primary); border-color: var(--primary); background: var(--primary-soft); }
</style>
