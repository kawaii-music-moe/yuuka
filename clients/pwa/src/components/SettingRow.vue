<script setup lang="ts">
// 設定の 1 行。左に状態（`title`）と説明（既定のスロットの `<p>`）、右に操作のボタン（`action` スロット）を置く。
defineProps<{ title: string }>();
</script>

<template>
  <div class="setting-row">
    <div>
      <strong>{{ title }}</strong>
      <slot />
    </div>
    <slot name="action" />
  </div>
</template>

<style scoped>
.setting-row { display: flex; justify-content: space-between; align-items: center; background: var(--primary-soft); border-left: 3px solid var(--primary); padding: 13px; }
.setting-row strong { font-size: 14px; }
.setting-row :deep(p) { font-size: 12px; color: var(--text-medium); margin: 4px 0 0; }
.setting-row :deep(.ui-button) { flex-shrink: 0; }
@media (max-width: 640px) {
  .setting-row { gap: 12px; }
}
</style>
