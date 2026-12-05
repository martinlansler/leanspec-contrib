import { isValidElement, type ComponentPropsWithoutRef } from 'react';
import type { Components } from 'react-markdown';
import { MermaidDiagram } from '../../mermaid-diagram';
import { EnhancedCodeBlock } from './enhanced-code-block';
import { EnhancedTable } from './enhanced-table';
import { Checkbox, MarkdownLink } from './markdown-components';
import { extractTextFromNode } from './utils';

export interface ChecklistToggleHandler {
  (itemText: string, checked: boolean): void;
}

export function useMarkdownComponents(
  specName: string = '',
  basePath: string = '',
  onChecklistToggle?: ChecklistToggleHandler
): Components {
  return {
    input(props) {
      if (props.type === 'checkbox') {
        // Extract text from the parent li element to identify this checkbox
        // We pass the onClick through and extract context from the DOM
        const isChecked = !!props.checked;

        if (onChecklistToggle) {
          return (
            <Checkbox
              {...props}
              onChange={(e) => {
                // Walk up to find the <li> parent and extract its text
                const li = e.target.closest('li');
                if (li) {
                  // Extract text content, excluding the checkbox itself
                  const textContent = li.textContent?.trim() || '';
                  onChecklistToggle(textContent, !isChecked);
                }
              }}
            />
          );
        }
        return <Checkbox {...props} />;
      }
      return <input {...props} />;
    },
    pre({ children, ...props }: ComponentPropsWithoutRef<'pre'>) {
      if (isValidElement(children) && (children.type === 'code' || (children.props as { className?: string }).className?.includes('language-'))) {
        const childProps = children.props as ComponentPropsWithoutRef<'code'>;
        const className = childProps.className || '';
        const match = /language-(\w+)/.exec(className);
        const language = match ? match[1] : null;

        if (language === 'mermaid') {
          const code = extractTextFromNode(childProps.children);
          return <MermaidDiagram chart={code} className="my-4" />;
        }

        const codeText = extractTextFromNode(childProps.children);

        return (
          <EnhancedCodeBlock language={language} code={codeText}>
            <pre className="!bg-transparent !m-0 !p-0 !shadow-none !border-0">
              <code className={className} {...childProps}>
                {childProps.children}
              </code>
            </pre>
          </EnhancedCodeBlock>
        );
      }

      return <pre {...props}>{children}</pre>;
    },
    table({ children }: ComponentPropsWithoutRef<'table'>) {
      return <EnhancedTable>{children}</EnhancedTable>;
    },
    a({ href, children, ...props }) {
      return (
        <MarkdownLink href={href} specName={specName} basePath={basePath} {...props}>
          {children}
        </MarkdownLink>
      );
    },
  };
}
