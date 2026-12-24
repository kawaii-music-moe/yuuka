<script lang="ts">
// 共有ノート（ギルドノート）（旧 assistant-note-guild-select + btn-open-assistant-note
//   + modal-assistant-note + loadAssistantGuildNote + btn-save-assistant-note）。

import { botAttributeApi } from "$lib/api/services";
import { componentAsyncState } from "$lib/componentAsyncState";
import { Button, Modal, Select } from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import type { AssistantGuild, GuildNoteResp } from "../config/configTypes";
import { guildLabel, guildOptions } from "../config/configTypes";
import { ensureGuildSelected, NO_GUILD_MESSAGE } from "./discordUtils";

interface Props {
	botId: string;
	guilds: AssistantGuild[];
}
let { botId, guilds }: Props = $props();

let selectedGuild = $state("");
// 編集中のノートのギルド。読み込みを待つ間に選択が変わっても、開いたギルドのノートとして扱う。
let editingGuild = $state("");
let noteContent = $state("");
let open = $state(false);
const request = componentAsyncState();

$effect(() => {
	selectedGuild = ensureGuildSelected(guilds, selectedGuild);
});

// Bot を切り替えたら、読み込み中だった前の Bot のノートは開かない。
$effect(() => {
	void botId;
	request.cancel();
});

function openEditor(guildId: string, content: string) {
	editingGuild = guildId;
	noteContent = content;
	open = true;
}

async function edit() {
	const guildId = selectedGuild;
	if (!guildId) {
		pushToast(NO_GUILD_MESSAGE, "error");
		return;
	}
	await request.run(
		async () =>
			(await botAttributeApi.getGuildNote(botId, { guildId })) as GuildNoteResp,
		(res) => openEditor(guildId, res.success ? (res.content ?? "") : ""),
		() => openEditor(guildId, ""),
	);
}

async function save() {
	try {
		const res = await botAttributeApi.setGuildNote({
			botId,
			guildId: editingGuild,
			content: noteContent,
		});
		if (res.success) {
			open = false;
			pushToast("保存しました。", "success");
		} else {
			pushToast(res.message ?? "保存に失敗しました。", "error");
		}
	} catch (err) {
		toastError(err, "通信エラーが発生しました。");
	}
}
</script>

<section class="config-card card">
	<div class="column-header">
		<h3><span class="material-symbols-outlined header-icon-symbol">description</span>共有ノート（ギルドノート）</h3>
	</div>
	<div class="section-body">
		<div class="note-row">
			<Select
				class="grow"
				ariaLabel="ギルド"
				options={guildOptions(guilds)}
				bind:value={selectedGuild}
			/>
			<Button variant="primary" onclick={edit}>編集</Button>
		</div>
	</div>
</section>

<Modal bind:open wide title="共有ノートの編集">
	<p class="field-sub note-modal-guild">
		{guildLabel(guilds, editingGuild)}（<span class="mono">{editingGuild}</span>）
	</p>
	<div class="form-group">
		<textarea
			rows="16"
			placeholder="共有ノートの内容（10,000文字まで）"
			bind:value={noteContent}
		></textarea>
	</div>
	<Button variant="primary" block onclick={save}>保存する</Button>
</Modal>

<style>
	.note-row {
		display: flex;
		gap: 12px;
	}
	.note-row :global(.grow) {
		flex-grow: 1;
	}
	/* Modal は body へポータルされ .discord-tab スコープ外のため、ここで直接底上げする */
	.note-modal-guild {
		margin-bottom: 8px;
		font-size: 0.9rem;
		color: var(--text-primary);
	}
	.note-modal-guild .mono {
		font-size: 0.8rem;
		color: var(--color-zinc-muted);
	}
	.mono {
		font-family: var(--font-family-mono);
	}
	textarea {
		width: 100%;
		resize: vertical;
	}
</style>
