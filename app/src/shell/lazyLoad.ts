import { createElement, use, type ComponentType, type ReactNode } from "react";

type Ready<P> = Promise<ComponentType<P>> & { status?: "fulfilled"; value?: ComponentType<P> };

export type LazyComponent<P> = ((props: P) => ReactNode) & { preload: () => Promise<unknown> & { status?: "fulfilled" } };

const registry: Array<() => Promise<unknown>> = [];

/**
 * A component loaded from its own chunk the first time it renders. Unlike `React.lazy`, a component whose chunk has already
 * arrived renders in the same pass (the promise carries its settled value, which `use` reads without suspending), so a screen
 * opened after `preloadWhenIdle` has run never shows a fallback and tests can `await preloadAll()` and render synchronously.
 */
export function lazyNamed<M extends Record<string, unknown>, K extends keyof M & string>(
  load: () => Promise<M>,
  name: K,
): LazyComponent<M[K] extends ComponentType<infer P> ? P : never> {
  type P = M[K] extends ComponentType<infer Q> ? Q : never;
  let ready: Ready<P> | null = null;
  const preload = (): Ready<P> => {
    if (!ready) {
      const promise: Ready<P> = load().then((module) => {
        const component = module[name] as ComponentType<P>;
        promise.status = "fulfilled";
        promise.value = component;
        return component;
      });
      ready = promise;
      promise.catch(() => {
        if (ready === promise) ready = null;
      });
    }
    return ready;
  };
  const Lazy = (props: P): ReactNode => createElement(use(preload() as Promise<ComponentType<P>>) as ComponentType<Record<string, unknown>>, props as Record<string, unknown>);
  Lazy.preload = preload;
  registry.push(preload);
  return Lazy;
}

export function openWhenLoaded(parts: ReadonlyArray<Pick<LazyComponent<never>, "preload">>, open: () => void): void {
  const pending = parts.map((part) => part.preload()).filter((ready) => ready.status !== "fulfilled");
  if (pending.length === 0) open();
  else void Promise.all(pending).then(open, open);
}

export async function preloadAll(): Promise<void> {
  let loaded = 0;
  while (loaded < registry.length) {
    const batch = registry.slice(loaded);
    loaded = registry.length;
    await Promise.all(batch.map((preload) => preload()));
  }
}

type Idle = (cb: () => void) => void;

const idle: Idle = (cb) => {
  if (typeof requestIdleCallback === "function") requestIdleCallback(cb, { timeout: 2000 });
  else setTimeout(cb, 200);
};

/** Loads every chunk one at a time in idle time, after the first screen is up, so a later click finds its code already parsed. */
export function preloadWhenIdle(schedule: Idle = idle): void {
  const queue = [...registry];
  const next = () => {
    const preload = queue.shift();
    if (!preload) return;
    void preload().catch(() => undefined);
    schedule(next);
  };
  schedule(next);
}
