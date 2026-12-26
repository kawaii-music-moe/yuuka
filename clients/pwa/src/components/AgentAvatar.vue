<script setup lang="ts">
import { ref, watch } from "vue";
import AppIcon from "./AppIcon.vue";

// エージェントの丸いアイコン。Discord 連携のアイコンが無い・読めないときはロボットのアイコンにする。
const props = withDefaults(
	defineProps<{ src?: string | null; size?: number }>(),
	{ src: null, size: 32 },
);
const failed = ref(false);
watch(
	() => props.src,
	() => {
		failed.value = false;
	},
);
</script>

<template>
  <span class="agent-avatar" :style="{ width: `${size}px`, height: `${size}px` }">
    <img v-if="src && !failed" :src="src" alt="" loading="lazy" referrerpolicy="no-referrer" @error="failed = true" />
    <AppIcon v-else name="smart_toy" :style="{ fontSize: `${Math.round(size * 0.6)}px` }" />
  </span>
</template>

<style scoped>
.agent-avatar { display: inline-grid; place-items: center; flex: none; overflow: hidden; border-radius: 50%; background: var(--primary-soft); color: var(--primary); }
.agent-avatar img { width: 100%; height: 100%; object-fit: cover; }
</style>
