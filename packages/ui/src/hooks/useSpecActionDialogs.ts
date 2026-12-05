import { useState, useCallback } from 'react';
import type { SpecTokenResponse, SpecValidationResponse } from '../types/api';
import { getBackend } from '../lib/backend-adapter';
import { useKeyedFetch } from './useKeyedFetch';

export function useSpecActionDialogs(projectId?: string) {
  const [activeSpecName, setActiveSpecName] = useState<string | null>(null);

  const [tokenDialogOpen, setTokenDialogOpen] = useState(false);
  const [validationDialogOpen, setValidationDialogOpen] = useState(false);

  const backend = getBackend();
  const requestKey = projectId && activeSpecName
    ? JSON.stringify([projectId, activeSpecName])
    : null;

  const fetchTokens = useCallback(
    () => (projectId && activeSpecName
      ? backend.getSpecTokens(projectId, activeSpecName)
      : Promise.resolve(null)),
    [activeSpecName, backend, projectId]
  );
  const fetchValidation = useCallback(
    () => (projectId && activeSpecName
      ? backend.getSpecValidation(projectId, activeSpecName)
      : Promise.resolve(null)),
    [activeSpecName, backend, projectId]
  );

  const { data: tokenDialogData, loading: tokenDialogLoading } =
    useKeyedFetch<SpecTokenResponse | null>(tokenDialogOpen ? requestKey : null, fetchTokens);
  const { data: validationDialogData, loading: validationDialogLoading } =
    useKeyedFetch<SpecValidationResponse | null>(validationDialogOpen ? requestKey : null, fetchValidation);

  const closeTokenDialog = useCallback(() => {
    setTokenDialogOpen(false);
  }, []);

  const closeValidationDialog = useCallback(() => {
    setValidationDialogOpen(false);
  }, []);

  const handleTokenClick = useCallback((specName: string) => {
    if (!projectId) return;
    setActiveSpecName(specName);
    setTokenDialogOpen(true);
  }, [projectId]);

  const handleValidationClick = useCallback((specName: string) => {
    if (!projectId) return;
    setActiveSpecName(specName);
    setValidationDialogOpen(true);
  }, [projectId]);

  return {
    activeSpecName,

    tokenDialogOpen,
    tokenDialogLoading,
    tokenDialogData,
    closeTokenDialog,
    handleTokenClick,

    validationDialogOpen,
    validationDialogLoading,
    validationDialogData,
    closeValidationDialog,
    handleValidationClick,
  };
}
