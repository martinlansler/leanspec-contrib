export { StatusBadge, type StatusBadgeProps } from './status-badge';

export { PriorityBadge, type PriorityBadgeProps } from './priority-badge';

export { SpecCard, type SpecCardProps } from './spec-card';

export { TagBadge, TagList, type TagBadgeProps, type TagListProps } from './tag-badge';

export { SpecMetadata, type SpecMetadataProps, type SpecMetadataData } from './spec-metadata';

export { SpecTimeline, type SpecTimelineProps } from './spec-timeline';

export { StatusEditor, type StatusEditorProps } from './status-editor';

export { PriorityEditor, type PriorityEditorProps } from './priority-editor';

// Default badge configs (shared by the badge and editor components)
export {
  statusConfig as defaultStatusConfig,
  statusConfig as defaultStatusEditorConfig,
  priorityConfig as defaultPriorityConfig,
  priorityConfig as defaultPriorityEditorConfig,
} from '@/lib/badge-config';

export { TagsEditor, type TagsEditorProps } from './tags-editor';
