<script lang="ts">
// 応答許可ギルド（旧 renderAssistantGuilds + btn-add-assistant-guild）。

import { botAttributeApi } from "$lib/api/services";
import { confirmDialog, Icon } from "$lib/components/ui";
import { pushToast } from "$lib/stores/toast";
import type { AssistantGuild } from "../config/configTypes";
import AddButton from "./AddButton.svelte";
import DeleteButton from "./DeleteButton.svelte";
import { isDiscordId, submitListChange } from "./discordUtils";

interface Props {
	botId: string;
	guilds: AssistantGuild[];
	/** 追加/削除の成功後に親へ再取得を要求 */
	onchanged: () => void;
}
let { botId, guilds, onchanged }: Props = $props();

let guildInput = $state("");

async function paste() {
	try {
		guildInput = (await navigator.clipboard.readText()).trim();
	} catch {
		pushToast("クリップボードを読み取れませんでした。", "error");
	}
}

async function add() {
	const guildId = guildInput.trim();
	if (!isDiscordId(guildId)) {
		pushToast(
			"ギルドID（数字）を入力してください。Discordの開発者モードでサーバーを右クリック →「IDをコピー」で取得できます。",
			"error",
		);
		return;
	}
	await submitListChange(
		() => botAttributeApi.setGuilds({ botId, guildId, action: "add" }),
		() => {
			guildInput = "";
			onchanged();
		},
	);
}

async function remove(g: AssistantGuild) {
	const label = g.guild_name
		? `${g.guild_name}（${g.guild_id}）`
		: `ギルド ${g.guild_id}`;
	const ok = await confirmDialog({
		message: `${label} を応答許可リストから削除しますか？`,
		danger: true,
		confirmLabel: "削除",
	});
	if (!ok) return;
	await submitListChange(
		() =>
			botAttributeApi.setGuilds({
				botId,
				guildId: g.guild_id,
				action: "remove",
			}),
		onchanged,
	);
}
</script>

<section class="config-card card">
	<div class="column-header">
		<h3><span class="material-symbols-outlined header-icon-symbol">dns</span>応答許可ギルド</h3>
	</div>
	<div class="section-body">
		<div class="add-row no-wrap">
			<div class="input-wrap">
				<input type="text" placeholder="ギルドID（数字）" class="mono" bind:value={guildInput} />
				<button
					type="button"
					class="inline-button"
					title="クリップボードから貼り付け"
					aria-label="クリップボードから貼り付け"
					onclick={paste}
				><Icon name="content_paste" /></button>
			</div>
			<AddButton onclick={add} disabled={!guildInput.trim()} icon="domain_add" title="ギルドを追加" />
		</div>
		<div class="row-list">
			{#if guilds.length === 0}
				<span class="field-sub">許可ギルドが未登録です。</span>
			{:else}
				{#each guilds as g (g.guild_id)}
					<div class="list-row">
						<span class="row-label">
							{#if g.guild_name}{g.guild_name}（<span class="mono">{g.guild_id}</span>）{:else}<span
									class="mono">{g.guild_id}</span
								>{/if}
						</span>
						<DeleteButton onclick={() => remove(g)} />
					</div>
				{/each}
			{/if}
		</div>
	</div>
</section>

<style>
	/* 共通の .discord-tab .add-row は折り返すが、ギルド行は 1 行に収める */
	.add-row.no-wrap {
		flex-wrap: nowrap;
	}
</style>
