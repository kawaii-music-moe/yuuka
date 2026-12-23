<script setup lang="ts">
import UiButton from "./UiButton.vue";
import UiDialog from "./UiDialog.vue";

// 入力フォームのモーダル（予定・計画・記録の追加と編集で共通）。既定のスロットに入力欄を置く。
// 送信（`submit`）の検証と通信は使う側が行い、通信中は `saving`、失敗したら `error` を渡す。
// `actions` スロットは、キャンセルの前に置くボタン（削除など）。
withDefaults(
	defineProps<{
		open: boolean;
		title: string;
		submitLabel: string;
		savingLabel?: string;
		saving: boolean;
		error: string;
	}>(),
	{ savingLabel: "保存中…" },
);
const emit = defineEmits<{ close: []; submit: [] }>();
</script>

<template>
  <UiDialog :open="open" :width="480" @close="emit('close')">
    <form class="form-dialog" novalidate @submit.prevent="emit('submit')">
      <h2>{{ title }}</h2>
      <slot />
      <p v-if="error" class="error form-error">{{ error }}</p>
      <div class="actions">
        <slot name="actions" />
        <UiButton variant="secondary" @click="emit('close')">キャンセル</UiButton>
        <UiButton type="submit" :disabled="saving">{{ saving ? savingLabel : submitLabel }}</UiButton>
      </div>
    </form>
  </UiDialog>
</template>

<style scoped>
.form-dialog { padding: 20px; display: grid; gap: 14px; }
.form-dialog h2 { margin: 0; font-size: 16px; }
.form-dialog :deep(textarea.memo) { min-height: 80px; }
.form-error { margin: 0; font-size: 13px; }
.actions { display: flex; align-items: center; justify-content: flex-end; gap: 8px; }
</style>
