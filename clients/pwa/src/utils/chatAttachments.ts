// チャットの添付ファイル（画像・音声・動画・PDF・テキスト）の検証と送信用の変換。
import type { ChatAttachment } from "../api/contracts";
import { readAsBase64, shrinkForUpload } from "./media";

/** 1 回に添付できる数（サーバーの MAX_CHAT_ATTACHMENTS と同じ）。 */
export const MAX_CHAT_ATTACHMENTS = 4;
/** 添付の合計サイズの上限。base64 で約 4/3 倍になってもリクエスト上限（10MB）に収まるようにする。 */
export const MAX_CHAT_ATTACHMENT_BYTES = 7 * 1024 * 1024;
/** ファイル選択で選べる形式。 */
export const CHAT_ATTACHMENT_ACCEPT =
	"image/*,audio/*,video/*,application/pdf,text/plain";

/** 送信できる形式か（サーバーの CHAT_ATTACHMENT_MIME_* と同じ）。 */
export const isSupportedChatAttachment = (mimeType: string) =>
	/^(image|audio|video)\//.test(mimeType) ||
	["application/pdf", "text/plain"].includes(mimeType);

/** ファイルの種類（表示の出し分け用）。 */
export type MediaKind = "image" | "audio" | "video" | "file";
export const mediaKind = (mimeType: string): MediaKind =>
	mimeType.startsWith("image/")
		? "image"
		: mimeType.startsWith("audio/")
			? "audio"
			: mimeType.startsWith("video/")
				? "video"
				: "file";

/**
 * 選んだファイル。`original` は画面に出す元のファイル、`prepared` は送信用に縮小したもの。縮小は選んだときに
 * 1 回だけ行い、大きさの確認（{@link chatAttachmentSizeError}）と送信（{@link encodeChatAttachment}）で使う。
 */
export type PickedFile = { original: File; prepared: Promise<File> };

/** 静止画は縮小する（GIF はアニメーションを保つためそのまま）。 */
export function pickFile(original: File): PickedFile {
	const still =
		original.type.startsWith("image/") && original.type !== "image/gif";
	return {
		original,
		prepared: still ? shrinkForUpload(original) : Promise.resolve(original),
	};
}

/**
 * 添付に追加できる種類と件数かを確かめる。問題があれば案内文、なければ `null`。
 * `current` は既に添付済みの件数、`adding` は今回選ばれたファイル。
 */
export function chatAttachmentError(
	current: number,
	adding: Pick<File, "type">[],
): string | null {
	if (adding.some((file) => !isSupportedChatAttachment(file.type)))
		return "画像・音声・動画・PDF・テキストのファイルを選んでください。";
	if (current + adding.length > MAX_CHAT_ATTACHMENTS)
		return `添付は ${MAX_CHAT_ATTACHMENTS} 件までです。`;
	return null;
}

/** 添付の合計の大きさを確かめる。`files` は実際に送るもの（{@link PickedFile} の `prepared`）。 */
export function chatAttachmentSizeError(
	files: Pick<File, "size">[],
): string | null {
	const total = files.reduce((sum, file) => sum + file.size, 0);
	return total > MAX_CHAT_ATTACHMENT_BYTES
		? "添付ファイルが大きすぎます（合計 7MB まで）。"
		: null;
}

/** 送信する形にする。 */
export async function encodeChatAttachment(
	picked: PickedFile,
): Promise<ChatAttachment> {
	const file = await picked.prepared;
	return {
		name: file.name,
		mimeType: file.type,
		dataBase64: await readAsBase64(file),
	};
}
