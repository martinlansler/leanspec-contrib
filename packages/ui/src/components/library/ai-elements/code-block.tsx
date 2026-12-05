"use client";

import { Button } from "../ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../ui/select";
import { cn } from "@/lib/utils";
import { CheckIcon, CopyIcon } from "lucide-react";
import {
  type ComponentProps,
  type CSSProperties,
  createContext,
  type HTMLAttributes,
  memo,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { List, type RowComponentProps } from "react-window";
import type { BundledLanguage, ThemedToken } from "shiki";
import {
  createRawTokens,
  getCachedTokens,
  getTokensCacheKey,
  highlightCode,
  type TokenizedCode,
} from "./code-block-highlight";

/* -------------------------------------------------------------------------- */
/*  Performance constants                                                     */
/* -------------------------------------------------------------------------- */

/** Use react-window virtualised rendering above this many lines */
const VIRTUALIZATION_LINE_THRESHOLD = 200;

/** Fixed row height (px) for virtualised lines – monospace @ text-sm */
const VIRTUAL_LINE_HEIGHT = 20;

/** Default max visible height (px) for the virtualised viewport */
const VIRTUAL_MAX_HEIGHT = 400;

// Shiki uses bitflags for font styles: 1=italic, 2=bold, 4=underline
// biome-ignore lint/suspicious/noBitwiseOperators: shiki bitflag check
const isItalic = (fontStyle: number | undefined) => fontStyle && fontStyle & 1;
// biome-ignore lint/suspicious/noBitwiseOperators: shiki bitflag check
const isBold = (fontStyle: number | undefined) => fontStyle && fontStyle & 2;
const isUnderline = (fontStyle: number | undefined) =>
  // biome-ignore lint/suspicious/noBitwiseOperators: shiki bitflag check
  fontStyle && fontStyle & 4;

// Transform tokens to include pre-computed keys to avoid noArrayIndexKey lint
interface KeyedToken {
  token: ThemedToken;
  key: string;
}
interface KeyedLine {
  tokens: KeyedToken[];
  key: string;
}

const addKeysToTokens = (lines: ThemedToken[][]): KeyedLine[] =>
  lines.map((line, lineIdx) => ({
    key: `line-${lineIdx}`,
    tokens: line.map((token, tokenIdx) => ({
      token,
      key: `line-${lineIdx}-${tokenIdx}`,
    })),
  }));

// Token rendering component
const TokenSpan = ({ token }: { token: ThemedToken }) => (
  <span
    className="dark:!bg-[var(--shiki-dark-bg)] dark:!text-[var(--shiki-dark)]"
    style={
      {
        color: token.color,
        backgroundColor: token.bgColor,
        ...token.htmlStyle,
        fontStyle: isItalic(token.fontStyle) ? "italic" : undefined,
        fontWeight: isBold(token.fontStyle) ? "bold" : undefined,
        textDecoration: isUnderline(token.fontStyle) ? "underline" : undefined,
      } as CSSProperties
    }
  >
    {token.content}
  </span>
);

// Line rendering component
const LineSpan = ({
  keyedLine,
  showLineNumbers,
}: {
  keyedLine: KeyedLine;
  showLineNumbers: boolean;
}) => (
  <span className={showLineNumbers ? LINE_NUMBER_CLASSES : "block"}>
    {keyedLine.tokens.length === 0
      ? "\n"
      : keyedLine.tokens.map(({ token, key }) => (
        <TokenSpan key={key} token={token} />
      ))}
  </span>
);

// Types
type CodeBlockProps = HTMLAttributes<HTMLDivElement> & {
  code: string;
  language: BundledLanguage;
  showLineNumbers?: boolean;
  maxHeight?: number;
};


interface CodeBlockContextType {
  code: string;
}

// Context
const CodeBlockContext = createContext<CodeBlockContextType>({
  code: "",
});


// Line number styles using CSS counters
const LINE_NUMBER_CLASSES = cn(
  "block",
  "before:content-[counter(line)]",
  "before:inline-block",
  "before:[counter-increment:line]",
  "before:w-8",
  "before:mr-4",
  "before:text-right",
  "before:text-muted-foreground/50",
  "before:font-mono",
  "before:select-none"
);

/* -------------------------------------------------------------------------- */
/*  Virtualised row component for react-window                                */
/* -------------------------------------------------------------------------- */

interface VirtualRowData {
  keyedLines: KeyedLine[];
  showLineNumbers: boolean;
}

const VirtualRow = ({
  index,
  style,
  ...rest
}: RowComponentProps & VirtualRowData) => {
  const { keyedLines, showLineNumbers } = rest;
  return (
    <div style={style} className="whitespace-pre">
      <LineSpan keyedLine={keyedLines[index]} showLineNumbers={showLineNumbers} />
    </div>
  );
};

/* -------------------------------------------------------------------------- */
/*  CodeBlockBody - uses virtualisation for large content                      */
/* -------------------------------------------------------------------------- */

const CodeBlockBody = memo(
  ({
    tokenized,
    showLineNumbers,
    maxHeight,
    className,
  }: {
    tokenized: TokenizedCode;
    showLineNumbers: boolean;
    maxHeight?: number;
    className?: string;
  }) => {
    const preStyle = useMemo(
      () => ({
        backgroundColor: tokenized.bg,
        color: tokenized.fg,
      }),
      [tokenized.bg, tokenized.fg]
    );

    const keyedLines = useMemo(
      () => addKeysToTokens(tokenized.tokens),
      [tokenized.tokens]
    );

    const useVirtualisation = keyedLines.length > VIRTUALIZATION_LINE_THRESHOLD;

    if (useVirtualisation) {
      const resolvedMax = maxHeight || VIRTUAL_MAX_HEIGHT;
      const totalHeight = keyedLines.length * VIRTUAL_LINE_HEIGHT;
      const viewportHeight = Math.min(totalHeight, resolvedMax);

      return (
        <div
          className={cn(
            "dark:!bg-[var(--shiki-dark-bg)] dark:!text-[var(--shiki-dark)] m-0 text-sm font-mono",
            className
          )}
          style={preStyle}
        >
          <List
            rowCount={keyedLines.length}
            rowHeight={VIRTUAL_LINE_HEIGHT}
            style={{ height: viewportHeight, width: "100%" }}
            className="px-4 py-2"
            rowComponent={VirtualRow}
            rowProps={{ keyedLines, showLineNumbers }}
          />
        </div>
      );
    }

    return (
      <pre
        className={cn(
          "dark:!bg-[var(--shiki-dark-bg)] dark:!text-[var(--shiki-dark)] m-0 p-4 text-sm",
          maxHeight ? "overflow-auto" : "",
          className
        )}
        style={{
          ...preStyle,
          ...(maxHeight ? { maxHeight: `${maxHeight}px` } : {}),
        }}
      >
        <code
          className={cn(
            "font-mono text-sm",
            showLineNumbers && "[counter-increment:line_0] [counter-reset:line]"
          )}
        >
          {keyedLines.map((keyedLine) => (
            <LineSpan
              key={keyedLine.key}
              keyedLine={keyedLine}
              showLineNumbers={showLineNumbers}
            />
          ))}
        </code>
      </pre>
    );
  },
  (prevProps, nextProps) =>
    prevProps.tokenized === nextProps.tokenized &&
    prevProps.showLineNumbers === nextProps.showLineNumbers &&
    prevProps.className === nextProps.className
);

export const CodeBlockContainer = ({
  className,
  language,
  style,
  ...props
}: HTMLAttributes<HTMLDivElement> & { language: string }) => (
  <div
    className={cn(
      "group relative w-full overflow-hidden rounded-md border bg-background text-foreground",
      className
    )}
    data-language={language}
    style={{
      contentVisibility: "auto",
      containIntrinsicSize: "auto 200px",
      ...style,
    }}
    {...props}
  />
);

export const CodeBlockHeader = ({
  children,
  className,
  ...props
}: HTMLAttributes<HTMLDivElement>) => (
  <div
    className={cn(
      "flex items-center justify-between bg-muted/80 px-3 py-2 text-muted-foreground text-xs",
      className
    )}
    {...props}
  >
    {children}
  </div>
);

export const CodeBlockTitle = ({
  children,
  className,
  ...props
}: HTMLAttributes<HTMLDivElement>) => (
  <div className={cn("flex items-center gap-2", className)} {...props}>
    {children}
  </div>
);

export const CodeBlockFilename = ({
  children,
  className,
  ...props
}: HTMLAttributes<HTMLSpanElement>) => (
  <span className={cn("font-mono", className)} {...props}>
    {children}
  </span>
);

export const CodeBlockActions = ({
  children,
  className,
  ...props
}: HTMLAttributes<HTMLDivElement>) => (
  <div className={cn("flex items-center gap-2", className)} {...props}>
    {children}
  </div>
);

export const CodeBlockContent = ({
  code,
  language,
  showLineNumbers = false,
  maxHeight,
}: {
  code: string;
  language: BundledLanguage;
  showLineNumbers?: boolean;
  maxHeight?: number;
}) => {
  // Memoized raw tokens for immediate display
  const rawTokens = useMemo(() => createRawTokens(code), [code]);

  // Latest async highlighting result, tagged with the input it belongs to so
  // a change of code/language never shows stale tokens.
  const cacheKey = getTokensCacheKey(code, language);
  const [asyncResult, setAsyncResult] = useState<{
    key: string;
    tokens: TokenizedCode;
  } | null>(null);

  useEffect(() => {
    // Start highlighting (no-op when cached) and subscribe to its results
    highlightCode(code, language, (tokens) => {
      setAsyncResult({ key: cacheKey, tokens });
    });
  }, [cacheKey, code, language]);

  // Prefer the latest async result for this input, then a cached result,
  // otherwise show raw tokens until highlighting finishes.
  const tokenized =
    (asyncResult?.key === cacheKey ? asyncResult.tokens : undefined) ??
    getCachedTokens(code, language) ??
    rawTokens;

  return (
    <div className="relative">
      <CodeBlockBody showLineNumbers={showLineNumbers} tokenized={tokenized} maxHeight={maxHeight} />
    </div>
  );
};

export const CodeBlock = ({
  code,
  language,
  showLineNumbers = false,
  maxHeight,
  className,
  children,
  ...props
}: CodeBlockProps) => (
  <CodeBlockContext.Provider value={{ code }}>
    <CodeBlockContainer className={className} language={language} {...props}>
      {children}
      <CodeBlockContent
        code={code}
        language={language}
        showLineNumbers={showLineNumbers}
        maxHeight={maxHeight}
      />
    </CodeBlockContainer>
  </CodeBlockContext.Provider>
);

export type CodeBlockCopyButtonProps = ComponentProps<typeof Button> & {
  onCopy?: () => void;
  onError?: (error: Error) => void;
  timeout?: number;
};

export const CodeBlockCopyButton = ({
  onCopy,
  onError,
  timeout = 2000,
  children,
  className,
  ...props
}: CodeBlockCopyButtonProps) => {
  const [isCopied, setIsCopied] = useState(false);
  const timeoutRef = useRef<number>(0);
  const { code } = useContext(CodeBlockContext);

  const copyToClipboard = async () => {
    if (typeof window === "undefined" || !navigator?.clipboard?.writeText) {
      onError?.(new Error("Clipboard API not available"));
      return;
    }

    try {
      if (!isCopied) {
        await navigator.clipboard.writeText(code);
        setIsCopied(true);
        onCopy?.();
        timeoutRef.current = window.setTimeout(
          () => setIsCopied(false),
          timeout
        );
      }
    } catch (error) {
      onError?.(error as Error);
    }
  };

  useEffect(
    () => () => {
      window.clearTimeout(timeoutRef.current);
    },
    []
  );

  const Icon = isCopied ? CheckIcon : CopyIcon;

  return (
    <Button
      className={cn("shrink-0", className)}
      onClick={copyToClipboard}
      size="icon"
      variant="ghost"
      {...props}
    >
      {children ?? <Icon size={14} />}
    </Button>
  );
};

export type CodeBlockLanguageSelectorProps = ComponentProps<typeof Select>;

export const CodeBlockLanguageSelector = (
  props: CodeBlockLanguageSelectorProps
) => <Select {...props} />;

export type CodeBlockLanguageSelectorTriggerProps = ComponentProps<
  typeof SelectTrigger
>;

export const CodeBlockLanguageSelectorTrigger = ({
  className,
  ...props
}: CodeBlockLanguageSelectorTriggerProps) => (
  <SelectTrigger
    className={cn(
      "h-7 border-none bg-transparent px-2 text-xs shadow-none",
      className
    )}
    size="sm"
    {...props}
  />
);

export type CodeBlockLanguageSelectorValueProps = ComponentProps<
  typeof SelectValue
>;

export const CodeBlockLanguageSelectorValue = (
  props: CodeBlockLanguageSelectorValueProps
) => <SelectValue {...props} />;

export type CodeBlockLanguageSelectorContentProps = ComponentProps<
  typeof SelectContent
>;

export const CodeBlockLanguageSelectorContent = ({
  align = "end",
  ...props
}: CodeBlockLanguageSelectorContentProps) => (
  <SelectContent align={align} {...props} />
);

export type CodeBlockLanguageSelectorItemProps = ComponentProps<
  typeof SelectItem
>;

export const CodeBlockLanguageSelectorItem = (
  props: CodeBlockLanguageSelectorItemProps
) => <SelectItem {...props} />;
