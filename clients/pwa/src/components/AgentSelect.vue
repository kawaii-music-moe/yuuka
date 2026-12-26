<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { agents, selectAgent, selectedAgent } from "../api/agents";
import AgentAvatar from "./AgentAvatar.vue";
import AppIcon from "./AppIcon.vue";

// サイドバーのエージェント選択。アイコンと名前を並べたドロップダウン（切り替え先が 1 つなら表示だけ）。
const emit = defineEmits<{ change: [] }>();
const open = ref(false);
const root = ref<HTMLElement>();
const current = computed(() => selectedAgent.value ?? agents.value[0]);
const switchable = computed(() => agents.value.length > 1);

function toggle() {
	if (switchable.value) open.value = !open.value;
}

function choose(id: string) {
	open.value = false;
	if (id === current.value?.id) return;
	selectAgent(id);
	emit("change");
}

function handlePointerDown(event: PointerEvent) {
	if (open.value && !root.value?.contains(event.target as Node))
		open.value = false;
}
function handleKeydown(event: KeyboardEvent) {
	if (event.key === "Escape" && open.value) {
		open.value = false;
		event.stopImmediatePropagation();
	}
}
onMounted(() => {
	document.addEventListener("pointerdown", handlePointerDown);
	window.addEventListener("keydown", handleKeydown, true);
});
onBeforeUnmount(() => {
	document.removeEventListener("pointerdown", handlePointerDown);
	window.removeEventListener("keydown", handleKeydown, true);
});
</script>

<template>
  <div v-if="current" ref="root" class="agent-select">
    <span class="agent-select-label">エージェント</span>
    <button
      class="agent-select-current"
      type="button"
      :disabled="!switchable"
      aria-haspopup="listbox"
      :aria-expanded="open"
      @click="toggle"
    >
      <AgentAvatar :src="current.avatarUrl" :size="32" />
      <span class="agent-name">{{ current.name }}</span>
      <AppIcon v-if="switchable" class="chevron" :class="{ open }" name="expand_more" />
    </button>
    <ul v-if="open" class="agent-options" role="listbox" aria-label="エージェントを選ぶ">
      <li v-for="agent in agents" :key="agent.id">
        <button
          type="button"
          role="option"
          class="agent-option"
          :class="{ selected: agent.id === current.id }"
          :aria-selected="agent.id === current.id"
          @click="choose(agent.id)"
        >
          <AgentAvatar :src="agent.avatarUrl" :size="32" />
          <span class="agent-name">{{ agent.name }}</span>
        </button>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.agent-select { position: relative; display: grid; gap: 6px; margin: 0 2px 16px; }
.agent-select-label { margin-left: 4px; font-size: 12px; color: var(--text-medium); }
.agent-select-current { display: flex; align-items: center; gap: 10px; width: 100%; padding: 8px 10px; border: 1px solid var(--field); border-radius: 12px; background: var(--surface-2); color: var(--text-high); text-align: left; cursor: pointer; }
.agent-select-current:hover:not(:disabled) { border-color: var(--primary-border); }
.agent-select-current:disabled { cursor: default; opacity: 1; }
.agent-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 14px; font-weight: 600; }
.chevron { color: var(--text-medium); transition: transform .15s ease; }
.chevron.open { transform: rotate(180deg); }
.agent-options { position: absolute; top: 100%; left: 0; right: 0; z-index: 5; margin: 6px 0 0; padding: 6px; list-style: none; display: grid; gap: 2px; max-height: 320px; overflow-y: auto; border: 1px solid var(--line); border-radius: 16px; background: var(--surface-2); box-shadow: 0 12px 32px rgba(0, 0, 0, .5); }
.agent-option { display: flex; align-items: center; gap: 10px; width: 100%; padding: 6px 10px 6px 6px; border: 0; border-radius: 999px; background: transparent; color: var(--text-high); text-align: left; cursor: pointer; }
.agent-option:hover { background: rgba(255, 255, 255, .06); }
.agent-option.selected { background: var(--primary); color: #1a1a1a; }
</style>
