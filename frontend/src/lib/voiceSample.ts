// 声のサンプルの取り込み（音声ファイルの読み込み・マイクでの録音）と、作った音声の再生。
// clients/pwa/src/voice/voiceSample.ts と同じ手順で、どちらも 48 kHz モノラルにする（サーバーの音声生成の形）。
import { TTS_SAMPLE_RATE } from "$lib/api/services/voiceApi";

/** 録音の上限（秒）。上流の推奨は合計 30 秒前後。 */
export const MAX_RECORDING_SECONDS = 30;
/** これより短いサンプルは声の特徴を取りにくい。 */
export const MIN_SAMPLE_SECONDS = 3;

export interface VoiceSample {
	audio: Float32Array;
	seconds: number;
}

/** 複数チャンネルを平均してモノラルにする。 */
export function downmix(channels: Float32Array[]): Float32Array {
	if (channels.length === 1) return channels[0];
	const out = new Float32Array(channels[0]?.length ?? 0);
	for (const ch of channels)
		for (let i = 0; i < out.length; i++) out[i] += ch[i] / channels.length;
	return out;
}

/** 音声ファイル（wav / mp3 / m4a / ogg / webm など）を 48 kHz モノラルにする。 */
export async function decodeSample(blob: Blob): Promise<VoiceSample> {
	// OfflineAudioContext の decodeAudioData は、そのコンテキストのサンプルレートへ変換して返す。
	const ctx = new OfflineAudioContext(1, 1, TTS_SAMPLE_RATE);
	let buffer: AudioBuffer;
	try {
		buffer = await ctx.decodeAudioData(await blob.arrayBuffer());
	} catch {
		throw new Error(
			"音声ファイルを読み込めませんでした（対応していない形式かもしれません）。",
		);
	}
	const channels = Array.from({ length: buffer.numberOfChannels }, (_, i) =>
		buffer.getChannelData(i),
	);
	const audio = downmix(channels).slice();
	return { audio, seconds: audio.length / TTS_SAMPLE_RATE };
}

export interface Recording {
	/** 録音を止めて、48 kHz モノラルにした音声を返す。 */
	stop(): Promise<VoiceSample>;
	/** 録音を捨てる。 */
	cancel(): void;
}

/** マイクで録音を始める。`MAX_RECORDING_SECONDS` で自動的に止まり、`onAutoStop` が呼ばれる。 */
export async function startRecording(
	onAutoStop: () => void,
): Promise<Recording> {
	if (
		!navigator.mediaDevices?.getUserMedia ||
		typeof MediaRecorder === "undefined"
	)
		throw new Error("このブラウザは録音に対応していません。");
	let stream: MediaStream;
	try {
		// 自動ゲインは切る。雑音抑制は声の特徴を取りやすくするために残す。
		stream = await navigator.mediaDevices.getUserMedia({
			audio: {
				channelCount: 1,
				autoGainControl: false,
				noiseSuppression: true,
				echoCancellation: true,
			},
		});
	} catch {
		throw new Error(
			"マイクを使えません。ブラウザの設定でマイクを許可してください。",
		);
	}
	const recorder = new MediaRecorder(stream);
	const chunks: Blob[] = [];
	recorder.ondataavailable = (event) => {
		if (event.data.size > 0) chunks.push(event.data);
	};
	const stopped = new Promise<Blob>((resolve) => {
		recorder.onstop = () => {
			for (const track of stream.getTracks()) track.stop();
			resolve(new Blob(chunks, { type: recorder.mimeType }));
		};
	});
	const timer = setTimeout(() => {
		if (recorder.state === "recording") {
			recorder.stop();
			onAutoStop();
		}
	}, MAX_RECORDING_SECONDS * 1000);
	recorder.start();
	return {
		async stop() {
			clearTimeout(timer);
			if (recorder.state === "recording") recorder.stop();
			return decodeSample(await stopped);
		},
		cancel() {
			clearTimeout(timer);
			if (recorder.state === "recording") recorder.stop();
		},
	};
}

let playback: { ctx: AudioContext; source?: AudioBufferSourceNode } | undefined;

/** 48 kHz モノラルの音声を鳴らす（前に鳴らしていた音は止める）。鳴り終えたら解決する。 */
export async function playAudio(audio: Float32Array): Promise<void> {
	stopAudio();
	playback ??= { ctx: new AudioContext() };
	const { ctx } = playback;
	if (ctx.state === "suspended") await ctx.resume();
	const buffer = ctx.createBuffer(
		1,
		Math.max(1, audio.length),
		TTS_SAMPLE_RATE,
	);
	buffer.getChannelData(0).set(audio);
	const source = ctx.createBufferSource();
	source.buffer = buffer;
	source.connect(ctx.destination);
	playback.source = source;
	await new Promise<void>((resolve) => {
		source.onended = () => resolve();
		source.start();
	});
}

export function stopAudio(): void {
	try {
		playback?.source?.stop();
	} catch {
		/* まだ鳴らしていない・鳴り終えた */
	}
	if (playback) playback.source = undefined;
}
