// WebGL context loss handling as a small state machine (pure, timers injected for tests).
// lost -> wait for the browser to restore the context -> otherwise re-initialize -> otherwise degrade.

export type RendererStatus = 'ok' | 'recovering' | 'degraded';

export interface ContextRecoveryOptions {
  /** How long to wait for webglcontextrestored before re-initializing the renderer. */
  readonly restoreTimeoutMs: number;
  /** Rebuilds the renderer. Resolves false, or rejects, when WebGL cannot be brought back. */
  readonly reinit: () => Promise<boolean>;
  readonly onStatus: (status: RendererStatus) => void;
}

export class ContextRecovery {
  status: RendererStatus = 'ok';
  private timer: ReturnType<typeof setTimeout> | null = null;
  private destroyed = false;

  constructor(private readonly options: ContextRecoveryOptions) {}

  /** `webglcontextlost` fired. */
  lost(): void {
    if (this.destroyed) return;
    this.clearTimer();
    this.setStatus('recovering');
    this.timer = setTimeout(() => void this.reinit(), this.options.restoreTimeoutMs);
  }

  /** `webglcontextrestored` fired. Also accepted after degrading: the browser may restore late. */
  restored(): void {
    if (this.destroyed) return;
    this.clearTimer();
    this.setStatus('ok');
  }

  destroy(): void {
    this.destroyed = true;
    this.clearTimer();
  }

  private async reinit(): Promise<void> {
    this.timer = null;
    const recovered = await this.options.reinit().catch(() => false);
    if (this.destroyed || this.status !== 'recovering') return;
    this.setStatus(recovered ? 'ok' : 'degraded');
  }

  private clearTimer(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  private setStatus(status: RendererStatus): void {
    if (this.status === status) return;
    this.status = status;
    this.options.onStatus(status);
  }
}
