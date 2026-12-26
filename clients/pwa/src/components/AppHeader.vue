<script setup lang="ts">
import { computed } from "vue";
import { useRoute, useRouter } from "vue-router";
import { selectedAgent } from "../api/agents";
import AgentAvatar from "./AgentAvatar.vue";
import AppIcon from "./AppIcon.vue";

const route = useRoute();
const router = useRouter();
const title = computed(() => route.meta.title ?? "Yuuka");
// チャットでは「誰と話しているか」が分かるよう、見出しをエージェントのアイコンと名前にする。
const chatAgent = computed(() =>
	route.path === "/chat" ? selectedAgent.value : undefined,
);
const fromChat = computed(() => route.query.from === "chat");
// 設定から開いた共有ノートは、設定へ戻れるようにする。
const fromSettings = computed(() => route.query.from === "settings");
const emit = defineEmits<{ openMenu: [] }>();
</script>

<template>
  <header class="app-header">
    <button class="menu-toggle" type="button" aria-label="メニューを開く" @click="emit('openMenu')">
      <AppIcon name="menu" />
    </button>
    <h1 v-if="chatAgent" class="agent-title">
      <AgentAvatar :src="chatAgent.avatarUrl" :size="30" />
      <span>{{ chatAgent.name }}</span>
    </h1>
    <h1 v-else>{{ title }}</h1>
    <button v-if="route.path === '/chat' && selectedAgent" class="icon-button" type="button" aria-label="過去の会話" title="過去の会話" @click="router.push('/chat/archive?from=chat')">
      <AppIcon name="archive" />
    </button>
    <button v-if="fromChat" class="back-button" type="button" @click="router.push('/chat')">
      <AppIcon name="arrow_back" />
      <span>チャットに戻る</span>
    </button>
    <button v-else-if="fromSettings" class="back-button" type="button" @click="router.push('/settings')">
      <AppIcon name="arrow_back" />
      <span>設定に戻る</span>
    </button>
  </header>
</template>

<style scoped>
.menu-toggle { display: none; padding: 2px; border: 0; background: transparent; color: var(--text-high); }
.menu-toggle .material-symbols-outlined { font-size: 26px; }
.agent-title { display: flex; align-items: center; gap: 10px; min-width: 0; letter-spacing: .02em; }
.agent-title span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
@media (max-width: 768px) { .menu-toggle { display: inline-flex; } }
</style>
