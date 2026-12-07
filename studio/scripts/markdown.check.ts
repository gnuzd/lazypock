// Self-check for the markdown previewer: `bun scripts/markdown.check.ts`.
import { toHtml } from "../src/lib/utils/markdown.ts";

const cases: [string, string][] = [
  ["<img src=x onerror=alert(1)>", "<p>&lt;img src=x onerror=alert(1)&gt;</p>"],
  ["**bold** and `code`", "<p><strong>bold</strong> and <code>code</code></p>"],
  ["_no_ *yes*", "<p>_no_ <em>yes</em></p>"],
  ["# Title", "<h1>Title</h1>"],
  ["## Title", "<h2>Title</h2>"],
  ["- one\n- two", "<ul><li>one</li><li>two</li></ul>"],
  ["1. one\n2. two", "<ol><li>one</li><li>two</li></ol>"],
  ["```\n**x**\n```", "<pre><code>**x**</code></pre>"],
  ["[site](https://example.com)", '<p><a href="https://example.com" rel="noreferrer">site</a></p>'],
  ["[js](javascript:alert(1))", "<p>[js](javascript:alert(1))</p>"],
  ["", ""],
];

let failed = 0;
for (const [input, expected] of cases) {
  const actual = toHtml(input);
  if (actual !== expected) {
    failed += 1;
    console.error(`FAIL ${JSON.stringify(input)}\n  expected ${JSON.stringify(expected)}\n  actual   ${JSON.stringify(actual)}`);
  }
}
if (failed > 0) throw new Error(`${failed} markdown case(s) failed`);
console.log(`markdown ok (${cases.length} cases)`);
