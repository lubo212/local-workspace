import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { UI_COPY, type VoiceSurface } from "@goosefs/types";
import { api } from "../api/client";
import { mergeDraft } from "./pcm";
import { startRecorder, type RecorderHandle } from "./recorder";

type Options = {
  surface: VoiceSurface;
  draft: string;
  onDraftChange: (value: string) => void;
  disabled: boolean;
  inputRef: RefObject<HTMLTextAreaElement | null>;
};

const KNOWN_VOICE_ERRORS = new Set<string>([
  UI_COPY.qaMicDenied,
  UI_COPY.qaVoiceUnconfigured,
  UI_COPY.qaVoiceFailed,
  UI_COPY.qaVoiceInsecure,
  UI_COPY.qaVoiceTooShort,
  "没有录到声音",
  "音频格式不合法",
  "单次听写不能超过 60 秒",
  "没有识别出文字",
]);

function voiceMessage(err: unknown, fallback: string): string {
  if (!(err instanceof Error)) return fallback;
  const message = err.message.trim();
  if (!message) return fallback;
  if (KNOWN_VOICE_ERRORS.has(message)) return message;
  if (message.includes("还没有配置太极令牌")) return UI_COPY.qaVoiceUnconfigured;
  if (/[\u4e00-\u9fff]/.test(message)) return message;
  return fallback;
}

export function useVoiceDictation({ surface, draft, onDraftChange, disabled, inputRef }: Options) {
  const recorderRef = useRef<RecorderHandle | null>(null);
  const confirmingRef = useRef(false);
  const sessionRef = useRef(0);
  const draftRef = useRef(draft);
  const baselineRef = useRef<string | null>(null);
  const confirmRef = useRef<() => Promise<void>>(async () => undefined);
  draftRef.current = draft;

  const [recording, setRecording] = useState(false);
  const [recognizing, setRecognizing] = useState(false);
  const [analyser, setAnalyser] = useState<AnalyserNode | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [focusNonce, setFocusNonce] = useState(0);

  const active = recording || recognizing;

  const releaseRecorder = useCallback(() => {
    recorderRef.current?.cancel();
    recorderRef.current = null;
    setAnalyser(null);
  }, []);

  const cancel = useCallback(() => {
    sessionRef.current += 1;
    confirmingRef.current = false;
    releaseRecorder();
    setRecording(false);
    setRecognizing(false);
  }, [releaseRecorder]);

  const confirm = useCallback(async () => {
    const handle = recorderRef.current;
    if (!handle || confirmingRef.current) return;
    confirmingRef.current = true;
    const session = sessionRef.current;
    setRecognizing(true);
    setError(null);
    try {
      const pcm = await handle.stop();
      if (session !== sessionRef.current) return;
      recorderRef.current = null;
      setAnalyser(null);
      const result = await api.recognizeVoice(pcm);
      if (session !== sessionRef.current) return;
      const text = result.text.trim();
      if (!text) {
        throw new Error(UI_COPY.qaVoiceFailed);
      }
      const next = mergeDraft(draftRef.current, text);
      onDraftChange(next);
      baselineRef.current = next;
      setRecording(false);
      setFocusNonce((value) => value + 1);
    } catch (err) {
      if (session !== sessionRef.current) return;
      releaseRecorder();
      setRecording(false);
      setError(voiceMessage(err, UI_COPY.qaVoiceFailed));
    } finally {
      if (session === sessionRef.current) {
        setRecognizing(false);
        confirmingRef.current = false;
      }
    }
  }, [onDraftChange, releaseRecorder]);

  confirmRef.current = confirm;

  const start = useCallback(async () => {
    if (disabled || recording || recognizing || confirmingRef.current) return;
    setError(null);
    try {
      const status = await api.voiceStatus();
      if (!status.configured) {
        setError(UI_COPY.qaVoiceUnconfigured);
        return;
      }
      const handle = await startRecorder(status.maxSeconds || 60, () => {
        if (!confirmingRef.current) void confirmRef.current();
      });
      recorderRef.current = handle;
      setAnalyser(handle.analyser);
      setRecording(true);
    } catch (err) {
      releaseRecorder();
      setRecording(false);
      setError(voiceMessage(err, UI_COPY.qaVoiceFailed));
    }
  }, [disabled, recording, recognizing, releaseRecorder]);

  const afterSuccessfulSend = useCallback(async (draftAtSend: string, sentText: string) => {
    const baseline = baselineRef.current;
    baselineRef.current = null;
    if (!baseline || baseline === draftAtSend) return;
    try {
      await api.recordVoiceCorrections({
        asrText: baseline,
        finalText: sentText,
        surface,
      });
    } catch {
      setError(UI_COPY.qaVoiceCorrectionFailed);
    }
  }, [surface]);

  useEffect(() => {
    if (!focusNonce) return;
    inputRef.current?.focus();
  }, [focusNonce, inputRef]);

  useEffect(() => () => {
    sessionRef.current += 1;
    recorderRef.current?.cancel();
    recorderRef.current = null;
  }, []);

  return {
    recording,
    recognizing,
    analyser,
    error,
    active,
    start,
    cancel,
    confirm,
    afterSuccessfulSend,
  };
}
