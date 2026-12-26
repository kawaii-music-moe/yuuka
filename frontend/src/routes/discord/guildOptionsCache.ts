// ─────────────────────────────────────────────────────────────────────────────
// guild-options（ギルドのメンバー・ロール・チャンネルの候補）の取得を、Discord ページの
// 各セクションで共有する。1 つの応答に 3 種類とも入っているので、同じギルドなら 1 回で足りる。
// ─────────────────────────────────────────────────────────────────────────────
import { botAttributeApi } from "$lib/api/services";
import type { GuildOptionsResp } from "../config/configTypes";

/** 使い回す時間。Discord 側でロールなどを足したとき、開き直せば候補に出る程度に短くする。 */
export const GUILD_OPTIONS_TTL_MS = 60_000;

interface Entry {
	request: Promise<GuildOptionsResp>;
	expiresAt: number;
}

const entries = new Map<string, Entry>();

/** 候補を取得する。取得中・取得から間もない同じ Bot×ギルドの結果があれば、それを返す。 */
export function loadGuildOptions(
	botId: string,
	guildId: string,
): Promise<GuildOptionsResp> {
	const key = `${botId}:${guildId}`;
	const cached = entries.get(key);
	if (cached && Date.now() < cached.expiresAt) return cached.request;

	const request = botAttributeApi.guildOptions(botId, {
		guildId,
	}) as Promise<GuildOptionsResp>;
	const entry = { request, expiresAt: Date.now() + GUILD_OPTIONS_TTL_MS };
	entries.set(key, entry);
	const forget = () => {
		if (entries.get(key) === entry) entries.delete(key);
	};
	// 失敗や Bot 未起動の結果は残さない（次に開いたときに取り直す）。
	request.then((res) => {
		if (!res.success || res.available === false) forget();
	}, forget);
	return request;
}

/** 覚えている候補を捨てる（設定を変えて読み直すとき）。 */
export function clearGuildOptions(): void {
	entries.clear();
}
