export const PENDING_INPUT_MESSAGE = "Computer input is paused while a request is pending.";

/** Approvals and blocking questions share the daemon permission lifecycle. */
export class ApprovalPause {
  private epoch = 0;
  private readonly pending = new Map<string, Set<string>>();

  get paused(): boolean {
    return this.pending.size > 0;
  }

  inputEpoch(): number | null {
    return this.paused ? null : this.epoch;
  }

  canSend(epoch: number): boolean {
    return !this.paused && this.epoch === epoch;
  }

  request(agentId: string, requestId: string): void {
    if (!this.paused) this.epoch += 1;
    const requests = this.pending.get(agentId) ?? new Set();
    requests.add(requestId);
    this.pending.set(agentId, requests);
  }

  resolve(agentId: string, requestId: string): void {
    const requests = this.pending.get(agentId);
    if (!requests) return;
    requests.delete(requestId);
    if (requests.size === 0) this.clear(agentId);
  }

  reset(): void {
    this.pending.clear();
  }

  clear(agentId: string): void {
    this.pending.delete(agentId);
  }
}
