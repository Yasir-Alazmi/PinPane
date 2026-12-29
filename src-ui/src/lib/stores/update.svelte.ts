import { checkForUpdate, installUpdate } from '../ipc';
import type { UpdateCheckResult, UpdateProgressEvent } from '../types';

/** A newer version of the program: looking for it and installing it. */
export class ProgramUpdate {
  found = $state.raw<UpdateCheckResult | null>(null);
  checking = $state(false);
  installing = $state(false);
  progress = $state.raw<UpdateProgressEvent | null>(null);
  dismissed = $state(false);
  version = $derived(this.found?.status === 'available' ? this.found.latestVersion : null);

  /** `askedIn` is the running version when the reader asked. Otherwise a failure stays quiet. */
  async check(askedIn?: string) {
    if (this.checking || this.installing) return;
    this.checking = true;
    try {
      this.found = await checkForUpdate();
      if (this.found.status === 'available') this.dismissed = false;
    } catch (err) {
      if (askedIn === undefined) return;
      this.found = {
        status: 'error',
        currentVersion: askedIn,
        latestVersion: null,
        notes: null,
        pubDate: null,
        message: String(err),
      };
    } finally {
      this.checking = false;
    }
  }

  async install() {
    if (this.installing) return;
    this.installing = true;
    this.progress = { phase: 'downloading', downloadedBytes: 0, totalBytes: null };
    try {
      await installUpdate();
    } finally {
      this.installing = false;
    }
  }
}
