/**
 * Check if a URL is external (http/https)
 */
export function isExternalUrl(href: string): boolean {
  return /^https?:\/\//.test(href);
}

/**
 * Check if the href is a relative markdown link that should be handled
 * Returns info about the link type and target
 */
export function parseRelativeLink(
  href: string,
  specName: string,
  basePath: string
): { type: 'external' | 'subspec' | 'spec' | 'anchor'; url: string } | null {
  // Handle anchor links (start with #)
  if (href.startsWith('#')) {
    return { type: 'anchor', url: href };
  }

  // Handle external URLs
  if (isExternalUrl(href)) {
    return { type: 'external', url: href };
  }

  // Handle same-directory sub-spec links (./DESIGN.md, ./IMPLEMENTATION.md, etc.)
  const sameDirectoryMatch = href.match(/^\.\/([^/]+\.md)$/i);
  if (sameDirectoryMatch) {
    const fileName = sameDirectoryMatch[1];
    return {
      type: 'subspec',
      url: `${basePath}/specs/${specName}?subspec=${encodeURIComponent(fileName)}`,
    };
  }

  // Handle links to other specs (../other-spec/README.md, ../042-feature/, etc.)
  const otherSpecMatch = href.match(/^\.\.\/([^/]+)\/?(?:README\.md)?$/i);
  if (otherSpecMatch) {
    const targetSpec = otherSpecMatch[1];
    return {
      type: 'spec',
      url: `${basePath}/specs/${targetSpec}`,
    };
  }

  // Handle links to other spec's sub-specs (../other-spec/DESIGN.md)
  const otherSpecSubspecMatch = href.match(/^\.\.\/([^/]+)\/([^/]+\.md)$/i);
  if (otherSpecSubspecMatch) {
    const targetSpec = otherSpecSubspecMatch[1];
    const fileName = otherSpecSubspecMatch[2];
    if (fileName.toLowerCase() === 'readme.md') {
      return {
        type: 'spec',
        url: `${basePath}/specs/${targetSpec}`,
      };
    }
    return {
      type: 'subspec',
      url: `${basePath}/specs/${targetSpec}?subspec=${encodeURIComponent(fileName)}`,
    };
  }

  // For any other relative links, return null to use default behavior
  return null;
}
