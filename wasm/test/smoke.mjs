// Smoke test for the wasm32 build of the extraction pipeline.
//
// Prereq: cd wasm && wasm-pack build --target nodejs --release
// Run:    node wasm/test/smoke.mjs
//
// Imports the nodejs-target build output and asserts on real extracted JSON:
// the HTML path produces the reader's {title, language, segments, outline}
// shape, and the plain-text path works too.

import { createRequire } from "node:module";
import assert from "node:assert/strict";

const require = createRequire(import.meta.url);
const mod = require("../pkg/souffleur_wasm.js");

assert.equal(typeof mod.extract_html, "function", "extract_html export missing");
assert.equal(typeof mod.extract_text, "function", "extract_text export missing");

// --- HTML path -----------------------------------------------------------

const html = `<html><head><title>Test Article</title></head><body><article>
<h1>Test Article</h1>
<p>First sentence here. Second sentence follows.</p>
<h2>Section One</h2>
<p>Body with citation [12] and a link text here.</p>
<h2>References</h2>
<p>Dropped body.</p>
</article></body></html>`;

const raw = mod.extract_html(html, "https://example.com/article");
const result = JSON.parse(raw);

assert.equal(result.title, "Test Article");
assert.equal(result.language, "en");
assert.ok(Array.isArray(result.segments), "segments is an array");
assert.ok(result.segments.length > 0, "segments is non-empty");

// Sentence splitting works: the first paragraph yields two segments.
assert.equal(result.segments[0].text, "First sentence here.");
assert.equal(result.segments[1].text, "Second sentence follows.");

// The References heading stops segmentation (its body is gone).
assert.ok(
  result.segments.every((s) => s.text !== "Dropped body."),
  "References body must be dropped"
);

// Outline: the leading H1 is the title, later headings become sections.
assert.equal(result.outline.length, 1);
assert.equal(result.outline[0].title, "Section One");
assert.equal(result.outline[0].sectionIndex, 1);

// Section indices follow the outline.
assert.equal(result.segments[0].sectionIndex, 0);
assert.equal(result.segments[2].sectionIndex, 1);

// Empty HTML is rejected with the endpoint's error message.
assert.throws(
  () => mod.extract_html("", null),
  /Could not extract readable content from the page\./
);

// --- Plain-text path ------------------------------------------------------

const textRaw = mod.extract_text("Hello world. This is plain text.");
const textResult = JSON.parse(textRaw);

assert.equal(textResult.title, "Hello world. This is plain text.");
assert.equal(textResult.segments.length, 2);
assert.equal(textResult.segments[0].text, "Hello world.");
assert.equal(textResult.segments[1].text, "This is plain text.");

console.log("OK");