// Quick Open: fuzzy matching and ranking of notes (QO-01, QO-02).

import { naturalCompare, stem, withoutExtension } from "./paths";

export interface FuzzyResult {
  score: number;
  /** Offsets in the candidate that matched, for highlighting (code points, as from `Array.from`). */
  indices: number[];
}

const IMPOSSIBLE = -(2 ** 40);
const NON_ASCII = /[^\x00-\x7f]/;

function isLowercase(c: string): boolean {
  const code = c.charCodeAt(0);
  if (code < 128) return code >= 97 && code <= 122;
  return /\p{Lowercase}/u.test(c);
}
function isUppercase(c: string): boolean {
  const code = c.charCodeAt(0);
  if (code < 128) return code >= 65 && code <= 90;
  return /\p{Uppercase}/u.test(c);
}
function isLetter(c: string): boolean {
  const code = c.charCodeAt(0);
  if (code < 128) return (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
  return /\p{Alphabetic}/u.test(c);
}

// Reusable flat DP scratch buffers (grown on demand) to avoid 2D array allocations per candidate.
let bestBuf = new Float64Array(1024);
let fromBuf = new Int32Array(1024);

function ensureBuffers(size: number) {
  if (size > bestBuf.length) {
    const next = Math.max(size, bestBuf.length * 2);
    bestBuf = new Float64Array(next);
    fromBuf = new Int32Array(next);
  }
}

interface PreparedNeedle {
  chars: string[];
  ascii: boolean;
  joined: string;
}

function prepareNeedle(query: string): PreparedNeedle {
  const ascii = !NON_ASCII.test(query);
  if (ascii) {
    const chars: string[] = [];
    for (let i = 0; i < query.length; i++) {
      const code = query.charCodeAt(i);
      if (code === 32 || (code >= 9 && code <= 13)) continue;
      chars.push(code >= 65 && code <= 90 ? String.fromCharCode(code + 32) : query[i]!);
    }
    return { chars, ascii: true, joined: chars.join("") };
  }
  const chars = Array.from(query).filter((c) => !/\s/u.test(c)).map((c) => c.toLowerCase());
  return { chars, ascii: false, joined: chars.join("") };
}

function fuzzyMatchPrepared(prepared: PreparedNeedle, candidate: string): FuzzyResult | null {
  const needle = prepared.chars;
  const n = needle.length;
  if (n === 0) return { score: 0, indices: [] };

  // Zero-allocation ASCII subsequence reject before allocating any character arrays.
  if (prepared.ascii && !NON_ASCII.test(candidate)) {
    const m = candidate.length;
    if (n > m) return null;
    const lower = candidate.toLowerCase();
    let probe = 0;
    const joined = prepared.joined;
    for (let j = 0; j < m && probe < n; j++) {
      if (lower.charCodeAt(j) === joined.charCodeAt(probe)) probe++;
    }
    if (probe !== n) return null;
    return scoreDp(needle, candidate, lower, m);
  }

  const original = Array.from(candidate);
  const m = original.length;
  if (n > m) return null;
  const haystack = original.map((c) => c.toLowerCase());
  let probe = 0;
  for (let j = 0; j < m && probe < n; j++) if (haystack[j] === needle[probe]) probe++;
  if (probe !== n) return null;
  return scoreDp(needle, original, haystack, m);
}

function scoreDp(needle: readonly string[], original: string | readonly string[], haystack: string | readonly string[], m: number): FuzzyResult | null {
  const n = needle.length;
  const total = n * m;
  ensureBuffers(total);
  const best = bestBuf;
  const from = fromBuf;
  best.fill(IMPOSSIBLE, 0, total);
  from.fill(-1, 0, total);

  const bonus = (j: number): number => {
    if (j === 0) return 12;
    const previous = original[j - 1]!;
    const current = original[j]!;
    if (previous === " " || previous === "-" || previous === "_" || previous === "/" || previous === ".") return 10;
    if (isLowercase(previous) && isUppercase(current)) return 8;
    if (!isLetter(previous) && isLetter(current)) return 6;
    return 0;
  };

  const n0 = needle[0]!;
  for (let j = 0; j < m; j++) {
    if (haystack[j] === n0) best[j] = 1 + bonus(j) - Math.min(j, 8);
  }
  for (let i = 1; i < n; i++) {
    const prevOff = (i - 1) * m;
    const rowOff = i * m;
    const ni = needle[i]!;
    let runningBest = IMPOSSIBLE;
    let runningIndex = -1;
    for (let j = i; j < m; j++) {
      if (j >= 2 && best[prevOff + j - 2]! > runningBest) {
        runningBest = best[prevOff + j - 2]!;
        runningIndex = j - 2;
      }
      if (haystack[j] !== ni) continue;
      const prevAdj = best[prevOff + j - 1]!;
      const consecutive = prevAdj > IMPOSSIBLE ? prevAdj + 8 : IMPOSSIBLE;
      const gapped = runningBest > IMPOSSIBLE ? runningBest - 2 : IMPOSSIBLE;
      if (consecutive >= gapped && consecutive > IMPOSSIBLE) {
        best[rowOff + j] = consecutive + 1 + bonus(j);
        from[rowOff + j] = j - 1;
      } else if (gapped > IMPOSSIBLE) {
        best[rowOff + j] = gapped + 1 + bonus(j);
        from[rowOff + j] = runningIndex;
      }
    }
  }

  const lastOff = (n - 1) * m;
  let end = 0;
  for (let j = 1; j < m; j++) if (best[lastOff + j]! > best[lastOff + end]!) end = j;
  const endScore = best[lastOff + end]!;
  if (!(endScore > IMPOSSIBLE)) return null;
  const indices = new Array<number>(n);
  let j = end;
  for (let i = n - 1; i >= 0; i--) {
    indices[i] = j;
    if (i > 0) j = from[i * m + j]!;
  }
  return { score: endScore * 4 - m, indices };
}

/**
 * Subsequence fuzzy matching: every query character must appear in order
 * (case-insensitive, whitespace in the query ignored). Matches at word
 * starts and runs of consecutive characters score higher; shorter
 * candidates win ties. Null if the query isn't a subsequence.
 */
export function fuzzyMatch(query: string, candidate: string): FuzzyResult | null {
  return fuzzyMatchPrepared(prepareNeedle(query), candidate);
}

export interface QuickOpenNote {
  path: string;
  aliases: string[];
  tags: string[];
}

export type QuickOpenField = { kind: "title" } | { kind: "alias"; alias: string } | { kind: "path" };

export interface QuickOpenHit {
  path: string;
  field: QuickOpenField;
  indices: number[];
  score: number;
}

const trimSpaces = (text: string) => text.replace(/^[\t\p{Zs}]+|[\t\p{Zs}]+$/gu, "");

function ranked(a: QuickOpenHit, b: QuickOpenHit): number {
  return b.score - a.score || naturalCompare(a.path, b.path);
}

/**
 * Ranks notes for the quick open palette. `recent` lists recently opened
 * paths, most recent first; they rank higher.
 * - "kyb" fuzzy-matches titles, then aliases, then paths (without extension).
 * - "#tag" lists notes with that tag (or a nested tag under it); "#" alone, every tagged note.
 * - An empty query lists recent notes.
 */
export function quickOpenSearch(notes: QuickOpenNote[], recent: string[], query: string, limit = 50): QuickOpenHit[] {
  const recentBonus = new Map<string, number>();
  for (let i = 0; i < recent.length; i++) {
    const bonus = Math.max(0, 20 - i * 2);
    if (bonus > 0 && !recentBonus.has(recent[i]!)) recentBonus.set(recent[i]!, bonus);
  }
  const recencyBonus = (path: string) => recentBonus.get(path) ?? 0;

  const trimmed = trimSpaces(query);
  if (trimmed === "") {
    const known = new Set(notes.map((note) => note.path));
    return recent
      .filter((path) => known.has(path))
      .slice(0, limit)
      .map((path) => ({ path, field: { kind: "title" }, indices: [], score: 0 }));
  }
  if (trimmed.startsWith("#")) {
    const tag = trimmed.slice(1).toLowerCase();
    return notes
      .filter((note) => note.tags.some((t) => tag === "" || t.toLowerCase() === tag || t.toLowerCase().startsWith(tag + "/")))
      .map((note): QuickOpenHit => ({ path: note.path, field: { kind: "title" }, indices: [], score: recencyBonus(note.path) }))
      .sort(ranked)
      .slice(0, limit);
  }

  const prepared = prepareNeedle(trimmed);
  const hits: QuickOpenHit[] = [];
  for (const note of notes) {
    let winner: QuickOpenHit | null = null;
    const title = fuzzyMatchPrepared(prepared, stem(note.path));
    if (title) winner = { path: note.path, field: { kind: "title" }, indices: title.indices, score: title.score + 40 };
    for (const alias of note.aliases) {
      const match = fuzzyMatchPrepared(prepared, alias);
      if (match && (winner === null || match.score + 20 > winner.score)) {
        winner = { path: note.path, field: { kind: "alias", alias }, indices: match.indices, score: match.score + 20 };
      }
    }
    if (winner === null) {
      const match = fuzzyMatchPrepared(prepared, withoutExtension(note.path));
      if (match) winner = { path: note.path, field: { kind: "path" }, indices: match.indices, score: match.score };
    }
    if (winner) {
      winner.score += recencyBonus(note.path);
      hits.push(winner);
    }
  }
  return hits.sort(ranked).slice(0, limit);
}
