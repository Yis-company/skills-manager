import {
  closestCenter,
  DndContext,
  type DragEndEvent,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import {
  rectSortingStrategy,
  SortableContext,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
  ArrowUpCircle,
  CheckCircle2,
  ChevronRight,
  Circle,
  CircleSlash,
  GitBranch,
  Layers,
  LayoutGrid,
  List,
  Loader2,
  RefreshCw,
  RotateCcw,
  Search,
  Share2,
  SquareCheck,
  Table2,
  Tag,
  Trash2,
  Wrench,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { AgentIcon } from "../components/AgentIcon";
import { BatchSyncAgentDialog } from "../components/BatchSyncAgentDialog";
import { BatchTagDialog } from "../components/BatchTagDialog";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { CreatorBadge } from "../components/CreatorBadge";
import {
  type FilterCategory,
  LibraryFilterChips,
  LibraryFilterPopover,
} from "../components/LibraryFilters";
import { LibrarySkillCard } from "../components/LibrarySkillCard";
import {
  librarySkillActions,
  type LibrarySkillItemProps,
  refreshLabel,
  sourceIcon,
} from "../components/librarySkillItem";
import { LibrarySkillRow } from "../components/LibrarySkillRow";
import { MultiSelectToolbar } from "../components/MultiSelectToolbar";
import { ResourceWorkspace } from "../components/ResourceWorkspace";
import { SkillDetailPanel } from "../components/SkillDetailPanel";
import { SkillMatrix } from "../components/SkillMatrix";
import { TagContextMenu, type TagMenuState } from "../components/TagContextMenu";
import { TagRenameDialog } from "../components/TagRenameDialog";
import { useApp } from "../context/AppContext";
import { useWorkspaceChanges } from "../context/WorkspaceChangesContext";
import { useGitToolbarStatus } from "../hooks/useGitToolbarStatus";
import {
  isLibraryGroupBy,
  isLibrarySortBy,
  useLibraryViewPrefs,
} from "../hooks/useLibraryViewPrefs";
import { useMultiSelect } from "../hooks/useMultiSelect";
import { usePresetSkillOrder } from "../hooks/usePresetSkillOrder";
import { useSkillViewMode } from "../hooks/useSkillViewMode";
import {
  managedSkillsQueryOptions,
  presetsQueryOptions,
  projectsQueryOptions,
  queryKeys,
  refreshQuery,
} from "../lib/appQueries";
import { getErrorMessage } from "../lib/error";
import { gitBackupMode, type GitBackupMode } from "../lib/gitBackupMode";
import { invokeHost } from "../lib/hostCall";
import {
  canRefreshSkill,
  filterLibrarySkills,
  groupLibrarySkills,
  LIBRARY_GROUP_BY_OPTIONS,
  LIBRARY_SORT_BY_OPTIONS,
  LIBRARY_UPDATE_FILTERS,
  libraryCreators,
  libraryFilterCounts,
  type LibraryQuery,
  type LibraryUpdateFilter,
  NO_TAG_GROUP,
  NOT_DEPLOYED,
  skillDisplayNames,
  sortLibrarySkills,
  togglableSkills,
} from "../lib/librarySkillQuery";
import { pickPath } from "../lib/pickPath";
import { countHiddenSelected, hiddenSelectionTexts } from "../lib/selectionVisibility";
import { channelLabel, channelsForSkills } from "../lib/skillChannels";
import { creatorLabel, LOCAL_CREATOR, skillCreator } from "../lib/skillCreator";
import { isSourceExpanded } from "../lib/skillRows";
import { getTagActiveColor, pruneStaleTagFilters, UNTAGGED_FILTER } from "../lib/skillTags";
import { replaceTagInFilters } from "../lib/tagFilter";
import * as api from "../lib/tauri";
import type {
  BatchDeleteSkillsResult,
  ManagedSkill,
  SkillToolToggle,
  ToolInfo,
} from "../lib/tauri";
import { cn } from "../utils";

function getToolDisplayName(toolKey: string, tools: ToolInfo[]) {
  return tools.find((tool) => tool.key === toolKey)?.display_name || toolKey;
}

export function MySkills() {
  const workspaceChanges = useWorkspaceChanges();
  const { t } = useTranslation();
  const navigate = useNavigate();

  const {
    setViewedPresetId,
    viewedPreset,
    activePreset,
    presets,
    tools,
    managedSkills: skills,
    refreshPresets,
    refreshManagedSkills,
    refreshTools,
    detailSkillId,
    openSkillDetailById,
    closeSkillDetail,
    projects,
    refreshProjects,
    activeHost,
    activeHostId,
  } = useApp();

  useEffect(() => {
    const refresh = () => {
      void refreshManagedSkills();
      void refreshTools();
    };

    window.addEventListener("workspace-targets-changed", refresh);

    return () => window.removeEventListener("workspace-targets-changed", refresh);
  }, [refreshManagedSkills, refreshTools]);
  // Async delete handlers check the detail that is open when they finish.
  const detailSkillIdRef = useRef(detailSkillId);
  useEffect(() => {
    detailSkillIdRef.current = detailSkillId;
  }, [detailSkillId]);
  const queryClient = useQueryClient();

  const deleteManagedSkill = useMutation({
    mutationFn: ({ hostId, skillId }: { hostId: null | string; skillId: string }) =>
      invokeHost<void>(hostId, "delete_managed_skill", { skillId }),
  });

  const deleteManagedSkills = useMutation({
    mutationFn: ({ hostId, skillIds }: { hostId: null | string; skillIds: string[] }) =>
      invokeHost<BatchDeleteSkillsResult>(hostId, "delete_managed_skills", { skillIds }),
  });

  const viewMountedRef = useRef(true);
  useEffect(() => {
    viewMountedRef.current = true;

    return () => {
      viewMountedRef.current = false;
    };
  }, []);
  // Backup is this computer's (it never follows a host), so its status and
  // conflicts don't describe a remote library.
  const onRemote = activeHost !== null;
  const [viewMode, setViewMode] = useSkillViewMode();
  const [filterMode, setFilterMode] = useState<"all" | "available" | "enabled">("all");
  const [repositoryFilters, setRepositoryFilters] = useState<Set<string>>(new Set());
  const [openBySource, setOpenBySource] = useState<Record<string, boolean>>({});
  const [sourceFilters, setSourceFilters] = useState<Set<string>>(new Set());
  const [tagFilters, setTagFilters] = useState<Set<string>>(new Set());
  const [agentFilters, setAgentFilters] = useState<Set<string>>(new Set());
  const [creatorFilters, setCreatorFilters] = useState<Set<string>>(new Set());
  const [updateFilters, setUpdateFilters] = useState<Set<LibraryUpdateFilter>>(new Set());
  const { groupBy, sortBy, chooseGroupBy, chooseSortBy } = useLibraryViewPrefs();
  const [allTags, setAllTags] = useState<string[]>([]);
  // Tag management from the filter popover (#233): right-click a tag to
  // rename (dialog) or delete (confirm). Left-click stays "filter only".
  const [tagMenu, setTagMenu] = useState<null | TagMenuState>(null);
  const [tagToRename, setTagToRename] = useState<null | string>(null);
  const [tagToDelete, setTagToDelete] = useState<null | string>(null);
  const [search, setSearch] = useState("");
  const [deletingIds, setDeletingIds] = useState<Set<string>>(new Set());
  const [batchDeleteConfirm, setBatchDeleteConfirm] = useState(false);
  const [batchTagDialogOpen, setBatchTagDialogOpen] = useState(false);
  const [batchSyncDialogOpen, setBatchSyncDialogOpen] = useState(false);
  const [batchToggling, setBatchToggling] = useState(false);
  const [checkingAll, setCheckingAll] = useState(false);
  const [checkingSkillId, setCheckingSkillId] = useState<null | string>(null);
  const [updatingSkillId, setUpdatingSkillId] = useState<null | string>(null);
  const [batchUpdating, setBatchUpdating] = useState(false);
  const [toolToggles, setToolToggles] = useState<null | SkillToolToggle[]>(null);
  const [togglingToolKey, setTogglingToolKey] = useState<null | string>(null);

  const [togglingTarget, setTogglingTarget] = useState<{ skillId: string; tool: string } | null>(
    null,
  );

  const [tagEditSkillId, setTagEditSkillId] = useState<null | string>(null);
  const [menuSkillId, setMenuSkillId] = useState<null | string>(null);
  const [skillToDelete, setSkillToDelete] = useState<ManagedSkill | null>(null);
  const [tagInput, setTagInput] = useState("");

  const { presetSkillOrder, reorder: reorderPresetSkills } = usePresetSkillOrder(
    viewedPreset,
    skills,
  );

  const { gitStatus, gitRemoteConfig } = useGitToolbarStatus(onRemote, skills);

  const viewedPresetName = viewedPreset?.name || t("mySkills.currentPresetFallback");

  // Skills with an unresolved sync conflict get a "needs attention" badge
  // that jumps to the Backup page (merge-engine design §4 UI).
  const [conflictIds, setConflictIds] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (onRemote) return;
    api
      .gitBackupPendingConflicts()
      .then((rows) => setConflictIds(new Set(rows.map((row) => row.skill_id))))
      .catch(() => setConflictIds(new Set()));
  }, [skills, onRemote]);

  const groupLabel = (key: string) => {
    if (groupBy === "tag") return key === NO_TAG_GROUP ? t("mySkills.tags.untagged") : key;

    if (groupBy === "source") return t(`mySkills.sourceFilter.${key}`, { defaultValue: key });

    return key === NOT_DEPLOYED
      ? t("mySkills.agentFilter.notDeployed")
      : getToolDisplayName(key, tools);
  };

  const refreshAllTags = () =>
    api.getAllTags().then(setAllTags, () => {
      // not critical
    });

  useEffect(() => {
    void refreshAllTags();
  }, [skills]);

  // Prune tag filters whose pill disappeared (e.g. its last skill was deleted),
  // otherwise a stale filter silently hides everything. An empty skill list
  // says nothing about which tags are valid, so wait for one before pruning.
  // A tag still carried by a loaded skill counts as available even when it is
  // missing from `allTags`: that list is refetched asynchronously and lags
  // `skills`, and in that window a rename would otherwise drop the filter that
  // `replaceTagInFilters` just moved onto the new name.
  const [prunedFor, setPrunedFor] = useState({ allTags, skills });

  if (prunedFor.allTags !== allTags || prunedFor.skills !== skills) {
    setPrunedFor({ allTags, skills });

    if (skills.length > 0) {
      const hasUntagged = skills.some((skill) => skill.tags.length === 0);
      const available = [...allTags, ...skills.flatMap((skill) => skill.tags)];
      setTagFilters((prev) => pruneStaleTagFilters(prev, available, hasUntagged));
    }
  }

  // Stable, so the open menu's Escape listener is not re-attached on every render.
  const closeTagMenu = useCallback(() => setTagMenu(null), []);

  const toggleFilter = <T,>(set: Set<T>, value: T): Set<T> => {
    const next = new Set(set);

    if (next.has(value)) next.delete(value);
    else next.add(value);

    return next;
  };

  // A filter can outlive the control that set it (the Tag category hides itself
  // once no tag is left), so the empty state carries the way out. `filterMode` is
  // reset too — its control never hides, but a button labelled "clear filters"
  // that leaves one of them on is a lie.
  const hasActiveFilters =
    search.trim() !== "" ||
    sourceFilters.size > 0 ||
    repositoryFilters.size > 0 ||
    tagFilters.size > 0 ||
    agentFilters.size > 0 ||
    creatorFilters.size > 0 ||
    updateFilters.size > 0 ||
    filterMode !== "all";

  // The chip row's "Clear" drops the filter categories but keeps search and
  // All/Enabled/Available, which have their own controls in the toolbar.
  const clearFilterCategories = () => {
    setSourceFilters(new Set());
    setRepositoryFilters(new Set());
    setTagFilters(new Set());
    setAgentFilters(new Set());
    setCreatorFilters(new Set());
    setUpdateFilters(new Set());
  };

  const clearFilters = () => {
    setSearch("");
    clearFilterCategories();
    setFilterMode("all");
  };

  const displayNames = useMemo(() => skillDisplayNames(skills), [skills]);

  const libraryQuery = useMemo<LibraryQuery>(
    () => ({
      search: search.toLowerCase(),
      sources: sourceFilters,
      repositories: repositoryFilters,
      tags: tagFilters,
      agents: agentFilters,
      creators: creatorFilters,
      updates: updateFilters,
      sortBy,
      groupBy,
      preset: viewedPreset
        ? { id: viewedPreset.id, order: presetSkillOrder, mode: filterMode }
        : undefined,
    }),
    [
      search,
      sourceFilters,
      repositoryFilters,
      tagFilters,
      agentFilters,
      creatorFilters,
      updateFilters,
      sortBy,
      groupBy,
      filterMode,
      viewedPreset,
      presetSkillOrder,
    ],
  );

  const displayNameOf = useCallback(
    (skill: ManagedSkill) => displayNames.get(skill.id) || skill.name,
    [displayNames],
  );

  const filtered = useMemo(
    () => sortLibrarySkills(filterLibrarySkills(skills, libraryQuery, displayNameOf), libraryQuery),
    [skills, libraryQuery, displayNameOf],
  );

  const filterCounts = useMemo(
    () => libraryFilterCounts(skills, libraryQuery, displayNameOf),
    [skills, libraryQuery, displayNameOf],
  );

  const groups = useMemo(
    () =>
      groupLibrarySkills(filtered, groupBy).map((group) => ({
        ...group,
        expanded:
          groupBy !== "repository" || isSourceExpanded(group, openBySource, !!search.trim()),
      })),
    [filtered, groupBy, openBySource, search],
  );

  const creatorOptions = useMemo(() => libraryCreators(skills), [skills]);

  const {
    isMultiSelect,
    setIsMultiSelect,
    selectedIds,
    toggleSelect,
    isAllSelected,
    anyDisabled,
    handleSelectAll,
    exitMultiSelect,
  } = useMultiSelect({
    items: skills,
    filtered,
    getKey: (s) => s.id,
    isItemActive: (s) => (viewedPreset ? s.preset_ids.includes(viewedPreset.id) : true),
    filterSignal: JSON.stringify([
      search,
      [...sourceFilters].sort(),
      [...repositoryFilters].sort(),
      [...tagFilters].sort(),
      [...agentFilters].sort(),
      [...creatorFilters].sort(),
      [...updateFilters].sort(),
      filterMode,
      viewedPreset?.id ?? null,
    ]),
    escapeEnabled: !batchTagDialogOpen && !batchSyncDialogOpen && !batchDeleteConfirm,
  });

  const hiddenCount = useMemo(
    () =>
      selectedIds.size
        ? countHiddenSelected(
            selectedIds,
            groups.flatMap((group) =>
              group.expanded ? group.skills.map((skill) => skill.id) : [],
            ),
          )
        : 0,
    [selectedIds, groups],
  );

  const selectionTexts = hiddenSelectionTexts(t, selectedIds.size, hiddenCount);

  const selectedSkill = useMemo(
    () => skills.find((skill) => skill.id === detailSkillId) || null,
    [detailSkillId, skills],
  );

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );

  const handleDragEnd = useCallback(
    async (event: DragEndEvent) => {
      const { active, over } = event;

      if (!over || active.id === over.id || !viewedPreset) return;

      // Only reorder enabled skills (they are always at the front)
      const enabledSkills = filtered.filter((s) => s.preset_ids.includes(viewedPreset.id));
      const oldIndex = enabledSkills.findIndex((s) => s.id === active.id);
      const newIndex = enabledSkills.findIndex((s) => s.id === over.id);

      if (oldIndex === -1 || newIndex === -1) return;

      const reordered = [...enabledSkills];
      const [moved] = reordered.splice(oldIndex, 1);
      reordered.splice(newIndex, 0, moved);

      await reorderPresetSkills(
        viewedPreset.id,
        reordered.map((s) => s.id),
      );
    },
    [filtered, viewedPreset, reorderPresetSkills],
  );

  // Reordering only makes sense in the flat preset view: grouped cards can
  // show one skill several times, and there is no single position to save.
  const canDrag = viewMode !== "matrix" && !!viewedPreset && groupBy === "none";

  useEffect(() => {
    let cancelled = false;

    const loadToggles = async () => {
      if (!selectedSkill || !viewedPreset) {
        setToolToggles(null);

        return;
      }

      if (!selectedSkill.preset_ids.includes(viewedPreset.id)) {
        setToolToggles(null);

        return;
      }

      try {
        const toggles = await api.getSkillToolToggles(selectedSkill.id, viewedPreset.id);

        if (!cancelled) setToolToggles(toggles);
      } catch {
        if (!cancelled) setToolToggles(null);
      }
    };

    loadToggles();

    return () => {
      cancelled = true;
    };
  }, [selectedSkill, viewedPreset]);

  const handleToggleSkillTool = async (toolKey: string, enabled: boolean) => {
    if (!selectedSkill || !viewedPreset) return;
    setTogglingToolKey(toolKey);

    try {
      await api.setSkillToolToggle(selectedSkill.id, viewedPreset.id, toolKey, enabled);
      const displayName = getToolDisplayName(toolKey, tools);
      toast.success(
        enabled
          ? t("mySkills.agentToggleEnabled", { agent: displayName })
          : t("mySkills.agentToggleDisabled", { agent: displayName }),
      );

      const [, toggles] = await Promise.all([
        refreshManagedSkills(),
        api.getSkillToolToggles(selectedSkill.id, viewedPreset.id),
      ]);

      setToolToggles(toggles);
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      await refreshManagedSkills();
    } finally {
      setTogglingToolKey(null);
    }
  };

  const handleToggleSkillTarget = useCallback(
    async (skill: ManagedSkill, toolKey: string, enabled: boolean) => {
      if (togglingTarget) return;
      setTogglingTarget({ skillId: skill.id, tool: toolKey });
      const displayName = getToolDisplayName(toolKey, tools);

      try {
        if (enabled) {
          await api.syncSkillToTool(skill.id, toolKey);
          toast.success(t("mySkills.targetInstalled", { name: skill.name, agent: displayName }));
        } else {
          await api.unsyncSkillFromTool(skill.id, toolKey);
          toast.success(t("mySkills.targetUninstalled", { name: skill.name, agent: displayName }));
        }

        await refreshManagedSkills();
      } catch (error: unknown) {
        toast.error(getErrorMessage(error, t("common.error")));
        await refreshManagedSkills();
      } finally {
        setTogglingTarget(null);
      }
    },
    [togglingTarget, tools, t, refreshManagedSkills],
  );

  const removeConfirmedManagedSkills = useCallback(
    async (hostId: null | string, ids: string[]) => {
      if (ids.length === 0) return;
      const key = queryKeys.managedSkills(hostId);
      await queryClient.cancelQueries({ queryKey: key, exact: true });
      const removed = new Set(ids);
      queryClient.setQueryData<ManagedSkill[]>(key, (current) =>
        current?.filter((skill) => !removed.has(skill.id)),
      );
    },
    [queryClient],
  );

  const refreshAfterManagedDelete = useCallback(
    async (hostId: null | string) => {
      await Promise.allSettled([
        refreshQuery(queryClient, managedSkillsQueryOptions(hostId)),
        refreshQuery(queryClient, presetsQueryOptions(hostId)),
        refreshQuery(queryClient, projectsQueryOptions(hostId)),
      ]);
    },
    [queryClient],
  );

  const handleDeleteSkill = useCallback(
    async (skill: ManagedSkill) => {
      const hostId = activeHostId;
      setDeletingIds((prev) => {
        if (prev.has(skill.id)) return prev;
        const next = new Set(prev);
        next.add(skill.id);

        return next;
      });

      try {
        await deleteManagedSkill.mutateAsync({ hostId, skillId: skill.id });
        await removeConfirmedManagedSkills(hostId, [skill.id]);

        if (viewMountedRef.current && detailSkillIdRef.current === skill.id) closeSkillDetail();

        if (viewMountedRef.current) toast.success(`${skill.name} ${t("mySkills.deleted")}`);
      } catch (error: unknown) {
        if (viewMountedRef.current) toast.error(getErrorMessage(error, t("common.error")));
      } finally {
        setSkillToDelete(null);
        setDeletingIds((prev) => {
          if (!prev.has(skill.id)) return prev;
          const next = new Set(prev);
          next.delete(skill.id);

          return next;
        });
        void refreshAfterManagedDelete(hostId);
      }
    },
    [
      activeHostId,
      closeSkillDetail,
      deleteManagedSkill,
      refreshAfterManagedDelete,
      removeConfirmedManagedSkills,
      t,
    ],
  );

  const handleBatchDelete = async () => {
    const ids = Array.from(selectedIds);
    const hostId = activeHostId;

    try {
      const result = await deleteManagedSkills.mutateAsync({ hostId, skillIds: ids });
      const confirmed = ids.filter((id) => !result.failed.includes(id));
      await removeConfirmedManagedSkills(hostId, confirmed);

      if (
        ids.includes(detailSkillIdRef.current ?? "") &&
        !result.failed.includes(detailSkillIdRef.current ?? "")
      ) {
        if (viewMountedRef.current) closeSkillDetail();
      }

      if (result.deleted > 0 && viewMountedRef.current) {
        toast.success(t("mySkills.batchDeleted", { count: result.deleted }));
      }

      if (result.failed.length > 0 && viewMountedRef.current) {
        toast.error(t("mySkills.batchDeleteFailed", { count: result.failed.length }));
      }
    } catch (error: unknown) {
      if (viewMountedRef.current) toast.error(getErrorMessage(error, t("common.error")));
    } finally {
      exitMultiSelect();
      setBatchDeleteConfirm(false);
      void refreshAfterManagedDelete(hostId);
    }
  };

  const handleBatchEditTags = async (adds: string[], removes: string[]) => {
    const selectedSkillsList = skills.filter((s) => selectedIds.has(s.id));
    let updated = 0;
    let failed = 0;

    for (const skill of selectedSkillsList) {
      const removeSet = new Set(removes);
      const remaining = skill.tags.filter((tag) => !removeSet.has(tag));
      const merged = [...remaining];

      for (const tag of adds) {
        if (!merged.includes(tag)) merged.push(tag);
      }

      const changed =
        merged.length !== skill.tags.length || merged.some((tag, i) => tag !== skill.tags[i]);

      if (!changed) continue;

      try {
        await api.setSkillTags(skill.id, merged);
        updated++;
      } catch {
        failed++;
      }
    }

    if (updated > 0) {
      toast.success(t("mySkills.batchTagsUpdated", { count: updated }));
    }

    if (failed > 0) {
      toast.error(t("mySkills.batchTagsFailed", { count: failed }));
    }

    await refreshManagedSkills();
    await refreshAllTags();
  };

  /**
   * Only the selected skills the toggle would actually change — a mixed selection
   * enables the ones that are off, so the button must not count the rest.
   */
  const togglableSelectedSkills = useMemo(
    () => (viewedPreset ? togglableSkills(skills, selectedIds, viewedPreset.id, anyDisabled) : []),
    [skills, selectedIds, viewedPreset, anyDisabled],
  );

  const handleBatchTogglePreset = async () => {
    if (!viewedPreset || batchToggling) return;
    const enabling = anyDisabled;
    let count = 0;
    let failed = 0;
    setBatchToggling(true);

    try {
      for (const skill of togglableSelectedSkills) {
        try {
          if (enabling) {
            await api.addSkillToPreset(skill.id, viewedPreset.id);
          } else {
            await api.removeSkillFromPreset(skill.id, viewedPreset.id);
          }

          count++;
        } catch {
          failed++;
          // continue with remaining
        }
      }

      if (count > 0) {
        toast.success(
          enabling ? t("mySkills.batchEnabled", { count }) : t("mySkills.batchDisabled", { count }),
        );
      }

      if (failed > 0) {
        toast.error(t("mySkills.batchToggleFailed", { count: failed }));
      }

      await Promise.all([refreshManagedSkills(), refreshPresets()]);
    } finally {
      setBatchToggling(false);
    }
  };

  const handleBatchSyncAgents = async (agentKeys: string[]) => {
    const selectedSkillsList = skills.filter((s) => selectedIds.has(s.id));
    let synced = 0;
    let failed = 0;

    for (const skill of selectedSkillsList) {
      for (const agentKey of agentKeys) {
        if (skill.targets.some((target) => target.tool === agentKey)) continue;

        try {
          await api.syncSkillToTool(skill.id, agentKey);
          synced++;
        } catch {
          failed++;
        }
      }
    }

    if (synced > 0) {
      toast.success(t("mySkills.batchSynced", { count: synced }));
    }

    if (failed > 0) {
      toast.error(t("mySkills.batchSyncFailed", { count: failed }));
    }

    await Promise.all([refreshManagedSkills(), refreshTools()]);
  };

  const handleBatchRefresh = async () => {
    const refreshableSkills = skills.filter(
      (skill) => selectedIds.has(skill.id) && canRefreshSkill(skill),
    );

    if (refreshableSkills.length === 0) return;

    setBatchUpdating(true);

    try {
      const result = await api.batchUpdateSkills(refreshableSkills.map((skill) => skill.id));

      if (result.refreshed > 0) {
        toast.success(t("mySkills.batchUpdated", { count: result.refreshed }));
      }

      if (result.source_gone?.length)
        toast.info(t("mySkills.batchSourceGone", { count: result.source_gone.length }));

      if (result.unchanged > 0) {
        toast.info(t("mySkills.batchAlreadyUpToDate", { count: result.unchanged }));
      }

      if (result.held_back.length > 0) {
        toast.warning(
          t("mySkills.batchHeldBack", {
            count: result.held_back.length,
            names: result.held_back.slice(0, 3).join("、"),
          }),
        );
      }

      if (result.failed.length > 0) {
        toast.error(t("mySkills.batchUpdateFailed", { count: result.failed.length }));
      }
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    } finally {
      await refreshManagedSkills();
      setBatchUpdating(false);
    }
  };

  /** The update the user has been asked to confirm, and what it would remove. */
  const [pendingRemoval, setPendingRemoval] = useState<{
    skill: ManagedSkill;
    removals: api.PendingRemoval[];
    approval: null | string;
    /** Set when the pending replacement is a relink, so confirming re-uses the
     *  directory the user already chose instead of asking for it again. */
    relinkSource?: string;
  } | null>(null);

  const handleUpdateAvailableSkills = async () => {
    const updatableSkills = skills.filter(
      (skill) => skill.update_status === "update_available" && canRefreshSkill(skill),
    );

    if (updatableSkills.length === 0) return;

    setBatchUpdating(true);

    try {
      const result = await api.batchUpdateSkills(updatableSkills.map((skill) => skill.id));

      if (result.refreshed > 0) {
        toast.success(t("mySkills.batchUpdated", { count: result.refreshed }));
      }

      if (result.source_gone?.length)
        toast.info(t("mySkills.batchSourceGone", { count: result.source_gone.length }));

      if (result.unchanged > 0) {
        toast.info(t("mySkills.batchAlreadyUpToDate", { count: result.unchanged }));
      }

      if (result.held_back.length > 0) {
        toast.warning(
          t("mySkills.batchHeldBack", {
            count: result.held_back.length,
            names: result.held_back.slice(0, 3).join("、"),
          }),
        );
      }

      if (result.failed.length > 0) {
        toast.error(t("mySkills.batchUpdateFailed", { count: result.failed.length }));
      }
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    } finally {
      await refreshManagedSkills();
      setBatchUpdating(false);
    }
  };

  const handleTogglePreset = async (skill: ManagedSkill, presetId: string) => {
    const preset = presets.find((p) => p.id === presetId)?.name ?? presetId;

    try {
      if (skill.preset_ids.includes(presetId)) {
        await api.removeSkillFromPreset(skill.id, presetId);
        toast.success(t("mySkills.disabledInPreset", { name: skill.name, preset }));
      } else {
        await api.addSkillToPreset(skill.id, presetId);
        toast.success(t("mySkills.enabledInPreset", { name: skill.name, preset }));
      }
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    }

    await Promise.all([refreshManagedSkills(), refreshPresets()]);
  };

  const handleCheckAllUpdates = async () => {
    setCheckingAll(true);

    try {
      await api.checkAllSkillUpdates(true);
      toast.success(t("mySkills.updateActions.checkedAll"));
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    } finally {
      await refreshManagedSkills();
      setCheckingAll(false);
    }
  };

  const handleCheckUpdate = async (skill: ManagedSkill) => {
    setCheckingSkillId(skill.id);

    try {
      await api.checkSkillUpdate(skill.id, true);
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      await refreshManagedSkills();
    } finally {
      setCheckingSkillId(null);
    }
  };

  const handleRefreshSkill = async (skill: ManagedSkill, approvedRemovals?: string) => {
    setUpdatingSkillId(skill.id);

    try {
      if (skill.source_type === "local" || skill.source_type === "import") {
        const result = await api.reimportLocalSkill(skill.id, approvedRemovals);

        if (result.pending_removals.length > 0) {
          setPendingRemoval({
            skill,
            removals: result.pending_removals,
            approval: result.removal_approval,
          });

          return;
        }

        toast.success(t("mySkills.updateActions.reimported"));
      } else {
        const result = await api.updateSkill(skill.id, approvedRemovals);

        // Nothing was changed: the update would have taken away files the new
        // version does not have. Show them and let the user decide (#256).
        if (result.pending_removals.length > 0) {
          setPendingRemoval({
            skill,
            removals: result.pending_removals,
            approval: result.removal_approval,
          });

          return;
        }

        if (result.skill.update_status === "source_gone") {
          toast.info(t("mySkills.updateStatus.sourceGone"));
        } else if (result.content_changed) {
          toast.success(t("mySkills.updateActions.updated"));
        } else {
          toast.info(t("mySkills.updateActions.alreadyUpToDate"));
        }
      }

      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      await refreshManagedSkills();
    } finally {
      setUpdatingSkillId(null);
    }
  };

  const handleRelinkSource = async (
    skill: ManagedSkill,
    presetSource?: string,
    approvedRemovals?: string,
  ) => {
    const selected =
      presetSource ??
      (await pickPath({ directory: true }, { startPath: skill.source_ref ?? undefined }));

    if (!selected) return;

    setUpdatingSkillId(skill.id);

    try {
      const result = await api.relinkLocalSkillSource(skill.id, selected, approvedRemovals);

      if (result.pending_removals.length > 0) {
        setPendingRemoval({
          skill,
          removals: result.pending_removals,
          approval: result.removal_approval,
          relinkSource: selected,
        });

        return;
      }

      toast.success(t("mySkills.updateActions.relinked"));
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      await refreshManagedSkills();
    } finally {
      setUpdatingSkillId(null);
    }
  };

  const handleDetachSource = async (skill: ManagedSkill) => {
    setUpdatingSkillId(skill.id);

    try {
      await api.detachLocalSkillSource(skill.id);
      toast.success(t("mySkills.updateActions.detachedSource"));
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      await refreshManagedSkills();
    } finally {
      setUpdatingSkillId(null);
    }
  };

  const handleAddTag = async (skill: ManagedSkill, inputValue?: string) => {
    const trimmed = (inputValue ?? tagInput).trim();

    if (!trimmed || skill.tags.includes(trimmed)) {
      setTagInput("");

      return false;
    }

    try {
      await api.setSkillTags(skill.id, [...skill.tags, trimmed]);
      toast.success(t("mySkills.tags.tagAdded"));
      setTagEditSkillId(null);
      setTagInput("");
      await refreshManagedSkills();

      return true;
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));

      return false;
    }
  };

  const handleRemoveTag = async (skill: ManagedSkill, tagToRemove: string) => {
    try {
      await api.setSkillTags(
        skill.id,
        skill.tags.filter((t) => t !== tagToRemove),
      );
      toast.success(t("mySkills.tags.tagsUpdated"));
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    }
  };

  // Throws on failure so the rename dialog stays open (it only closes after a
  // resolved onRename), matching how RenamePresetDialog behaves.
  const handleRenameTag = async (newName: string) => {
    const oldName = tagToRename;

    if (oldName === null) return;
    const trimmed = newName.trim();

    if (!trimmed || trimmed === oldName) return;

    try {
      await api.renameTag(oldName, trimmed);
      setTagFilters((prev) => replaceTagInFilters(prev, oldName, trimmed));
      toast.success(t("mySkills.tags.tagRenamed"));
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
      throw error;
    }
  };

  const handleDeleteTag = async () => {
    const tag = tagToDelete;

    if (tag === null) return;

    try {
      await api.deleteTag(tag);
      setTagFilters((prev) => replaceTagInFilters(prev, tag));
      toast.success(t("mySkills.tags.tagDeleted"));
      await refreshManagedSkills();
    } catch (error: unknown) {
      toast.error(getErrorMessage(error, t("common.error")));
    }
  };

  const getGitStatusMeta = (mode: GitBackupMode) => {
    if (mode === "loading") {
      return {
        icon: Loader2,
        label: t("backup.status.loading"),
        className: "text-muted",
        iconClassName: "animate-spin",
      };
    }

    if (mode === "uninitialized" || mode === "needs_remote") {
      return {
        icon: GitBranch,
        label: t("backup.status.notConnected"),
        className: "text-muted",
        iconClassName: "",
      };
    }

    if (mode === "needs_fix") {
      return {
        icon: Wrench,
        label: t("backup.status.needsFix"),
        className: "text-red-500",
        iconClassName: "",
      };
    }

    if (mode === "pending_changes") {
      return {
        icon: ArrowUpCircle,
        label: t("backup.status.pending"),
        className: "text-amber-600 dark:text-amber-400",
        iconClassName: "",
      };
    }

    return {
      icon: CheckCircle2,
      label: t("backup.status.synced"),
      className: "text-muted",
      iconClassName: "",
    };
  };

  const anyRefreshableSelected = useMemo(
    () => skills.some((skill) => selectedIds.has(skill.id) && canRefreshSkill(skill)),
    [skills, selectedIds],
  );

  const availableUpdateCount = useMemo(
    () =>
      skills.filter((skill) => skill.update_status === "update_available" && canRefreshSkill(skill))
        .length,
    [skills],
  );

  const refreshableSelectedCount = useMemo(
    () => skills.filter((skill) => selectedIds.has(skill.id) && canRefreshSkill(skill)).length,
    [skills, selectedIds],
  );

  const filterCategories: FilterCategory[] = [
    {
      key: "source",
      label: t("mySkills.filterPopover.categories.source"),
      options: channelsForSkills(skills).map((src) => ({
        key: src,
        label: channelLabel(t, src),
        count: filterCounts.sources.get(src) ?? 0,
        icon: sourceIcon(src),
      })),
      selected: sourceFilters,
      onToggle: (key) => setSourceFilters((prev) => toggleFilter(prev, key)),
      onClear: () => setSourceFilters(new Set()),
    },
    {
      key: "repository",
      label: t("mySkills.filterPopover.categories.repository"),
      options: filterCounts.repositories.map(({ key, count, label }) => ({
        key,
        count,
        label: label || t("mySkills.sourcePicker.unknownSource"),
      })),
      selected: repositoryFilters,
      onToggle: (key) => setRepositoryFilters((prev) => toggleFilter(prev, key)),
      onClear: () => setRepositoryFilters(new Set()),
    },
    {
      key: "creator",
      label: t("mySkills.filterPopover.categories.creator"),
      hidden: creatorOptions.length < 2,
      options: creatorOptions.map(({ key, creator }) => ({
        key,
        label: key === LOCAL_CREATOR ? t("mySkills.creator.local") : creatorLabel(creator),
        count: filterCounts.creators.get(key) ?? 0,
        badge: (
          <CreatorBadge creator={creator} linked={false} size="md" className="text-secondary" />
        ),
      })),
      selected: creatorFilters,
      onToggle: (key) => setCreatorFilters((prev) => toggleFilter(prev, key)),
      onClear: () => setCreatorFilters(new Set()),
    },
    {
      key: "tag",
      label: t("mySkills.filterPopover.categories.tag"),
      hidden: allTags.length === 0,
      options: [
        ...(skills.some((s) => s.tags.length === 0)
          ? [
              {
                key: UNTAGGED_FILTER,
                label: t("mySkills.tags.untagged"),
                count: filterCounts.tags.get(UNTAGGED_FILTER) ?? 0,
                icon: <CircleSlash className="h-3 w-3 shrink-0 text-muted" />,
              },
            ]
          : []),
        ...allTags.map((tag) => ({
          key: tag,
          label: tag,
          count: filterCounts.tags.get(tag) ?? 0,
          icon: (
            <span
              className={cn("h-2 w-2 shrink-0 rounded-full", getTagActiveColor(tag, allTags))}
            />
          ),
          title: t("mySkills.tags.manageHint"),
          onContextMenu: (e: React.MouseEvent) => {
            e.preventDefault();
            setTagMenu({
              tag,
              x: Math.min(e.clientX, window.innerWidth - 160),
              y: Math.min(e.clientY, window.innerHeight - 90),
            });
          },
        })),
      ],
      selected: tagFilters,
      onToggle: (key) => setTagFilters((prev) => toggleFilter(prev, key)),
      onClear: () => setTagFilters(new Set()),
    },
    {
      key: "agent",
      label: t("mySkills.filterPopover.categories.agent"),
      options: [
        ...tools
          .filter((tool) => tool.installed)
          .map((tool) => ({
            key: tool.key,
            label: tool.display_name,
            count: filterCounts.agents.get(tool.key) ?? 0,
            icon: (
              <AgentIcon
                agentKey={tool.key}
                displayName={tool.display_name}
                className="h-4 w-4 rounded-[3px]"
              />
            ),
          })),
        {
          key: NOT_DEPLOYED,
          label: t("mySkills.agentFilter.notDeployed"),
          count: filterCounts.agents.get(NOT_DEPLOYED) ?? 0,
          icon: <CircleSlash className="h-3 w-3 shrink-0 text-muted" />,
        },
      ],
      selected: agentFilters,
      onToggle: (key) => setAgentFilters((prev) => toggleFilter(prev, key)),
      onClear: () => setAgentFilters(new Set()),
    },
    {
      key: "update",
      label: t("mySkills.filterPopover.categories.update"),
      options: LIBRARY_UPDATE_FILTERS.map((bucket) => ({
        key: bucket,
        label: t(`mySkills.updateFilter.${bucket}`),
        count: filterCounts.updates.get(bucket) ?? 0,
      })),
      selected: updateFilters,
      onToggle: (key) => {
        const bucket = LIBRARY_UPDATE_FILTERS.find((known) => known === key);

        if (bucket) setUpdateFilters((prev) => toggleFilter(prev, bucket));
      },
      onClear: () => setUpdateFilters(new Set()),
    },
  ];

  const skillItemProps = (skill: ManagedSkill): LibrarySkillItemProps => {
    return {
      skill,
      hideCreator: groupBy === "creator",
      displayName: displayNames.get(skill.id) || skill.name,
      enabledInPreset: viewedPreset ? skill.preset_ids.includes(viewedPreset.id) : false,
      hasViewedPreset: !!viewedPreset,
      viewedPresetName,
      tools,
      allTags,
      isMultiSelect,
      selected: selectedIds.has(skill.id),
      canDrag,
      deleting: deletingIds.has(skill.id),
      hasConflict: conflictIds.has(skill.id),
      checking: checkingSkillId === skill.id,
      updating: updatingSkillId === skill.id,
      menuOpen: menuSkillId === skill.id,
      pendingTool: togglingTarget?.skillId === skill.id ? togglingTarget.tool : null,
      onToggleSelect: toggleSelect,
      onOpenDetail: openSkillDetailById,
      onOpenBackup: () => navigate({ to: "/backup" }),
      onMenuSkillChange: setMenuSkillId,
      onCheckUpdate: handleCheckUpdate,
      onRefresh: handleRefreshSkill,
      onRelinkSource: handleRelinkSource,
      onDetachSource: handleDetachSource,
      onDelete: setSkillToDelete,
      onTogglePreset: (s) => {
        if (viewedPreset) void handleTogglePreset(s, viewedPreset.id);
      },
      onToggleTarget: handleToggleSkillTarget,
    };
  };

  return (
    <ResourceWorkspace
      scope={{ kind: "library" }}
      skills={
        <div className="app-page gap-4">
          <p
            className="flex flex-wrap gap-x-5 gap-y-1 text-[13px] text-secondary"
            aria-live="polite"
          >
            <label className="flex items-center gap-2">
              {t("workspace.browsePreset")}
              <select
                className="app-input"
                aria-label={t("workspace.browsePreset")}
                value={viewedPreset?.id ?? ""}
                onChange={async (event) => {
                  const value = event.target.value;

                  if (await workspaceChanges.confirmLeave()) setViewedPresetId(value);
                }}
              >
                {presets.map((preset) => (
                  <option key={preset.id} value={preset.id}>
                    {preset.name}
                  </option>
                ))}
              </select>
            </label>
            <span className="sr-only">
              {t("mySkills.viewingPreset", { name: viewedPreset?.name ?? t("common.none") })}
            </span>
            <span>
              {t("mySkills.sharedPreset", { name: activePreset?.name ?? t("common.none") })}
            </span>
          </p>
          <div className="space-y-3">
            <div className="flex min-w-0 flex-wrap items-center gap-3">
              {" "}
              <div className="relative w-full min-w-[200px] max-w-[280px]">
                <Search className="absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted" />
                <input
                  type="text"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder={t("mySkills.searchPlaceholder")}
                  aria-label={t("mySkills.searchPlaceholder")}
                  className="app-input w-full pl-9 font-medium"
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                />
              </div>
              <div className="app-segmented app-toolbar-segmented shrink-0">
                {(["all", "enabled", "available"] as const).map((mode) => (
                  <button
                    key={mode}
                    onClick={() => setFilterMode(mode)}
                    className={cn(
                      "app-segmented-button",
                      filterMode === mode && "app-segmented-button-active",
                    )}
                  >
                    {t(`mySkills.filters.${mode}`)}
                  </button>
                ))}
              </div>
              <LibraryFilterPopover
                categories={filterCategories}
                onClearAll={clearFilterCategories}
                holdOpen={tagMenu !== null || tagToRename !== null || tagToDelete !== null}
              />
            </div>
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div
                role="group"
                aria-label={t("mySkills.displayOptions")}
                className="flex min-w-0 flex-wrap items-center gap-2"
              >
                {" "}
                <select
                  value={groupBy}
                  onChange={(e) => {
                    if (isLibraryGroupBy(e.target.value)) chooseGroupBy(e.target.value);
                  }}
                  className="app-input shrink-0 py-2 font-medium"
                  title={t("mySkills.groupBy.label")}
                  aria-label={t("mySkills.groupBy.label")}
                >
                  {LIBRARY_GROUP_BY_OPTIONS.map((option) => (
                    <option key={option} value={option}>
                      {t(`mySkills.groupBy.${option}`)}
                    </option>
                  ))}
                </select>
                <select
                  value={sortBy}
                  onChange={(e) => {
                    if (isLibrarySortBy(e.target.value)) chooseSortBy(e.target.value);
                  }}
                  className="app-input shrink-0 py-2 font-medium"
                  title={t("mySkills.sortBy.label")}
                  aria-label={t("mySkills.sortBy.label")}
                >
                  {LIBRARY_SORT_BY_OPTIONS.map((option) => (
                    <option key={option} value={option}>
                      {t(`mySkills.sortBy.${option}`)}
                    </option>
                  ))}
                </select>
                <div className="app-segmented flex-wrap">
                  {" "}
                  <button
                    type="button"
                    onClick={() => setViewMode("matrix")}
                    aria-label={t("workspace.matrixView")}
                    aria-pressed={viewMode === "matrix"}
                    className={cn(
                      "rounded-md p-2",
                      viewMode === "matrix" ? "bg-surface-active text-secondary" : "text-muted",
                    )}
                  >
                    <Table2 className="h-4 w-4" />
                  </button>
                  <button
                    onClick={() => setViewMode("grid")}
                    data-testid="view-grid"
                    aria-label={t("mySkills.view.grid")}
                    aria-pressed={viewMode === "grid"}
                    className={cn(
                      "rounded-md p-2 transition-colors outline-none",
                      viewMode === "grid"
                        ? "bg-surface-active text-secondary"
                        : "text-muted hover:text-tertiary",
                    )}
                  >
                    <LayoutGrid className="h-4 w-4" />
                  </button>
                  <button
                    onClick={() => setViewMode("list")}
                    data-testid="view-list"
                    aria-label={t("mySkills.view.list")}
                    aria-pressed={viewMode === "list"}
                    className={cn(
                      "rounded-md p-2 transition-colors outline-none",
                      viewMode === "list"
                        ? "bg-surface-active text-secondary"
                        : "text-muted hover:text-tertiary",
                    )}
                  >
                    <List className="h-4 w-4" />
                  </button>
                  {/* Selection can stay active in either view. */}
                  <span
                    aria-hidden="true"
                    className="mx-1 h-5 w-px shrink-0 self-center bg-border-subtle"
                  />
                  <button
                    type="button"
                    aria-pressed={isMultiSelect}
                    onClick={() => (isMultiSelect ? exitMultiSelect() : setIsMultiSelect(true))}
                    className={cn(
                      "app-segmented-button inline-flex items-center gap-1.5 hover:bg-surface-hover focus-visible:ring-2 focus-visible:ring-border",
                      isMultiSelect &&
                        "app-segmented-button-active hover:bg-surface-active hover:text-secondary",
                    )}
                  >
                    <SquareCheck className="h-4 w-4" />
                    {isMultiSelect ? t("mySkills.cancelSelect") : t("mySkills.selectMode")}
                  </button>
                </div>
              </div>
              <details className="relative">
                <summary className="app-button-secondary cursor-pointer">
                  {t("mySkills.libraryActions")}
                </summary>
                <div
                  role="group"
                  aria-label={t("mySkills.libraryActions")}
                  className="absolute right-0 z-30 mt-2 flex w-max flex-wrap gap-2 rounded-lg border border-border bg-surface p-2 shadow-lg"
                >
                  {" "}
                  {!onRemote &&
                    (() => {
                      const mode = gitBackupMode(gitStatus, gitRemoteConfig);
                      const meta = getGitStatusMeta(mode);
                      const Icon = meta.icon;

                      return (
                        <button
                          type="button"
                          onClick={() => navigate({ to: "/backup" })}
                          className={cn(
                            "inline-flex items-center gap-1 rounded-md px-3 py-2 text-[13px] font-medium transition-colors hover:bg-surface-hover hover:text-secondary",
                            meta.className,
                          )}
                          title={t("sidebar.backup")}
                        >
                          <Icon className={cn("h-3.5 w-3.5", meta.iconClassName)} />
                          {meta.label}
                        </button>
                      );
                    })()}
                  <button
                    onClick={handleCheckAllUpdates}
                    disabled={checkingAll}
                    className={cn(
                      "mr-2 inline-flex items-center gap-1 rounded-md pr-3 py-2 text-[13px] font-medium text-muted transition-colors hover:bg-surface-hover hover:text-secondary disabled:opacity-50",
                      onRemote ? "pl-3" : "ml-2 border-l border-border-subtle pl-4",
                    )}
                  >
                    <RefreshCw className={cn("h-3.5 w-3.5", checkingAll && "animate-spin")} />
                    {t("mySkills.updateActions.checkAll")}
                  </button>
                  <button
                    onClick={handleUpdateAvailableSkills}
                    disabled={batchUpdating || availableUpdateCount === 0}
                    className="mr-2 inline-flex items-center gap-1 rounded-md px-3 py-2 text-[13px] font-medium text-accent-light transition-colors hover:bg-accent-bg disabled:opacity-50"
                  >
                    <RotateCcw className={cn("h-3.5 w-3.5", batchUpdating && "animate-spin")} />
                    {t("mySkills.updateActions.updateAvailable", { count: availableUpdateCount })}
                  </button>
                </div>
              </details>
            </div>
          </div>

          <LibraryFilterChips
            categories={filterCategories}
            onClearAll={clearFilterCategories}
            className="-mb-2 -mt-3 px-1"
          />

          {isMultiSelect && (
            <MultiSelectToolbar
              selectedCount={selectedIds.size}
              isAllSelected={isAllSelected}
              actions={[
                ...(viewedPreset && togglableSelectedSkills.length > 0
                  ? [
                      {
                        key: "toggle",
                        tone: "primary" as const,
                        label: anyDisabled
                          ? t("mySkills.batchEnable", { count: togglableSelectedSkills.length })
                          : t("mySkills.batchDisable", { count: togglableSelectedSkills.length }),
                        icon: anyDisabled ? (
                          <CheckCircle2 className="h-3.5 w-3.5" />
                        ) : (
                          <Circle className="h-3.5 w-3.5" />
                        ),
                        busy: batchToggling,
                        onSelect: handleBatchTogglePreset,
                      },
                    ]
                  : []),
                {
                  key: "sync",
                  label: t("mySkills.batchSyncAgents", { count: selectedIds.size }),
                  icon: <Share2 className="h-3.5 w-3.5" />,
                  onSelect: () => setBatchSyncDialogOpen(true),
                },
                {
                  key: "tags",
                  label: t("mySkills.batchEditTags", { count: selectedIds.size }),
                  icon: <Tag className="h-3.5 w-3.5" />,
                  onSelect: () => setBatchTagDialogOpen(true),
                },
              ]}
              overflowActions={[
                ...(anyRefreshableSelected
                  ? [
                      {
                        key: "update",
                        label: t("mySkills.batchUpdate", { count: refreshableSelectedCount }),
                        icon: <RotateCcw className="h-3.5 w-3.5" />,
                        busy: batchUpdating,
                        onSelect: handleBatchRefresh,
                      },
                    ]
                  : []),
                {
                  key: "delete",
                  tone: "danger" as const,
                  label: t("mySkills.deleteSelected", { count: selectedIds.size }),
                  icon: <Trash2 className="h-3.5 w-3.5" />,
                  onSelect: () => setBatchDeleteConfirm(true),
                },
              ]}
              labels={{
                hint: t("mySkills.selectHint"),
                selected: t("mySkills.selectedCount", { count: selectedIds.size }),
                hiddenSelected: selectionTexts.toolbarNote,
                selectAll: t("mySkills.selectAll"),
                deselectAll: t("mySkills.deselectAll"),
                cancel: t("common.cancel"),
                more: t("mySkills.moreActions"),
              }}
              onSelectAll={handleSelectAll}
              onCancel={exitMultiSelect}
            />
          )}

          {filtered.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center pb-20 text-center">
              <Layers className="mb-4 h-12 w-12 text-faint" />
              <h3 className="mb-1.5 text-[14px] font-semibold text-tertiary">
                {t("mySkills.noSkills")}
              </h3>
              <p className="text-[13px] text-muted">
                {skills.length === 0 ? t("mySkills.addFirst") : t("mySkills.noMatch")}
              </p>
              {hasActiveFilters && (
                <button onClick={clearFilters} className="app-button-secondary mt-4">
                  {t("mySkills.clearFilters")}
                </button>
              )}
            </div>
          ) : (
            <DndContext
              sensors={sensors}
              collisionDetection={closestCenter}
              onDragEnd={handleDragEnd}
            >
              <SortableContext
                items={filtered.map((s) => s.id)}
                strategy={viewMode === "grid" ? rectSortingStrategy : verticalListSortingStrategy}
              >
                <div className="flex flex-col gap-6 pb-8">
                  {groups.map((group) => (
                    <section key={group.key || "all"}>
                      {groupBy !== "none" && (
                        <h3 className="mb-2 flex items-baseline gap-2 text-[12px] font-semibold uppercase tracking-wide text-muted">
                          {groupBy === "repository" ? (
                            <button
                              className="flex items-center gap-1"
                              type="button"
                              disabled={!!search.trim()}
                              aria-expanded={group.expanded}
                              onClick={() =>
                                setOpenBySource((prev) => ({
                                  ...prev,
                                  [group.key]: !group.expanded,
                                }))
                              }
                            >
                              <ChevronRight
                                className={cn("h-4 w-4", group.expanded && "rotate-90")}
                              />
                              {group.label || t("mySkills.sourcePicker.unknownSource")}
                            </button>
                          ) : groupBy === "creator" ? (
                            <CreatorBadge
                              creator={skillCreator(group.skills[0])}
                              className="self-center normal-case tracking-normal"
                            />
                          ) : (
                            groupLabel(group.key)
                          )}
                          <span className="font-normal text-faint">{group.skills.length}</span>
                        </h3>
                      )}
                      {!group.expanded ? null : viewMode === "matrix" ? (
                        <SkillMatrix
                          library={group.skills}
                          agents={tools.filter((tool) => tool.installed && tool.enabled)}
                          inspect={(id) =>
                            isMultiSelect ? toggleSelect(id) : openSkillDetailById(id)
                          }
                          selection={
                            isMultiSelect ? { ids: selectedIds, toggle: toggleSelect } : undefined
                          }
                          details={(id) => {
                            const skill = group.skills.find((item) => item.id === id)!;

                            return (
                              <LibrarySkillCard
                                {...skillItemProps(skill)}
                                tagEditing={tagEditSkillId === id}
                                tagInput={tagInput}
                                onTagInputChange={setTagInput}
                                onTagEditSkillChange={setTagEditSkillId}
                                onAddTag={handleAddTag}
                                onRemoveTag={handleRemoveTag}
                              />
                            );
                          }}
                        />
                      ) : (
                        <div
                          style={
                            viewMode === "grid"
                              ? {
                                  gridTemplateColumns:
                                    "repeat(auto-fit, minmax(min(100%, 300px), 1fr))",
                                }
                              : undefined
                          }
                          className={cn(
                            viewMode === "grid" ? "grid gap-3" : "flex flex-col gap-0.5",
                          )}
                        >
                          {group.skills.map((skill) => {
                            const itemProps = skillItemProps(skill);

                            return viewMode === "grid" ? (
                              <LibrarySkillCard
                                key={skill.id}
                                {...itemProps}
                                tagEditing={tagEditSkillId === skill.id}
                                tagInput={tagInput}
                                onTagInputChange={setTagInput}
                                onTagEditSkillChange={setTagEditSkillId}
                                onAddTag={handleAddTag}
                                onRemoveTag={handleRemoveTag}
                              />
                            ) : (
                              <LibrarySkillRow key={skill.id} {...itemProps} />
                            );
                          })}
                        </div>
                      )}
                    </section>
                  ))}
                </div>
              </SortableContext>
            </DndContext>
          )}

          <SkillDetailPanel
            key={selectedSkill?.id ?? "skill-detail-empty"}
            skill={selectedSkill}
            onClose={closeSkillDetail}
            tools={tools}
            toolToggles={toolToggles}
            togglingTool={togglingToolKey}
            onToggleTool={handleToggleSkillTool}
            presets={presets}
            {...(selectedSkill && {
              menuActions: librarySkillActions(skillItemProps(selectedSkill), t),
              canRefresh: canRefreshSkill(selectedSkill),
              updating: updatingSkillId === selectedSkill.id,
              checking: checkingSkillId === selectedSkill.id,
              refreshLabel: refreshLabel(selectedSkill, t),
              onRefresh: () => void handleRefreshSkill(selectedSkill),
              onCheckUpdate: () => void handleCheckUpdate(selectedSkill),
              onRelinkSource: () => void handleRelinkSource(selectedSkill),
              onDetachSource: () => void handleDetachSource(selectedSkill),
            })}
            onToggleMembership={handleTogglePreset}
            isActivePreset={!!viewedPreset && viewedPreset.id === activePreset?.id}
            viewedPresetName={viewedPreset?.name}
            inViewedPreset={!!viewedPreset && selectedSkill?.preset_ids.includes(viewedPreset.id)}
            allTags={allTags}
            onAddTag={selectedSkill ? (tag) => handleAddTag(selectedSkill, tag) : undefined}
            onRemoveTag={
              selectedSkill ? (tag) => void handleRemoveTag(selectedSkill, tag) : undefined
            }
            projects={projects}
            onProjectsChanged={refreshProjects}
          />

          <ConfirmDialog
            open={pendingRemoval !== null}
            tone="warning"
            title={t("mySkills.updateActions.removalTitle")}
            message={t("mySkills.updateActions.removalMessage", {
              name: pendingRemoval?.skill.name ?? "",
              count: pendingRemoval?.removals.length ?? 0,
            })}
            // Every path, never a truncated sample: recognising one's own file is
            // the whole point, and it might be the twenty-first.
            details={pendingRemoval?.removals.map((r) =>
              r.location === "library" ? r.path : `${r.location}: ${r.path}`,
            )}
            confirmLabel={t("mySkills.updateActions.removalConfirm")}
            onClose={() => setPendingRemoval(null)}
            onConfirm={async () => {
              const target = pendingRemoval?.skill;
              const approval = pendingRemoval?.approval ?? undefined;
              const relinkSource = pendingRemoval?.relinkSource;
              setPendingRemoval(null);

              if (!target) return;

              if (relinkSource) {
                await handleRelinkSource(target, relinkSource, approval);
              } else {
                await handleRefreshSkill(target, approval);
              }
            }}
          />
          <ConfirmDialog
            open={batchDeleteConfirm}
            message={selectionTexts.deleteConfirm}
            onClose={() => setBatchDeleteConfirm(false)}
            onConfirm={handleBatchDelete}
          />
          <ConfirmDialog
            open={skillToDelete !== null}
            title={t("mySkills.delete")}
            message={t("mySkills.deleteConfirm", { name: skillToDelete?.name || "" })}
            onClose={() => setSkillToDelete(null)}
            onConfirm={async () => {
              if (skillToDelete) await handleDeleteSkill(skillToDelete);
            }}
          />
          <ConfirmDialog
            open={tagToDelete !== null}
            title={t("mySkills.tags.deleteTag")}
            message={t("mySkills.tags.deleteConfirm", { tag: tagToDelete || "" })}
            onClose={() => setTagToDelete(null)}
            onConfirm={handleDeleteTag}
          />
          <TagRenameDialog
            open={tagToRename !== null}
            currentName={tagToRename || ""}
            onClose={() => setTagToRename(null)}
            onRename={handleRenameTag}
          />
          {tagMenu && (
            <TagContextMenu
              menu={tagMenu}
              onClose={closeTagMenu}
              onRename={setTagToRename}
              onDelete={setTagToDelete}
            />
          )}
          <BatchTagDialog
            open={batchTagDialogOpen}
            skills={skills.filter((s) => selectedIds.has(s.id))}
            allTags={allTags}
            onClose={() => setBatchTagDialogOpen(false)}
            onApply={handleBatchEditTags}
          />

          <BatchSyncAgentDialog
            open={batchSyncDialogOpen}
            skills={skills.filter((s) => selectedIds.has(s.id))}
            tools={tools}
            onClose={() => setBatchSyncDialogOpen(false)}
            onApply={handleBatchSyncAgents}
          />
        </div>
      }
    />
  );
}
