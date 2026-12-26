import type { ChatMessage, ChatReplyTo } from "@/api/contracts";

/** 引用に出す本文の最大文字数（サーバーの引用と同じ）。 */
const QUOTE_CHARS = 160;

/** 発言を、返信先の引用（送信中の表示と入力欄の上）にする。 */
export function quoteOf(message: ChatMessage): ChatReplyTo {
	return {
		id: message.id,
		role: message.role,
		content: [...message.content].slice(0, QUOTE_CHARS).join(""),
	};
}

/** 引用の 1 行表示。Markdown の記号と改行を落とし、本文が無ければ添付とみなす。 */
export function quoteText(quote: ChatReplyTo): string {
	const text = quote.content
		.replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
		.replace(/^\s*(?:#{1,6}|>|[-*+]|\d+\.)\s+/gm, "")
		.replace(/\*\*|__|~~|`+/g, "")
		.replace(/\s+/g, " ")
		.trim();
	return text || "[添付ファイル]";
}

/** サーバーに保存済みの発言か（送信中の仮の発言には返信できない）。 */
export const canReplyTo = (message: ChatMessage) => /^\d+$/.test(message.id);
