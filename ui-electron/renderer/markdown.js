const HTML_ESCAPES = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
};

function escapeHtml(value) {
  return String(value ?? '').replace(/[&<>"']/g, (ch) => HTML_ESCAPES[ch]);
}

function formatInlineText(escaped, restoreCodes) {
  let out = escaped;
  out = out.replace(/\*\*\*([^*]+)\*\*\*/g, '<strong><em>$1</em></strong>');
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  out = out.replace(/(^|[^\w])__([^_\n]+)__(?=[^\w]|$)/g, '$1<strong>$2</strong>');
  out = out.replace(/~~([^~]+)~~/g, '<del>$1</del>');
  out = out.replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, '$1<em>$2</em>');
  return restoreCodes(out);
}

function renderInline(raw) {
  const codeSlots = [];
  const withCodeTokens = String(raw ?? '').replace(/`([^`\n]+)`/g, (_match, code) => {
    const token = `\u0000CODE${codeSlots.length}\u0000`;
    codeSlots.push(`<code>${escapeHtml(code)}</code>`);
    return token;
  });
  const restoreCodes = (text) => text.replace(/\u0000CODE(\d+)\u0000/g, (_m, i) => codeSlots[Number(i)] || '');

  const linkSlots = [];
  const escaped = escapeHtml(withCodeTokens).replace(
    /\[([^\]]+)\]\((https:\/\/[^\s)]+)\)/g,
    (_match, label, url) => {
      const token = `\u0000LINK${linkSlots.length}\u0000`;
      const renderedLabel = formatInlineText(label, restoreCodes);
      linkSlots.push(
        `<a class="md-link" href="#" data-external-url="${url}" title="${url}">${renderedLabel}</a>`,
      );
      return token;
    },
  );

  return formatInlineText(escaped, restoreCodes).replace(
    /\u0000LINK(\d+)\u0000/g,
    (_m, i) => linkSlots[Number(i)] || '',
  );
}

/**
 * Renders GitHub-flavored release notes into safe HTML.
 * All raw HTML is escaped first; only `https://` links are converted into
 * external-link anchors handled via `window.fgm.openUrl`.
 */
export function renderMarkdown(source) {
  const text = String(source ?? '').replace(/\r\n?/g, '\n').trim();
  if (!text) return '';

  const lines = text.split('\n');
  const html = [];
  const listStack = [];
  let paragraph = [];
  let quoteLines = [];
  let inCode = false;
  let codeLines = [];

  const flushParagraph = () => {
    if (!paragraph.length) return;
    html.push(`<p>${paragraph.map((line) => renderInline(line)).join('<br />')}</p>`);
    paragraph = [];
  };

  const flushQuote = () => {
    if (!quoteLines.length) return;
    html.push(`<blockquote><p>${quoteLines.map((line) => renderInline(line)).join('<br />')}</p></blockquote>`);
    quoteLines = [];
  };

  const closeListsTo = (targetDepth) => {
    while (listStack.length > targetDepth) {
      const top = listStack.pop();
      html.push(`</li></${top.tag}>`);
    }
  };

  const openOrAdvanceList = (tag, indent, content) => {
    if (listStack.length === 0) {
      html.push(`<${tag}><li>${renderInline(content)}`);
      listStack.push({ tag, indent });
      return;
    }

    let top = listStack[listStack.length - 1];
    if (indent > top.indent) {
      html.push(`<${tag}><li>${renderInline(content)}`);
      listStack.push({ tag, indent });
      return;
    }

    while (listStack.length > 1 && indent < listStack[listStack.length - 1].indent) {
      const closed = listStack.pop();
      html.push(`</li></${closed.tag}>`);
    }

    top = listStack[listStack.length - 1];
    if (top.tag !== tag) {
      listStack.pop();
      html.push(`</li></${top.tag}><${tag}><li>${renderInline(content)}`);
      listStack.push({ tag, indent });
    } else {
      html.push(`</li><li>${renderInline(content)}`);
    }
  };

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();

    if (inCode) {
      if (/^```/.test(trimmed)) {
        html.push(`<pre class="md-pre"><code>${escapeHtml(codeLines.join('\n'))}</code></pre>`);
        codeLines = [];
        inCode = false;
      } else {
        codeLines.push(rawLine);
      }
      continue;
    }

    if (/^```/.test(trimmed)) {
      flushParagraph();
      flushQuote();
      closeListsTo(0);
      inCode = true;
      codeLines = [];
      continue;
    }

    if (!trimmed) {
      flushParagraph();
      flushQuote();
      closeListsTo(0);
      continue;
    }

    if (/^#{1,6}$/.test(trimmed)) {
      flushParagraph();
      flushQuote();
      closeListsTo(0);
      if (html.length > 0 && html[html.length - 1] !== '<div class="md-spacer" aria-hidden="true"></div>') {
        html.push('<div class="md-spacer" aria-hidden="true"></div>');
      }
      continue;
    }

    const headingMatch = trimmed.match(/^(#{1,4})\s+(.+?)\s*#*$/);
    if (headingMatch) {
      flushParagraph();
      flushQuote();
      closeListsTo(0);
      const level = headingMatch[1].length;
      html.push(`<h${level} class="md-h${level}">${renderInline(headingMatch[2])}</h${level}>`);
      continue;
    }

    if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      flushParagraph();
      flushQuote();
      closeListsTo(0);
      html.push('<hr class="md-hr" />');
      continue;
    }

    const quoteMatch = rawLine.match(/^\s*>\s?(.*)$/);
    if (quoteMatch) {
      flushParagraph();
      closeListsTo(0);
      quoteLines.push(quoteMatch[1]);
      continue;
    }
    flushQuote();

    const ulMatch = rawLine.match(/^(\s*)(?:[-*+]|•)\s+(.+)$/);
    if (ulMatch) {
      flushParagraph();
      openOrAdvanceList('ul', ulMatch[1].replace(/\t/g, '  ').length, ulMatch[2]);
      continue;
    }

    const olMatch = rawLine.match(/^(\s*)\d+\.\s+(.+)$/);
    if (olMatch) {
      flushParagraph();
      openOrAdvanceList('ol', olMatch[1].replace(/\t/g, '  ').length, olMatch[2]);
      continue;
    }

    closeListsTo(0);
    paragraph.push(trimmed);
  }

  if (inCode && codeLines.length) {
    html.push(`<pre class="md-pre"><code>${escapeHtml(codeLines.join('\n'))}</code></pre>`);
  }
  flushParagraph();
  flushQuote();
  closeListsTo(0);

  return html.join('\n');
}
