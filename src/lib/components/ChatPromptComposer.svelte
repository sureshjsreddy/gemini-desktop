<script lang="ts">
  import type {
    Workspace,
    WorkspaceFileEntry,
    AttachmentItem,
    ApprovalMode,
    MentionOption,
    SlashCommandOption,
    DynamicAcpCommand,
    QueuedPromptItem,
    CliEngine,
  } from "$lib/types";
  import FilePickerModal from "$lib/components/FilePickerModal.svelte";
  import ChatMentionPopover from "$lib/components/ChatMentionPopover.svelte";
  import ChatSlashPopover from "$lib/components/ChatSlashPopover.svelte";
  import { modalManager } from "$lib/modal.svelte";
  import { engineStore } from "$lib/stores/engineStore.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import { dialogManager } from "$lib/dialog.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import {
    Compass,
    Send,
    Square,
    Paperclip,
    ChevronDown,
    File as FileIcon,
    Folder,
    GitBranch,
    Plus,
    X,
    FileCode,
    Bug,
    Image,
    Clock,
  } from "lucide-svelte";
  import { parseDebugError } from "$lib/utils/debugParser";
  import { resolvePromptHistoryNavigation } from "$lib/utils/promptHistory";
  import {
    supportsAcpUsageCommand,
    getDirectModalSlashActionIds,
    resolveDirectSubmitSlashCommand,
  } from "$lib/utils/engineModels";
  import type { ParsedDebugError } from "$lib/types";
  import { tick, onMount, onDestroy } from "svelte";

  let {
    workspace = null,
    workspaceFiles = [],
    isStreaming = false,
    approvalMode = "default",
    activeEngine = "gemini",
    dynamicCommands = [],
    queuedPrompts = [],
    onSendPrompt,
    onCancelPrompt,
    onSteerPrompt,
    onQueuePrompt,
    onRemoveQueuedPrompt,
    onTriggerDebugDoctor,
    onDebugErrorDetected,
    onOpenDiffModal,
    onToggleTerminal,
    onOpenMcpModal,
    onOpenRewindModal,
  }: {
    workspace: Workspace | null;
    workspaceFiles?: WorkspaceFileEntry[];
    isStreaming: boolean;
    approvalMode?: ApprovalMode;
    activeEngine?: CliEngine;
    dynamicCommands?: DynamicAcpCommand[];
    queuedPrompts?: QueuedPromptItem[];
    onSendPrompt: (prompt: string, attachments?: AttachmentItem[]) => void;
    onCancelPrompt: () => void;
    onSteerPrompt?: (hint: string) => void;
    onQueuePrompt?: (prompt: string, attachments?: AttachmentItem[]) => void;
    onRemoveQueuedPrompt?: (id: string) => void;
    onTriggerDebugDoctor?: () => void;
    onDebugErrorDetected?: (error: ParsedDebugError) => void;
    onOpenDiffModal?: () => void;
    onToggleTerminal?: () => void;
    onOpenMcpModal?: () => void;
    onOpenRewindModal?: () => void;
  } = $props();

  let inputPrompt = $state("");
  let textareaElem: HTMLTextAreaElement | null = $state(null);

  // Prompt History Navigation (Up/Down arrow)
  const PROMPT_HISTORY_STORAGE_KEY = "gemini_desktop_prompt_history";
  let promptHistory = $state<string[]>([]);
  let historyIndex = $state(-1);

  // File & Git Attachments State
  let attachments: AttachmentItem[] = $state([]);
  let isSavingImage = $state(false);
  let showAttachMenu = $state(false);
  let showFilePickerModal = $state(false);
  let filePickerMode: "file" | "directory" = $state("file");

  // Inline @ Mention Autocomplete State
  let showMentionPopover = $state(false);
  let mentionQuery = $state("");
  let mentionMatchStart = $state(0);
  let mentionSelectedIndex = $state(0);
  let dismissedMatchStart: number | null = $state(null);

  // Inline / Slash Command Autocomplete State
  let showSlashPopover = $state(false);
  let slashQuery = $state("");
  let slashMatchStart = $state(0);
  let slashSelectedIndex = $state(0);
  let dismissedSlashMatchStart: number | null = $state(null);

  let activeCliVersion = $derived.by(() => {
    const desc = engineStore.getDescriptor(activeEngine);
    return (
      desc.cliVersion ||
      (engineStore.activeEngine === activeEngine ? engineStore.envStatus?.version : null) ||
      null
    );
  });

  let hasDynamicAcpUsage = $derived(
    (dynamicCommands || []).some(
      (d) => (d.name || "").replace(/^\//, "").trim().toLowerCase() === "usage",
    ),
  );

  let acpUsageSupported = $derived(
    supportsAcpUsageCommand(activeEngine, activeCliVersion, dynamicCommands),
  );

  let availableSlashCommands = $derived.by(() => {
    const desc = engineStore.getDescriptor(activeEngine);
    const caps = desc.capabilities;
    const isAgy = desc.id === "agy";
    const commands: SlashCommandOption[] = [
      {
        id: "compact",
        label: "/compact",
        insertText: "/compact",
        title: "Context Compaction",
        description: "Distill conversation history into a dense summary to save context",
        category: "action",
        engine: "all",
      },
    ];

    if (caps.supportsNativeCompress) {
      commands.push({
        id: "compress",
        label: "/compress",
        insertText: "/compress",
        title: "Compress Context",
        description: `${desc.shortName} native conversation context compression`,
        category: "action",
        engine: activeEngine,
      });
    }

    commands.push({
      id: "diff",
      label: "/diff",
      insertText: "/diff",
      title: "File Changes & Git Diff",
      description: "Inspect session modified files, unstaged diffs, and reverts",
      category: "tool",
      engine: "all",
    });

    commands.push({
      id: "rewind",
      label: "/rewind",
      insertText: "/rewind",
      title: "Rewind Turn",
      description: "Rollback to previous conversation turn or checkpoint",
      category: "action",
      engine: "all",
    });

    commands.push({
      id: "terminal",
      label: "/terminal",
      insertText: "/terminal",
      title: "Workspace Terminal",
      description: isAgy
        ? "Toggle integrated terminal with Antigravity agy environment"
        : "Toggle integrated PowerShell workspace terminal drawer",
      category: "tool",
      engine: "all",
    });

    commands.push({
      id: "mcp",
      label: "/mcp",
      insertText: "/mcp",
      title: isAgy ? "Antigravity MCP Config" : "MCP Server Config",
      description: isAgy
        ? "Configure Antigravity MCP servers (.agents/mcp_config.json)"
        : "Configure Gemini CLI MCP servers (~/.gemini/settings.json)",
      category: "config",
      engine: "all",
    });

    if (caps.supportsPlugins) {
      commands.push({
        id: "plugins",
        label: "/plugins",
        insertText: "/plugins",
        title: "Plugins & Skills",
        description: `Inspect active ${desc.shortName} plugins, extensions, and custom skills`,
        category: "tool",
        engine: activeEngine,
      });
    }

    if (caps.supportsAgentPersona || isAgy) {
      commands.push({
        id: "agents",
        label: "/agents",
        insertText: "/agents",
        title: "Agents & Personas",
        description: "Browse, create, and switch custom agent.md personas (--agent)",
        category: "tool",
        engine: activeEngine,
      });
    }

    if (isAgy) {
      commands.push({
        id: "quota",
        label: "/quota",
        insertText: "/quota",
        title: "Quota & Diagnostics Panel",
        description: "Open the local Antigravity quota and connection diagnostics modal",
        category: "tool",
        engine: activeEngine,
      });

      if (!acpUsageSupported) {
        commands.push({
          id: "usage",
          label: "/usage",
          insertText: "/usage",
          title: "Account Quota & Limits",
          description: "Inspect Antigravity 5-hour and weekly account quota usage",
          category: "tool",
          engine: activeEngine,
        });
      } else if (!hasDynamicAcpUsage) {
        commands.push({
          id: "acp-usage",
          label: "/usage",
          insertText: "/usage",
          title: "Live Session & Quota Usage",
          description: "Query ACP /usage for live context, cumulative tokens, and refreshed quota",
          category: "tool",
          engine: activeEngine,
        });
      }
    }

    commands.push({
      id: "tools",
      label: "/tools",
      insertText: "/tools",
      title: "List Active Tools",
      description: `View ${desc.shortName} file, terminal, and MCP tool capabilities`,
      category: "tool",
      engine: "all",
    });

    commands.push({
      id: "model",
      label: "/model",
      insertText: "/model ",
      title: "Switch Model",
      description: `Switch ${desc.shortName} models`,
      category: "config",
      engine: "all",
    });

    commands.push({
      id: "mode",
      label: "/mode",
      insertText: "/mode ",
      title: "Approval Mode",
      description: isAgy
        ? "Switch approval mode (yolo, accept-edits, plan, ask)"
        : "Switch approval mode (yolo, auto_edit, plan, ask)",
      category: "mode",
      engine: "all",
    });

    commands.push({
      id: "doctor",
      label: "/doctor",
      insertText: "/doctor",
      title: "Debug Doctor",
      description: "Analyze clipboard errors or run instant diagnostics",
      category: "tool",
      engine: "all",
    });

    commands.push({
      id: "settings",
      label: "/settings",
      insertText: "/settings",
      title: `${desc.shortName} Settings`,
      description: `Configure settings in ${desc.globalSettingsHint}`,
      category: "config",
      engine: "all",
    });

    commands.push({
      id: "setup",
      label: "/setup",
      insertText: "/setup",
      title: "Engine & Auth Setup",
      description: `Configure ${desc.shortName} binary, updates, and credentials`,
      category: "config",
      engine: "all",
    });

    commands.push({
      id: "clear",
      label: "/clear",
      insertText: "/clear",
      title: "Clear Composer",
      description: "Clear input prompt and reset attached files",
      category: "action",
      engine: "all",
    });

    // Merge dynamically discovered ACP slash commands from the active agent
    for (const dyn of dynamicCommands || []) {
      const cmdName = (dyn.name || "").replace(/^\//, "").trim();
      if (!cmdName) continue;
      if (commands.some((c) => c.id === cmdName || c.label === `/${cmdName}`)) continue;
      commands.push({
        id: `acp-${cmdName}`,
        label: `/${cmdName}`,
        insertText: `/${cmdName}${dyn.inputHint ? " " : ""}`,
        title: cmdName,
        description: dyn.description || `Run /${cmdName} on active CLI runtime`,
        category: "tool",
        engine: activeEngine,
      });
    }

    return commands;
  });

  let filteredSlashOptions = $derived.by(() => {
    const q = slashQuery.toLowerCase().trim();
    if (!q) return availableSlashCommands;
    return availableSlashCommands.filter((cmd) => {
      return (
        cmd.label.toLowerCase().includes(q) ||
        cmd.title.toLowerCase().includes(q) ||
        cmd.description.toLowerCase().includes(q)
      );
    });
  });

  onMount(() => {
    if (typeof window !== "undefined") {
      try {
        const saved = localStorage.getItem(PROMPT_HISTORY_STORAGE_KEY);
        if (saved) {
          const parsed = JSON.parse(saved);
          if (Array.isArray(parsed)) {
            promptHistory = parsed.slice(-50);
          }
        }
      } catch (e) {
        console.warn("Failed to load prompt history:", e);
      }
    }

    function handlePrefill(e: Event) {
      const customEvent = e as CustomEvent<string>;
      if (customEvent.detail) {
        historyIndex = -1;
        inputPrompt = (inputPrompt ? inputPrompt + "\n\n" : "") + customEvent.detail;
        tick().then(() => {
          if (textareaElem) {
            textareaElem.focus();
            textareaElem.setSelectionRange(inputPrompt.length, inputPrompt.length);
          }
        });
      }
    }
    window.addEventListener("gemini-prefill-prompt", handlePrefill);
    return () => {
      window.removeEventListener("gemini-prefill-prompt", handlePrefill);
    };
  });

  const gitOptions: MentionOption[] = [
    {
      id: "git-diff",
      label: "@git:diff",
      insertText: "@git:diff ",
      title: "Git Diff (@git:diff)",
      subtitle: "Working directory unstaged changes",
      kind: "git",
    },
    {
      id: "git-staged",
      label: "@git:staged",
      insertText: "@git:staged ",
      title: "Git Staged (@git:staged)",
      subtitle: "Staged index changes",
      kind: "git",
    },
    {
      id: "git-status",
      label: "@git:status",
      insertText: "@git:status ",
      title: "Git Status (@git:status)",
      subtitle: "Repository status overview",
      kind: "git",
    },
  ];

  let filteredMentionOptions = $derived.by(() => {
    const q = mentionQuery.toLowerCase().trim();
    const results: MentionOption[] = [];

    // 1. Git suggestions
    for (const opt of gitOptions) {
      if (!q || opt.label.toLowerCase().includes(q) || opt.subtitle.toLowerCase().includes(q)) {
        results.push(opt);
      }
    }

    // 2. Workspace file/directory suggestions
    if (workspaceFiles && workspaceFiles.length > 0) {
      for (const f of workspaceFiles) {
        const relPath = f.relative_path.replace(/\\/g, "/");
        const label = f.is_dir ? `@${relPath}/` : `@${relPath}`;
        if (!q || label.toLowerCase().includes(q) || f.name.toLowerCase().includes(q)) {
          results.push({
            id: `file-${relPath}`,
            label,
            insertText: label + " ",
            title: f.name + (f.is_dir ? "/" : ""),
            subtitle: relPath + (f.is_dir ? "/" : ""),
            kind: f.is_dir ? "directory" : "file",
          });
          if (results.length >= 25) break;
        }
      }
    }

    return results;
  });


  let folderBasename = $derived(
    workspace?.path
      ? workspace.path.split(/[\/\\]/).filter(Boolean).pop() || workspace.path
      : "C:\\"
  );

  export function insertFileMention(relPath: string) {
    const mention = `@${relPath} `;
    if (inputPrompt && !inputPrompt.endsWith(" ")) {
      inputPrompt += " " + mention;
    } else {
      inputPrompt += mention;
    }
    tick().then(() => {
      if (textareaElem) {
        textareaElem.focus();
        const pos = inputPrompt.length;
        textareaElem.setSelectionRange(pos, pos);
      }
    });
  }

  export function attachItem(path: string, isDir: boolean, name?: string) {
    const itemName = name || path.split("/").pop() || path;
    const cleanPath = isDir && !path.endsWith("/") ? `${path}/` : path;
    addAttachment({
      id: `${isDir ? "dir" : "file"}-${Date.now()}-${Math.random().toString(36).substring(2, 6)}`,
      name: itemName,
      path: cleanPath,
      kind: isDir ? "directory" : "file",
    });
    tick().then(() => {
      if (textareaElem) {
        textareaElem.focus();
      }
    });
  }

  export function attachMultiple(items: { path: string; isDir: boolean; name?: string }[]) {
    for (const item of items) {
      attachItem(item.path, item.isDir, item.name);
    }
  }

  export function setPrompt(text: string) {
    inputPrompt = text;
    tick().then(() => {
      if (textareaElem) {
        textareaElem.focus();
        textareaElem.setSelectionRange(inputPrompt.length, inputPrompt.length);
      }
    });
  }

  export function getPrompt(): string {
    return inputPrompt;
  }

  export function focus() {
    textareaElem?.focus();
  }

  function checkMentionTrigger() {
    if (!textareaElem) return;
    const cursor = textareaElem.selectionStart;
    const textBeforeCursor = inputPrompt.slice(0, cursor);

    // Matches e.g. "@", "@src", "@git:", "@comp" right before cursor
    const match = textBeforeCursor.match(/(?:^|\s)@([^\s]*)$/);
    if (match) {
      const matchStart = cursor - match[1].length - 1;
      if (dismissedMatchStart === matchStart) {
        showMentionPopover = false;
        return;
      }
      mentionQuery = match[1];
      mentionMatchStart = matchStart;
      showMentionPopover = true;
      showSlashPopover = false;
      mentionSelectedIndex = 0;
    } else {
      showMentionPopover = false;
      dismissedMatchStart = null;
    }
  }

  function dismissMentionPopover() {
    showMentionPopover = false;
    dismissedMatchStart = mentionMatchStart;
  }

  function checkSlashTrigger() {
    if (!textareaElem) return;
    const cursor = textareaElem.selectionStart;
    const textBeforeCursor = inputPrompt.slice(0, cursor);

    // Matches "/" or "/xyz" right before cursor at start of line or after whitespace
    const match = textBeforeCursor.match(/(?:^|\s)\/([^\s]*)$/);
    if (match) {
      const matchStart = cursor - match[1].length - 1;
      if (dismissedSlashMatchStart === matchStart) {
        showSlashPopover = false;
        return;
      }
      slashQuery = match[1];
      slashMatchStart = matchStart;
      showSlashPopover = true;
      showMentionPopover = false;
      slashSelectedIndex = 0;
    } else {
      showSlashPopover = false;
      dismissedSlashMatchStart = null;
    }
  }

  function dismissSlashPopover() {
    showSlashPopover = false;
    dismissedSlashMatchStart = slashMatchStart;
  }

  function executeSlashAction(commandId: string): boolean {
    switch (commandId) {
      case "compact":
      case "compress":
        onSendPrompt("/compact");
        return true;
      case "diff":
        if (onOpenDiffModal) {
          onOpenDiffModal();
          return true;
        }
        return false;
      case "rewind":
        if (onOpenRewindModal) {
          onOpenRewindModal();
        } else {
          modalManager.open("rewind");
        }
        return true;
      case "terminal":
        if (onToggleTerminal) {
          onToggleTerminal();
          return true;
        }
        return false;
      case "mcp":
        if (onOpenMcpModal) {
          onOpenMcpModal();
        } else {
          modalManager.open("mcp");
        }
        return true;
      case "plugins":
        modalManager.open("plugins");
        return true;
      case "agents":
        modalManager.open("agents");
        return true;
      case "settings":
        modalManager.open("cli-settings");
        return true;
      case "setup":
        modalManager.open("cli-setup");
        return true;
      case "quota":
        modalManager.openWithTab("cli-setup", "diagnostics");
        return true;
      case "usage":
        if (!acpUsageSupported) {
          modalManager.openWithTab("cli-setup", "diagnostics");
          return true;
        }
        return false;
      case "doctor":
        if (onTriggerDebugDoctor) {
          onTriggerDebugDoctor();
          return true;
        }
        return false;
      case "clear":
        inputPrompt = "";
        historyIndex = -1;
        attachments = [];
        return true;
      default:
        return false;
    }
  }

  function applySlashCommand(option: SlashCommandOption, isEnter: boolean) {
    if (!textareaElem) return;
    const cursor = textareaElem.selectionStart;
    const textBefore = inputPrompt.slice(0, slashMatchStart);
    const textAfter = inputPrompt.slice(cursor);

    showSlashPopover = false;
    dismissedSlashMatchStart = null;

    const directActionIds = [...getDirectModalSlashActionIds(acpUsageSupported), "compact", "compress"];
    if (isEnter && directActionIds.includes(option.id)) {
      if (executeSlashAction(option.id)) {
        inputPrompt = (textBefore + textAfter).trim();
        return;
      }
    }

    const insert = option.insertText.endsWith(" ") ? option.insertText : option.insertText + " ";
    historyIndex = -1;
    inputPrompt = textBefore + insert + textAfter;
    tick().then(() => {
      if (textareaElem) {
        const newPos = textBefore.length + insert.length;
        textareaElem.focus();
        textareaElem.setSelectionRange(newPos, newPos);
      }
    });
  }

  function applyMention(option: MentionOption) {
    if (!textareaElem) return;
    const cursor = textareaElem.selectionStart;
    const textBefore = inputPrompt.slice(0, mentionMatchStart);
    const textAfter = inputPrompt.slice(cursor);

    historyIndex = -1;
    inputPrompt = textBefore + option.insertText + textAfter;
    showMentionPopover = false;
    dismissedMatchStart = null;

    tick().then(() => {
      if (textareaElem) {
        const newPos = textBefore.length + option.insertText.length;
        textareaElem.focus();
        textareaElem.setSelectionRange(newPos, newPos);
      }
    });
  }

  function addAttachment(item: AttachmentItem) {
    if (!attachments.some((a) => a.path === item.path)) {
      attachments = [...attachments, item];
    }
    showAttachMenu = false;
  }

  function removeAttachment(id: string) {
    attachments = attachments.filter((a) => a.id !== id);
  }

  function handleAddGitPreset(kind: "diff" | "staged" | "status") {
    addAttachment({
      id: "git-" + kind + "-" + Date.now(),
      name: `@git:${kind}`,
      path: `git:${kind}`,
      kind: "git",
    });
  }

  async function handleCustomPathPrompt() {
    showAttachMenu = false;
    const path = await dialogManager.prompt(
      "Enter relative or absolute path to attach (e.g. src/main.rs or docs/):",
      "",
      {
        title: "Attach Custom Path",
        placeholder: "e.g. src/main.rs or docs/",
        confirmText: "Attach",
      }
    );
    if (path && path.trim()) {
      const clean = path.trim().replace(/^@/, "");
      addAttachment({
        id: "custom-" + Date.now(),
        name: clean,
        path: clean,
        kind: clean.endsWith("/") ? "directory" : "file",
      });
    }
  }

  function handleSteer() {
    const trimmed = inputPrompt.trim();
    if (!trimmed) return;
    if (onSteerPrompt) {
      onSteerPrompt(trimmed);
      inputPrompt = "";
      historyIndex = -1;
    }
  }

  function handleQueue() {
    const trimmed = inputPrompt.trim();
    if (!trimmed && attachments.length === 0) return;
    const submitAttachments = [...attachments];
    let finalPrompt = trimmed;
    if (submitAttachments.length > 0) {
      const unmentioned = submitAttachments.filter((att) => {
        const ref = `@${att.path}`;
        return !finalPrompt.includes(ref) && !finalPrompt.includes(att.path);
      });
      if (unmentioned.length > 0) {
        const refsText = unmentioned.map((att) => `@${att.path}`).join(" ");
        finalPrompt = finalPrompt ? `${finalPrompt}\n\n${refsText}` : refsText;
      }
    }
    inputPrompt = "";
    historyIndex = -1;
    attachments = [];
    showMentionPopover = false;
    onQueuePrompt?.(finalPrompt, submitAttachments);
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (showSlashPopover && filteredSlashOptions.length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        slashSelectedIndex = (slashSelectedIndex + 1) % filteredSlashOptions.length;
        return;
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        slashSelectedIndex =
          (slashSelectedIndex - 1 + filteredSlashOptions.length) % filteredSlashOptions.length;
        return;
      } else if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        applySlashCommand(filteredSlashOptions[slashSelectedIndex], e.key === "Enter");
        return;
      } else if (e.key === "Escape") {
        e.preventDefault();
        dismissSlashPopover();
        return;
      }
    }

    if (showMentionPopover && filteredMentionOptions.length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        mentionSelectedIndex = (mentionSelectedIndex + 1) % filteredMentionOptions.length;
        return;
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        mentionSelectedIndex =
          (mentionSelectedIndex - 1 + filteredMentionOptions.length) % filteredMentionOptions.length;
        return;
      } else if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        applyMention(filteredMentionOptions[mentionSelectedIndex]);
        return;
      } else if (e.key === "Escape") {
        e.preventDefault();
        dismissMentionPopover();
        return;
      }
    }

    // Prompt History Navigation: ArrowUp and ArrowDown (only enters history when prompt is empty)
    if (!showSlashPopover && !showMentionPopover && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      const nav = resolvePromptHistoryNavigation({
        key: e.key,
        inputPrompt,
        selectionStart: textareaElem?.selectionStart ?? 0,
        selectionEnd: textareaElem?.selectionEnd ?? 0,
        historyIndex,
        promptHistory,
        hasModifiers: e.shiftKey || e.ctrlKey || e.altKey || e.metaKey,
      });

      if (nav.handled) {
        e.preventDefault();
        historyIndex = nav.nextHistoryIndex;
        inputPrompt = nav.nextPrompt;
        tick().then(() => {
          if (textareaElem) {
            textareaElem.selectionStart = textareaElem.selectionEnd = textareaElem.value.length;
          }
        });
        return;
      }
    }

    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (isStreaming) {
        if (e.altKey || e.ctrlKey) {
          handleQueue();
        } else {
          handleSteer();
        }
      } else {
        handleSubmit();
      }
    } else if (e.key === "Escape" && isStreaming) {
      e.preventDefault();
      onCancelPrompt();
    }
  }

  function handleSubmit() {
    const trimmed = inputPrompt.trim();
    if ((!trimmed && attachments.length === 0) || isStreaming) return;

    if (trimmed && (!promptHistory.length || promptHistory[promptHistory.length - 1] !== trimmed)) {
      promptHistory = [...promptHistory, trimmed].slice(-50);
      if (typeof window !== "undefined") {
        try {
          localStorage.setItem(PROMPT_HISTORY_STORAGE_KEY, JSON.stringify(promptHistory));
        } catch {}
      }
    }
    historyIndex = -1;

    const directCmd = resolveDirectSubmitSlashCommand(trimmed, acpUsageSupported);
    if (directCmd) {
      inputPrompt = "";
      showSlashPopover = false;
      executeSlashAction(directCmd);
      return;
    }

    const submitAttachments = [...attachments];
    let finalPrompt = trimmed;

    // Append attached context chips if not already present in the prompt
    if (submitAttachments.length > 0) {
      const unmentioned = submitAttachments.filter((att) => {
        const ref = `@${att.path}`;
        return !finalPrompt.includes(ref) && !finalPrompt.includes(att.path);
      });

      if (unmentioned.length > 0) {
        const refsText = unmentioned.map((att) => `@${att.path}`).join(" ");
        finalPrompt = finalPrompt ? `${finalPrompt}\n\n${refsText}` : refsText;
      }
    }

    inputPrompt = "";
    attachments = [];
    showMentionPopover = false;
    onSendPrompt(finalPrompt, submitAttachments);
  }
  function handleImagePaste(file: File): Promise<void> {
    if (isSavingImage) return Promise.resolve();
    isSavingImage = true;
    return new Promise((resolve) => {
      const reader = new FileReader();
      reader.onload = async () => {
        try {
          const base64Data = reader.result as string;
          const savedPath = await invoke<string>("save_clipboard_image", {
            workspacePath: workspace?.path || null,
            imageBase64: base64Data,
            fileName: file.name && file.name !== "image.png" ? file.name : undefined,
          });

          const cleanName = savedPath.split(/[/\\]/).pop() || `screenshot_${Date.now()}.png`;
          addAttachment({
            id: "img-" + Date.now(),
            name: cleanName,
            path: savedPath,
            kind: "file",
            previewUrl: base64Data,
          });
        } catch (err) {
          console.error("Failed to save clipboard image:", err);
        } finally {
          isSavingImage = false;
          resolve();
        }
      };
      reader.onerror = () => {
        isSavingImage = false;
        resolve();
      };
      reader.readAsDataURL(file);
    });
  }

  export async function handleDroppedFiles(fileList: FileList | File[]) {
    const files = Array.from(fileList);
    for (const file of files) {
      if (file.type.startsWith("image/") || /\.(png|jpe?g|webp|gif|bmp|svg)$/i.test(file.name)) {
        await handleImagePaste(file);
      } else {
        const filePath = (file as any).path as string | undefined;
        let targetPath = file.name;
        if (filePath) {
          const normalized = filePath.replace(/\\/g, "/");
          const wsPath = workspace?.path ? workspace.path.replace(/\\/g, "/") : "";
          if (wsPath && normalized.toLowerCase().startsWith(wsPath.toLowerCase())) {
            targetPath = normalized.substring(wsPath.length).replace(/^\/+/, "");
          } else {
            targetPath = normalized;
          }
        } else if (workspaceFiles && workspaceFiles.length > 0) {
          const match = workspaceFiles.find((wf) => wf.name === file.name);
          if (match) {
            targetPath = match.relative_path.replace(/\\/g, "/");
          }
        }
        addAttachment({
          id: `drop-${Date.now()}-${Math.random().toString(36).substring(2, 6)}`,
          name: file.name,
          path: targetPath,
          kind: "file",
        });
      }
    }
    tick().then(() => {
      if (textareaElem) {
        textareaElem.focus();
      }
    });
  }

  function handlePaste(e: ClipboardEvent) {
    if (!e.clipboardData) return;

    // 1. Check for clipboard image items (e.g. Snipping Tool Win+Shift+S or copy image)
    const items = e.clipboardData.items;
    if (items && items.length > 0) {
      for (let i = 0; i < items.length; i++) {
        const item = items[i];
        if (item.type.startsWith("image/")) {
          const file = item.getAsFile();
          if (file) {
            e.preventDefault();
            handleImagePaste(file);
            return;
          }
        }
      }
    }

    // 2. Check for debug error/stack trace if plain text
    if (onDebugErrorDetected) {
      const pasted = e.clipboardData.getData("text");
      if (pasted) {
        const err = parseDebugError(pasted);
        if (err) {
          onDebugErrorDetected(err);
        }
      }
    }
  }
</script>

<!-- Prompt Input Bar -->
<div class="p-4 sm:px-6 bg-surface border-t border-subtle relative z-20">
  <div class="w-full max-w-4xl lg:max-w-5xl xl:max-w-6xl 2xl:max-w-7xl mx-auto relative rounded-xl border border-theme-default bg-app/80 focus-within:border-accent-theme transition-colors shadow-inner">
    
    <!-- Inline @ Mention Autocomplete Floating Popover -->
    <ChatMentionPopover
      show={showMentionPopover}
      options={filteredMentionOptions}
      selectedIndex={mentionSelectedIndex}
      onSelect={applyMention}
      onDismiss={dismissMentionPopover}
      onSelectIndex={(idx) => (mentionSelectedIndex = idx)}
    />

    <!-- Inline / Slash Command Autocomplete Floating Popover -->
    <ChatSlashPopover
      show={showSlashPopover}
      options={filteredSlashOptions}
      selectedIndex={slashSelectedIndex}
      {activeEngine}
      onSelect={(opt) => applySlashCommand(opt, true)}
      onDismiss={dismissSlashPopover}
      onSelectIndex={(idx) => (slashSelectedIndex = idx)}
    />

    <!-- Queued Prompts Strip (Next Turns Waiting Behind Active Generation) -->
    {#if queuedPrompts && queuedPrompts.length > 0}
      <div class="px-3.5 py-2 flex flex-wrap items-center gap-1.5 border-b border-subtle/60 bg-amber-500/5 rounded-t-xl">
        <span class="text-[10px] uppercase font-bold tracking-wider text-amber-400 mr-1 flex items-center gap-1">
          <Clock size={10} />
          <span>Queued ({queuedPrompts.length}):</span>
        </span>
        {#each queuedPrompts as q (q.id)}
          <div class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-surface-elevated border border-amber-500/30 text-xs text-primary-theme shadow-xs max-w-[260px]">
            <span class="truncate text-[11px]">{q.displayText || q.prompt}</span>
            {#if onRemoveQueuedPrompt}
              <button
                type="button"
                onclick={() => onRemoveQueuedPrompt(q.id)}
                class="text-muted-theme hover:text-rose-400 p-0.5 rounded transition-colors cursor-pointer shrink-0"
                title="Remove queued prompt"
              >
                <X size={11} />
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}

    <!-- Visual Attachment Chips Row -->
    {#if attachments.length > 0}
      <div class="px-3.5 pt-2.5 pb-1.5 flex flex-wrap items-center gap-1.5 border-b border-subtle/60 bg-surface/50 rounded-t-xl">
        <span class="text-[10px] uppercase font-bold tracking-wider text-muted-theme mr-1 flex items-center gap-1">
          <Paperclip size={10} class="text-accent-theme" />
          <span>Attached Context:</span>
        </span>
        {#each attachments as att (att.id)}
          <div class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-surface-elevated border border-subtle text-xs text-primary-theme shadow-xs">
            {#if att.kind === "git"}
              <GitBranch size={12} class="text-amber-400" />
            {:else if att.kind === "directory"}
              <Folder size={12} class="text-sky-400" />
            {:else if att.previewUrl || att.name.match(/\.(png|jpe?g|gif|webp|bmp)$/i)}
              {#if att.previewUrl}
                <img src={att.previewUrl} alt={att.name} class="w-4 h-4 object-cover rounded shrink-0 border border-subtle" />
              {:else}
                <Image size={12} class="text-emerald-400" />
              {/if}
            {:else}
              <FileCode size={12} class="text-accent-theme" />
            {/if}
            <span class="font-mono text-[11px] truncate max-w-[220px]" title={att.path}>{att.name}</span>
            <button
              type="button"
              onclick={() => removeAttachment(att.id)}
              class="text-muted-theme hover:text-rose-400 p-0.5 rounded transition-colors cursor-pointer"
              title="Remove attachment"
            >
              <X size={11} />
            </button>
          </div>
        {/each}
        <button
          type="button"
          onclick={() => (attachments = [])}
          class="text-[10px] text-muted-theme hover:text-rose-400 underline ml-1 cursor-pointer transition-colors"
        >
          Clear all
        </button>
      </div>
    {/if}

    <textarea
      bind:this={textareaElem}
      bind:value={inputPrompt}
      onkeydown={handleKeyDown}
      oninput={() => { historyIndex = -1; checkMentionTrigger(); checkSlashTrigger(); }}
      onpaste={handlePaste}
      placeholder={isStreaming
        ? "🎯 Steer active agent in real time (e.g. skip tests, focus on src/api)... Press Enter or click Steer"
        : "Type prompt, '/' for tools & commands, or @file, @git:diff... (Shift+Enter for newline, Enter to send)"}
      rows="3"
      class="w-full px-3.5 py-2.5 bg-transparent text-primary-theme placeholder:text-muted-theme text-xs focus:outline-none resize-none font-sans select-text"
    ></textarea>

    <div class="flex items-center justify-between gap-2 px-3 py-2 border-t border-subtle text-[11px] text-muted-theme min-w-0">
      <div class="flex items-center gap-2 min-w-0 flex-1">
        <!-- Attachment Dropdown Action Button -->
        <div class="relative shrink-0">
          <Tooltip
            text="Attach Context"
            subtext="Select workspace files, folders, or git diffs (@git:diff, @git:staged) to include in prompt"
            shortcut="@"
            position="top"
          >
            <button
              type="button"
              onclick={() => (showAttachMenu = !showAttachMenu)}
              class="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-surface hover:bg-surface-hover text-secondary-theme hover:text-primary-theme transition-colors border border-theme-default cursor-pointer text-xs shrink-0"
            >
              <Paperclip size={13} class="text-accent-theme shrink-0" />
              <span class="font-medium hidden sm:inline">Attach</span>
              <ChevronDown size={11} class="opacity-60 shrink-0" />
            </button>
          </Tooltip>

          <!-- Attachment Quick Menu -->
          {#if showAttachMenu}
            <div
              class="fixed inset-0 z-30"
              onclick={() => (showAttachMenu = false)}
              role="presentation"
            ></div>
            <div class="absolute bottom-full left-0 mb-2 w-56 bg-surface-elevated border border-subtle rounded-xl shadow-2xl py-1.5 z-40 text-xs">
              <button
                type="button"
                onclick={() => {
                  showAttachMenu = false;
                  filePickerMode = "file";
                  showFilePickerModal = true;
                }}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <FileIcon size={14} class="text-accent-theme" />
                <span>Attach Workspace File...</span>
              </button>

              <button
                type="button"
                onclick={() => {
                  showAttachMenu = false;
                  filePickerMode = "directory";
                  showFilePickerModal = true;
                }}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <Folder size={14} class="text-sky-400" />
                <span>Attach Workspace Folder...</span>
              </button>

              <div class="my-1 border-t border-subtle"></div>
              <div class="px-3 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-theme">Git Context</div>

              <button
                type="button"
                onclick={() => handleAddGitPreset("diff")}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <GitBranch size={14} class="text-amber-400" />
                <span class="font-mono text-[11px]">@git:diff</span>
                <span class="text-[10px] text-muted-theme ml-auto">unstaged</span>
              </button>

              <button
                type="button"
                onclick={() => handleAddGitPreset("staged")}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <GitBranch size={14} class="text-emerald-400" />
                <span class="font-mono text-[11px]">@git:staged</span>
                <span class="text-[10px] text-muted-theme ml-auto">staged</span>
              </button>

              <button
                type="button"
                onclick={() => handleAddGitPreset("status")}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <GitBranch size={14} class="text-sky-400" />
                <span class="font-mono text-[11px]">@git:status</span>
                <span class="text-[10px] text-muted-theme ml-auto">overview</span>
              </button>

              <div class="my-1 border-t border-subtle"></div>

              <button
                type="button"
                onclick={handleCustomPathPrompt}
                class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-secondary-theme hover:text-primary-theme flex items-center gap-2 cursor-pointer"
              >
                <Plus size={14} class="text-muted-theme" />
                <span>Custom Path / Ref...</span>
              </button>

              {#if onTriggerDebugDoctor}
                <div class="my-1 border-t border-subtle"></div>
                <button
                  type="button"
                  onclick={() => {
                    showAttachMenu = false;
                    onTriggerDebugDoctor();
                  }}
                  class="w-full px-3 py-1.5 text-left hover:bg-surface-hover text-rose-400 hover:text-rose-300 flex items-center gap-2 cursor-pointer"
                >
                  <Bug size={14} class="text-rose-400" />
                  <span>Instant Debug Doctor</span>
                  <span class="text-[10px] text-muted-theme font-mono ml-auto">Ctrl+Alt+D</span>
                </button>
              {/if}
            </div>
          {/if}
        </div>

        <Tooltip
          text={`Working Dir: ${workspace?.path || "C:\\"}`}
          subtext="Commands, MCP tools, and file paths execute relative to this root folder."
          position="top"
          class="min-w-0 inline-flex items-center"
        >
          <div
            title={`Working Dir: ${workspace?.path || "C:\\"}`}
            class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-surface/80 border border-subtle/80 text-secondary-theme cursor-help min-w-0 max-w-[160px] sm:max-w-[280px]"
          >
            <Folder size={12} class="text-sky-400 shrink-0" />
            <span class="font-mono text-[11px] truncate">{folderBasename}</span>
          </div>
        </Tooltip>
      </div>

      <div class="flex items-center gap-2 shrink-0 ml-auto">
        {#if isStreaming}
          {#if inputPrompt.trim() || attachments.length > 0}
            <Tooltip
              text="Steer Active Agent"
              subtext="Inject guidance into the active turn immediately"
              shortcut="Enter"
              position="top"
            >
              <button
                onclick={handleSteer}
                disabled={!inputPrompt.trim()}
                class="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-amber-500 hover:bg-amber-400 disabled:opacity-40 text-white font-semibold text-xs transition-colors shadow-xs cursor-pointer"
              >
                <Compass size={12} />
                <span>Steer</span>
                <span class="text-[10px] opacity-75 font-mono">Enter</span>
              </button>
            </Tooltip>
            {#if onQueuePrompt}
              <Tooltip
                text="Queue Next Turn"
                subtext="Send automatically right after the current turn completes"
                shortcut="Alt+Enter"
                position="top"
              >
                <button
                  type="button"
                  onclick={handleQueue}
                  class="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-surface-elevated hover:bg-surface-hover border border-accent-theme/40 text-accent-theme font-semibold text-xs transition-colors shadow-xs cursor-pointer"
                >
                  <Clock size={12} />
                  <span>Queue</span>
                </button>
              </Tooltip>
            {/if}
          {/if}
          <Tooltip
            text="Cancel Generation"
            subtext="Interrupt active model output or tool execution"
            shortcut="Esc"
            position="top"
          >
            <button
              onclick={onCancelPrompt}
              class="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-rose-500 hover:bg-rose-400 text-white font-medium text-xs transition-colors cursor-pointer"
            >
              <Square size={12} />
              <span>Stop</span>
              <span class="text-[10px] opacity-75 font-mono">Esc</span>
            </button>
          </Tooltip>
        {:else}
          <Tooltip
            text="Send Message"
            subtext="Submit prompt and attached files to Gemini"
            shortcut="Enter"
            position="top"
          >
            <button
              onclick={handleSubmit}
              disabled={!inputPrompt.trim() && attachments.length === 0}
              class="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-accent-theme hover:bg-accent-hover disabled:opacity-40 disabled:hover:bg-accent-theme text-white font-semibold text-xs transition-colors shadow-xs cursor-pointer"
            >
              <Send size={12} />
              <span>Send</span>
              <span class="text-[10px] opacity-75 font-mono">Enter</span>
            </button>
          </Tooltip>
        {/if}
      </div>
    </div>
  </div>
</div>

<!-- Workspace File / Folder Picker Modal -->
<FilePickerModal
  isOpen={showFilePickerModal}
  mode={filePickerMode}
  workspaceFiles={workspaceFiles || []}
  onClose={() => (showFilePickerModal = false)}
  onSelect={(entry: WorkspaceFileEntry) => {
    addAttachment({
      id: "att-" + Date.now() + "-" + Math.random().toString(36).substring(2, 6),
      name: entry.name + (entry.is_dir ? "/" : ""),
      path: entry.relative_path.replace(/\\/g, "/") + (entry.is_dir ? "/" : ""),
      kind: entry.is_dir ? "directory" : "file",
    });
  }}
  onSelectCustomPath={(customPath: string) => {
    const clean = customPath.replace(/^@/, "").trim();
    addAttachment({
      id: "att-" + Date.now() + "-" + Math.random().toString(36).substring(2, 6),
      name: clean,
      path: clean,
      kind: clean.endsWith("/") ? "directory" : "file",
    });
  }}
/>
