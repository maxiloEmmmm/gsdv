import { setLanguage, t } from "../i18n.js";
import Button from "ant-design-vue/es/button";
import Drawer from "ant-design-vue/es/drawer";
import { useVirtualizer } from "@tanstack/vue-virtual";
import {
  computed,
  defineComponent,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
} from "vue";
import { sessionActivity, sessionEvents } from "../sessionEvents";
import { withSessionMarkdown } from "../sessionMarkdown";
import { renderSessionMermaid } from "../sessionMermaid";
import NmkPage from "./NmkPage.jsx";
import { renderNmkDetail, renderNmkPanels } from "./NmkPanels.jsx";

/**
 * Max distance from the bottom (px) at which the session view keeps following.
 */
const TERMINAL_BOTTOM_THRESHOLD_PX = 2;
const AGENT_RECONNECT_BASE_DELAY_MS = 400;
const AGENT_RECONNECT_MAX_DELAY_MS = 8000;
const WORKSPACE_RECONNECT_BASE_DELAY_MS = 500;
const WORKSPACE_RECONNECT_MAX_DELAY_MS = 8000;
const REMOTE_SHELL_VIEWPORT_HEIGHT_VAR = "--remote-shell-viewport-height";
const SESSION_ROW_ESTIMATE_PX = 72;
const SESSION_ROW_OVERSCAN = 6;
const PANEL_RECONNECT_DELAY_MS = 2000;

/**
 * Renders the remote terminal page layout.
 *
 * This component owns the remote workspace tree, current agent binding, and
 * append-only terminal stream defined by the remote API document.
 */
export default defineComponent({
  name: "RemoteShell",

  /**
   * Creates state and event handlers for the remote workspace shell.
   */
  setup() {
    const drawerOpen = ref(false);
    const workspaceLoading = ref(false);
    const workspaceError = ref("");
    const workspaces = ref([]);
    const spotlightMode = ref(false);
    const spotlightRankMode = ref(false);
    const spotlightSidebarCollapsed = ref(false);
    const keyMenuOpen = ref(false);
    const expandedTreeNodes = ref(new Set());
    const tabs = ref([]);
    const activeTabId = ref(null);
    const draftInputElement = ref(null);
    const terminalOutputElement = ref(null);
    const imageInputElement = ref(null);
    const scrollFrame = ref(0);
    let visualViewportHandler = null;
    let visualViewportSyncTimers = [];
    let receivedWorkspaceStream = false;
    let workspaceSocket = null;
    let workspaceReconnectTimer = 0;
    let workspaceReconnectAttempt = 0;
    let workspaceSocketClosing = false;
    let spotlightLeaderId = null;

    /**
     * Returns render rows only after the initial session snapshot is complete.
     *
     * Example: 500 MiB history at seek 20 MiB -> no message VDOM yet.
     */
    const sessionRows = computed(() => {
      const tab = activeTab();
      if (!tab || tab.kind === "nmk-page" || tab.initialLoading) {
        return [];
      }
      const rows = sessionRenderRows(
        tab.events,
        tabDisplayActivity(tab) === "busy",
      );
      if (tab.historyStartSeek > 0) {
        rows.unshift({
          kind: "history_loader",
          id: `history-loader:${tab.sessionId}:${tab.historyStartSeek}`,
          loading: tab.historyLoading,
          error: tab.historyError,
        });
      }
      return rows;
    });

    /**
     * Virtualizes variable-height session rows against the terminal viewport.
     *
     * Example: 20,000 history rows -> mount only the visible rows plus overscan.
     */
    const sessionVirtualizer = useVirtualizer(
      computed(() => ({
        count: sessionRows.value.length,
        getScrollElement: () => terminalOutputElement.value,
        estimateSize: () => SESSION_ROW_ESTIMATE_PX,
        getItemKey: (index) =>
          `${activeTabId.value ?? "none"}:${sessionRows.value[index]?.id ?? index}`,
        overscan: SESSION_ROW_OVERSCAN,
      })),
    );

    /**
     * Returns the small set of rows currently mounted by the virtualizer.
     *
     * Example: viewport around row 100 -> rows 94 through 112.
     */
    const visibleSessionRows = computed(() =>
      sessionVirtualizer.value.getVirtualItems(),
    );

    /**
     * Loads workspace metadata from the documented remote HTTP route.
     */
    async function loadWorkspaceTree() {
      workspaceLoading.value = true;
      workspaceError.value = "";
      try {
        const response = await fetch("/api/workspace");
        if (!response.ok) {
          throw new Error(t("workspace api failed: {status}", { status: response.status }));
        }
        const payload = await response.json();
        if (!receivedWorkspaceStream) applyWorkspaceSnapshot(payload);
      } catch (error) {
        workspaceError.value =
          error instanceof Error ? error.message : String(error);
      } finally {
        workspaceLoading.value = false;
      }
    }

    /**
     * Builds the live workspace metadata WebSocket URL.
     */
    function workspaceOutputUrl() {
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      return `${protocol}//${window.location.host}/api/workspace/ws`;
    }

    /**
     * Applies one server workspace snapshot and repairs spotlight selection.
     */
    function applyWorkspaceSnapshot(payload) {
      setLanguage(payload?.language);
      const nextRankMode = payload?.spotlight_rank_mode === true;
      if (spotlightRankMode.value !== nextRankMode) {
        spotlightLeaderId = null;
      }
      spotlightRankMode.value = nextRankMode;
      workspaces.value = Array.isArray(payload?.workspaces)
        ? payload.workspaces
        : [];
      refreshOpenTabBindings();
      if (spotlightMode.value) {
        if (spotlightRankMode.value) {
          reconcileSpotlightLeader();
        } else {
          ensureSpotlightSelection();
        }
      }
    }

    /**
     * Opens the metadata stream used by live spotlight ordering.
     */
    function connectWorkspaceSocket() {
      closeWorkspaceSocket(false);
      workspaceSocketClosing = false;
      const socket = new WebSocket(workspaceOutputUrl());
      workspaceSocket = socket;
      socket.onopen = () => {
        if (workspaceSocket === socket) {
          workspaceReconnectAttempt = 0;
          workspaceError.value = "";
        }
      };
      socket.onmessage = (event) => {
        if (workspaceSocket !== socket) {
          return;
        }
        try {
          applyWorkspaceSnapshot(JSON.parse(event.data));
          receivedWorkspaceStream = true;
        } catch (_error) {
          workspaceError.value = "Received invalid workspace metadata.";
        }
      };
      socket.onerror = () => {
        if (workspaceSocket === socket) {
          workspaceError.value = "Workspace metadata connection failed.";
        }
      };
      socket.onclose = () => {
        if (workspaceSocket !== socket) {
          return;
        }
        workspaceSocket = null;
        if (!workspaceSocketClosing) {
          scheduleWorkspaceReconnect();
        }
      };
    }

    /**
     * Closes the workspace stream and optionally suppresses reconnect.
     */
    function closeWorkspaceSocket(closing = true) {
      workspaceSocketClosing = closing;
      if (workspaceReconnectTimer !== 0) {
        window.clearTimeout(workspaceReconnectTimer);
        workspaceReconnectTimer = 0;
      }
      if (workspaceSocket) {
        const socket = workspaceSocket;
        workspaceSocket = null;
        socket.close();
      }
    }

    /**
     * Reconnects workspace metadata with bounded exponential backoff.
     */
    function scheduleWorkspaceReconnect() {
      if (workspaceSocketClosing || workspaceReconnectTimer !== 0) {
        return;
      }
      const delay = Math.min(
        WORKSPACE_RECONNECT_MAX_DELAY_MS,
        WORKSPACE_RECONNECT_BASE_DELAY_MS * 2 ** workspaceReconnectAttempt,
      );
      workspaceReconnectAttempt = Math.min(workspaceReconnectAttempt + 1, 8);
      workspaceReconnectTimer = window.setTimeout(() => {
        workspaceReconnectTimer = 0;
        if (!workspaceSocketClosing) {
          connectWorkspaceSocket();
        }
      }, delay);
    }

    /**
     * Opens the workspace drawer from the header icon.
     */
    function openDrawer() {
      drawerOpen.value = true;
    }

    /**
     * Closes the workspace drawer from mask, close button, or model updates.
     */
    function closeDrawer() {
      drawerOpen.value = false;
    }

    /**
     * Mirrors drawer model updates emitted by ant-design-vue.
     */
    function updateDrawerOpen(open) {
      drawerOpen.value = open;
    }

    /**
     * Returns a stable tree id for the expandable drawer node.
     */
    function treeNodeId(...parts) {
      return parts.join(":");
    }

    /**
     * Checks whether the drawer tree node is currently expanded.
     */
    function treeNodeExpanded(id) {
      return expandedTreeNodes.value.has(id);
    }

    /**
     * Toggles a drawer tree node without mutating the Set in place.
     */
    function toggleTreeNode(id) {
      const next = new Set(expandedTreeNodes.value);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      expandedTreeNodes.value = next;
    }

    /**
     * Returns every expandable node id below one workspace.
     */
    function workspaceTreeNodeIds(workspace) {
      const ids = [treeNodeId(workspace.workspace_id)];
      const rows = Array.isArray(workspace.rows) ? workspace.rows : [];
      for (const row of rows) {
        ids.push(treeNodeId(workspace.workspace_id, row.row_index));
        const cols = Array.isArray(row.cols) ? row.cols : [];
        for (const col of cols) {
          ids.push(
            treeNodeId(workspace.workspace_id, row.row_index, col.col_index),
          );
        }
      }
      return ids;
    }

    /**
     * Expands one workspace to agents and collapses other workspaces.
     */
    function toggleWorkspaceTree(workspace) {
      const rootId = treeNodeId(workspace.workspace_id);
      if (treeNodeExpanded(rootId)) {
        expandedTreeNodes.value = new Set();
        return;
      }

      expandedTreeNodes.value = new Set(workspaceTreeNodeIds(workspace));
    }

    /**
     * Builds the documented WebSocket URL for one agent binding.
     */
    function agentOutputUrl(tab) {
      const binding = tab.binding;
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      if (binding.nmk) {
        const nmkParams = new URLSearchParams({
          workspace_id: binding.workspace.workspace_id,
          agent: binding.agent.agent_id,
          session_id: tab.sessionId,
          seek: String(tab.seek),
        });
        return `${protocol}//${window.location.host}/api/nmk/agent/session/ws?${nmkParams}`;
      }
      const params = new URLSearchParams({
        workspace_id: binding.workspace.workspace_id,
        row_index: String(binding.row.row_index),
        col_index: String(binding.col.col_index),
        agent_id: binding.agent.agent_id,
        session_id: tab.sessionId,
        seek: String(tab.seek),
      });
      return `${protocol}//${window.location.host}/api/agent/session/ws?${params}`;
    }

    /**
     * Returns a stable browser tab id for one agent binding.
     */
    function agentTabId(workspace, row, col, agent) {
      return [
        workspace.workspace_id,
        row.row_index,
        col.col_index,
        agent.agent_id,
      ].join(":");
    }

    /**
     * Returns each current Agent binding once, independent of grid duplication.
     */
    function allAgentBindings() {
      const bindings = [];
      const seen = new Set();
      for (const workspace of workspaces.value) {
        for (const row of Array.isArray(workspace.rows) ? workspace.rows : []) {
          for (const col of Array.isArray(row.cols) ? row.cols : []) {
            for (const agent of Array.isArray(col.agents) ? col.agents : []) {
              const id = agentTabId(workspace, row, col, agent);
              const stableId = `${workspace.workspace_id}:${agent.agent_id}`;
              if (seen.has(stableId)) {
                continue;
              }
              seen.add(stableId);
              bindings.push({ id, workspace, row, col, agent });
            }
          }
        }
      }
      return bindings;
    }

    /**
     * Returns persisted spotlight Agents with stopped/error entries first.
     */
    function spotlightAgentBindings() {
      return allAgentBindings()
        .filter((binding) => Number.isInteger(binding.agent.spotlight_level))
        .sort((left, right) => {
          const rank =
            spotlightAgentRank(left.agent) - spotlightAgentRank(right.agent);
          if (rank !== 0) {
            return rank;
          }
          const level =
            left.agent.spotlight_level - right.agent.spotlight_level;
          if (level !== 0) {
            return level;
          }
          return (
            spotlightStoppedOrder(left.agent) -
            spotlightStoppedOrder(right.agent)
          );
        });
    }

    /**
     * Maps server activity to the stable spotlight ordering group.
     */
    function spotlightAgentRank(agent) {
      if (
        agent.manually_stopped === true ||
        agent.activity === "idle" ||
        agent.activity === "error"
      ) {
        return 0;
      }
      return agent.activity === "busy" ? 2 : 1;
    }

    /**
     * Returns a stopped Agent's runtime order or a stable trailing fallback.
     */
    function spotlightStoppedOrder(agent) {
      return Number.isFinite(agent.stopped_order)
        ? agent.stopped_order
        : Number.MAX_SAFE_INTEGER;
    }

    /**
     * Returns the stable cross-workspace identity used for leader changes.
     */
    function spotlightBindingId(binding) {
      return `${binding.workspace.workspace_id}:${binding.agent.agent_id}`;
    }

    /**
     * Returns the final workspace path segment for compact spotlight tabs.
     */
    function spotlightWorkspaceLeaf(name) {
      const segments = String(name ?? "")
        .split(/[\\/]/)
        .filter(Boolean);
      return segments.at(-1) ?? "";
    }

    /**
     * Refreshes metadata references held by already-open terminal tabs.
     */
    function refreshOpenTabBindings() {
      const current = new Map(
        allAgentBindings().map((binding) => [binding.id, binding]),
      );
      for (const tab of tabs.value) {
        if (tab.binding?.nmk) {
          const workspace = workspaces.value.find(
            (item) => item.workspace_id === tab.binding.workspace.workspace_id,
          );
          if (workspace) {
            tab.binding = { ...tab.binding, workspace };
          }
          continue;
        }
        const binding = current.get(tab.id);
        if (binding) {
          tab.binding = binding;
          tab.title = binding.agent.title;
        }
      }
      refreshTabs();
    }

    /**
     * Opens the read-only Web spotlight browser.
     */
    function enterSpotlightMode() {
      spotlightMode.value = true;
      drawerOpen.value = false;
      spotlightLeaderId = null;
      if (spotlightRankMode.value) {
        reconcileSpotlightLeader();
      } else {
        ensureSpotlightSelection();
      }
    }

    /**
     * Returns to the ordinary remote workspace browser.
     */
    function exitSpotlightMode() {
      spotlightMode.value = false;
    }

    /**
     * Persists the Web rank-mode checkbox and applies it immediately.
     */
    async function updateSpotlightRankMode(event) {
      const enabled = event.target.checked === true;
      const previous = spotlightRankMode.value;
      spotlightRankMode.value = enabled;
      spotlightLeaderId = null;
      if (enabled) {
        reconcileSpotlightLeader();
      }
      try {
        const response = await fetch("/api/spotlight/rank-mode", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ enabled }),
        });
        if (!response.ok) {
          throw new Error(t("spotlight rank mode failed: {status}", { status: response.status }));
        }
      } catch (error) {
        spotlightRankMode.value = previous;
        spotlightLeaderId = null;
        workspaceError.value =
          error instanceof Error ? error.message : String(error);
      }
    }

    /**
     * Switches only when rank mode observes a different first Agent.
     */
    function reconcileSpotlightLeader() {
      const bindings = spotlightAgentBindings();
      const first = bindings.find(
        (binding) => spotlightAgentRank(binding.agent) === 0,
      ) ?? null;
      const nextLeaderId = first ? spotlightBindingId(first) : null;
      if (!first) {
        spotlightLeaderId = null;
        ensureSpotlightSelection();
        return;
      }
      if (spotlightLeaderId === nextLeaderId) {
        ensureSpotlightSelection();
        return;
      }
      spotlightLeaderId = nextLeaderId;
      if (first) {
        selectAgent(first.workspace, first.row, first.col, first.agent);
      } else {
        activeTabId.value = null;
        refreshTabs();
      }
    }

    /**
     * Keeps the selected Web terminal bound to a current spotlight member.
     */
    function ensureSpotlightSelection() {
      const bindings = spotlightAgentBindings();
      const current = activeBinding();
      if (
        current &&
        bindings.some(
          (binding) =>
            binding.workspace.workspace_id === current.workspace.workspace_id &&
            binding.agent.agent_id === current.agent.agent_id,
        )
      ) {
        return;
      }
      const first = bindings[0];
      if (first) {
        selectAgent(first.workspace, first.row, first.col, first.agent);
      } else {
        activeTabId.value = null;
        refreshTabs();
      }
    }

    /**
     * Returns the currently visible remote agent tab.
     */
    function activeTab() {
      return tabs.value.find((tab) => tab.id === activeTabId.value) ?? null;
    }

    /**
     * Returns the currently visible agent binding.
     */
    function activeBinding() {
      return activeTab()?.binding ?? null;
    }

    /**
     * Returns the visible runtime state for one Agent.
     *
     * Example: manually stopped busy Agent -> stopped.
     */
    function agentDisplayActivity(agent, persistedActivity = null) {
      if (agent?.manually_stopped === true) {
        return "stopped";
      }
      if (["busy", "idle", "error"].includes(persistedActivity)) {
        return persistedActivity;
      }
      const activity = agent?.activity;
      return ["busy", "idle", "error"].includes(activity)
        ? activity
        : "unknown";
    }

    /**
     * Returns one open tab's session-derived activity with hook state as fallback.
     *
     * Example: stale hook plus task_started record -> busy.
     */
    function tabDisplayActivity(tab) {
      return agentDisplayActivity(
        tab?.binding?.agent,
        tab?.sessionActivity ?? null,
      );
    }

    /**
     * Forces Vue to re-render after mutating tab fields in place.
     */
    function refreshTabs() {
      tabs.value = tabs.value.slice();
    }

    /**
     * Creates a browser tab state for one remote agent binding.
     */
    function createAgentTab(workspace, row, col, agent) {
      return createSessionTab(
        agentTabId(workspace, row, col, agent),
        { workspace, row, col, agent },
      );
    }

    /**
     * Creates the session tab state shared by grid Agents and NMK agents.
     *
     * Example: ("nmk:ws:n1", { nmk: true, ... }) -> a tab streaming n1's session.
     */
    function createSessionTab(id, binding) {
      const agent = binding.agent;
      return {
        id,
        kind: "agent",
        binding,
        // Live Panels the NMK agent has open, and whether the panel view is shown.
        panels: [],
        panelOpen: false,
        // The 待确认 item whose click opened this main dialogue, shown first in the panel view.
        detail: null,
        panelSocket: null,
        panelTimer: 0,
        title: agent.title,
        events: [],
        eventIndexes: new Map(),
        eventSerial: 0,
        questionnaireResults: new Map(),
        // Inputs accepted by the PTY but not yet observed in provider JSONL.
        pendingInputs: [],
        localInputSerial: 0,
        sessionActivity: null,
        sessionId: agent.session_id ?? "",
        // A successful /clear hides the current session until its replacement arrives.
        awaitingSessionReset: false,
        // The old session is retained so reconnects cannot refill cleared history.
        clearedSessionId: null,
        agentKind: agent.agent_kind ?? "codex",
        seek: 0,
        // Earliest browser-held byte; older pages move only this cursor.
        historyStartSeek: 0,
        historyLoading: false,
        historyError: "",
        initialEndSeek: 0,
        initialLoading: true,
        hasLoadedInitialSession: false,
        decoder: new TextDecoder(),
        lineBuffer: "",
        status: "Connecting to agent session...",
        error: "",
        draft: "",
        socket: null,
        reconnectTimer: 0,
        reconnectAttempt: 0,
        renderFrame: 0,
        closing: false,
        // Whether ordinary terminal history follows new output.
        followOutput: true,
        // Last native scroll position saved for this tab.
        scrollTop: 0,
      };
    }

    /**
     * Checks whether a tab object is still present in the tab strip.
     */
    function tabStillOpen(tab) {
      return tabs.value.some((candidate) => candidate.id === tab.id);
    }

    /**
     * Empties a tab's rendered session, for a fresh load or after /clear.
     *
     * A fresh load rewinds the stream cursor and shows the loading state;
     * keepCursor keeps reading from the current seek.
     * Example: (tab at seek 42, "Loading agent session...") -> empty view reading from 0.
     * Example: (tab at seek 42, after /clear, { keepCursor: true }) -> empty view still reading from 42.
     */
    function resetSession(tab, message, { keepCursor = false } = {}) {
      tab.events = [];
      tab.eventIndexes = new Map();
      tab.eventSerial = 0;
      tab.questionnaireResults = new Map();
      tab.pendingInputs = [];
      tab.localInputSerial = 0;
      tab.sessionActivity = null;
      tab.decoder = new TextDecoder();
      tab.lineBuffer = "";
      if (!keepCursor) {
        tab.seek = 0;
        tab.initialEndSeek = 0;
      }
      tab.historyStartSeek = 0;
      tab.historyLoading = false;
      tab.historyError = "";
      tab.initialLoading = !keepCursor;
      tab.hasLoadedInitialSession = keepCursor;
      tab.followOutput = true;
      tab.scrollTop = 0;
      tab.error = "";
      tab.status = message;
      refreshTabs();
    }

    /**
     * Closes one WebSocket and cancels delayed reconnect work.
     */
    function closeAgentSocket(tab, closing = false) {
      if (!tab) {
        return;
      }
      if (tab.reconnectTimer !== 0) {
        window.clearTimeout(tab.reconnectTimer);
        tab.reconnectTimer = 0;
      }
      if (tab.renderFrame !== 0) {
        window.cancelAnimationFrame(tab.renderFrame);
        tab.renderFrame = 0;
      }
      tab.historyLoading = false;
      tab.closing = closing;
      if (tab.socket) {
        tab.socket.close();
        tab.socket = null;
      }
      refreshTabs();
    }

    /**
     * Closes every open agent tab during component teardown.
     */
    function closeAllAgentSockets() {
      for (const tab of tabs.value) {
        closeAgentSocket(tab, true);
      }
    }

    /**
     * Cancels pending terminal scroll work during component teardown.
     */
    function cancelTerminalScroll() {
      if (scrollFrame.value !== 0) {
        window.cancelAnimationFrame(scrollFrame.value);
        scrollFrame.value = 0;
      }
    }

    /**
     * Syncs the shell height with the browser visual viewport.
     */
    function syncVisualViewportHeight() {
      const viewport = window.visualViewport;
      const height = viewport ? viewport.height : window.innerHeight;
      document.documentElement.style.setProperty(
        REMOTE_SHELL_VIEWPORT_HEIGHT_VAR,
        `${Math.max(1, Math.floor(height))}px`,
      );
      window.scrollTo(0, 0);
    }

    /**
     * Clears delayed visual viewport sync work.
     */
    function clearVisualViewportSyncTimers() {
      for (const timer of visualViewportSyncTimers) {
        window.clearTimeout(timer);
      }
      visualViewportSyncTimers = [];
    }

    /**
     * Re-syncs mobile viewport height across iOS keyboard animation frames.
     */
    function scheduleVisualViewportSync() {
      clearVisualViewportSyncTimers();
      syncVisualViewportHeight();
      window.requestAnimationFrame(syncVisualViewportHeight);
      visualViewportSyncTimers = [80, 220, 480].map((delay) =>
        window.setTimeout(() => {
          syncVisualViewportHeight();
        }, delay),
      );
    }

    /**
     * Watches mobile keyboard viewport changes for fixed shell layout.
     */
    function observeVisualViewportSize() {
      visualViewportHandler = () => {
        scheduleVisualViewportSync();
      };
      scheduleVisualViewportSync();
      window.addEventListener("resize", visualViewportHandler);
      if (window.visualViewport) {
        window.visualViewport.addEventListener("resize", visualViewportHandler);
        window.visualViewport.addEventListener("scroll", visualViewportHandler);
      }
    }

    /**
     * Stops watching mobile visual viewport changes during teardown.
     */
    function disconnectVisualViewportObserver() {
      if (!visualViewportHandler) {
        return;
      }
      window.removeEventListener("resize", visualViewportHandler);
      if (window.visualViewport) {
        window.visualViewport.removeEventListener("resize", visualViewportHandler);
        window.visualViewport.removeEventListener("scroll", visualViewportHandler);
      }
      document.documentElement.style.removeProperty(
        REMOTE_SHELL_VIEWPORT_HEIGHT_VAR,
      );
      clearVisualViewportSyncTimers();
      visualViewportHandler = null;
    }

    /**
     * Scrolls the terminal output after Vue has rendered new rows.
     * Example: a following tab receives output -> scroll its viewport to bottom.
     */
    function scrollTerminalToBottom(tab = activeTab()) {
      cancelTerminalScroll();
      scrollFrame.value = window.requestAnimationFrame(() => {
        const output = terminalOutputElement.value;
        if (output && tab?.followOutput && activeTabId.value === tab.id) {
          const lastIndex = sessionRows.value.length - 1;
          if (lastIndex >= 0) {
            sessionVirtualizer.value.scrollToIndex(lastIndex, { align: "end" });
          }
          output.scrollTop = output.scrollHeight;
          tab.scrollTop = output.scrollTop;
          tab.followOutput = true;
        }
        // Dynamic row measurements settle after the first paint. Pin once more
        // so opening a large session starts at its real, measured bottom.
        scrollFrame.value = window.requestAnimationFrame(() => {
          scrollFrame.value = 0;
          const settledOutput = terminalOutputElement.value;
          if (
            settledOutput &&
            tab?.followOutput &&
            activeTabId.value === tab.id
          ) {
            settledOutput.scrollTop = settledOutput.scrollHeight;
            tab.scrollTop = settledOutput.scrollTop;
          }
        });
      });
    }

    /**
     * Checks whether the terminal viewport is currently at the bottom.
     * Example: remaining scroll distance 1px -> true.
     */
    function terminalViewportAtBottom(output) {
      if (output.scrollHeight <= output.clientHeight) {
        return true;
      }
      return (
        output.scrollHeight - output.scrollTop - output.clientHeight <=
        TERMINAL_BOTTOM_THRESHOLD_PX
      );
    }

    /**
     * Checks whether new output for one tab should remain pinned to the bottom.
     * Example: a tab paused by wheel-up -> false.
     */
    function terminalShouldFollowOutput(tab) {
      return tab?.followOutput ?? true;
    }

    /**
     * Records native terminal scrolling and resumes following at the bottom.
     * Example: scrollTop 120 above the bottom -> save 120 and pause following.
     */
    function handleTerminalScroll() {
      const output = terminalOutputElement.value;
      const tab = activeTab();
      if (!output || !tab) {
        return;
      }
      tab.scrollTop = output.scrollTop;
      tab.followOutput = terminalViewportAtBottom(output);
      if (!tab.followOutput) {
        cancelTerminalScroll();
      }
    }

    /**
     * Restores a tab's history position after its terminal DOM is redrawn.
     * Example: scrollTop 240 before snapshot -> scrollTop 240 after snapshot.
     */
    function restoreTerminalScroll(tab, scrollTop = tab?.scrollTop ?? 0) {
      cancelTerminalScroll();
      const output = terminalOutputElement.value;
      if (!output || !tab || activeTabId.value !== tab.id) {
        return;
      }
      output.scrollTop = scrollTop;
      tab.scrollTop = output.scrollTop;
    }

    /**
     * Connects one browser tab to its append-only session stream.
     *
     * Example: reconnect at seek 4096 -> server resumes from byte 4096.
     */
    function connectAgentSocket(tab, preserveSession = false) {
      closeAgentSocket(tab);
      tab.closing = false;
      if (preserveSession && (tab.events.length > 0 || tab.seek > 0)) {
        tab.status = "Reconnecting to agent session...";
        tab.error = "";
        refreshTabs();
      } else {
        resetSession(tab, "Connecting to agent session...");
      }

      const socket = new WebSocket(agentOutputUrl(tab));
      socket.binaryType = "arraybuffer";
      tab.socket = socket;
      refreshTabs();

      socket.onopen = () => {
        if (tab.socket === socket && tabStillOpen(tab)) {
          tab.status = "Loading agent session...";
          tab.error = "";
          refreshTabs();
        }
      };

      socket.onmessage = (event) => {
        if (tab.socket !== socket || !tabStillOpen(tab)) {
          return;
        }
        handleSessionSocketMessage(tab, event.data);
      };

      socket.onerror = () => {
        if (tab.socket === socket && tabStillOpen(tab)) {
          tab.error = "Agent session connection failed.";
          refreshTabs();
        }
      };

      socket.onclose = () => {
        if (tab.socket === socket && tabStillOpen(tab)) {
          tab.socket = null;
          scheduleAgentReconnect(tab, "Agent session disconnected.");
        }
      };
    }

    /**
     * Schedules bounded exponential reconnect while the browser tab stays open.
     * Example: three failed sockets -> retry after 400ms, 800ms, then 1600ms.
     */
    function scheduleAgentReconnect(tab, reason) {
      if (
        tab.closing ||
        !tabStillOpen(tab) ||
        tab.reconnectTimer !== 0
      ) {
        return;
      }
      const exponent = Math.min(tab.reconnectAttempt, 8);
      const delay = Math.min(
        AGENT_RECONNECT_MAX_DELAY_MS,
        AGENT_RECONNECT_BASE_DELAY_MS * 2 ** exponent,
      );
      tab.reconnectAttempt += 1;
      tab.status = "Reconnecting to agent session...";
      tab.error = reason;
      tab.reconnectTimer = window.setTimeout(() => {
        tab.reconnectTimer = 0;
        if (!tab.closing && tabStillOpen(tab)) {
          connectAgentSocket(tab, true);
        }
      }, delay);
      refreshTabs();
    }

    /**
     * Handles one text reset or binary JSONL range from the session stream.
     *
     * Example: 16-byte header plus JSONL -> validate seek, parse, render locally.
     */
    function handleSessionSocketMessage(tab, rawMessage) {
      if (typeof rawMessage === "string") {
        applySessionReset(tab, rawMessage);
        return;
      }
      if (!(rawMessage instanceof ArrayBuffer) || rawMessage.byteLength < 16) {
        reconnectCurrentAgent(tab, "Invalid session frame.");
        return;
      }
      const view = new DataView(rawMessage);
      const fromSeek = Number(view.getBigUint64(0, true));
      const toSeek = Number(view.getBigUint64(8, true));
      const validRange =
        Number.isSafeInteger(fromSeek) &&
        Number.isSafeInteger(toSeek) &&
        toSeek >= fromSeek;
      const isHistoryRange =
        validRange &&
        tab.historyLoading &&
        toSeek === tab.historyStartSeek;
      const payload = new Uint8Array(rawMessage, 16);
      if (isHistoryRange) {
        prependSessionBytes(tab, payload, fromSeek);
        return;
      }
      if (!validRange || fromSeek !== tab.seek) {
        reconnectCurrentAgent(tab, "Session range changed.");
        return;
      }
      appendSessionBytes(tab, payload, toSeek);
    }

    /**
     * Applies provider/session metadata and clears only on a real session switch.
     *
     * Example: reset from session a to b -> discard a and restart at seek 0.
     */
    function applySessionReset(tab, rawMessage) {
      let message;
      try {
        message = JSON.parse(rawMessage);
      } catch (_error) {
        reconnectCurrentAgent(tab, "Invalid session metadata.");
        return;
      }
      if (message.type === "agent_not_running") {
        tab.initialLoading = false;
        tab.hasLoadedInitialSession = true;
        tab.status = "Agent is not running. Send a message to start it.";
        tab.error = "";
        refreshTabs();
        return;
      }
      if (message.type === "error") {
        tab.error = String(message.message ?? message.code ?? "");
        refreshTabs();
        return;
      }
      if (message.type !== "session_reset") {
        return;
      }
      const sessionId = String(message.session_id ?? "");
      const seek = Number(message.seek ?? 0);
      const availableSeek = Number(message.available_seek ?? seek);
      const resetsSessionView =
        sessionId !== tab.sessionId ||
        !Number.isSafeInteger(seek) ||
        seek !== tab.seek;
      if (resetsSessionView) {
        resetSession(tab, "Loading agent session...");
        tab.sessionId = sessionId;
        tab.seek = Number.isSafeInteger(seek) ? seek : 0;
        tab.historyStartSeek = tab.seek;
      }
      if (
        tab.awaitingSessionReset &&
        sessionId.length > 0 &&
        sessionId !== tab.clearedSessionId
      ) {
        tab.awaitingSessionReset = false;
        tab.clearedSessionId = null;
      }
      tab.initialEndSeek = Number.isSafeInteger(availableSeek)
        ? Math.max(tab.seek, availableSeek)
        : tab.seek;
      tab.initialLoading =
        !tab.hasLoadedInitialSession &&
        sessionId.length > 0 &&
        tab.seek < tab.initialEndSeek;
      if (!tab.initialLoading) {
        tab.hasLoadedInitialSession = true;
      }
      tab.agentKind = message.agent_kind === "claude" ? "claude" : "codex";
      tab.reconnectAttempt = 0;
      tab.status = tab.initialLoading
        ? "Loading agent session..."
        : sessionId
          ? "Agent session connected."
          : "Waiting for session id...";
      tab.error = "";
      refreshTabs();
    }

    /**
     * Decodes complete JSONL records while retaining a split trailing line.
     *
     * Example: chunk ending mid-record -> keep suffix until the next chunk.
     */
    function appendSessionBytes(tab, bytes, toSeek) {
      if (
        tab.awaitingSessionReset &&
        tab.sessionId === tab.clearedSessionId
      ) {
        // /clear does not create its replacement session until the next prompt.
        // Keep the transport cursor current without restoring the old history.
        tab.seek = toSeek;
        tab.status = "Waiting for the next prompt...";
        tab.error = "";
        refreshTabs();
        return;
      }
      const isActive = activeTabId.value === tab.id;
      const initialLoading = tab.initialLoading;
      const followOutput = isActive ? terminalShouldFollowOutput(tab) : false;
      const decoded = tab.decoder.decode(bytes, { stream: true });
      const lines = `${tab.lineBuffer}${decoded}`.split("\n");
      tab.lineBuffer = lines.pop() ?? "";
      for (const line of lines) {
        appendSessionLine(tab, line);
      }
      tab.seek = toSeek;
      if (initialLoading && tab.seek < tab.initialEndSeek) {
        // Initial history may span thousands of frames. Parsing without a Vue
        // refresh prevents a growing full-session VDOM and scrolling animation.
        tab.status = "Loading agent session...";
        return;
      }
      if (initialLoading) {
        tab.initialLoading = false;
        tab.hasLoadedInitialSession = true;
        tab.followOutput = true;
      }
      tab.status = "Agent session connected.";
      tab.error = "";
      scheduleSessionRender(tab, initialLoading || followOutput);
    }

    /**
     * Requests the preceding 100 complete records for the active session.
     *
     * Example: earliest byte 4096 -> request the JSONL page ending at 4096.
     */
    function loadEarlierSession(tab = activeTab()) {
      if (!tab || tab.historyLoading || tab.historyStartSeek <= 0) {
        return;
      }
      if (tab.socket?.readyState !== WebSocket.OPEN) {
        tab.historyError = "Session connection is unavailable.";
        refreshTabs();
        return;
      }
      tab.historyLoading = true;
      tab.historyError = "";
      tab.socket.send(
        JSON.stringify({
          type: "load_history",
          session_id: tab.sessionId,
          before_seek: tab.historyStartSeek,
        }),
      );
      refreshTabs();
    }

    /**
     * Prepends one complete history page while keeping the current content anchored.
     *
     * Example: range [2048, 4096) -> move only historyStartSeek to 2048.
     */
    function prependSessionBytes(tab, bytes, fromSeek) {
      const output =
        activeTabId.value === tab.id ? terminalOutputElement.value : null;
      const anchorRow = sessionRows.value.find(
        (row) => row.kind !== "history_loader",
      );
      const anchorElement = anchorRow
        ? [...document.querySelectorAll(".remote-shell__session-virtual-row")].find(
            (element) => element.dataset.rowKey === anchorRow.id,
          )
        : null;
      const anchorOffset =
        output && anchorElement
          ? anchorElement.getBoundingClientRect().top -
            output.getBoundingClientRect().top
          : 0;
      const historyState = {
        agentKind: tab.agentKind,
        events: [],
        eventIndexes: new Map(),
        eventSerial: tab.eventSerial,
        questionnaireResults: new Map(tab.questionnaireResults),
        sessionActivity: null,
      };
      const decoded = new TextDecoder().decode(bytes);
      for (const line of decoded.split("\n")) {
        // Historical task state is stale by definition and must not replace
        // the current busy/idle state derived from the live tail.
        appendSessionLine(historyState, line, false);
      }
      tab.eventSerial = historyState.eventSerial;
      tab.questionnaireResults = historyState.questionnaireResults;
      // Stable provider ids can span page boundaries. Keep the newer copy so
      // loading history cannot roll a completed event back to an older form.
      const olderEvents = historyState.events.filter(
        (event) => !tab.eventIndexes.has(event.id),
      );
      tab.events = olderEvents.concat(tab.events);
      tab.eventIndexes = new Map(
        tab.events.map((event, index) => [event.id, index]),
      );
      tab.historyStartSeek = fromSeek;
      tab.historyLoading = false;
      tab.historyError = "";
      refreshTabs();

      if (!output) {
        return;
      }
      nextTick(() => {
        const anchorIndex = sessionRows.value.findIndex(
          (row) => row.id === anchorRow?.id,
        );
        if (anchorIndex < 0) {
          return;
        }
        // Virtual row estimates change as older rows mount. Anchoring the same
        // message twice prevents those measurements from moving the viewport.
        sessionVirtualizer.value.scrollToIndex(anchorIndex, { align: "start" });
        const correctAnchor = () => {
          const currentOutput = terminalOutputElement.value;
          if (activeTabId.value !== tab.id || !currentOutput) {
            return;
          }
          const currentAnchor = [
            ...document.querySelectorAll(
              ".remote-shell__session-virtual-row",
            ),
          ].find((element) => element.dataset.rowKey === anchorRow.id);
          if (!currentAnchor) {
            return;
          }
          const currentOffset =
            currentAnchor.getBoundingClientRect().top -
            currentOutput.getBoundingClientRect().top;
          currentOutput.scrollTop += currentOffset - anchorOffset;
          tab.scrollTop = currentOutput.scrollTop;
          tab.followOutput = false;
        };
        window.requestAnimationFrame(() => {
          correctAnchor();
          window.requestAnimationFrame(correctAnchor);
        });
      });
    }

    /**
     * Coalesces large initial session loads to at most one Vue render per frame.
     *
     * Example: ten 256 KiB frames arrive together -> one DOM update.
     */
    function scheduleSessionRender(tab, followOutput) {
      if (tab.renderFrame !== 0) {
        return;
      }
      tab.renderFrame = window.requestAnimationFrame(() => {
        tab.renderFrame = 0;
        refreshTabs();
        nextTick(async () => {
          if (followOutput) {
            scrollTerminalToBottom(tab);
          }
          const rendered = await renderSessionMermaid(
            terminalOutputElement.value,
          );
          if (
            rendered &&
            followOutput &&
            activeTabId.value === tab.id &&
            terminalShouldFollowOutput(tab)
          ) {
            scrollTerminalToBottom(tab);
          }
        });
      });
    }

    /**
     * Parses and upserts the visible events produced by one JSONL record.
     *
     * Example: duplicate tool id -> replace its existing rendered event.
     */
    function appendSessionLine(tab, line, updateActivity = true) {
      if (!line.trim()) {
        return;
      }
      let record;
      try {
        record = JSON.parse(line);
      } catch (_error) {
        return;
      }
      const fallbackKey = `line:${tab.eventSerial}`;
      tab.eventSerial += 1;
      const nextActivity = sessionActivity(tab.agentKind, record);
      if (updateActivity && nextActivity) {
        tab.sessionActivity = nextActivity;
      }
      for (const event of sessionEvents(tab.agentKind, record, fallbackKey)) {
        const renderedEvent = withSessionMarkdown(event);
        if (!renderedEvent) {
          continue;
        }
        const questionnaireKey = `questionnaire:${renderedEvent.key}`;
        const questionnaireIndex = tab.eventIndexes.get(questionnaireKey);
        if (
          renderedEvent.kind === "questionnaire_result" ||
          (renderedEvent.kind === "tool_result" &&
            questionnaireIndex !== undefined)
        ) {
          const result = {
            text: renderedEvent.text,
            cancelled: renderedEvent.cancelled === true,
          };
          tab.questionnaireResults.set(renderedEvent.key, result);
          if (questionnaireIndex !== undefined) {
            const questionnaire = tab.events[questionnaireIndex];
            questionnaire.answerResult = renderedEvent.text;
            if (questionnaire.submitting && questionnaire.pendingReply) {
              void finishQuestionnaireSubmit(tab, questionnaire);
            } else {
              questionnaire.answered = !result.cancelled;
              questionnaire.submitting = false;
            }
          }
          continue;
        }
        if (renderedEvent.kind === "user") {
          reconcilePendingInput(tab, renderedEvent.text);
        }
        const key = `${renderedEvent.kind}:${renderedEvent.key}`;
        const index = tab.eventIndexes.get(key);
        if (index === undefined) {
          tab.eventIndexes.set(key, tab.events.length);
          const questionnaireResult = tab.questionnaireResults.get(
            renderedEvent.key,
          );
          const questionnaireState = renderedEvent.kind === "questionnaire"
            ? {
                  activeQuestion: 0,
                  answers: renderedEvent.questions.map(() => ""),
                  submitting: false,
                  submissionStage: "",
                  pendingReply: "",
                  answered:
                    questionnaireResult !== undefined &&
                    !questionnaireResult.cancelled,
                  answerResult: questionnaireResult?.text ?? "",
                }
            : {};
          tab.events.push({ ...renderedEvent, ...questionnaireState, id: key });
        } else {
          tab.events[index] = {
            ...tab.events[index],
            ...renderedEvent,
            id: key,
          };
        }
      }
    }

    /**
     * Adds a submitted user message before the provider persists it.
     *
     * Example: busy Claude accepts "next" -> render "next" immediately.
     */
    function appendPendingInput(tab, text) {
      const key = `local-input:${tab.localInputSerial}`;
      tab.localInputSerial += 1;
      const event = withSessionMarkdown({
        kind: "user",
        text,
        title: "You",
        key,
      });
      if (!event) {
        return null;
      }
      const id = `user:${key}`;
      tab.pendingInputs.push({ id, text });
      tab.eventIndexes.set(id, tab.events.length);
      tab.events.push({ ...event, id });
      scheduleSessionRender(tab, true);
      return id;
    }

    /**
     * Removes one local input after delivery fails or provider JSONL confirms it.
     *
     * Example: local-input:2 fails -> remove only that optimistic message.
     */
    function removePendingInput(tab, id) {
      const pendingIndex = tab.pendingInputs.findIndex(
        (input) => input.id === id,
      );
      if (pendingIndex < 0) {
        return;
      }
      tab.pendingInputs.splice(pendingIndex, 1);
      const eventIndex = tab.eventIndexes.get(id);
      if (eventIndex === undefined) {
        return;
      }
      tab.events.splice(eventIndex, 1);
      tab.eventIndexes = new Map(
        tab.events.map((event, index) => [event.id, index]),
      );
    }

    /**
     * Replaces the oldest matching local input with its persisted provider event.
     *
     * Example: queued "next" reaches JSONL -> remove its local duplicate.
     */
    function reconcilePendingInput(tab, text) {
      const normalized = text.trim();
      const pending = tab.pendingInputs.find(
        (input) => input.text.trim() === normalized,
      );
      if (pending) {
        removePendingInput(tab, pending.id);
      }
    }

    /**
     * Reconnects from the browser's last complete byte range after a gap.
     *
     * Example: expected seek 4096, received 8192 -> resume again at 4096.
     */
    function reconnectCurrentAgent(tab, reason) {
      closeAgentSocket(tab);
      scheduleAgentReconnect(tab, reason);
    }

    /**
     * Selects an agent from the drawer and binds terminal output to it.
     */
    function selectAgent(workspace, row, col, agent) {
      const tabId = agentTabId(workspace, row, col, agent);
      const existing = tabs.value.find((tab) => tab.id === tabId);
      drawerOpen.value = false;
      if (existing) {
        activateAgentTab(existing.id);
        return;
      }

      const tab = createAgentTab(workspace, row, col, agent);
      tabs.value = tabs.value.concat(tab);
      activateAgentTab(tab.id);
      connectAgentSocket(tab);
    }

    /**
     * Builds the shared agent operation body for remote API calls.
     */
    function agentRequestBody(binding) {
      if (binding.nmk) {
        return {
          workspace_id: binding.workspace.workspace_id,
          agent: binding.agent.agent_id,
        };
      }
      return {
        workspace_id: binding.workspace.workspace_id,
        row_index: binding.row.row_index,
        col_index: binding.col.col_index,
        agent_id: binding.agent.agent_id,
      };
    }

    /**
     * Handles Enter submit while leaving Shift+Enter for textarea newlines.
     */
    function handleDraftKeydown(event) {
      if (event.key !== "Enter" || event.shiftKey) {
        return;
      }

      event.preventDefault();
      submitDraft();
    }

    /**
     * Stores the current composer draft on the active browser tab.
     */
    function handleDraftInput(event) {
      const tab = activeTab();
      if (tab) {
        tab.draft = event.target.value;
      }
    }

    /**
     * Sends prepared text through the documented agent input route.
     *
     * Example: questionnaire summary -> optimistic message plus PTY submit.
     */
    async function submitAgentText(tab, text) {
      const binding = tab?.binding ?? null;
      if (!binding || text.length === 0) {
        return false;
      }

      const body = {
        ...agentRequestBody(binding),
        text,
      };
      // Claude may execute input queued during a reply without persisting a
      // standalone user record. Keep the accepted text visible in that case.
      const pendingInputId =
        text === "/clear" ? null : appendPendingInput(tab, text);

      try {
        const response = await fetch(binding.nmk ? "/api/nmk/agent/input" : "/api/agent/input", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(body),
        });
        if (!response.ok) {
          throw new Error(t("input api failed: {status}", { status: response.status }));
        }
        // A successful response now means the complete text + submit sequence
        // reached the PTY channel. Reflect that before JSONL catches up.
        tab.sessionActivity = "busy";
        if (text === "/clear") {
          tab.awaitingSessionReset = true;
          tab.clearedSessionId = tab.sessionId;
          resetSession(tab, "Waiting for the next prompt...", { keepCursor: true });
        }
        refreshTabs();
        return true;
      } catch (error) {
        if (pendingInputId) {
          removePendingInput(tab, pendingInputId);
        }
        tab.error = error instanceof Error ? error.message : String(error);
        refreshTabs();
        return false;
      }
    }

    /**
     * Sends the current composer draft through the shared Agent input path.
     */
    async function submitDraft() {
      const tab = activeTab();
      const input = draftInputElement.value;
      const text = input?.value.trim() ?? "";
      if (!tab || !input || text.length === 0) {
        return;
      }
      const submitted = await submitAgentText(tab, text);
      if (submitted) {
        input.value = "";
        tab.draft = "";
        refreshTabs();
      }
    }

    /**
     * Selects one question or the final submit tab on an interactive card.
     *
     * Example: question 1 -> submit tab index 3.
     */
    function selectQuestionnaireTab(event, index) {
      event.activeQuestion = index;
      refreshTabs();
      nextTick(() => sessionVirtualizer.value.measure());
    }

    /**
     * Stores one free-form questionnaire answer.
     *
     * Example: question 0 + "Use option A" -> first answer draft.
     */
    function setQuestionnaireAnswer(event, index, answer) {
      if (event.answered || event.submitting) {
        return;
      }
      event.answers[index] = answer;
      refreshTabs();
    }

    /**
     * Applies one provider option to its question's editable answer.
     *
     * Example: single-select option -> replace; multi-select -> toggle label.
     */
    function selectQuestionnaireOption(event, questionIndex, option) {
      const question = event.questions[questionIndex];
      if (!question || event.answered || event.submitting) {
        return;
      }
      if (!question.multiSelect) {
        setQuestionnaireAnswer(event, questionIndex, option.label);
        return;
      }
      const selected = new Set(
        (event.answers[questionIndex] ?? "")
          .split("、")
          .map((value) => value.trim())
          .filter(Boolean),
      );
      if (selected.has(option.label)) {
        selected.delete(option.label);
      } else {
        selected.add(option.label);
      }
      setQuestionnaireAnswer(
        event,
        questionIndex,
        [...selected].join("、"),
      );
    }

    /**
     * Returns whether one option is represented by the editable answer.
     *
     * Example: multi-select answer "A、B" contains option B.
     */
    function questionnaireOptionSelected(event, questionIndex, option) {
      const question = event.questions[questionIndex];
      const answer = event.answers[questionIndex] ?? "";
      if (!question?.multiSelect) {
        return answer === option.label;
      }
      return answer
        .split("、")
        .map((value) => value.trim())
        .includes(option.label);
    }

    /**
     * Formats all answers as plain Agent input requested by the user.
     *
     * Example: two answers -> two `question: answer` lines.
     */
    function questionnaireReply(event) {
      return event.questions
        .map(
          (question, index) =>
            `${question.question}: ${(event.answers[index] ?? "").trim()}`,
        )
        .join("\n");
    }

    /**
     * Submits a completed questionnaire through the active Agent terminal.
     *
     * Example: all tabs answered -> one multi-line user message.
     */
    function submitQuestionnaire(event) {
      const tab = activeTab();
      const complete = event.answers.every((answer) => answer.trim().length > 0);
      if (!tab || !complete || event.answered || event.submitting) {
        return;
      }
      if (tab.socket?.readyState !== WebSocket.OPEN) {
        tab.error = "Agent session is not connected.";
        refreshTabs();
        return;
      }
      event.submitting = true;
      event.submissionStage = "canceling";
      event.pendingReply = questionnaireReply(event);
      refreshTabs();
      // AskUserQuestion owns the Agent TUI while it is visible. Escape first,
      // then let its persisted tool result trigger the normal composer submit.
      tab.socket.send(JSON.stringify({ type: "key", key: "esc" }));
    }

    /**
     * Sends questionnaire text after the native Agent prompt confirms cancellation.
     *
     * Example: matching tool result -> ordinary two-line user message.
     */
    async function finishQuestionnaireSubmit(tab, event) {
      const reply = event.pendingReply;
      event.pendingReply = "";
      event.submissionStage = "sending";
      refreshTabs();
      const submitted = await submitAgentText(tab, reply);
      event.submitting = false;
      event.submissionStage = "";
      if (submitted) {
        event.answered = true;
      }
      refreshTabs();
    }

    /**
     * Toggles the compact terminal key menu beside the composer.
     */
    function toggleKeyMenu() {
      keyMenuOpen.value = !keyMenuOpen.value;
    }

    /**
     * Sends one whitelisted terminal key through the active output socket.
     */
    function sendAgentKey(key) {
      const tab = activeTab();
      keyMenuOpen.value = false;
      if (!tab || tab.socket?.readyState !== WebSocket.OPEN) {
        if (tab) {
          tab.error = "Agent terminal is not connected.";
          refreshTabs();
        }
        return;
      }
      tab.socket.send(JSON.stringify({ type: "key", key }));
    }

    /**
     * Opens the local image picker for the selected agent.
     */
    function openImagePicker() {
      if (!activeTab() || !imageInputElement.value) {
        return;
      }

      imageInputElement.value.click();
    }

    /**
     * Sends the selected image file through the remote image route.
     */
    async function submitImageFile(file) {
      const tab = activeTab();
      const binding = tab?.binding ?? null;
      if (!binding || !file) {
        return;
      }

      try {
        const image = await readImageFile(file);
        const response = await fetch(binding.nmk ? "/api/nmk/agent/image" : "/api/agent/image", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            ...agentRequestBody(binding),
            image_base64: image.base64,
            mime_type: image.mimeType,
          }),
        });
        if (!response.ok) {
          throw new Error(t("image api failed: {status}", { status: response.status }));
        }
      } catch (error) {
        tab.error = error instanceof Error ? error.message : String(error);
        refreshTabs();
      }
    }

    /**
     * Handles image input changes and resets the input for repeat picks.
     */
    function handleImageChange(event) {
      const input = event.target;
      const file = input.files?.[0] ?? null;
      submitImageFile(file);
      input.value = "";
    }

    /**
     * Reads a browser image file into API-ready base64 payload fields.
     */
    function readImageFile(file) {
      return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onerror = () => reject(new Error("image file read failed"));
        reader.onload = () => {
          const parsed = parseImageDataUrl(reader.result);
          if (parsed) {
            resolve(parsed);
          } else {
            reject(new Error("invalid image data url"));
          }
        };
        reader.readAsDataURL(file);
      });
    }

    /**
     * Parses a FileReader data URL without inventing a MIME fallback.
     */
    function parseImageDataUrl(value) {
      if (typeof value !== "string") {
        return null;
      }

      const match = value.match(/^data:([^;]+);base64,(.*)$/);
      if (!match) {
        return null;
      }

      return {
        mimeType: match[1],
        base64: match[2],
      };
    }

    /**
     * Activates one open browser tab without opening duplicate sockets.
     */
    function activateAgentTab(tabId) {
      keyMenuOpen.value = false;
      handleTerminalScroll();
      cancelTerminalScroll();
      activeTabId.value = tabId;
      const tab = activeTab();
      nextTick(async () => {
        refreshTabs();
        sessionVirtualizer.value.measure();
        await renderSessionMermaid(terminalOutputElement.value);
        if (terminalShouldFollowOutput(tab)) {
          scrollTerminalToBottom(tab);
        } else {
          restoreTerminalScroll(tab);
        }
        if (draftInputElement.value && tab) {
          draftInputElement.value.value = tab.draft;
        }
      });
    }

    /**
     * Opens (or shows again) the NMK page of one workspace as a tab.
     *
     * Example: workspace "shop" -> tab "nmk-page:<id>" with its NS list and 待确认.
     */
    function openNmkPage(workspace) {
      const id = `nmk-page:${workspace.workspace_id}`;
      drawerOpen.value = false;
      if (!tabs.value.some((tab) => tab.id === id)) {
        tabs.value = tabs.value.concat({
          id,
          kind: "nmk-page",
          title: "NMK",
          workspaceId: workspace.workspace_id,
          // The NS whose tabs show and which tab (n, m, overview), kept across tab switches.
          selectedNs: null,
          nsTab: "n",
          // 概览 tree rows the user unfolded; every row starts folded.
          unfolded: new Set(),
          // The + NS form and the last refused action.
          newNsOpen: false,
          newNsId: "",
          newNsLabel: "",
          actionError: "",
          status: "",
          error: "",
          socket: null,
          reconnectTimer: 0,
          renderFrame: 0,
        });
      }
      activateAgentTab(id);
    }

    /**
     * Opens the page of one NMK agent, addressed by its NMK id (main dialogue, N or M; never
     * K). A 待确认 click passes its item, which opens in the panel view beside the dialogue.
     *
     * Example: ("ws", "c-main", "Main · Main dialogue", d1) -> c-main's page, d1's detail open.
     */
    function openNmkAgent(workspaceId, agentId, label, detail) {
      const id = `nmk:${workspaceId}:${agentId}`;
      const existing = tabs.value.find((tab) => tab.id === id);
      if (existing) {
        if (detail) {
          existing.detail = detail;
          existing.panelOpen = true;
        }
        activateAgentTab(id);
        return;
      }
      const workspace = workspaces.value.find(
        (item) => item.workspace_id === workspaceId,
      ) ?? { workspace_id: workspaceId, name: workspaceId };
      const tab = createSessionTab(id, {
        nmk: true,
        workspace,
        agent: { agent_id: agentId, title: label, agent_kind: "codex" },
      });
      tab.detail = detail ?? null;
      tab.panelOpen = Boolean(detail);
      tabs.value = tabs.value.concat(tab);
      activateAgentTab(tab.id);
      connectAgentSocket(tab);
      connectPanelSocket(tab);
    }

    /**
     * Streams the NMK agent's open Live Panels; retries while the tab stays open.
     *
     * Example: n1 opens a panel -> the Panel button appears.
     */
    function connectPanelSocket(tab) {
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const params = new URLSearchParams(agentRequestBody(tab.binding));
      const socket = new WebSocket(
        `${protocol}//${window.location.host}/api/nmk/agent/panel/ws?${params}`,
      );
      tab.panelSocket = socket;
      socket.onmessage = (event) => {
        if (tab.panelSocket !== socket) {
          return;
        }
        try {
          const payload = JSON.parse(event.data);
          tab.panels = Array.isArray(payload?.panels) ? payload.panels : [];
          if (tab.panels.length === 0 && !tab.detail) {
            tab.panelOpen = false;
          }
          refreshTabs();
        } catch (_error) {
          // A malformed frame keeps the last panels.
        }
      };
      socket.onclose = () => {
        if (tab.panelSocket !== socket || !tabStillOpen(tab)) {
          return;
        }
        tab.panelSocket = null;
        tab.panelTimer = window.setTimeout(() => {
          tab.panelTimer = 0;
          if (tabStillOpen(tab)) {
            connectPanelSocket(tab);
          }
        }, PANEL_RECONNECT_DELAY_MS);
      };
    }

    /**
     * Stops one tab's panel stream and its retry.
     */
    function closePanelSocket(tab) {
      if (tab.panelTimer) {
        window.clearTimeout(tab.panelTimer);
        tab.panelTimer = 0;
      }
      if (tab.panelSocket) {
        const socket = tab.panelSocket;
        tab.panelSocket = null;
        socket.close();
      }
    }

    /**
     * Shows or hides the panel view of the active NMK agent.
     */
    function togglePanel(tab) {
      tab.panelOpen = !tab.panelOpen;
      refreshTabs();
    }

    /**
     * Closes the 待确认 detail of an NMK agent tab; the panel view closes with it when the
     * agent has no Live Panel.
     *
     * Example: c-main with d1 open and no panels -> no detail, panel view closed.
     */
    function closeDetail(tab) {
      tab.detail = null;
      if (tab.panels.length === 0) {
        tab.panelOpen = false;
      }
      refreshTabs();
    }

    /**
     * Groups consecutive tool events and exposes only the active tail.
     *
     * Example: active tool + result -> open group with only the result expanded.
     */
    function sessionRenderRows(events, agentBusy) {
      const rows = [];
      let tools = [];
      // Only a trailing Tool block is current. A later assistant/user event
      // closes both levels so completed history never keeps stealing space.
      const flushTools = (active) => {
        const lastIndex = tools.length - 1;
        const renderedTools = tools.map((event, index) => ({
          ...event,
          expanded: active && index === lastIndex,
        }));
        if (tools.length === 1) {
          rows.push(renderedTools[0]);
        } else if (tools.length > 1) {
          rows.push({
            kind: "tool_group",
            id: `tool-group:${tools[0].id}:${tools[tools.length - 1].id}`,
            events: renderedTools,
            expanded: active,
          });
        }
        tools = [];
      };
      for (const event of events) {
        if (event.kind === "tool" || event.kind === "tool_result") {
          tools.push(event);
          continue;
        }
        flushTools(false);
        rows.push(event);
      }
      // Historical sessions can end with an aborted Tool and no result. Agent
      // activity prevents that stale tail from opening after reload.
      flushTools(agentBusy);
      return rows;
    }

    /**
     * Closes one browser tab and selects a neighboring tab when needed.
     */
    function closeAgentTab(tab, event) {
      keyMenuOpen.value = false;
      event?.stopPropagation();
      const index = tabs.value.findIndex((candidate) => candidate.id === tab.id);
      if (index < 0) {
        return;
      }
      closeAgentSocket(tab, true);
      closePanelSocket(tab);
      const nextTabs = tabs.value.filter((candidate) => candidate.id !== tab.id);
      tabs.value = nextTabs;
      if (activeTabId.value === tab.id) {
        const next = nextTabs[Math.max(0, index - 1)] ?? nextTabs[index] ?? null;
        activeTabId.value = next?.id ?? null;
        nextTick(() => {
          const active = activeTab();
          refreshTabs();
          if (terminalShouldFollowOutput(active)) {
            scrollTerminalToBottom(active);
          } else {
            restoreTerminalScroll(active);
          }
        });
      }
    }

    /**
     * Renders one normalized session event with native selectable text.
     *
     * Example: tool result -> collapsed details row; assistant -> message row.
     */
    function renderSessionEvent(event) {
      if (event.kind === "history_loader") {
        return (
          <div class="remote-shell__session-history-loader" key={event.id}>
            <button
              type="button"
              class={[
                "remote-shell__session-history-button",
                event.error
                  ? "remote-shell__session-history-button--error"
                  : "",
              ]}
              aria-label={t("Load 100 earlier records")}
              title={t(event.error || "Load 100 earlier records")}
              disabled={event.loading}
              onClick={() => loadEarlierSession()}
            >
              {event.loading ? (
                <span
                  class="remote-shell__session-history-spinner"
                  aria-hidden="true"
                />
              ) : (
                <span aria-hidden="true">↑</span>
              )}
            </button>
          </div>
        );
      }
      if (event.kind === "questionnaire") {
        const submitIndex = event.questions.length;
        const activeIndex = Math.min(event.activeQuestion, submitIndex);
        const question = event.questions[activeIndex];
        const complete = event.answers.every(
          (answer) => answer.trim().length > 0,
        );
        return (
          <section
            class={{
              "remote-shell__questionnaire": true,
              "remote-shell__questionnaire--answered": event.answered,
            }}
            key={event.id}
          >
            <div
              class="remote-shell__questionnaire-tabs"
              role="tablist"
              aria-label={t("Questions")}
            >
              {event.questions.map((item, index) => (
                <button
                  key={item.id}
                  type="button"
                  role="tab"
                  class={{
                    "remote-shell__questionnaire-tab": true,
                    "remote-shell__questionnaire-tab--active":
                      activeIndex === index,
                    "remote-shell__questionnaire-tab--complete":
                      event.answers[index]?.trim().length > 0,
                  }}
                  aria-selected={activeIndex === index}
                  onClick={() => selectQuestionnaireTab(event, index)}
                >
                  <span>{index + 1}</span>
                  {item.header}
                </button>
              ))}
              <button
                type="button"
                role="tab"
                class={{
                  "remote-shell__questionnaire-tab": true,
                  "remote-shell__questionnaire-tab--submit": true,
                  "remote-shell__questionnaire-tab--active":
                    activeIndex === submitIndex,
                }}
                aria-selected={activeIndex === submitIndex}
                onClick={() => selectQuestionnaireTab(event, submitIndex)}
              >
                {t("Submit")}
              </button>
            </div>
            {question ? (
              <div class="remote-shell__questionnaire-panel" role="tabpanel">
                <div class="remote-shell__questionnaire-heading">
                  <span>{question.header}</span>
                  {question.multiSelect ? <small>{t("Multiple")}</small> : null}
                </div>
                <p class="remote-shell__questionnaire-question">
                  {question.question}
                </p>
                {question.options.length > 0 ? (
                  <div class="remote-shell__questionnaire-options">
                    {question.options.map((option) => (
                      <div
                        class="remote-shell__questionnaire-option-wrap"
                        key={option.label}
                      >
                        <button
                          type="button"
                          class={{
                            "remote-shell__questionnaire-option": true,
                            "remote-shell__questionnaire-option--selected":
                              questionnaireOptionSelected(
                                event,
                                activeIndex,
                                option,
                              ),
                          }}
                          disabled={event.answered || event.submitting}
                          onClick={() =>
                            selectQuestionnaireOption(
                              event,
                              activeIndex,
                              option,
                            )
                          }
                        >
                          <span>{option.label}</span>
                          {option.description ? (
                            <small>{option.description}</small>
                          ) : null}
                        </button>
                        {option.preview ? (
                          <details class="remote-shell__questionnaire-preview">
                            <summary>{t("Preview")}</summary>
                            <pre>{option.preview}</pre>
                          </details>
                        ) : null}
                      </div>
                    ))}
                  </div>
                ) : null}
                <textarea
                  class="remote-shell__questionnaire-answer"
                  value={event.answers[activeIndex] ?? ""}
                  rows="3"
                  aria-label={t("Answer {name}", { name: question.header })}
                  placeholder={t("Answer")}
                  disabled={event.answered || event.submitting}
                  onInput={(inputEvent) =>
                    setQuestionnaireAnswer(
                      event,
                      activeIndex,
                      inputEvent.target.value,
                    )
                  }
                />
              </div>
            ) : (
              <div class="remote-shell__questionnaire-panel" role="tabpanel">
                <div class="remote-shell__questionnaire-review">
                  {event.questions.map((item, index) => (
                    <div
                      class="remote-shell__questionnaire-review-row"
                      key={item.id}
                    >
                      <span>{item.header}</span>
                      <p>{event.answers[index]?.trim() || "-"}</p>
                    </div>
                  ))}
                </div>
                <button
                  type="button"
                  class="remote-shell__questionnaire-submit"
                  disabled={!complete || event.answered || event.submitting}
                  onClick={() => submitQuestionnaire(event)}
                >
                  {t(event.submitting
                    ? event.submissionStage === "canceling"
                      ? "Preparing..."
                      : "Sending..."
                    : event.answered
                      ? "Submitted"
                      : "Submit")}
                </button>
              </div>
            )}
          </section>
        );
      }
      if (event.kind === "tool_group") {
        return (
          <details
            class="remote-shell__session-tool-group"
            key={event.id}
            open={event.expanded}
          >
            <summary>{t("Tools ({count})", { count: event.events.length })}</summary>
            <div class="remote-shell__session-tool-group-items">
              {event.events.map(renderSessionEvent)}
            </div>
          </details>
        );
      }
      if (event.kind === "tool" || event.kind === "tool_result") {
        return (
          <details
            class={[
              "remote-shell__session-tool",
              `remote-shell__session-tool--${event.kind}`,
            ]}
            key={event.id}
            open={event.expanded}
          >
            <summary>{event.kind === "tool_result" ? t(event.title) : event.title}</summary>
            <pre>{event.text}</pre>
          </details>
        );
      }
      if (event.kind === "notification") {
        return (
          <details
            class="remote-shell__session-tool remote-shell__session-tool--notification"
            key={event.id}
          >
            <summary>{event.title}</summary>
            <pre>{event.text}</pre>
          </details>
        );
      }
      if (event.kind === "reasoning") {
        return (
          <details class="remote-shell__session-reasoning" key={event.id}>
            <summary>{t(event.title)}</summary>
            <div
              class="remote-shell__session-text remote-shell__session-markdown"
              innerHTML={event.html}
            />
          </details>
        );
      }
      if (event.kind === "compacted") {
        return (
          <div class="remote-shell__session-compacted" key={event.id}>
            <span>{t(event.text)}</span>
          </div>
        );
      }
      return (
        <article
          class={[
            "remote-shell__session-item",
            `remote-shell__session-item--${event.kind}`,
          ]}
          key={event.id}
        >
          <div class="remote-shell__session-content">
            <div class="remote-shell__session-label">{t(event.title)}</div>
            <div
              class="remote-shell__session-text remote-shell__session-markdown"
              innerHTML={event.html}
            />
          </div>
        </article>
      );
    }

    /**
     * Measures one mounted session row for variable-height virtualization.
     *
     * Example: expanded Tool row -> update its cached height.
     */
    function measureSessionRow(element) {
      if (element) {
        sessionVirtualizer.value.measureElement(element);
      }
    }

    /**
     * Checks whether a drawer agent row matches the active binding.
     */
    function agentSelected(workspace, row, col, agent) {
      return activeTabId.value === agentTabId(workspace, row, col, agent);
    }

    /**
     * Renders a drawer tree toggle row.
     */
    function renderTreeToggle(label, id, depth, extraClass, onClick) {
      const expanded = treeNodeExpanded(id);
      return (
        <button
          class={["remote-shell__drawer-node", extraClass]}
          style={{ paddingLeft: `${8 + depth * 16}px` }}
          type="button"
          aria-expanded={expanded}
          onClick={onClick ?? (() => toggleTreeNode(id))}
        >
          <span class="remote-shell__drawer-caret" aria-hidden="true">
            {expanded ? "v" : ">"}
          </span>
          <span class="remote-shell__drawer-label">{label}</span>
        </button>
      );
    }

    /**
     * Renders all agents in one column tree node.
     */
    function renderAgents(workspace, row, col) {
      const agents = Array.isArray(col.agents) ? col.agents : [];
      return agents.map((agent) => (
        <button
          class={{
            "remote-shell__agent-node": true,
            "remote-shell__agent-node--selected": agentSelected(
              workspace,
              row,
              col,
              agent,
            ),
          }}
          style={{ paddingLeft: "56px" }}
          type="button"
          key={agent.agent_id}
          onClick={() => selectAgent(workspace, row, col, agent)}
        >
          <span
            class={[
              "remote-shell__agent-state-dot",
              `remote-shell__agent-state-dot--${agentDisplayActivity(agent)}`,
            ]}
            aria-hidden="true"
          />
          {agent.title}
        </button>
      ));
    }

    /**
     * Renders one column branch from the workspace tree.
     */
    function renderColumn(workspace, row, col) {
      const id = treeNodeId(
        workspace.workspace_id,
        row.row_index,
        col.col_index,
      );
      return (
        <div class="remote-shell__drawer-branch" key={id}>
          {renderTreeToggle(t("col {index}", { index: col.col_index }), id, 2)}
          {treeNodeExpanded(id) ? renderAgents(workspace, row, col) : null}
        </div>
      );
    }

    /**
     * Renders one row branch from the workspace tree.
     */
    function renderRow(workspace, row) {
      const id = treeNodeId(workspace.workspace_id, row.row_index);
      const cols = Array.isArray(row.cols) ? row.cols : [];
      return (
        <div class="remote-shell__drawer-branch" key={id}>
          {renderTreeToggle(t("row {index}", { index: row.row_index }), id, 1)}
          {treeNodeExpanded(id)
            ? cols.map((col) => renderColumn(workspace, row, col))
            : null}
        </div>
      );
    }

    /**
     * Renders one workspace branch from the workspace tree.
     */
    function renderWorkspace(workspace) {
      const id = treeNodeId(workspace.workspace_id);
      const rows = Array.isArray(workspace.rows) ? workspace.rows : [];
      return (
        <div class="remote-shell__drawer-branch" key={workspace.workspace_id}>
          {renderTreeToggle(
            workspace.name,
            id,
            0,
            "remote-shell__drawer-node--root",
            () => toggleWorkspaceTree(workspace),
          )}
          {treeNodeExpanded(id) && workspace.nmk ? (
            <button
              class={{
                "remote-shell__agent-node": true,
                "remote-shell__nmk-node": true,
                "remote-shell__agent-node--selected":
                  activeTabId.value === `nmk-page:${workspace.workspace_id}`,
              }}
              style={{ paddingLeft: "24px" }}
              type="button"
              aria-label={t("Open NMK page")}
              onClick={() => openNmkPage(workspace)}
            >
              NMK
            </button>
          ) : null}
          {treeNodeExpanded(id)
            ? rows.map((row) => renderRow(workspace, row))
            : null}
        </div>
      );
    }

    /**
     * Releases browser resources owned by the remote shell.
     */
    function cleanupRemoteShell() {
      closeWorkspaceSocket(true);
      closeAllAgentSockets();
      for (const tab of tabs.value) {
        closePanelSocket(tab);
      }
      cancelTerminalScroll();
      disconnectVisualViewportObserver();
    }

    onMounted(() => {
      observeVisualViewportSize();
      loadWorkspaceTree();
      connectWorkspaceSocket();
      refreshTabs();
    });
    onBeforeUnmount(cleanupRemoteShell);

    /**
     * Renders the remote shell with drawer, terminal, and composer.
     */
    return () => {
      const tab = activeTab();
      const nmkPage = tab?.kind === "nmk-page" ? tab : null;
      const nmkPageWorkspace = nmkPage
        ? workspaces.value.find((item) => item.workspace_id === nmkPage.workspaceId)
        : null;
      const binding = tab?.binding ?? null;
      const terminalBanner = tab?.error || (tab?.status === "dis" ? "dis" : "");
      const panels = binding?.nmk ? tab.panels : [];
      // The panel view holds the 待确认 detail (if any) above the agent's Live Panels.
      const detail = binding?.nmk ? tab.detail : null;
      const hasPanel = panels.length > 0 || Boolean(detail);
      return (
      <div
        class={{
          "remote-shell": true,
          "remote-shell--spotlight": spotlightMode.value,
          "remote-shell--spotlight-collapsed":
            spotlightMode.value && spotlightSidebarCollapsed.value,
        }}
      >
        {spotlightMode.value ? (
          <aside class="remote-shell__spotlight-sidebar">
            <div class="remote-shell__spotlight-toolbar">
              {!spotlightSidebarCollapsed.value ? (
                <button
                  class="remote-shell__spotlight-exit"
                  type="button"
                  aria-label={t("Exit spotlight mode")}
                  title={t("Exit spotlight mode")}
                  onClick={exitSpotlightMode}
                >
                  <span aria-hidden="true" />
                </button>
              ) : null}
              <button
                class={{
                  "remote-shell__spotlight-collapse": true,
                  "remote-shell__spotlight-collapse--collapsed":
                    spotlightSidebarCollapsed.value,
                }}
                type="button"
                aria-label={t(spotlightSidebarCollapsed.value ? "Expand spotlight sidebar" : "Collapse spotlight sidebar")}
                title={t(spotlightSidebarCollapsed.value ? "Expand spotlight sidebar" : "Collapse spotlight sidebar")}
                onClick={() => {
                  spotlightSidebarCollapsed.value = !spotlightSidebarCollapsed.value;
                }}
              >
                <span aria-hidden="true" />
              </button>
              {!spotlightSidebarCollapsed.value ? (
                <label
                  class="remote-shell__spotlight-rank-mode"
                  title={t("Spotlight rank mode")}
                >
                  <input
                    type="checkbox"
                    aria-label={t("Spotlight rank mode")}
                    checked={spotlightRankMode.value}
                    onChange={updateSpotlightRankMode}
                  />
                </label>
              ) : null}
            </div>
            <nav class="remote-shell__spotlight-list" aria-label={t("Spotlight agents")}>
              {spotlightAgentBindings().map((item) => (
                <button
                  class={{
                    "remote-shell__spotlight-agent": true,
                    "remote-shell__spotlight-agent--active":
                      activeTabId.value === item.id,
                  }}
                  type="button"
                  key={`${item.workspace.workspace_id}:${item.agent.agent_id}`}
                  title={`${item.agent.title}\n${item.workspace.name}`}
                  aria-label={`${item.agent.title} / ${item.workspace.name}`}
                  onClick={() =>
                    selectAgent(item.workspace, item.row, item.col, item.agent)
                  }
                >
                  <span class="remote-shell__spotlight-star" aria-hidden="true">★</span>
                  <span class="remote-shell__spotlight-copy">
                    <span class="remote-shell__spotlight-title">{item.agent.title}</span>
                    <span class="remote-shell__spotlight-separator" aria-hidden="true">·</span>
                    <span class="remote-shell__spotlight-workspace">
                      {spotlightWorkspaceLeaf(item.workspace.name)}
                    </span>
                  </span>
                  <span
                    class={[
                      "remote-shell__spotlight-status",
                      `remote-shell__spotlight-status--${agentDisplayActivity(item.agent)}`,
                    ]}
                    aria-label={t(agentDisplayActivity(item.agent))}
                  />
                </button>
              ))}
            </nav>
          </aside>
        ) : null}

        {!spotlightMode.value ? <header class="remote-shell__header">
          <Button
            class="remote-shell__menu-button"
            aria-label={t("Open workspaces")}
            onClick={openDrawer}
          >
            <span class="remote-shell__menu-icon" aria-hidden="true">
              <span />
              <span />
              <span />
            </span>
          </Button>
          <div class="remote-shell__heading">
            <div class="remote-shell__title">GSDV</div>
            <span class="remote-shell__heading-divider" aria-hidden="true" />
            <div class="remote-shell__subtitle">
              {binding
                ? `${binding.workspace.name} / ${binding.agent.title}`
                : nmkPage
                  ? `${nmkPageWorkspace?.name ?? nmkPage.workspaceId} / NMK`
                  : t("No agent selected")}
            </div>
          </div>
        </header> : null}

        {!spotlightMode.value && tabs.value.length > 0 ? (
          <div class="remote-shell__tabs" aria-label={t("Open agents")}>
            {tabs.value.map((item) => (
              <button
                class={{
                  "remote-shell__tab": true,
                  "remote-shell__tab--active": item.id === activeTabId.value,
                  "remote-shell__tab--disconnected": item.status === "dis",
                }}
                type="button"
                key={item.id}
                onClick={() => activateAgentTab(item.id)}
              >
                {item.kind === "nmk-page" ? null : (
                  <span
                    class={[
                      "remote-shell__agent-state-dot",
                      `remote-shell__agent-state-dot--${tabDisplayActivity(item)}`,
                    ]}
                    aria-hidden="true"
                  />
                )}
                <span class="remote-shell__tab-label">{item.title}</span>
                {item.kind === "nmk-page" ? null : (
                  <span class="remote-shell__tab-state">
                    {t(item.status === "dis"
                      ? "dis"
                      : tabDisplayActivity(item))}
                  </span>
                )}
                <span
                  class="remote-shell__tab-close"
                  role="button"
                  aria-label={t("Close {name}", { name: item.title })}
                  onClick={(event) => closeAgentTab(item, event)}
                >
                  x
                </span>
              </button>
            ))}
          </div>
        ) : null}

        {nmkPage ? (
          <main class="remote-shell__terminal remote-shell__nmk" aria-label="NMK">
            <NmkPage
              key={nmkPage.id}
              tab={nmkPage}
              onOpenAgent={(agentId, label, question) =>
                openNmkAgent(nmkPage.workspaceId, agentId, label, question)
              }
            />
          </main>
        ) : (
        <main
          class={{
            "remote-shell__terminal": true,
            "remote-shell__terminal--panel-open": hasPanel && tab.panelOpen,
          }}
          aria-label={t("Agent session output")}
        >
          <div
            class="remote-shell__terminal-output remote-shell__session"
            ref={terminalOutputElement}
            onScroll={handleTerminalScroll}
          >
            {tab?.initialLoading ? (
              <div class="remote-shell__terminal-empty">{t(tab.status)}</div>
            ) : sessionRows.value.length ? (
              <div
                class="remote-shell__session-virtual-space"
                style={{
                  height: `${sessionVirtualizer.value.getTotalSize()}px`,
                }}
              >
                {visibleSessionRows.value.map((virtualRow) => (
                  <div
                    class="remote-shell__session-virtual-row"
                    data-index={virtualRow.index}
                    data-row-key={
                      sessionRows.value[virtualRow.index]?.id ?? virtualRow.key
                    }
                    key={virtualRow.key}
                    ref={measureSessionRow}
                    style={{
                      transform: `translateY(${virtualRow.start}px)`,
                    }}
                  >
                    {renderSessionEvent(sessionRows.value[virtualRow.index])}
                  </div>
                ))}
              </div>
            ) : (
              <div class="remote-shell__terminal-empty">
                {t(tab?.status ?? "Select an agent from the workspace drawer.")}
              </div>
            )}
          </div>
          {terminalBanner ? (
            <div class="remote-shell__terminal-banner">
              {t(terminalBanner)}{tab.reconnectTimer ? " " + t("Retrying...") : ""}
            </div>
          ) : null}
          {hasPanel ? (
            <div
              class={{
                "remote-shell__panel-backdrop": true,
                "remote-shell__panel-backdrop--open": tab.panelOpen,
              }}
              onClick={() => togglePanel(tab)}
            />
          ) : null}
          {hasPanel ? (
            <aside
              class={{
                "remote-shell__panel": true,
                "remote-shell__panel--open": tab.panelOpen,
              }}
              aria-label={t("Panel")}
              aria-hidden={!tab.panelOpen}
            >
              <div class="remote-shell__panel-header">
                <span>{t("Panel")}</span>
                <button
                  type="button"
                  class="remote-shell__panel-close"
                  aria-label={t("Close panel")}
                  onClick={() => togglePanel(tab)}
                >
                  x
                </button>
              </div>
              <div class="remote-shell__panel-body">
                {detail ? renderNmkDetail(detail, () => closeDetail(tab)) : null}
                {renderNmkPanels(panels)}
              </div>
            </aside>
          ) : null}
        </main>
        )}

        {binding ? (
          <div
            class={[
              "remote-shell__activity-strip",
              `remote-shell__activity-strip--${tabDisplayActivity(tab)}`,
            ]}
            role="status"
            aria-live="polite"
          >
            <span
              class={[
                "remote-shell__agent-state-dot",
                `remote-shell__agent-state-dot--${tabDisplayActivity(tab)}`,
              ]}
              aria-hidden="true"
            />
            {tabDisplayActivity(tab) === "busy" ? (
              <>
                <span>{t("Agent is responding")}</span>
                <span class="remote-shell__activity-dots" aria-hidden="true">
                  <i />
                  <i />
                  <i />
                </span>
              </>
            ) : (
              <span>{t(tabDisplayActivity(tab))}</span>
            )}
            {hasPanel ? (
              <button
                type="button"
                class={{
                  "remote-shell__panel-button": true,
                  "remote-shell__panel-button--active": tab.panelOpen,
                }}
                aria-pressed={tab.panelOpen}
                onClick={() => togglePanel(tab)}
              >
                {t("Panel")}
              </button>
            ) : null}
          </div>
        ) : null}

        {nmkPage ? null : <footer class="remote-shell__composer">
          <div class="remote-shell__key-control">
            <Button
              class="remote-shell__action-button"
              aria-label={t("Terminal keys")}
              aria-expanded={keyMenuOpen.value}
              disabled={!binding}
              onClick={toggleKeyMenu}
            >
              ESC
            </Button>
            {keyMenuOpen.value ? (
              <div class="remote-shell__key-menu" role="menu" aria-label={t("Terminal keys")}>
                {[
                  ["up", "↑", "Up"],
                  ["down", "↓", "Down"],
                  ["left", "←", "Left"],
                  ["right", "→", "Right"],
                  ["enter", "Enter", "Enter"],
                  ["esc", "Esc", "Escape"],
                ].map(([key, label, ariaLabel]) => (
                  <button
                    class="remote-shell__key-menu-button"
                    type="button"
                    role="menuitem"
                    aria-label={t(ariaLabel)}
                    key={key}
                    onClick={() => sendAgentKey(key)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            ) : null}
          </div>
          <Button
            class="remote-shell__action-button"
            aria-label={t("Select image")}
            disabled={!binding}
            onClick={openImagePicker}
          >
            {t("Image")}
          </Button>
          <textarea
            class="remote-shell__input"
            aria-label={t("Agent input")}
            ref={draftInputElement}
            disabled={!binding}
            placeholder={t("Send input to the selected agent")}
            rows="1"
            value={tab?.draft ?? ""}
            onInput={handleDraftInput}
            onFocus={scheduleVisualViewportSync}
            onBlur={scheduleVisualViewportSync}
            onKeydown={handleDraftKeydown}
          />
          <Button
            class="remote-shell__send-button"
            aria-label={t("Send input")}
            type="primary"
            disabled={!binding}
            onClick={submitDraft}
          >
            &gt;
          </Button>
          <input
            class="remote-shell__image-input"
            ref={imageInputElement}
            type="file"
            accept="image/*"
            onChange={handleImageChange}
          />
        </footer>}

        <Drawer
          title={t("Workspaces")}
          rootClassName="remote-shell__drawer"
          placement="left"
          open={drawerOpen.value}
          width={320}
          onClose={closeDrawer}
          {...{ "onUpdate:open": updateDrawerOpen }}
        >
          <nav class="remote-shell__drawer-tree" aria-label={t("Workspace tree")}>
            {workspaceLoading.value ? (
              <div class="remote-shell__drawer-state">{t("Loading workspaces...")}</div>
            ) : null}
            {workspaceError.value ? (
              <div class="remote-shell__drawer-state remote-shell__drawer-state--error">
                {t(workspaceError.value)}
              </div>
            ) : null}
            {!workspaceLoading.value &&
            !workspaceError.value &&
            workspaces.value.length === 0 ? (
              <div class="remote-shell__drawer-state">{t("No workspaces")}</div>
            ) : null}
            {workspaces.value.map(renderWorkspace)}
          </nav>
          <div class="remote-shell__drawer-footer">
            <Button block onClick={enterSpotlightMode}>
              ★ {t("Spotlight mode")}
            </Button>
          </div>
        </Drawer>
      </div>
      );
    };
  },
});
