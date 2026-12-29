<script lang="ts">
  import type { PromptTemplate, Workspace, GeneratedSkillResult } from "#lib/types.ts";
  import { X, BookOpen, Sparkles, Save, Copy, Check } from "lucide-svelte";
  import ModalShell from "#lib/components/ModalShell.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { dialogManager } from "#lib/dialog.svelte.ts";

  let {
    isOpen = false,
    templates = [],
    activeWorkspace = null,
    onClose,
    onSelectTemplate,
  }: {
    isOpen: boolean;
    templates: PromptTemplate[];
    activeWorkspace?: Workspace | null;
    onClose: () => void;
    onSelectTemplate: (text: string) => void;
  } = $props();

  let activeCategory = $state("All");
  let categories = $derived(["All", ...new Set(templates.map((t) => t.category))]);
  let filteredTemplates = $derived(
    activeCategory === "All"
      ? templates
      : templates.filter((t) => t.category === activeCategory)
  );

  let showSkillGenerator = $state(false);
  let skillGoal = $state("");
  let skillNameInput = $state("");
  let isGeneratingSkill = $state(false);
  let isSavingSkill = $state(false);
  let generatedSkillMarkdown = $state("");
  let generatedSkillMeta = $state<GeneratedSkillResult | null>(null);
  let skillStatus = $state<{ type: "success" | "error"; text: string } | null>(null);
  let copiedSkill = $state(false);

  async function handleGenerateSkill() {
    if (!activeWorkspace?.path || !skillGoal.trim() || isGeneratingSkill) return;
    isGeneratingSkill = true;
    skillStatus = null;
    try {
      const res = await invoke<GeneratedSkillResult>("generate_workspace_skill", {
        workspacePath: activeWorkspace.path,
        goal: skillGoal.trim(),
        skillName: skillNameInput.trim() || null,
      });
      generatedSkillMeta = res;
      generatedSkillMarkdown = res.skillMarkdown;
      if (!skillNameInput.trim()) {
        skillNameInput = res.skillName;
      }
      skillStatus = {
        type: "success",
        text: `Drafted ${res.skillName}/SKILL.md via ${res.engine} (${res.model}, ${res.source}) in ${(res.durationMs / 1000).toFixed(1)}s.`,
      };
    } catch (e: any) {
      skillStatus = { type: "error", text: e?.toString() || "Skill generation failed." };
    } finally {
      isGeneratingSkill = false;
    }
  }

  async function handleSaveSkill(scope: "workspace" | "global") {
    const md = generatedSkillMarkdown.trim();
    const name = (skillNameInput || generatedSkillMeta?.skillName || "").trim();
    if (!md || !name || isSavingSkill) return;
    if (scope === "workspace" && !activeWorkspace?.path) return;
    isSavingSkill = true;
    skillStatus = null;
    try {
      const savedPath = await invoke<string>("save_workspace_skill", {
        workspacePath: activeWorkspace?.path || null,
        skillName: name,
        skillMarkdown: md,
        scope,
        overwrite: false,
      });
      skillStatus = { type: "success", text: `Saved SKILL.md to ${savedPath}` };
    } catch (e: any) {
      const msg = e?.toString() || "Failed to save SKILL.md";
      if (msg.toLowerCase().includes("already exists")) {
        const overwrite = await dialogManager.confirm(
          `Skill "${name}" already exists. Overwrite existing SKILL.md?`,
          { title: "Overwrite Skill?", confirmText: "Overwrite" }
        );
        if (overwrite) {
          try {
            const savedPath = await invoke<string>("save_workspace_skill", {
              workspacePath: activeWorkspace?.path || null,
              skillName: name,
              skillMarkdown: md,
              scope,
              overwrite: true,
            });
            skillStatus = { type: "success", text: `Updated ${savedPath}` };
          } catch (err2: any) {
            skillStatus = { type: "error", text: err2?.toString() || "Failed to overwrite skill." };
          }
        }
      } else {
        skillStatus = { type: "error", text: msg };
      }
    } finally {
      isSavingSkill = false;
    }
  }

  async function handleCopySkill() {
    if (!generatedSkillMarkdown.trim()) return;
    try {
      await navigator.clipboard.writeText(generatedSkillMarkdown);
      copiedSkill = true;
      setTimeout(() => (copiedSkill = false), 1800);
    } catch {
      // Ignore clipboard failure
    }
  }
</script>

<ModalShell
  {isOpen}
  {onClose}
  ariaLabel="Prompt Template Library"
  panelClass="w-full max-w-2xl bg-surface border border-theme-default rounded-2xl shadow-2xl overflow-hidden flex flex-col max-h-[80vh]"
>
      <!-- Header -->
      <div class="px-5 py-4 border-b border-subtle flex items-center justify-between bg-surface-elevated/40">
        <div class="flex items-center gap-2">
          <BookOpen size={18} class="text-accent-theme" />
          <h2 class="text-sm font-semibold text-primary-theme">Prompt Template Library</h2>
        </div>
        <button onclick={onClose} class="p-1 text-secondary-theme hover:text-primary-theme rounded" aria-label="Close modal">
          <X size={16} />
        </button>
      </div>

      <!-- Categories Filter -->
      <div class="px-5 py-2.5 border-b border-subtle flex items-center justify-between gap-2 text-xs">
        <div class="flex items-center gap-1.5 overflow-x-auto">
          {#each categories as cat}
            <button
              onclick={() => (activeCategory = cat)}
              class="px-2.5 py-1 rounded-full transition-colors {activeCategory === cat ? 'bg-accent-theme text-white font-semibold shadow-xs' : 'bg-surface-elevated text-secondary-theme hover:text-primary-theme'}"
            >
              {cat}
            </button>
          {/each}
        </div>
        {#if activeWorkspace?.path}
          <button
            type="button"
            onclick={() => (showSkillGenerator = !showSkillGenerator)}
            class="flex items-center gap-1.5 px-2.5 py-1 rounded-full border shrink-0 transition-colors cursor-pointer {showSkillGenerator ? 'bg-violet-500/20 border-violet-500/40 text-violet-200 font-semibold' : 'bg-surface-elevated border-theme-default text-secondary-theme hover:text-primary-theme'}"
          >
            <Sparkles size={12} />
            <span>Skill Generator</span>
          </button>
        {/if}
      </div>

      {#if showSkillGenerator && activeWorkspace?.path}
        <div class="px-5 py-3.5 border-b border-subtle bg-surface-elevated/45 space-y-2.5 text-xs">
          <div class="flex flex-col sm:flex-row gap-2">
            <input
              type="text"
              bind:value={skillGoal}
              placeholder="Describe workflow for new SKILL.md (e.g. Run Tauri release gate & verify WinGet manifest)"
              class="flex-1 px-3 py-1.5 rounded-lg bg-app border border-theme-default text-primary-theme focus:outline-none focus:border-accent-theme"
            />
            <input
              type="text"
              bind:value={skillNameInput}
              placeholder="Skill slug (optional)"
              class="w-full sm:w-44 px-3 py-1.5 rounded-lg bg-app border border-theme-default text-primary-theme font-mono focus:outline-none focus:border-accent-theme"
            />
            <button
              type="button"
              onclick={handleGenerateSkill}
              disabled={isGeneratingSkill || !skillGoal.trim()}
              class="flex items-center justify-center gap-1.5 px-3 py-1.5 rounded-lg bg-accent-theme text-white font-medium hover:opacity-90 cursor-pointer disabled:opacity-45 shrink-0"
            >
              <Sparkles size={13} class={isGeneratingSkill ? "animate-spin" : ""} />
              <span>{isGeneratingSkill ? "Generating..." : "Draft SKILL.md"}</span>
            </button>
          </div>
          {#if skillStatus}
            <div class="px-2.5 py-1.5 rounded-md text-[11px] {skillStatus.type === 'success' ? 'bg-emerald-500/12 text-emerald-400 border border-emerald-500/25' : 'bg-rose-500/12 text-rose-400 border border-rose-500/25'}">
              {skillStatus.text}
            </div>
          {/if}
          {#if generatedSkillMarkdown}
            <textarea
              bind:value={generatedSkillMarkdown}
              rows="7"
              class="w-full px-3 py-2 rounded-lg bg-app border border-theme-default font-mono text-[11px] text-primary-theme focus:outline-none focus:border-accent-theme resize-y"
            ></textarea>
            <div class="flex items-center justify-between gap-2 flex-wrap">
              <button
                type="button"
                onclick={handleCopySkill}
                class="flex items-center gap-1 px-2.5 py-1 rounded-md bg-surface hover:bg-surface-hover border border-theme-default text-[11px] text-secondary-theme hover:text-primary-theme cursor-pointer"
              >
                {#if copiedSkill}
                  <Check size={12} class="text-emerald-400" />
                  <span>Copied</span>
                {:else}
                  <Copy size={12} />
                  <span>Copy</span>
                {/if}
              </button>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  onclick={() => handleSaveSkill("workspace")}
                  disabled={isSavingSkill}
                  class="flex items-center gap-1 px-2.5 py-1 rounded-md bg-emerald-600 hover:bg-emerald-500 text-white text-[11px] font-medium cursor-pointer disabled:opacity-45"
                >
                  <Save size={12} />
                  <span>Save to Workspace (.agents/skills)</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleSaveSkill("global")}
                  disabled={isSavingSkill}
                  class="flex items-center gap-1 px-2.5 py-1 rounded-md bg-surface-elevated hover:bg-surface-hover border border-theme-default text-primary-theme text-[11px] font-medium cursor-pointer disabled:opacity-45"
                >
                  <Save size={12} />
                  <span>Save Globally</span>
                </button>
              </div>
            </div>
          {/if}
        </div>
      {/if}

      <!-- Templates Grid -->
      <div class="flex-1 overflow-y-auto p-5 grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
        {#each filteredTemplates as item}
          <div class="p-3.5 rounded-xl bg-app/60 border border-subtle hover:border-theme-strong flex flex-col justify-between transition-colors">
            <div>
              <div class="flex items-center justify-between mb-1.5">
                <span class="font-semibold text-primary-theme">{item.title}</span>
                <span class="text-[10px] px-1.5 py-0.5 rounded bg-surface-elevated text-accent-theme font-mono">{item.category}</span>
              </div>
              <p class="text-[11px] text-secondary-theme leading-relaxed line-clamp-3">
                {item.content}
              </p>
            </div>

            <div class="mt-3 pt-2.5 border-t border-subtle flex items-center justify-end">
              <button
                onclick={() => {
                  onSelectTemplate(item.content);
                  onClose();
                }}
                class="flex items-center gap-1 text-xs text-accent-theme hover:underline font-medium transition-colors"
              >
                <span>Use Prompt</span>
                &rarr;
              </button>
            </div>
          </div>
        {/each}
      </div>
</ModalShell>
