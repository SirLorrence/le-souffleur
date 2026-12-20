/* tslint:disable */
/* eslint-disable */

/**
 * HTML-source candidates for an arXiv URL, best first (server path only —
 * the ar5iv entry has no CORS headers and is unreachable from a browser).
 */
export function arxiv_candidates(url: string): string[];

/**
 * Canonical arXiv HTML URL for an abs/pdf/html link, or undefined.
 */
export function arxiv_html_url(url: string): string | undefined;

/**
 * Encode float samples as a PCM 16-bit mono WAV (44-byte header).
 */
export function encode_pcm16_wav(samples: Float32Array | number[], sample_rate: number): Uint8Array;

/**
 * Turn an HTML document into the reader's `{title, language, segments,
 * outline}` JSON. Errors (e.g. nothing readable extracted) reject with a
 * string message.
 */
export function extract_html(html: string, source_url?: string | null): string;

/**
 * Plain-text path: same JSON shape as `extract_html`, for pasted text with
 * no markup.
 */
export function extract_text(text: string): string;

/**
 * Normalise to -20 dBFS RMS with a hard peak ceiling (same rule as the
 * server). Returns the normalised samples; gain of 1.0 for silence.
 */
export function normalize_loudness(samples: Float32Array | number[]): Float32Array;

/**
 * JS `/\s+/`-equivalent word split. Returns a JSON array of the words.
 */
export function split_words(text: string): string;

/**
 * Syllable-weighted per-word `(start, end)` schedule for `text` over
 * `duration` seconds. Returns a JSON array of `[start, end]` pairs, or
 * `"null"` when there is nothing to schedule. Words are split with the same
 * whitespace rules as the server.
 */
export function syllable_schedule(text: string, duration: number): string;

/**
 * Map each token to its word index. `input` is JSON:
 * `{"ids": [...i64], "space_id": i64, "has_alnum": [bool, ...]}`.
 * Returns a JSON array of `number|null` (same length as `ids`), or `"null"`
 * when the token stream cannot be aligned to the words.
 */
export function word_map(input: string): string;

/**
 * Fill gaps and convert sample spans to seconds. `input` is JSON:
 * `{"spans": [[start, end] | null, ...], "audio_len": usize, "sample_rate": f64}`.
 * Returns a JSON array of `[start, end]` in seconds.
 */
export function word_spans_to_timings(input: string): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly arxiv_candidates: (a: number, b: number) => [number, number];
    readonly arxiv_html_url: (a: number, b: number) => [number, number];
    readonly encode_pcm16_wav: (a: number, b: number, c: number) => [number, number];
    readonly extract_html: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly extract_text: (a: number, b: number) => [number, number, number, number];
    readonly normalize_loudness: (a: number, b: number) => [number, number];
    readonly split_words: (a: number, b: number) => [number, number];
    readonly syllable_schedule: (a: number, b: number, c: number) => [number, number];
    readonly word_map: (a: number, b: number) => [number, number, number, number];
    readonly word_spans_to_timings: (a: number, b: number) => [number, number, number, number];
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
