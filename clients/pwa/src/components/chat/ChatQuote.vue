<script setup lang="ts">
import { computed } from "vue";
import type { ChatReplyTo } from "@/api";
import { selectedAgent } from "@/api/agents";
import { quoteText } from "@/utils/chatQuote";

/** 返信先の引用（発言の上と、入力欄の上で共通）。 */
const props = defineProps<{ quote: ChatReplyTo }>();
const name = computed(() =>
	props.quote.role === "agent"
		? (selectedAgent.value?.name ?? "エージェント")
		: "あなた",
);
</script>

<template>
  <span class="chat-quote"><strong>{{ name }}</strong><span>{{ quoteText(quote) }}</span></span>
</template>

<style scoped>
.chat-quote { display: grid; gap: 1px; min-width: 0; padding-left: 9px; border-left: 3px solid var(--primary); text-align: left; font-size: 12px; line-height: 1.45; }
.chat-quote strong { font-size: 11px; color: var(--primary); }
.chat-quote span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-medium); }
</style>
