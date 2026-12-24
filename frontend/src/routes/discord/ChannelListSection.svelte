<script lang="ts">
// チャンネル単位のリスト（Rust 新機能）。応答許可ギルドを選び、そのギルド内のチャンネルID（数字）を登録する。
//   - kind="enabled": 有効化チャンネル。登録チャンネルでは Bot がメンション/返信なしで全メッセージに
//     応答する（利用資格・レート制限は従来どおり適用）。
//   - kind="muted": 発言禁止チャンネル。有効化の逆で、登録チャンネルでは Bot がメンションされても一切応答しない。

import { botAttributeApi } from "$lib/api/services";
import { confirmDialog, Select } from "$lib/components/ui";
import { pushToast } from "$lib/stores/toast";
import type { AssistantChannel, AssistantGuild } from "../config/configTypes";
import { guildLabel, guildOptions } from "../config/configTypes";
import AddButton from "./AddButton.svelte";
import DeleteButton from "./DeleteButton.svelte";
import {
	ensureGuildSelected,
	isDiscordId,
	NO_GUILD_MESSAGE,
	submitListChange,
} from "./discordUtils";
import GuildOptionInput from "./GuildOptionInput.svelte";

type Kind = "enabled" | "muted";

const VARIANTS = {
	enabled: {
		icon: "forum",
		title: "メンション不要で応答",
		listName: "有効化リスト",
		emptyText: "有効化チャンネルはありません。",
		save: botAttributeApi.setChannels,
	},
	muted: {
		icon: "volume_off",
		title: "発言禁止チャンネル",
		listName: "発言禁止リスト",
		emptyText: "発言禁止チャンネルはありません。",
		save: botAttributeApi.setMutedChannels,
	},
} satisfies Record<Kind, unknown>;

interface Props {
	kind: Kind;
	botId: string;
	guilds: AssistantGuild[];
	channels: AssistantChannel[];
	/** 追加/削除の成功後に親へ再取得を要求 */
	onchanged: () => void;
}
let { kind, botId, guilds, channels, onchanged }: Props = $props();

const variant = $derived(VARIANTS[kind]);

let selectedGuild = $state("");
let channelInput = $state("");

// ギルド一覧が変わったら選択を先頭へ補正（RolesSection と同じ挙動）。
$effect(() => {
	selectedGuild = ensureGuildSelected(guilds, selectedGuild);
});

async function add() {
	const guildId = selectedGuild;
	const channelId = channelInput.trim();
	if (!guildId) {
		pushToast(NO_GUILD_MESSAGE, "error");
		return;
	}
	if (!isDiscordId(channelId)) {
		pushToast(
			"チャンネルID（数字）を入力してください。Discordの開発者モードでチャンネルを右クリック →「IDをコピー」で取得できます。",
			"error",
		);
		return;
	}
	await submitListChange(
		() => variant.save({ botId, guildId, channelId, action: "add" }),
		() => {
			channelInput = "";
			onchanged();
		},
	);
}

async function remove(ch: AssistantChannel, shift: boolean) {
	if (!shift) {
		const label = ch.channel_name
			? `#${ch.channel_name}`
			: `チャンネル ${ch.channel_id}`;
		const ok = await confirmDialog({
			message: `${label} を${variant.listName}から削除しますか？`,
			danger: true,
			confirmLabel: "削除",
		});
		if (!ok) return;
	}
	await submitListChange(
		() =>
			variant.save({
				botId,
				guildId: ch.guild_id,
				channelId: ch.channel_id,
				action: "remove",
			}),
		onchanged,
	);
}
</script>

<section class="config-card card">
	<div class="column-header">
		<h3><span class="material-symbols-outlined header-icon-symbol">{variant.icon}</span>{variant.title}</h3>
	</div>
	<div class="section-body">
		<div class="add-row">
			<div class="joined-field">
				<Select
					class="guild-select"
					ariaLabel="ギルド"
					options={guildOptions(guilds)}
					bind:value={selectedGuild}
				/>
				<span class="divider" aria-hidden="true"></span>
				<GuildOptionInput
					kind="channels"
					{botId}
					guildId={selectedGuild}
					bind:value={channelInput}
					exclude={channels.filter((ch) => ch.guild_id === selectedGuild).map((ch) => ch.channel_id)}
				/>
			</div>
			<AddButton onclick={add} disabled={!channelInput.trim()} icon="add_comment" title="チャンネルを追加" />
		</div>
		<div class="row-list">
			{#if channels.length === 0}
				<span class="field-sub">{variant.emptyText}</span>
			{:else}
				{#each channels as ch (ch.guild_id + ":" + ch.channel_id)}
					<div class="list-row">
						<span class="row-label">
							{#if ch.channel_name}#{ch.channel_name}（<span class="mono">{ch.channel_id}</span
								>）{:else}<span class="mono">#{ch.channel_id}</span>{/if}
							@ {guildLabel(guilds, ch.guild_id)}
						</span>
						<DeleteButton title="Shiftを押しながらで確認なしに削除" onclick={(e) => remove(ch, e.shiftKey)} />
					</div>
				{/each}
			{/if}
		</div>
	</div>
</section>
