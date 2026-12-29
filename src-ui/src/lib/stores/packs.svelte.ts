import {
  installPack,
  isTauriRuntime,
  listPacks,
  refreshPackCatalog,
  setPackEnabled,
  stopPackRuntime,
  uninstallPack,
} from '../ipc';
import type { PackProgressEvent, PackStatusInfo } from '../types';

/** The add-on an error asks for, if it asks for one. */
export function parsePackError(err: unknown): { mode: 'required' | 'disabled'; packId: string } | null {
  const msg = String(err);
  const req = msg.match(/PACK_REQUIRED:([a-z0-9-]+)/i);
  if (req) return { mode: 'required', packId: req[1] };
  const dis = msg.match(/PACK_DISABLED:([a-z0-9-]+)/i);
  if (dis) return { mode: 'disabled', packId: dis[1] };
  return null;
}

export function isPackStoppedError(err: unknown): boolean {
  return String(err).includes('PACK_STOPPED:');
}

/** The add-ons and what is happening to them. */
export class PackList {
  all = $state.raw<PackStatusInfo[]>([]);
  progress = $state.raw<Record<string, PackProgressEvent | null>>({});
  refreshing = $state(false);
  updates = $derived(this.all.filter((p) => p.updateAvailable).length);
  #onError: (err: unknown) => void;

  constructor(onError: (err: unknown) => void) {
    this.#onError = onError;
  }

  /** What is on this device, without asking the internet. */
  async load() {
    this.all = await listPacks().catch(() => this.all);
  }

  put(updated: PackStatusInfo) {
    this.all = this.all.some((p) => p.id === updated.id)
      ? this.all.map((p) => (p.id === updated.id ? updated : p))
      : [...this.all, updated];
  }

  async refresh() {
    if (!isTauriRuntime() || this.refreshing) return;
    this.refreshing = true;
    try {
      this.all = await refreshPackCatalog();
    } catch (err) {
      this.#onError(err);
    } finally {
      this.refreshing = false;
    }
  }

  install(id: string) {
    this.progress = { ...this.progress, [id]: null };
    return this.#change(installPack(id));
  }

  async uninstall(id: string) {
    await this.#change(uninstallPack(id));
  }

  async enable(id: string, enabled: boolean) {
    await this.#change(setPackEnabled(id, enabled));
  }

  async stop(id: string) {
    await this.#change(stopPackRuntime(id));
  }

  report(event: PackProgressEvent) {
    this.progress = { ...this.progress, [event.packId]: event.phase === 'ready' ? null : event };
    if (event.phase === 'ready' || event.phase === 'error') void this.load();
  }

  async #change(work: Promise<PackStatusInfo>): Promise<PackStatusInfo | null> {
    try {
      const updated = await work;
      this.put(updated);
      return updated;
    } catch (err) {
      this.#onError(err);
      return null;
    }
  }
}
