// チャットの既読位置（どこまで読んだか）。エージェントごとに、最後に表示しきった発言の id をこの端末に覚えておき、
// 次に開いたとき、それより後のエージェントの発言（未読）の先頭から読めるようにする。
// clients/android の util/ChatUnread.kt と同じ判定。
import type { ChatMessage } from "../api/contracts";
import { readStorage, writeStorage } from "./storage";

const STORAGE_PREFIX = "yuuka.pwa.chatReadId.";

/**
 * 発言の通し番号（`message_logs.id`）。文字列のままだと "10" < "9" になるので数値で比べる。
 * 送信中の自分の発言（`local-…`）など、まだサーバーに保存されていないものは undefined。
 */
export function messageSeq(id: string): number | undefined {
	return /^\d+$/.test(id) ? Number(id) : undefined;
}

/**
 * 最後に読んだ発言より後の、最初のエージェントの発言（未読の先頭）。自分の発言は未読にしない。
 * 一度も読んだ記録が無い（初めて開いた）ときは、全部を未読にはせず undefined（今までどおり最新を出す）。
 */
export function firstUnreadMessage(
	messages: readonly ChatMessage[],
	lastReadId: number | undefined,
): ChatMessage | undefined {
	if (lastReadId === undefined) return undefined;
	return messages.find((message) => {
		const seq = messageSeq(message.id);
		return message.role === "agent" && seq !== undefined && seq > lastReadId;
	});
}

/** 表示しきった発言（`seenIds`）までを読んだことにした既読位置。戻ることはない（変わらなければ同じ値）。 */
export function advanceReadId(
	current: number | undefined,
	seenIds: readonly string[],
): number | undefined {
	let next = current;
	for (const id of seenIds) {
		const seq = messageSeq(id);
		if (seq !== undefined && (next === undefined || seq > next)) next = seq;
	}
	return next;
}

/** このエージェントで最後に読んだ発言の id（記録が無い・読めないときは undefined）。 */
export function loadReadId(agentId: string): number | undefined {
	const stored = readStorage(STORAGE_PREFIX + agentId);
	return stored === null ? undefined : messageSeq(stored);
}

export function saveReadId(agentId: string, id: number): void {
	writeStorage(STORAGE_PREFIX + agentId, String(id));
}
