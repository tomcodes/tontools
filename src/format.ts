export function formatDuration(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  const mm = String(m).padStart(2, "0");
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${m}:${ss}`;
}

export function noteName(pitch: number): string {
  const names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
  return `${names[pitch % 12]}${Math.floor(pitch / 12) - 1}`;
}

/** A note typed by name ("C4", "c#4", "Db4", "C-1"; 60 = C4) or as a MIDI number; null when it is neither or
 * falls outside 0..127. */
export function parseNote(text: string): number | null {
  const t = text.trim();
  if (/^\d{1,3}$/.test(t)) {
    const n = Number(t);
    return n <= 127 ? n : null;
  }
  const m = /^([a-g])\s*([#b♯♭]?)\s*(-?\d{1,2})$/i.exec(t);
  if (!m) return null;
  const base = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 }[m[1].toLowerCase() as "c"];
  const shift = m[2] === "#" || m[2] === "♯" ? 1 : m[2] === "b" || m[2] === "♭" ? -1 : 0;
  const n = (Number(m[3]) + 1) * 12 + base + shift;
  return n >= 0 && n <= 127 ? n : null;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1e6) return `${(bytes / 1e3).toFixed(0)} kB`;
  if (bytes < 1e9) return `${(bytes / 1e6).toFixed(1)} MB`;
  return `${(bytes / 1e9).toFixed(2)} GB`;
}

/** The folder / file name the backend makes of a multi-sample name (`slice::sanitize_name`): spaces kept, characters
 *  exFAT and Windows refuse dropped, whitespace runs as one space, trailing dots removed. */
export function safeFileName(name: string): string {
  return name
    .replace(/\s+/g, " ")
    .replace(/[\/\\:*?"<>|\p{Cc}]/gu, "")
    .replace(/ +/g, " ")
    .trim()
    .replace(/[. ]+$/, "");
}
