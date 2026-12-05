"use client";

import type { ReactNode } from "react";
import {
  BoardResultView,
  JsonResultView,
  SearchResultView,
  ViewResultView,
} from "./tool-result-views";

export type ToolResultRenderer = (output: unknown) => ReactNode;

const registry: Record<string, ToolResultRenderer> = {
  search: (output) => <SearchResultView output={output} />,
  board: (output) => <BoardResultView output={output} />,
  view: (output) => <ViewResultView output={output} />,
};

export const ToolResultRegistry = {
  resolve: (toolName: string): ToolResultRenderer | null =>
    registry[toolName] ?? null,
  render: (toolName: string, output: unknown): ReactNode => {
    const renderer = registry[toolName];
    return renderer ? renderer(output) : <JsonResultView output={output} />;
  },
};
