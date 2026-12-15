export type ModalType =
  | "search"
  | "workspace"
  | "templates"
  | "theme"
  | "mcp"
  | "cli-setup"
  | "rewind"
  | "cli-settings"
  | "plugins"
  | "agents"
  | "palette";

class ModalManager {
  active = $state<ModalType | null>(null);
  requestedTab = $state<string | null>(null);

  isOpen(type: ModalType): boolean {
    return this.active === type;
  }

  open(type: ModalType) {
    this.requestedTab = null;
    this.active = type;
  }

  openWithTab(type: ModalType, tab: string) {
    this.requestedTab = tab;
    this.active = type;
  }

  consumeRequestedTab(): string | null {
    const tab = this.requestedTab;
    this.requestedTab = null;
    return tab;
  }

  close() {
    this.requestedTab = null;
    this.active = null;
  }

  toggle(type: ModalType) {
    this.requestedTab = null;
    this.active = this.active === type ? null : type;
  }
}

export const modalManager = new ModalManager();
