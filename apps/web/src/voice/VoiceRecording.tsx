import { useEffect, useRef, useState } from "react";
import { Check, X } from "lucide-react";
import { UI_COPY } from "@goosefs/types";

type VoiceRecordingProps = {
  analyser: AnalyserNode | null;
  recognizing: boolean;
  onCancel: () => void;
  onConfirm: () => void;
};

function formatTime(total: number): string {
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${seconds.toString().padStart(2, "0")}`;
}

function waveColor(): string {
  const value = getComputedStyle(document.documentElement).getPropertyValue("--text-primary").trim();
  return value || "#171717";
}

export default function VoiceRecording({ analyser, recognizing, onCancel, onConfirm }: VoiceRecordingProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [seconds, setSeconds] = useState(0);

  useEffect(() => {
    const timer = window.setInterval(() => setSeconds((value) => value + 1), 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onCancel]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !analyser) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const data = new Uint8Array(analyser.fftSize);
    let frame = 0;
    const draw = () => {
      analyser.getByteTimeDomainData(data);
      const { width, height } = canvas;
      ctx.clearRect(0, 0, width, height);
      ctx.strokeStyle = waveColor();
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      for (let i = 0; i < data.length; i += 1) {
        const x = (i / (data.length - 1)) * width;
        const y = ((data[i] ?? 128) / 255) * height;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      frame = window.requestAnimationFrame(draw);
    };
    frame = window.requestAnimationFrame(draw);
    return () => window.cancelAnimationFrame(frame);
  }, [analyser]);

  return (
    <div className="qa-voice-bar" role="group" aria-label="正在听写">
      <button type="button" className="qa-voice-cancel" aria-label={UI_COPY.qaMicCancel} onClick={onCancel}>
        <X size={16} />
      </button>
      <canvas ref={canvasRef} className="qa-voice-wave" width={220} height={28} aria-hidden />
      <span className="qa-voice-time">{recognizing ? UI_COPY.qaRecognizing : formatTime(seconds)}</span>
      <button
        type="button"
        className="qa-voice-confirm"
        aria-label={UI_COPY.qaMicConfirm}
        disabled={recognizing}
        onClick={onConfirm}
      >
        <Check size={16} />
      </button>
    </div>
  );
}
