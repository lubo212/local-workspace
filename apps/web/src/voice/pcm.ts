const TARGET_RATE = 16000;

const LEADING_PUNCT = /^[\s，。！？、,.!?;；:：…—\-]/;
const ASCII_WORD = /[A-Za-z0-9]/;

export function mergeDraft(draft: string, text: string): string {
  const next = text.trim();
  if (!next) return draft;
  if (!draft) return next;
  if (/\s$/.test(draft) || LEADING_PUNCT.test(next)) return `${draft}${next}`;
  if (ASCII_WORD.test(draft.slice(-1)) && ASCII_WORD.test(next[0] ?? "")) {
    return `${draft} ${next}`;
  }
  return `${draft}${next}`;
}

export function downsampleToPcm16(input: Float32Array, inputRate: number): ArrayBuffer {
  if (inputRate === TARGET_RATE) return floatToPcm16(input);
  const ratio = inputRate / TARGET_RATE;
  const length = Math.max(1, Math.round(input.length / ratio));
  const sampled = new Float32Array(length);
  for (let i = 0; i < length; i += 1) {
    const start = Math.floor(i * ratio);
    const end = Math.min(input.length, Math.floor((i + 1) * ratio));
    let sum = 0;
    let count = 0;
    for (let j = start; j < end; j += 1) {
      sum += input[j] ?? 0;
      count += 1;
    }
    sampled[i] = count ? sum / count : (input[start] ?? 0);
  }
  return floatToPcm16(sampled);
}

function floatToPcm16(input: Float32Array): ArrayBuffer {
  const buffer = new ArrayBuffer(input.length * 2);
  const view = new DataView(buffer);
  for (let i = 0; i < input.length; i += 1) {
    const sample = Math.max(-1, Math.min(1, input[i] ?? 0));
    view.setInt16(i * 2, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
  }
  return buffer;
}

export function concatFloat32(chunks: Float32Array[]): Float32Array {
  const total = chunks.reduce((sum, chunk) => sum + chunk.length, 0);
  const out = new Float32Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

export const PCM_SAMPLE_RATE = TARGET_RATE;
export const MIN_RECORD_SECONDS = 0.25;
