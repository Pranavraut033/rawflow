import type { Photo } from './core';

export type Badge = { icon: string; text: string; short?: string; tone: 'success' | 'danger' | 'warning' | 'info' | 'muted' };

export function cullBadge(p: Photo): Badge | null {
  if (p.cull === 'kept') return { icon: 'check', text: 'Kept', tone: 'success' };
  if (p.cull === 'rejected') return { icon: 'x', text: 'Rejected', tone: 'danger' };
  if (p.suggest === 'reject') return { icon: 'sparkle', text: 'Suggested reject', short: 'Suggested', tone: 'warning' };
  return null; // no decision: empty slot (the mocks' "New" is not a spec state)
}

// ponytail: one pipeline slot shows the furthest state (HANDOVER open question 1).
// Backup is shown until it is hash-verified, then the export state takes over.
export function pipelineBadge(p: Photo): Badge {
  if (p.backup === 'pending') return { icon: 'cloud-off', text: 'Not backed up', tone: 'muted' };
  if (p.backup === 'running') return { icon: 'cloud-up', text: 'Backing up', tone: 'info' };
  if (p.state === 'exported') return { icon: 'file-check', text: 'Exported', tone: 'success' };
  if (p.state === 'changed') return { icon: 'refresh', text: 'Changed since export', short: 'Changed', tone: 'warning' };
  return { icon: 'cloud-check', text: 'Backed up', tone: 'info' };
}
