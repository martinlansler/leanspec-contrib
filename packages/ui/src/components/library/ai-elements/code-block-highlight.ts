import {
  type BundledLanguage,
  type BundledTheme,
  createHighlighter,
  type HighlighterGeneric,
  type ThemedToken,
} from "shiki";

/**
 * Number of lines per chunk for progressive Shiki highlighting.
 * Content with fewer lines is highlighted in one pass (fast enough).
 * Larger content is tokenised chunk-by-chunk during idle time so the
 * main thread never blocks for more than one chunk's worth of work.
 */
const HIGHLIGHT_CHUNK_LINES = 500;

export interface TokenizedCode {
  tokens: ThemedToken[][];
  fg?: string;
  bg?: string;
}

// Highlighter cache (singleton per language)
const highlighterCache = new Map<
  string,
  Promise<HighlighterGeneric<BundledLanguage, BundledTheme>>
>();

// Token cache
const tokensCache = new Map<string, TokenizedCode>();

// Subscribers for async token updates
const subscribers = new Map<string, Set<(result: TokenizedCode) => void>>();

export const getTokensCacheKey = (code: string, language: BundledLanguage) => {
  const start = code.slice(0, 100);
  const end = code.length > 100 ? code.slice(-100) : "";
  return `${language}:${code.length}:${start}:${end}`;
};

/** Synchronously read a finished highlight result, without starting one. */
export const getCachedTokens = (
  code: string,
  language: BundledLanguage
): TokenizedCode | undefined => tokensCache.get(getTokensCacheKey(code, language));

const getHighlighter = (
  language: BundledLanguage
): Promise<HighlighterGeneric<BundledLanguage, BundledTheme>> => {
  const cached = highlighterCache.get(language);
  if (cached) {
    return cached;
  }

  const highlighterPromise = createHighlighter({
    themes: ["github-light", "github-dark"],
    langs: [language],
  });

  highlighterCache.set(language, highlighterPromise);
  return highlighterPromise;
};

// Create raw tokens for immediate display while highlighting loads
export const createRawTokens = (code: string): TokenizedCode => ({
  tokens: code.split("\n").map((line) =>
    line === ""
      ? []
      : [
        {
          content: line,
          color: "inherit",
        } as ThemedToken,
      ]
  ),
  fg: "inherit",
  bg: "transparent",
});

// Synchronous highlight with callback for async results
export function highlightCode(
  code: string,
  language: BundledLanguage,
  callback?: (result: TokenizedCode) => void
): TokenizedCode | null {
  const tokensCacheKey = getTokensCacheKey(code, language);

  // Return cached result if available
  const cached = tokensCache.get(tokensCacheKey);
  if (cached) {
    return cached;
  }

  // Subscribe callback if provided
  if (callback) {
    if (!subscribers.has(tokensCacheKey)) {
      subscribers.set(tokensCacheKey, new Set());
    }
    subscribers.get(tokensCacheKey)?.add(callback);
  }

  // Count lines to decide single-pass vs chunked
  const lines = code.split("\n");

  if (lines.length > HIGHLIGHT_CHUNK_LINES) {
    // Large content → progressive chunked highlighting
    highlightCodeChunked(lines, language, tokensCacheKey);
  } else {
    // Small content → single-pass (existing fast path)
    highlightCodeSinglePass(code, language, tokensCacheKey);
  }

  return null;
}

/* -------------------------------------------------------------------------- */
/*  Single-pass highlighting (small content)                                  */
/* -------------------------------------------------------------------------- */

function highlightCodeSinglePass(
  code: string,
  language: BundledLanguage,
  cacheKey: string
): void {
  getHighlighter(language)
    .then((highlighter) => {
      const availableLangs = highlighter.getLoadedLanguages();
      const langToUse = availableLangs.includes(language) ? language : "text";

      const result = highlighter.codeToTokens(code, {
        lang: langToUse,
        themes: {
          light: "github-light",
          dark: "github-dark",
        },
      });

      const tokenized: TokenizedCode = {
        tokens: result.tokens,
        fg: result.fg,
        bg: result.bg,
      };

      tokensCache.set(cacheKey, tokenized);
      notifySubscribers(cacheKey, tokenized, true);
    })
    .catch((error) => {
      console.error("Failed to highlight code:", error);
      subscribers.delete(cacheKey);
    });
}

/* -------------------------------------------------------------------------- */
/*  Chunked progressive highlighting (large content)                          */
/* -------------------------------------------------------------------------- */

/** Track in-progress chunked jobs to avoid duplicates */
const chunkingInProgress = new Set<string>();

function highlightCodeChunked(
  lines: string[],
  language: BundledLanguage,
  cacheKey: string
): void {
  // Don't start a second job for the same content
  if (chunkingInProgress.has(cacheKey)) return;
  chunkingInProgress.add(cacheKey);

  const totalLines = lines.length;
  const numChunks = Math.ceil(totalLines / HIGHLIGHT_CHUNK_LINES);

  // Start with raw (unhighlighted) tokens for every line
  const mergedTokens: ThemedToken[][] = lines.map((line) =>
    line === ""
      ? []
      : [{ content: line, color: "inherit" } as ThemedToken]
  );
  let fg: string | undefined;
  let bg: string | undefined;
  let currentChunk = 0;

  const processNextChunk = () => {
    if (currentChunk >= numChunks) {
      chunkingInProgress.delete(cacheKey);
      return;
    }

    const startLine = currentChunk * HIGHLIGHT_CHUNK_LINES;
    const endLine = Math.min(startLine + HIGHLIGHT_CHUNK_LINES, totalLines);
    const chunkCode = lines.slice(startLine, endLine).join("\n");

    getHighlighter(language)
      .then((highlighter) => {
        const availableLangs = highlighter.getLoadedLanguages();
        const langToUse = availableLangs.includes(language)
          ? language
          : "text";

        const result = highlighter.codeToTokens(chunkCode, {
          lang: langToUse,
          themes: { light: "github-light", dark: "github-dark" },
        });

        // Merge highlighted tokens into the full array
        for (let i = 0; i < result.tokens.length; i++) {
          mergedTokens[startLine + i] = result.tokens[i];
        }
        if (!fg) {
          fg = result.fg;
          bg = result.bg;
        }

        currentChunk++;
        const isFinal = currentChunk >= numChunks;

        // New object + array ref so React detects the change
        const tokenized: TokenizedCode = {
          tokens: mergedTokens.slice(),
          fg,
          bg,
        };

        if (isFinal) {
          tokensCache.set(cacheKey, tokenized);
        }

        // Notify subscribers after each chunk (progressive update)
        notifySubscribers(cacheKey, tokenized, isFinal);

        // Schedule next chunk during browser idle time
        if (!isFinal) {
          if (typeof requestIdleCallback === "function") {
            requestIdleCallback(processNextChunk);
          } else {
            setTimeout(processNextChunk, 16);
          }
        } else {
          chunkingInProgress.delete(cacheKey);
        }
      })
      .catch((error) => {
        console.error("Failed to highlight code chunk:", error);
        chunkingInProgress.delete(cacheKey);
        subscribers.delete(cacheKey);
      });
  };

  // Kick off the first chunk immediately
  processNextChunk();
}

/* -------------------------------------------------------------------------- */
/*  Subscriber helpers                                                        */
/* -------------------------------------------------------------------------- */

function notifySubscribers(
  cacheKey: string,
  tokenized: TokenizedCode,
  isFinal: boolean
): void {
  const subs = subscribers.get(cacheKey);
  if (subs) {
    for (const sub of subs) {
      sub(tokenized);
    }
    if (isFinal) {
      subscribers.delete(cacheKey);
    }
  }
}
