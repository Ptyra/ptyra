// Builds the site into dist/: the landing page, one HTML page per docs/*.md,
// the raw Markdown beside each page, sitemap.xml, robots.txt, llms.txt and llms-full.txt.
// SITE_URL sets the public address used in canonical links and the sitemap.
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Marked } from "marked";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "dist");
const site = (process.env.SITE_URL ?? "https://ptyra.com").replace(/\/$/, "");
const repo = "https://github.com/Ptyra/ptyra";
const today = new Date().toISOString().slice(0, 10);

// Page order in the sidebar, llms.txt and llms-full.txt.
const order = ["index", "desktop-app", "telegram", "slack", "agents", "terminal", "api", "extensions", "faq"];

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const slug = (s) => s.toLowerCase().replace(/<[^>]+>|&#39;/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

// Each page starts with "# Title" and then a "> description" line.
function parse(name) {
  const md = readFileSync(join(here, "docs", `${name}.md`), "utf8");
  const title = md.match(/^# (.+)$/m)[1];
  const description = md.match(/^> (.+)$/m)[1];
  const body = md.replace(/^# .+\n+> .+\n+/, "");
  return { name, title, description, md, body };
}

function render(body) {
  const toc = [];
  const marked = new Marked({
    renderer: {
      image({ href, title, text }) {
        const img = `<img src="${href}" alt="${esc(text)}" loading="lazy" decoding="async">`;
        return title ? `<figure>${img}<figcaption>${esc(title)}</figcaption></figure>` : img;
      },
      heading({ tokens, depth }) {
        const text = this.parser.parseInline(tokens);
        const id = slug(text);
        if (depth === 2) toc.push({ id, text });
        return `<h${depth} id="${id}"><a class="anchor" href="#${id}">${text}</a></h${depth}>\n`;
      },
    },
  });
  return { html: marked.parse(body), toc };
}

const pages = order.map(parse);
const href = (p) => (p.name === "index" ? "./" : `${p.name}.html`);
const url = (p) => `${site}/docs/${p.name === "index" ? "" : `${p.name}.html`}`;

function page(p) {
  const { html, toc } = render(p.body);
  const nav = pages
    .map((q) => `<a href="${href(q)}"${q === p ? ' aria-current="page"' : ""}>${esc(q.title)}</a>`)
    .join("\n      ");
  const onPage = toc.length
    ? `<nav class="toc" aria-label="On this page"><p>On this page</p>${toc.map((t) => `<a href="#${t.id}">${t.text}</a>`).join("")}</nav>`
    : "";
  const i = pages.indexOf(p);
  const next = pages[i + 1];
  const ld = {
    "@context": "https://schema.org",
    "@graph": [
      {
        "@type": "TechArticle",
        headline: p.title,
        description: p.description,
        url: url(p),
        dateModified: today,
        author: { "@type": "Person", name: "Michael Chau", url: "https://chaumichael.com" },
        about: { "@type": "SoftwareApplication", name: "ptyra", url: `${site}/` },
        publisher: { "@type": "Organization", name: "ptyra", url: `${site}/` },
      },
      {
        "@type": "BreadcrumbList",
        itemListElement: [
          { "@type": "ListItem", position: 1, name: "ptyra", item: `${site}/` },
          { "@type": "ListItem", position: 2, name: "Docs", item: `${site}/docs/` },
          ...(p.name === "index" ? [] : [{ "@type": "ListItem", position: 3, name: p.title, item: url(p) }]),
        ],
      },
    ],
  };
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(p.title)} - ptyra docs</title>
<meta name="description" content="${esc(p.description)}">
<link rel="canonical" href="${url(p)}">
<link rel="alternate" type="text/markdown" href="${p.name}.md" title="This page as Markdown">
<meta property="og:type" content="article">
<meta property="og:site_name" content="ptyra">
<meta property="og:title" content="${esc(p.title)} - ptyra docs">
<meta property="og:description" content="${esc(p.description)}">
<meta property="og:url" content="${url(p)}">
<meta property="og:image" content="${site}/og.png">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="../favicon.svg" type="image/svg+xml">
<link rel="icon" href="../icon-32.png" sizes="32x32">
<link rel="apple-touch-icon" href="../apple-touch-icon.png">
<meta name="author" content="Michael Chau">
<meta name="theme-color" content="#0b1020">
<link rel="stylesheet" href="../docs.css">
<script type="application/ld+json">${JSON.stringify(ld)}</script>
</head>
<body>
<a class="skip" href="#content">Skip to content</a>
<header class="top">
  <a href="../" aria-label="ptyra home"><img src="../lockup.svg" alt="ptyra" height="32"></a>
  <nav><a href="./" aria-current="true">Docs</a><a href="${repo}">GitHub</a></nav>
</header>
<div class="layout">
  <nav class="side" aria-label="Docs">
      ${nav}
  </nav>
  <main id="content">
    <article>
      <h1>${esc(p.title)}</h1>
      <p class="lede">${esc(p.description)}</p>
      ${html}
    </article>
    <footer class="pager">
      ${next ? `<a href="${href(next)}">Next: ${esc(next.title)}</a>` : `<a href="./">Back to Getting started</a>`}
      <a href="${repo}/edit/main/site/docs/${p.name}.md">Edit this page on GitHub</a>
    </footer>
  </main>
  ${onPage}
</div>
<footer class="site">&copy; 2026 <a href="https://chaumichael.com" rel="author">Michael Chau</a>. Open source under the <a href="${repo}/blob/main/LICENSE">MIT License</a>.</footer>
</body>
</html>
`;
}

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "docs"), { recursive: true });
writeFileSync(join(out, "index.html"), readFileSync(join(here, "index.html"), "utf8").replaceAll("%SITE%", site));
for (const f of ["docs.css", "favicon.svg", "icon-32.png", "apple-touch-icon.png", "lockup.svg", "og.png", "fonts", "CNAME", "img", "demo.mp4"]) {
  cpSync(join(here, f), join(out, f), { recursive: true });
}
for (const p of pages) {
  writeFileSync(join(out, "docs", p.name === "index" ? "index.html" : `${p.name}.html`), page(p));
  writeFileSync(join(out, "docs", `${p.name}.md`), p.md);
}

// The landing page and every docs page.
const urls = [`${site}/`, ...pages.map(url)];
writeFileSync(
  join(out, "sitemap.xml"),
  `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls
    .map((u) => `  <url><loc>${u}</loc><lastmod>${today}</lastmod></url>`)
    .join("\n")}\n</urlset>\n`,
);
writeFileSync(join(out, "robots.txt"), `User-agent: *\nAllow: /\n\nSitemap: ${site}/sitemap.xml\n`);

// llms.txt (https://llmstxt.org): a summary and a link to each page's Markdown.
const summary =
  "ptyra is a local terminal for running coding agents such as Claude Code, Codex, Grok and OpenCode side by side. " +
  "One server owns every shell; the desktop app, the terminal view, a browser and scripts are all clients of the same command bus. " +
  "Each pane shows whether it is free, busy, done or needs you, from reports the agents send themselves. Made by Michael Chau (https://chaumichael.com). MIT licensed.";
writeFileSync(
  join(out, "llms.txt"),
  `# ptyra\n\n> ${summary}\n\n## Docs\n\n${pages
    .map((p) => `- [${p.title}](${site}/docs/${p.name}.md): ${p.description}`)
    .join("\n")}\n\n## Optional\n\n- [All docs in one file](${site}/llms-full.txt)\n- [Source code](${repo})\n`,
);
writeFileSync(join(out, "llms-full.txt"), `# ptyra\n\n> ${summary}\n\n${pages.map((p) => p.md.trim()).join("\n\n---\n\n")}\n`);

console.log(`built ${pages.length} docs pages into ${out} for ${site}`);
