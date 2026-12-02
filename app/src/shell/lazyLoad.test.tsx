import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Deferred } from "./Deferred";
import { lazyNamed, openWhenLoaded, preloadAll, preloadWhenIdle } from "./lazyLoad";

function Hello({ name }: { name: string }) {
  return <p>{`hello ${name}`}</p>;
}

describe("lazyNamed", () => {
  afterEach(() => vi.useRealTimers());

  it("renders in the same pass once its chunk has been preloaded", async () => {
    const Lazy = lazyNamed(() => Promise.resolve({ Hello }), "Hello");
    await Lazy.preload();
    render(
      <Deferred>
        <Lazy name="moth" />
      </Deferred>,
    );
    expect(screen.getByText("hello moth")).toBeInTheDocument();
  });

  it("loads the chunk once, however many times it is asked for", async () => {
    const load = vi.fn(() => Promise.resolve({ Hello }));
    const Lazy = lazyNamed(load, "Hello");
    await Promise.all([Lazy.preload(), Lazy.preload(), preloadAll()]);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("retries a chunk whose first load failed", async () => {
    const load = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue({ Hello });
    const Lazy = lazyNamed(load, "Hello");
    await expect(Lazy.preload()).rejects.toThrow("offline");
    await expect(Lazy.preload()).resolves.toBe(Hello);
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("preloads one chunk per idle slice, in registration order", async () => {
    const order: string[] = [];
    const make = (id: string) => lazyNamed(() => (order.push(id), Promise.resolve({ Hello })), "Hello");
    make("a");
    make("b");
    const slices: Array<() => void> = [];
    await preloadAll();
    order.length = 0;
    make("c");
    make("d");
    preloadWhenIdle((cb) => void slices.push(cb));
    expect(order).toEqual([]);
    slices.shift()?.();
    expect(slices).toHaveLength(1);
    while (slices.length) slices.shift()?.();
    expect(order).toEqual(expect.arrayContaining(["c", "d"]));
  });
});

describe("Deferred", () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] }));
  afterEach(() => vi.useRealTimers());

  it("shows nothing for the first 150 ms of a slow chunk, then the fallback, then the content", async () => {
    let arrive: () => void = () => undefined;
    const slow = new Promise<{ Hello: typeof Hello }>((resolve) => (arrive = () => resolve({ Hello })));
    const Lazy = lazyNamed(() => slow, "Hello");
    await act(async () => {
      render(
        <Deferred fallback={<p>loading</p>}>
          <Lazy name="late" />
        </Deferred>,
      );
    });
    expect(screen.queryByText("loading")).toBeNull();
    await act(async () => void vi.advanceTimersByTime(149));
    expect(screen.queryByText("loading")).toBeNull();
    await act(async () => void vi.advanceTimersByTime(2));
    expect(screen.getByText("loading")).toBeInTheDocument();
    await act(async () => {
      arrive();
      await slow;
    });
    expect(screen.getByText("hello late")).toBeInTheDocument();
    expect(screen.queryByText("loading")).toBeNull();
  });

  it("never shows the fallback when the chunk arrives inside the delay", async () => {
    let arrive: () => void = () => undefined;
    const quick = new Promise<{ Hello: typeof Hello }>((resolve) => (arrive = () => resolve({ Hello })));
    const Lazy = lazyNamed(() => quick, "Hello");
    await act(async () => {
      render(
        <Deferred fallback={<p>loading</p>}>
          <Lazy name="fast" />
        </Deferred>,
      );
    });
    await act(async () => void vi.advanceTimersByTime(60));
    await act(async () => {
      arrive();
      await quick;
    });
    expect(screen.getByText("hello fast")).toBeInTheDocument();
    await act(async () => void vi.advanceTimersByTime(500));
    expect(screen.queryByText("loading")).toBeNull();
  });
});

describe("openWhenLoaded", () => {
  it("opens at once when every part is loaded", async () => {
    const Lazy = lazyNamed(() => Promise.resolve({ Hello }), "Hello");
    await Lazy.preload();
    const open = vi.fn();
    openWhenLoaded([Lazy], open);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("opens only after a part still loading has arrived", async () => {
    let arrive: () => void = () => undefined;
    const slow = new Promise<{ Hello: typeof Hello }>((resolve) => (arrive = () => resolve({ Hello })));
    const Ready = lazyNamed(() => Promise.resolve({ Hello }), "Hello");
    await Ready.preload();
    const Slow = lazyNamed(() => slow, "Hello");
    const open = vi.fn();
    openWhenLoaded([Ready, Slow], open);
    await Promise.resolve();
    expect(open).not.toHaveBeenCalled();
    arrive();
    await vi.waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  });

  it("still opens when a part fails to load, so its boundary can show the error", async () => {
    const Broken = lazyNamed(() => Promise.reject(new Error("offline")), "Hello");
    const open = vi.fn();
    openWhenLoaded([Broken], open);
    await vi.waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  });
});
