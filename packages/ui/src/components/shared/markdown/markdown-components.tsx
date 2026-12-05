import type { ComponentPropsWithoutRef, AnchorHTMLAttributes } from 'react';
import { Link } from 'react-router-dom';
import { parseRelativeLink } from './link-utils';

interface MarkdownLinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {
  specName: string;
  basePath: string;
}

export function MarkdownLink({ href, children, specName, basePath, ...props }: MarkdownLinkProps) {
  if (!href) {
    return <a {...props}>{children}</a>;
  }

  const parsed = parseRelativeLink(href, specName, basePath);

  if (!parsed) {
    // Unknown link type, render as-is
    return (
      <a href={href} {...props}>
        {children}
      </a>
    );
  }

  switch (parsed.type) {
    case 'external':
      return (
        <a href={parsed.url} target="_blank" rel="noopener noreferrer" {...props}>
          {children}
        </a>
      );
    case 'anchor':
      return (
        <a href={parsed.url} {...props}>
          {children}
        </a>
      );
    case 'subspec':
    case 'spec':
      return (
        <Link to={parsed.url} {...props}>
          {children}
        </Link>
      );
    default:
      return (
        <a href={href} {...props}>
          {children}
        </a>
      );
  }
}

export function Checkbox({
  onChange,
  ...props
}: ComponentPropsWithoutRef<'input'> & { onChange?: (e: React.ChangeEvent<HTMLInputElement>) => void }) {
  const isInteractive = !!onChange;
  return (
    <input
      type="checkbox"
      {...props}
      disabled={!isInteractive}
      onChange={onChange}
      className={`appearance-none h-4 w-4 shrink-0 rounded-sm border border-input bg-background checked:bg-primary checked:border-primary relative mr-2 top-[3px] after:content-[''] after:hidden checked:after:block after:absolute after:left-[5px] after:top-[1px] after:w-[4px] after:h-[8px] after:border-r-[2px] after:border-b-[2px] after:border-primary-foreground after:rotate-45 ${isInteractive ? 'cursor-pointer hover:border-primary/70 transition-colors' : 'disabled:cursor-default'}`}
    />
  );
}
