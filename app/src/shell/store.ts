export class Registry<T> {
  private entries = new Map<string, ReadonlyArray<T>>();
  private sigs = new Map<string, string>();
  private cache: ReadonlyArray<T> = [];
  private dirty = false;
  private listeners = new Set<() => void>();

  constructor(private sig: (item: T) => string) {}

  set = (key: string, items: ReadonlyArray<T>) => {
    const sig = items.map(this.sig).join("\u0001");
    this.entries.set(key, items);
    this.dirty = true;
    if (this.sigs.get(key) !== sig) {
      this.sigs.set(key, sig);
      this.emit();
    }
  };

  delete = (key: string) => {
    if (!this.entries.delete(key)) return;
    this.sigs.delete(key);
    this.dirty = true;
    this.emit();
  };

  snapshot = (): ReadonlyArray<T> => {
    if (this.dirty) {
      this.cache = [...this.entries.values()].flat();
      this.dirty = false;
    }
    return this.cache;
  };

  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };

  private emit() {
    this.listeners.forEach((fn) => fn());
  }
}
