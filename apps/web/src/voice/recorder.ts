import { UI_COPY } from "@goosefs/types";
import { concatFloat32, downsampleToPcm16, MIN_RECORD_SECONDS } from "./pcm";

export type RecorderHandle = {
  stop: () => Promise<ArrayBuffer>;
  cancel: () => void;
  analyser: AnalyserNode;
};

function permissionDenied(err: unknown): boolean {
  if (!err || typeof err !== "object") return false;
  const name = "name" in err ? String(err.name) : "";
  const message = "message" in err ? String(err.message) : "";
  return (
    name === "NotAllowedError" ||
    name === "PermissionDeniedError" ||
    name === "SecurityError" ||
    /Permission|NotAllowed|denied/i.test(message)
  );
}

export async function startRecorder(maxSeconds: number, onLimit: () => void): Promise<RecorderHandle> {
  if (!window.isSecureContext) {
    throw new Error(UI_COPY.qaVoiceInsecure);
  }
  if (!navigator.mediaDevices?.getUserMedia) {
    throw new Error(UI_COPY.qaVoiceFailed);
  }

  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
    });
  } catch (err) {
    if (permissionDenied(err)) throw new Error(UI_COPY.qaMicDenied);
    throw new Error(UI_COPY.qaVoiceFailed);
  }

  const context = new AudioContext();
  if (context.state === "suspended") {
    await context.resume();
  }
  const sampleRate = context.sampleRate;
  const source = context.createMediaStreamSource(stream);
  const analyser = context.createAnalyser();
  analyser.fftSize = 256;
  source.connect(analyser);
  const processor = context.createScriptProcessor(4096, 1, 1);
  const mute = context.createGain();
  mute.gain.value = 0;
  const chunks: Float32Array[] = [];
  let stopped = false;
  processor.onaudioprocess = (event) => {
    if (stopped) return;
    chunks.push(new Float32Array(event.inputBuffer.getChannelData(0)));
  };
  source.connect(processor);
  processor.connect(mute);
  mute.connect(context.destination);

  const limit = window.setTimeout(() => {
    onLimit();
  }, Math.max(1, maxSeconds) * 1000);

  const cleanup = () => {
    if (stopped) return;
    stopped = true;
    window.clearTimeout(limit);
    processor.onaudioprocess = null;
    processor.disconnect();
    mute.disconnect();
    source.disconnect();
    analyser.disconnect();
    stream.getTracks().forEach((track) => track.stop());
    void context.close();
  };

  return {
    analyser,
    cancel: cleanup,
    stop: async () => {
      cleanup();
      const samples = concatFloat32(chunks);
      if (samples.length < sampleRate * MIN_RECORD_SECONDS) {
        throw new Error(UI_COPY.qaVoiceTooShort);
      }
      return downsampleToPcm16(samples, sampleRate);
    },
  };
}
