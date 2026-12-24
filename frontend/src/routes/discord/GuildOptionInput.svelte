<script lang="ts">
// ギルドごとに追加するもの（チャンネル・メンバー・ロール）の入力。選択ギルドの候補を guild-options から引き、
// 候補つき入力に渡す。Bot 未起動・未参加で候補が引けないときは、ID の手入力だけになる。

import { componentAsyncState } from "$lib/componentAsyncState";
import type { GuildOptionItem } from "../config/configTypes";
import { loadGuildOptions } from "./guildOptionsCache";
import OptionCombobox from "./OptionCombobox.svelte";

type Kind = "channels" | "members" | "roles";

const VARIANTS: Record<
	Kind,
	{ prefix?: string; placeholder: string; unavailable: string }
> = {
	channels: {
		prefix: "#",
		placeholder: "チャンネル名 または ID",
		unavailable: "チャンネルID（数字）",
	},
	members: {
		placeholder: "メンバー名 または ユーザーID",
		unavailable: "ユーザーID（数字）",
	},
	roles: {
		placeholder: "ロール名 または ID",
		unavailable: "Bot未起動/未参加のため取得できません",
	},
};

interface Props {
	kind: Kind;
	botId: string;
	guildId: string;
	value: string;
	/** 選択ギルドの候補（ID から名前を引きたい呼び出し側が bind する） */
	options?: GuildOptionItem[];
	/** 候補から外す ID（登録済みのもの） */
	exclude?: string[];
}
let {
	kind,
	botId,
	guildId,
	value = $bindable(),
	options = $bindable([]),
	exclude = [],
}: Props = $props();

const variant = $derived(VARIANTS[kind]);
let available = $state(true);
const request = componentAsyncState();

// 切り替えたら、前のギルドの候補はすぐに消す（別のギルドのものを選べないようにする）。
$effect(() => {
	const bot = botId;
	const guild = guildId;
	options = [];
	if (!guild) {
		request.cancel();
		return;
	}
	void request.run(
		() => loadGuildOptions(bot, guild),
		(res) => {
			available = res.available ?? true;
			options = res[kind] ?? [];
		},
		() => {
			available = false;
		},
	);
});
</script>

<OptionCombobox
	options={options.filter((opt) => !exclude.includes(opt.id))}
	bind:value
	prefix={variant.prefix}
	placeholder={available ? variant.placeholder : variant.unavailable}
/>
