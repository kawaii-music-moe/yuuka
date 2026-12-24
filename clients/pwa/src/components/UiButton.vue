<script setup lang="ts">
import { RouterLink } from "vue-router";
import type { IconName } from "../icons";
import AppIcon from "./AppIcon.vue";

// `href` は静的ファイル（APK など）へのダウンロードリンク。`to` はアプリ内の遷移。
withDefaults(
	defineProps<{
		variant?: "primary" | "secondary" | "text";
		to?: string;
		href?: string;
		icon?: IconName;
		type?: "button" | "submit";
		disabled?: boolean;
	}>(),
	{ variant: "primary", type: "button" },
);
</script>
<template>
  <component :is="to ? RouterLink : href ? 'a' : 'button'" :to="to" :href="href" :download="href ? '' : undefined" :type="to || href ? undefined : type" :disabled="disabled" class="ui-button" :class="`ui-button--${variant}`">
    <AppIcon v-if="icon" :name="icon" />
    <slot />
  </component>
</template>
<style scoped>
.ui-button { min-height: 40px; padding: 0 14px; display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 1px solid var(--primary); border-radius: 4px; font: inherit; font-size: 13px; font-weight: 600; white-space: nowrap; transition: all .15s ease; }
.ui-button--primary { color: #000; background: var(--primary); }
.ui-button--primary:hover { background: var(--primary-hover); }
.ui-button--secondary { color: var(--primary); background: transparent; border-color: var(--line); }
.ui-button--secondary:hover { background: var(--primary-soft); border-color: var(--primary); }
.ui-button--text { color: var(--primary); background: transparent; border-color: transparent; padding: 0 4px; min-height: 32px; }
.ui-button:disabled { opacity: .5; cursor: not-allowed; }
@media (max-width: 640px) {
  .ui-button { min-height: 42px; }
}
</style>
