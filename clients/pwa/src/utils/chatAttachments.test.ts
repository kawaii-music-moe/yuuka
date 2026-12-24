// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import {
	chatAttachmentError,
	chatAttachmentSizeError,
	MAX_CHAT_ATTACHMENT_BYTES,
	mediaKind,
	pickFile,
} from "./chatAttachments";

const file = (type: string) => ({ type });

describe("chatAttachmentError", () => {
	it("accepts images, audio, video, PDF and text", () => {
		assert.equal(
			chatAttachmentError(0, [
				file("image/png"),
				file("audio/mpeg"),
				file("video/mp4"),
				file("application/pdf"),
			]),
			null,
		);
		assert.equal(chatAttachmentError(0, [file("text/plain")]), null);
	});

	it("rejects unsupported types and too many files", () => {
		assert.match(
			chatAttachmentError(0, [file("application/zip")]) ?? "",
			/画像・音声/,
		);
		assert.match(
			chatAttachmentError(3, [file("image/png"), file("image/png")]) ?? "",
			/4 件まで/,
		);
	});
});

describe("chatAttachmentSizeError", () => {
	it("limits the total, not each file", () => {
		const half = { size: MAX_CHAT_ATTACHMENT_BYTES / 2 };
		assert.equal(chatAttachmentSizeError([half, half]), null);
		assert.match(
			chatAttachmentSizeError([half, half, { size: 1 }]) ?? "",
			/大きすぎ/,
		);
	});
});

describe("pickFile", () => {
	// ブラウザの画像処理の代わり。HEIC は描画できず、ほかの画像は 1000 バイトの JPEG になる。
	before(() => {
		Object.assign(globalThis, {
			createImageBitmap: async (image: Blob) => {
				if (image.type === "image/heic") throw new Error("cannot decode");
				return { width: 4000, height: 3000, close: () => undefined };
			},
			document: {
				createElement: () => ({
					getContext: () => null,
					toBlob: (done: (blob: Blob) => void, type: string) =>
						done(new Blob(["x".repeat(1000)], { type })),
				}),
			},
		});
	});
	after(() => {
		Reflect.deleteProperty(globalThis, "createImageBitmap");
		Reflect.deleteProperty(globalThis, "document");
	});

	const large = (name: string, type: string) =>
		new File([new Uint8Array(MAX_CHAT_ATTACHMENT_BYTES)], name, { type });

	it("measures photos after shrinking them", async () => {
		const photos = [
			pickFile(large("IMG_1.png", "image/png")),
			pickFile(large("IMG_2.webp", "image/webp")),
		];
		const prepared = await Promise.all(photos.map((photo) => photo.prepared));
		assert.deepEqual(
			prepared.map(({ name, type, size }) => [name, type, size]),
			[
				["IMG_1.jpg", "image/jpeg", 1000],
				["IMG_2.jpg", "image/jpeg", 1000],
			],
		);
		assert.equal(chatAttachmentSizeError(prepared), null);
	});

	it("measures files it cannot shrink at their original size", async () => {
		for (const original of [
			large("IMG_3.heic", "image/heic"),
			large("anime.gif", "image/gif"),
			large("movie.mp4", "video/mp4"),
		]) {
			const prepared = await pickFile(original).prepared;
			assert.equal(prepared, original);
			assert.match(
				chatAttachmentSizeError([prepared, { size: 1 }]) ?? "",
				/大きすぎ/,
				original.name,
			);
		}
	});
});

describe("mediaKind", () => {
	it("classifies by MIME type", () => {
		assert.deepEqual(
			["image/png", "audio/ogg", "video/mp4", "application/pdf"].map(mediaKind),
			["image", "audio", "video", "file"],
		);
	});
});
