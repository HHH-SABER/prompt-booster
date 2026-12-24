const TARGET_SAMPLE_RATE = 16000;
const MIN_DURATION_SEC = 0.25;

function mapMicrophoneError(err: unknown): Error {
  const name =
    err && typeof err === "object" && "name" in err
      ? String((err as { name?: unknown }).name ?? "")
      : "";

  switch (name) {
    case "NotAllowedError":
    case "PermissionDeniedError":
      return new Error("麦克风权限被拒绝，请在系统或应用权限设置中允许使用麦克风后重试");
    case "NotFoundError":
    case "DevicesNotFoundError":
      return new Error("未检测到可用麦克风，请连接麦克风并确认设备已启用后重试");
    case "NotReadableError":
    case "TrackStartError":
      return new Error("麦克风正被其他应用占用或无法读取，请关闭占用麦克风的程序后重试");
    default:
      if (err instanceof Error && err.message) return new Error(err.message);
      if (typeof err === "string" && err.trim()) return new Error(err);
      return new Error("无法启动麦克风录音，请检查麦克风设备与权限设置");
  }
}

function resampleLinear(
  samples: Float32Array,
  sourceRate: number,
  targetRate: number
): Float32Array {
  if (samples.length === 0 || sourceRate <= 0 || targetRate <= 0) {
    return new Float32Array(0);
  }
  if (sourceRate === targetRate) return samples;

  const targetLength = Math.max(
    1,
    Math.round((samples.length * targetRate) / sourceRate)
  );
  const output = new Float32Array(targetLength);
  const scale = sourceRate / targetRate;
  const lastIndex = samples.length - 1;

  for (let i = 0; i < targetLength; i += 1) {
    const position = Math.min(i * scale, lastIndex);
    const leftIndex = Math.floor(position);
    const rightIndex = Math.min(leftIndex + 1, lastIndex);
    const fraction = position - leftIndex;
    const left = samples[leftIndex];
    output[i] = left + (samples[rightIndex] - left) * fraction;
  }

  return output;
}

function encodeWavPcm16(samples: Float32Array, sampleRate: number): Uint8Array {
  const dataSize = samples.length * 2;
  const buffer = new ArrayBuffer(44 + dataSize);
  const view = new DataView(buffer);

  const writeAscii = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i += 1) {
      view.setUint8(offset + i, text.charCodeAt(i));
    }
  };

  writeAscii(0, "RIFF");
  view.setUint32(4, 36 + dataSize, true);
  writeAscii(8, "WAVE");
  writeAscii(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeAscii(36, "data");
  view.setUint32(40, dataSize, true);

  let offset = 44;
  for (let i = 0; i < samples.length; i += 1) {
    const clamped = Math.max(-1, Math.min(1, samples[i]));
    const pcm = clamped < 0 ? Math.round(clamped * 0x8000) : Math.round(clamped * 0x7fff);
    view.setInt16(offset, pcm, true);
    offset += 2;
  }

  return new Uint8Array(buffer);
}

function bytesToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    const chunk = bytes.subarray(offset, Math.min(offset + chunkSize, bytes.length));
    parts.push(String.fromCharCode(...chunk));
  }
  return btoa(parts.join(""));
}

export class AudioRecorder {
  private stream: MediaStream | null = null;
  private audioContext: AudioContext | null = null;
  private source: MediaStreamAudioSourceNode | null = null;
  private processor: ScriptProcessorNode | null = null;
  private chunks: Float32Array[] = [];
  private sampleRate = TARGET_SAMPLE_RATE;
  private recording = false;

  async start(onLevel?: (rms: number) => void): Promise<void> {
    if (this.recording) {
      throw new Error("当前正在录音，请先停止或取消本次录音");
    }

    if (
      typeof navigator === "undefined" ||
      !navigator.mediaDevices ||
      typeof navigator.mediaDevices.getUserMedia !== "function"
    ) {
      throw new Error("当前环境不支持麦克风录音（缺少 mediaDevices.getUserMedia），请使用最新版 WebView 或浏览器");
    }

    const AudioContextClass =
      typeof globalThis !== "undefined" ? globalThis.AudioContext : undefined;
    if (!AudioContextClass) {
      throw new Error("当前环境不支持 Web Audio 音频采集（AudioContext 不可用）");
    }

    this.cleanupResources();

    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true
        }
      });
    } catch (err) {
      throw mapMicrophoneError(err);
    }

    try {
      const audioContext = new AudioContextClass();
      if (audioContext.state === "suspended") {
        await audioContext.resume();
      }

      const source = audioContext.createMediaStreamSource(stream);
      const processor = audioContext.createScriptProcessor(4096, 1, 1);
      const chunks: Float32Array[] = [];

      processor.onaudioprocess = (event: AudioProcessingEvent) => {
        const input = event.inputBuffer.getChannelData(0);
        const copy = new Float32Array(input.length);
        let sumSquares = 0;
        for (let i = 0; i < input.length; i += 1) {
          const value = input[i];
          copy[i] = value;
          sumSquares += value * value;
        }
        chunks.push(copy);
        if (onLevel) {
          try {
            onLevel(input.length > 0 ? Math.sqrt(sumSquares / input.length) : 0);
          } catch {}
        }
      };

      source.connect(processor);
      processor.connect(audioContext.destination);

      this.stream = stream;
      this.audioContext = audioContext;
      this.source = source;
      this.processor = processor;
      this.chunks = chunks;
      this.sampleRate = audioContext.sampleRate;
      this.recording = true;
    } catch (err) {
      stream.getTracks().forEach((track) => track.stop());
      throw mapMicrophoneError(err);
    }
  }

  async stop(): Promise<{ wavBase64: string; durationSec: number }> {
    if (!this.recording) {
      throw new Error("当前未在录音，无法停止");
    }

    const chunks = this.chunks;
    const sourceRate = this.sampleRate;
    this.recording = false;

    await this.releaseAsync();

    let totalLength = 0;
    for (const chunk of chunks) totalLength += chunk.length;
    const durationSec = sourceRate > 0 ? totalLength / sourceRate : 0;

    if (durationSec < MIN_DURATION_SEC) {
      throw new Error("录音时间太短，请按住或说话后再停止");
    }

    const merged = new Float32Array(totalLength);
    let offset = 0;
    for (const chunk of chunks) {
      merged.set(chunk, offset);
      offset += chunk.length;
    }

    const resampled = resampleLinear(merged, sourceRate, TARGET_SAMPLE_RATE);
    const wavBytes = encodeWavPcm16(resampled, TARGET_SAMPLE_RATE);
    return { wavBase64: bytesToBase64(wavBytes), durationSec };
  }

  cancel(): void {
    try {
      this.recording = false;
      this.chunks = [];
      void this.releaseAsync().catch(() => {});
    } catch {}
  }

  isRecording(): boolean {
    return this.recording;
  }

  private cleanupResources(): void {
    const processor = this.processor;
    if (processor) {
      processor.onaudioprocess = null;
      try {
        processor.disconnect();
      } catch {}
    }
    const source = this.source;
    if (source) {
      try {
        source.disconnect();
      } catch {}
    }
    if (this.stream) {
      for (const track of this.stream.getTracks()) {
        try {
          track.stop();
        } catch {}
      }
    }

    this.stream = null;
    this.processor = null;
    this.source = null;
    this.chunks = [];
  }

  private async releaseAsync(): Promise<void> {
    const context = this.audioContext;
    this.audioContext = null;
    this.cleanupResources();
    if (context && context.state !== "closed") {
      try {
        await context.close();
      } catch {}
    }
  }
}
