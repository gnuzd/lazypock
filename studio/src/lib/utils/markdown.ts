/** Markdown in, HTML out. Deliberately small: headings, lists, quotes, fences
 *  and four inline marks — enough to preview what the studio's editor writes.
 *  Everything is escaped first, so stored text can never inject markup. */

const ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

const escape = (text: string) => text.replace(/[&<>"']/g, (char) => ESCAPES[char]);

function inline(text: string, origin: string): string {
  return escape(text)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/\*([^*]+)\*/g, "<em>$1</em>")
    // Images first: `![alt](url)` also looks like a link.
    .replace(/!\[([^\]]*)\]\(([^\s)]+)\)/g, '<img src="$2" alt="$1" loading="lazy">')
    .replace(
      /\[([^\]]+)\]\((https?:\/\/[^\s)]+|\/[^\s)]*)\)/g,
      '<a href="$2" rel="noreferrer">$1</a>',
    )
    .replace(/src="(\/[^"\s]+)"/g, (_match, path: string) => `src="${origin}${path}"`);
}

const FENCE = /^\s*```/;
const HEADING = /^(#{1,4})\s+(.*)$/;
const BULLET = /^\s*[-*+]\s+/;
const NUMBERED = /^\s*\d+[.)]\s+/;
const QUOTE = /^\s*>\s?/;

export function toHtml(markdown: string, origin = ""): string {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const out: string[] = [];
  let list: "ul" | "ol" | null = null;
  const closeList = () => {
    if (list) out.push(`</${list}>`);
    list = null;
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];

    if (FENCE.test(line)) {
      closeList();
      const body: string[] = [];
      for (i++; i < lines.length && !FENCE.test(lines[i]); i++) body.push(lines[i]);
      out.push(`<pre><code>${escape(body.join("\n"))}</code></pre>`);
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      closeList();
      const level = heading[1].length;
      out.push(`<h${level}>${inline(heading[2], origin)}</h${level}>`);
      continue;
    }

    if (line.trim() === "") {
      closeList();
      continue;
    }

    if (BULLET.test(line) || NUMBERED.test(line)) {
      const kind = BULLET.test(line) ? "ul" : "ol";
      if (list !== kind) {
        closeList();
        out.push(`<${kind}>`);
        list = kind;
      }
      out.push(`<li>${inline(line.replace(BULLET, "").replace(NUMBERED, ""), origin)}</li>`);
      continue;
    }

    closeList();
    if (QUOTE.test(line)) {
      out.push(`<blockquote>${inline(line.replace(QUOTE, ""), origin)}</blockquote>`);
      continue;
    }
    out.push(`<p>${inline(line, origin)}</p>`);
  }

  closeList();
  return out.join("");
}
